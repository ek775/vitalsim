# Cardiac electrical sources and the twelve-lead ECG

This is an initial, deterministic **forward model**, not a clinically validated
ECG simulator. It calculates spatial myocardial voltage gradients, projects
their equivalent current dipoles to ten electrodes, and derives twelve
simultaneous leads. It does not construct independent P/QRS/T templates per
lead or use a heart-rate-indexed waveform lookup.

## API and coupling

`Patient::new()` includes a default `cardiac::EcgModel`. Each 1 ms patient step
passes the pacing model's events, origins and rhythm context to
`EcgModel::advance_cardiac()`. `PatientOutput::ecg` contains an `EcgSample` at the same
simulation time, with `electrodes_mv[Electrode as usize]` and
`leads_mv[Lead as usize]`. Both enums provide `ALL` in array order.
The electrical model does not alter pacing, circulation, or gas exchange.

`Patient::new_with_ecg(parameters, controls, ecg_parameters)` accepts explicit
`EcgModelParameters { torso, strands }`. `patient.ecg()` exposes the model,
including its dipole sources and the most recent accepted activation at every
strand site. `patient.set_ecg_torso(torso)` changes electrode locations or
conductivity and recomputes capture without resetting tissue activity or time.
Invalid construction, stepping, and geometry updates return `InputError`;
failed patient steps/acquisitions leave all models unchanged.

The electrical model can also run independently, with explicit pacing events:

```rust
use vitalsim::physiology::cardiac::{
    EcgModel, EcgModelParameters,
    ecg::Lead,
};

let mut ecg = EcgModel::new(EcgModelParameters::default())?;
for millisecond in 1..=600 {
    let sample = ecg.advance(millisecond == 1, millisecond == 151)?;
    let lead_ii_mv = sample.leads_mv[Lead::II as usize];
    assert!(lead_ii_mv.is_finite());
}
# Ok::<(), vitalsim::physiology::InputError>(())
```

Changing a rhythm does not erase existing myocardial action potentials:
the remaining activation/recovery completes naturally after arrest. A
junctional escape triggers ventricular sources but no atrial source; complete
AV block allows independently paced atrial and ventricular activity. Escape
uses the same ventricular activation paths as conducted beats, not a separately
validated junctional morphology. AVNRT/AVRT presets add timed retrograde atrial
activation with reversed spatial recruitment.

`advance_cardiac()` enforces matching simulation time and consistent event
flags/origins. The standalone `advance(atrial, ventricular)` API remains an
unmodified normal-recruitment driver. See the complete [rhythm catalog](model.md).

## Myocardial activation and sources

The default has eight spatial strands: right/left atrial myocardium, septum,
apical/lateral/posterior/basal LV, and RV. Each strand contains 129 sites.
The finer spacing resolves the 2 ms upstroke in the default geometry instead
of moving an activation front between widely spaced source midpoints.
Its configured trigger, start delay, length, and conduction velocity determine
the arrival at distance `s`:

```text
activation_time(s) = pacing_event_time + activation_delay + s / velocity
```

A wave advances in order along its strand. A site cannot be re-excited until
its previous action potential has fully recovered; encountering a refractory
site terminates that wave rather than stimulating downstream sites.
The atrial and ventricular triggers come from the existing SA/AV pacing model.
Strand start delays lump interatrial and ventricular recruitment; this does
**not** integrate the separate `ConductionGraph` scaffold or solve a whole-heart
eikonal/bidomain equation.

At each activated site, a prescribed transmembrane excursion rises smoothly
from zero to its amplitude, remains on a plateau, then smoothly returns to
zero. The rise/recovery ramps use `3*u^2 - 2*u^3` for `u` clamped to 0..1.
The spatially uniform healthy resting voltage cancels from the gradient and is omitted.
Action-potential duration (APD, measured to complete recovery) interpolates
between the proximal and distal values.

Two optional signed strand parameters, both zero by default, describe
distal-minus-proximal voltage differences in mV:
`resting_potential_gradient_mv` adds a linearly varying resting voltage, and
`action_potential_amplitude_gradient_mv` varies the AP excursion along the
strand. The distal AP amplitude must remain positive. Resting gradients
contribute diastolic injury currents; AP amplitude gradients change the plateau
relative to the resting segment, producing ST-like deviations through the same
source projection as every other part of the ECG. These parameters allow
qualitative regional injury patterns without inventing independent lead offsets.
They do **not** model coronary perfusion, evolving infarction, or calibrated
diagnostic ST amplitudes; symptom descriptions alone do not establish such a pattern.

For each adjacent pair of sites the equivalent dipole is

```text
p = sigma_intracellular * area(f) * (Vm_proximal - Vm_distal) * direction
area(f) = cross_section_m2 * 16 * f^2 * (1-f)^2
```

`Vm` is converted from mV to V, so `p` has units A*m. This is a finite-volume
approximation to the integral of `-sigma_i * grad(Vm)` along a bundle, with
the dipole placed at the segment midpoint [1]. `f` is normalized distance along
the strand; `cross_section_m2` is the peak effective area. The smooth recruitment
taper avoids the box-shaped P/QRS sources of a uniform, abruptly terminated
bundle. It is an illustrative spatial distribution, not a temporal ECG filter.
Uniform resting or plateau
voltages produce no dipole. Propagating depolarization creates one polarity;
recovery creates the opposite polarity for the same recovery direction.
Shorter distal ventricular APDs allow recovery to proceed in the reverse
sequence, producing concordant repolarization without drawing a separate
T-wave [2,3]. The default regional recovery centers are coordinated: ventricular
recovery end is `340 ms + dot(g, position - strand_center)`, where the illustrative
gradient `g = (-1100, -500, -2200) ms/m` favors left/inferior/anterior recovery
orientation. Endpoint APDs subtract **both** recruitment delay and conduction
time from this recovery end, rather than assigning unrelated regional clocks.
Atrial recovery ends at 230-240 ms after the atrial event, with a much smaller
spatial dispersion, so Ta remains small and overlaps the default QRS rather
than depressing the PR baseline.

Default assumptions are explicit and editable in `EcgModelParameters`:

| Parameter | Default |
| --- | --- |
| Myocardial propagation speed | 0.8 m/s |
| Transmembrane excursion / upstroke | 110 mV / 2 ms |
| Spatial resolution / effective area | 129 sites; smooth taper from zero to configured peak |
| Atrial APD / recovery ramp | Derived from 230-240 ms recovery end; 70 ms ramp |
| Ventricular APD / recovery ramp | Derived from coordinated regional recovery; 100 ms ramp |
| Effective intracellular / torso conductivity | 0.2 / 0.2 S/m |

The approximate AP amplitude, duration, conduction speed, septal-first,
LV-dominant and late-basal recruitment, and reverse ventricular recovery
sequence follow the qualitative physiology in [2,3]. **The numerical strand
coordinates, cross sections, delays, AP shapes/APD gradients and conductivities
are illustrative model choices, not fitted measurements from those sources.**
Regional dipole superposition determines lead morphology and amplitude.
Fixed source/electrode projection geometry is cached and shared across atomic
state clones; moving electrodes rebuilds the cache. Voltages still equal direct
projection of the exposed dipoles, including transient pacing sources.

Rhythm presets select per-wave recruitment: ectopic foci choose the nearer
strand endpoint as the propagation origin, wide ventricular events reduce
conduction speed, and bundle/fascicular block alters spatial recruitment.
Polymorphic VT changes the focus between beats; torsades moves it smoothly with
an amplitude envelope. WPW combines early slow basal activation with delayed
bulk recruitment. Right/left and anterior/posterior territories are coarse
coordinate-based classifications, not patient-specific conduction anatomy.

Fast organized rhythms shorten prescribed APs heuristically to allow repeated
capture; coupled/triplet/run profiles use shorter recovery. AF/VF independently
stimulate regional strands at deterministic irregular intervals (atrial
125-200 ms, ventricular 145-230 ms), with shorter APs and differing directions.
Fine VF scales coarse VF source amplitude by 0.1. Regional stimuli are not
counted as organized chamber beats or mechanical ejections. Paced atrial and
ventricular events add idealized one-step stimulus dipoles. These are qualitative
models, not validated disease-specific ECG morphologies.

Each wave and activated site retains its chosen profile through recovery:
switching presets does not retroactively reshape an existing action potential.

All parameters must be finite, lengths/speeds/areas/conductivities and AP
amplitude/times positive, and APDs longer than upstroke plus recovery.
Start delay is nonnegative; delay plus strand transit is limited to 1 second.
Custom geometry is limited to 128 strands, with at most 64 pending wavefronts
per strand. Excess geometry or pending history returns an explicit `InputError`
without changing state; activations are not silently dropped to satisfy limits.

## Ten-electrode geometry and volume conductor

Coordinates are meters in `[patient-left, inferior, anterior]` axes, relative
to the heart region. The preset represents an illustrative supine adult with
standard limb and chest electrodes [3,4]. `electrodes_m` contains **effective
forward-projection sites**, not a physical skin-position atlas:

| Electrode | Anatomical landmark | Model coordinate (m) |
| --- | --- | --- |
| RA | Right arm, represented at its torso connection | (-0.12, -0.08, 0) |
| LA | Left arm, represented at its torso connection | (0.12, -0.08, 0) |
| LL | Left leg, represented at its torso connection | (0.04, 0.16, 0) |
| RL | Right leg, represented at its torso connection | (-0.04, 0.16, 0) |
| V1 | Fourth intercostal space, right sternal border | (-0.02, 0, 0.11) |
| V2 | Fourth intercostal space, left sternal border | (0.02, 0, 0.11) |
| V3 | Midway between V2 and V4 | (0.055, 0.0225, 0.1025) |
| V4 | Fifth intercostal space, left midclavicular line | (0.09, 0.045, 0.095) |
| V5 | Left anterior axillary line, level with V4 | (0.15, 0.045, 0.06) |
| V6 | Left midaxillary line, level with V4 | (0.18, 0.045, 0) |

Landmarks are established; **these metric coordinates are illustrative reduced
model parameters, not measured anatomy or a validated transfer function**.
With a high-input-impedance recorder, a passive limb approximately extends the
potential from its torso connection to the distal electrode. Evaluating a
free-space dipole directly at a wrist or ankle incorrectly introduces a large
distance attenuation through a medium that does not represent that limb.
The default therefore samples effective limb roots instead; this is a coarse
limb-conduction approximation motivated by the torso/Einthoven model in [3],
not a finite-element torso solution.

Each `TorsoModel::electrodes_m` position can be changed independently to
investigate effective pickup displacement or cable reversal. For limb sites,
changing these values changes the **effective root**, not the distance along a
physical arm or leg. There is no physical limb-length or skin-contact model.
These sites do not claim to reproduce Mason-Likar torso placement or its
differences from standard distal electrode placement.

The forward solution sums the quasi-static potential of every current dipole:

```text
phi(electrode) = sum_k dot(p_k, electrode - source_k)
                      / (4*pi*sigma_torso*|electrode - source_k|^3)
```

The local projection remains the infinite, homogeneous, isotropic
volume-conductor solution [1], evaluated at the effective sites above.
It preserves source orientation, distance dependence, conductivity scaling,
and linear superposition. Output potentials are in mV relative to infinity.
Correcting the limb potentials also changes Wilson's central terminal, so chest
lead voltages are rederived from the same corrected reference. No per-lead
gain, peak fitting, or time-dependent amplitude normalization is applied.
Coincident source/pickup positions and nonfinite/overflowing computations
are errors, not clamped values.

## Lead derivation and acquisition

The lead equations are [3]:

```text
I   = LA - RA                 aVR = RA - (LA + LL)/2
II  = LL - RA                 aVL = LA - (RA + LL)/2
III = LL - LA                 aVF = LL - (RA + LA)/2
WCT = (RA + LA + LL)/3        Vn  = chest_n - WCT
```

RL is the electronic common-mode/reference electrode in a real instrument,
not part of Wilson's central terminal [4]. Its ambient potential is available,
but it does not contribute to any of these twelve lead equations. This ideal
model has no driven-right-leg feedback or electrode impedance.

The twelve signals share the same sources and electrode potentials, so
Einthoven's identity (`II = I + III`), augmented-lead redundancy, and common-mode
cancellation hold algebraically. Moving V2 affects V2, whereas moving a limb
electrode also changes the Wilson reference and thus chest leads.

Signals are generated at the internal 1,000 Hz cadence. `try_acquire()` returns
the raw ECG at its final 125/250/500 Hz acquisition boundary, after advancing
the electrical model on every internal step. **Bandwidth settings remain
metadata: no high/low-pass or anti-alias filters are applied.** These snapshots
must not be treated as band-limited device recordings.

The monitor and six-second paper capture use the same raw 1,000 Hz ECG.
Screen reduction preserves each column's first sample, extrema in time order,
and last sample; it does not join extrema while discarding the column boundaries.
Paper rows reserve +/-2 mV at the selected common gain. Live traces report
off-scale clipping rather than silently changing gain. No high-pass filtering,
baseline subtraction, independent lead gains, or ST flattening is applied.

## Normal-reference comparison

The normal preset was compared qualitatively with LITFL's normal twelve-lead
example and normal-waveform/ST descriptions [6-8], not fitted to one person's
recording. Targets are smooth P/QRS recruitment, a QRS under 100 ms, a quiet
PR/TP reference and isoelectric ST plateau, and predominantly upright T waves
in I, II and V2-V6. III/aVL/V1 polarity can vary normally; a negative S wave in
V1-V3 is not itself ST depression. All leads must retain their shared electrode
derivation rather than being corrected independently.

A reproducible raw comparison uses `cargo run --example simulate -- 4 42`,
aligning the second QRS to its ventricular event. At 1,000 Hz:

| Check | Earlier nine-site source | Refined source |
| --- | --- | --- |
| III QRS second-difference RMS | 0.0450 mV/sample^2 | 0.0021 mV/sample^2 |
| aVL QRS second-difference RMS | 0.0364 mV/sample^2 | 0.0019 mV/sample^2 |
| Maximum II PR departure from TP baseline | 0.1624 mV | Below 0.001 mV |
| V1-V3 ST, 100-160 ms after ventricular event | Near zero despite blocky QRS appearance | Below 0.001 mV |

Second-difference RMS measures discrete stair-stepping, not clinical noise or
diagnostic quality. Regression tests also check these baseline/morphology
properties with physiological variability enabled, selecting TP samples only
after recovery and outside the next P wave. Paper rendering is checked at all
three gains for normal-signal clipping and amplitude preservation.

Median-beat amplitudes were calibrated against MIT-BIH Arrhythmia Database
records 100-109 (`references/analyze_real.py`, `references/final_compare.py`;
see `references/REAL_REFERENCE_TARGETS.md`). Real MLII median beats show P
0.2-0.7 mV, QRS peak-to-peak 0.8-3.2 mV and T 0.3-2.3 mV. With the calibrated
effective strand cross sections, the simulator's NSR II lead reaches about
1.5 mV QRS peak-to-peak with a ~+0.25 mV P wave and ~+0.5 mV T wave, a P wave
about 114 ms before the ventricular event, a QRS above 0.05 mV for roughly
66 ms centered on the R peak about 41 ms after it, and a T wave peaking about
290 ms later - within or near the measured real ranges rather than orders of
magnitude away. The calibration used illustrative effective cross sections; it
is not patient-specific anatomy.

## Sensor artifacts (noise, baseline wander, motion)

Optional ECG sensor artifacts are modeled separately from physiology by
`cardiac::EcgArtifactModel`, configured through `patient.set_ecg_artifacts(seed,
parameters)`, the interpreter's `ecg.artifacts` scenario field, or the monitor's
About panel (mild preset at rest). Parameters: `broadband_rms_mv` per-lead
Gaussian noise, `wander_rms_mv`/`wander_correlation_s` for first-order OU
baseline wander, and `motion_rate_hz`/`motion_amplitude_mv` for Poisson motion
bursts. Presets `clean()`, `mild()`, `moderate()` (default) and `heavy()` are
calibrated against measured real bands: broadband noise RMS of roughly 0.08,
0.2, 0.45 and 1.2 mV respectively, matching the progression from cleanest
MIT-BIH NSR (~0.12 mV) through the Noise Stress Test Database's 18/12/6/0 dB
records (~0.4-0.6 mV at the most extreme). Artifacts are applied after capture
on a dedicated `RandomStream::SensorArtifacts`, so they never alter pacing,
circulation, gas exchange, or any physiological RNG stream; disabling them
restores deterministic raw voltages from the same state.

## Limits and validation

Tests check representative normal-sinus limb/chest amplitudes against the old
distal free-space projection, preservation of source-strength changes without
normalization, the analytic dipole solution (units, polarity, inverse-square
attenuation and conductivity), superposition/translation invariance, all lead
equations, common-mode cancellation, electrode displacement/reversal, RL
independence, conduction timing/speed, refractory block, plateau cancellation,
repolarization, normal-reference morphology, chronological screen reduction,
rhythm coupling, arrest decay, and atomic error handling.
These establish internal behavior, **not clinical waveform accuracy**.

This is prescribed activation plus membrane-gradient forward projection, not
an ionic cell, monodomain, or bidomain solver. It omits heart/torso surfaces,
anisotropy, blood/lung/bone conductivity differences, resolved limb conduction,
fiber architecture, biophysical rate-dependent restitution, inter-strand coupling,
wave collisions/reentry, ischemia, electrode contact loss/impedance asymmetry,
analog filtering, and ADC quantization. Sensor artifacts (broadband noise,
baseline wander, motion bursts) are modeled but not fitted to any specific
patient or recording beyond the aggregate bands above. The effective limb roots
correct an overly attenuating distal-point approximation, but are not
patient-specific anatomy or a calibrated replacement for a bounded torso/limb
volume conductor. Spatial discretization can create waveform steps; activation
triggers have up to 1 ms quantization relative to the pacing model's internal
event time. Prescribed APDs can reject stimuli, without feeding that tissue-level
block back into mechanical ejection. No recorded reference ECG samples have been
fitted or clinically validated.

## Internet references

1. Malmivuo & Plonsey, *Bioelectromagnetism*, [chapter 8, Source-Field
   Models](https://www.bem.fi/book/08/08.htm), sections 8.2.2 and 8.3.2:
   homogeneous-conductor dipoles and membrane-gradient equivalent sources.
2. Malmivuo & Plonsey, [chapter 6, The Heart](https://www.bem.fi/book/06/06.htm),
   sections 6.2-6.3: action potentials, conduction velocities, activation and
   recovery sequences.
3. Malmivuo & Plonsey, [chapter 15, 12-Lead ECG
   System](https://www.bem.fi/book/15/15.htm), sections 15.1-15.5:
   activation-front polarity, ECG genesis, Wilson/Goldberger lead equations
   and chest-lead placement.
4. Norav Medical, [12 Lead ECG Electrode Placement Guide V1 to V6 and Limb
   Electrodes](https://noravmedical.com/12-lead-ecg-placement/):
   standard anatomical landmarks, distal limb placement and RL's role.
5. Medical University of Graz, [Cardiac
   Electrophysiology](https://ccl.medunigraz.at/ep_modeling.html):
   distinctions between bidomain, eikonal and reaction-eikonal approaches.
   This implementation uses only a much simpler strand arrival-time approach.
6. LITFL, [Normal Sinus Rhythm](https://litfl.com/normal-sinus-rhythm-ecg-library/):
   normal rhythm criteria and example twelve-lead recording.
7. LITFL, [The ST Segment](https://litfl.com/st-segment-ecg-library/):
   the isoelectric segment begins at the end of S, not at its negative peak.
8. The Cardiovascular, [Characteristics of the normal ECG](https://cardvasc.org/docs/books/the-ecg-book/introduction-to-ecg-interpretation-2/ecg-normal-p-wave-qrs-complex-st-segment-t-wave-j-point):
   normal intervals, T-wave polarity and the distinction between PR/TP baseline,
   QRS, ST and repolarization.

Source/lead references consulted November 30, 2026; normal morphology comparison
December 5, 2026. They ground mechanisms and qualitative targets, not clinical
accuracy of the implementation or its numerical defaults.
