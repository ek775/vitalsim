# Student portable monitor

Run `cargo run` to open the native egui monitor. An OpenGL-capable desktop is
required; `cargo run -- --check` initializes the same scenario without a window.
`cargo run -- --help` lists executable options. The CSV simulation example
remains independent of the UI.

The resting setup is defined by `physiology::scenarios::normal_sinus()`.
The monitor runs 30 simulated seconds before opening so completed-beat pressure,
heart rate, and completed-breath measurements are available. This may take
several seconds in debug builds; release builds are faster.
The live monitor and `--check` enable the engine's bounded physiological
variability with **seed 42**, including during preconditioning. Inspiration
increases sinus rate and expiration decreases it through respiratory-phase
autonomic modulation, changing actual beat intervals rather than jittering a
display number. Slow correlated autonomic/breathing drift, tidal-volume
variation, and per-ejection stroke-volume variation are also enabled.
The demo uses `PatientVariabilityParameters::pronounced_respiratory()`: a
pronounced-RSA teaching profile targeting approximately **25 bpm peak-to-peak**,
not +/-25 bpm and not a universal healthy-adult baseline. The generic library
defaults remain gentle. The profile uses:

| Input | Demo configuration |
| --- | --- |
| Respiratory sinus autonomic amplitude | 0.18 (versus 0.02 in the generic defaults) |
| Slow autonomic drift | SD 0.01, bounded to +/-0.02 |
| Respiratory-rate factor | SD 0.12, correlation time 8 s, bounds 0.8-1.25 |
| Tidal volume above dead space | SD 0.24, correlation time 20 s, bounds 0.6-1.4 |
| Stroke-volume factor | SD 0.03, bounds 0.85-1.15 |

Breathing is centered at 15/min, so prescribed rates remain 12-18.75/min.
Baseline alveolar ventilation is 3.8 L/min (tidal volume approximately 403 mL,
including 150 mL dead space), targeting CO2 near the middle of the normal
teaching range rather than its lower edge. Gas stores and exchange determine
the actual pressures; no output value is clamped into a normal range.

The demo also opts into **breath-resolved ventilation**. Inspired gas enters
the alveolar compartment during the first 35% of the actual breath cycle;
ongoing blood-gas exchange restores CO2 during expiration. Thus breath widths,
plateau slopes, and breath-to-breath pressure levels change with actual
respiratory timing, depth, gas stores, and perfusion. CO2 stores buffer changes,
so pressure does not jump independently each frame. ETCO2 is shown to one
decimal place to make these real changes visible; this is display precision,
not a claim of sensor accuracy.

Reset restores the same seeded state and replays its trajectory; wall-clock
timing does not seed the physiology. The coefficients are illustrative, not
validated HRV population statistics. Resting values fluctuate around the
approximations below (including respiratory rate around 15/min). The underlying
`scenarios::normal_sinus()` and `MonitorModel::normal_sinus()` remain fixed,
variability-free baselines for deterministic reference tests. The standalone
CSV example uses the same pronounced profile and breath-resolved mode with a
selectable seed, while retaining its independent physiological setup.

## Display and controls

The monitor has a selectable ECG lead, a second chest-lead trace, and an
**estimated capnogram**. There is no arterial-line trace. Every ECG lead comes
from the same engine-generated electrode potentials; published voltages are raw
physiological sources with no added display noise.

| Readout | Source | Approximate resting display |
| --- | --- | --- |
| HR | Last ventricular interval, not a pulse-oximeter pulse rate | 75 bpm |
| O2 SAT | Calculated arterial SaO2 from the gas model, not measured SpO2 | 97% |
| NIBP SYS/DIA | Reduced-order, intermittent cuff acquisition from completed-beat pressure | 115/75 mmHg |
| ETCO2 | Duration-weighted late-expiratory plateau from estimated expired CO2 | 35-45 mmHg |
| RR (under ETCO2) | Interval between valid capnographic breaths | 15/min |

These illustrative values and traces are not clinically validated.
Temperature is not modeled. Estimated ETCO2 is not measured expired gas or
arterial **PaCO2**. The UI makes no
clinical diagnosis and does not expose a rhythm answer label, treatment
controls, or clinical alarms.

- **Pause / Space** stops the physiological clock and retains the display.
  Resume continues from that state without processing time spent paused.
- **Reset / R** restores the preconditioned normal-sinus scenario immediately,
  including its history and baseline cuff reading; clears the capture and closes
  its window. Display lead/gain/sweep preferences are retained.
- **NIBP Now** starts a manual 12-second cuff cycle. Otherwise, completed
  readings are five simulated minutes apart, with the next cycle starting
  twelve seconds before the due time. Successful manual acquisition restarts
  that schedule. The last pressure and its age remain visible between cycles.
- **12L ECG** starts a six-second recording in a separate native window, or
  reopens the existing recording. See the capture section below.
- **Lead** selects any of the twelve stored simultaneous leads. The second
  trace is V1, or V5 when V1 is selected above.
- **25 / 50 mm/s** and **5 / 10 / 20 mm/mV** use logical screen
  millimeters, not a calibrated physical device scale. Both ECG screens default
  to the standard **10 mm/mV** (1 mV spans ten minor grid squares).
  Gain is fixed and common to all leads on each screen; only a manual gain
  selection changes vertical scaling. There is no auto-scaling or per-lead
  normalization.
- **Grid**, **Info**, and **Exit** change the display, show modeling limits,
  and close the app.

Live traces are stationary sweeps: each sample has a fixed horizontal position
for the selected time scale. A blank refresh gap moves left to right, wrapping
at the edge. Prior-cycle data remains until overwritten; paths never connect
across the refresh gap or screen wrap. Changing sweep speed or window width
changes the time scale and therefore remaps existing data. Vertical ECG scaling
does not change with amplitude, selected lead, capture contents, or window size.

## Estimated instruments

The cuff averages available completed-beat systolic/diastolic estimates over its
12-second acquisition. It requires valid pulse-linked estimates for at least 75%
of the cycle and a recent pulse at completion. Failure does not publish a new
normal value: the previous pressure/timestamp is retained and marked **FAILED**,
with another automatic attempt five minutes later. Startup completes a cuff
cycle during the final twelve seconds of preconditioning. This does not model
cuff inflation pressure, oscillometry, motion artifacts, or validated accuracy
in shock or arrhythmia.

The capnogram uses actual respiratory phase and alveolar CO2: inspiration and
dead-space expiration are near zero, followed by a short upstroke, nearly flat alveolar
plateau, and rapid inspiratory downstroke. The held ETCO2 estimate is the
duration-weighted plateau over phases 0.50-0.96, published per completed breath.
It is **not the average of the entire waveform**; including inspiration would
underestimate end-tidal pressure. Apnea or absent effective ventilation produces
a zero waveform and stops new measurements. Reduced perfusion affects the
underlying alveolar gas balance; residual alveolar gas is not instantly forced
to zero on loss of a pulse.

The monitor also displays an **AIRFLOW** trace: prescribed smooth breathing
morphology in L/s (positive = inspiration). Normal morphology uses rounded
half-sine flow with I:E about 1:1.6; obstructive (asthma/COPD-like) morphology
uses a shorter inspiration, prolonged expiration with a broader expiratory
shoulder, and a **sharkfin capnogram** (sloping phase III, incomplete phase IV).
Morphology is selected through the interpreter's `breathing_morphology` scenario
field or `Patient::set_breathing_morphology`; it changes waveform shape only,
not gas exchange chemistry. Airway mechanics, sampling-line delay, sensor
bandwidth, dead-space washout beyond the configured dead space, and calibration
are not implemented. The fixed-reference scenario retains cycle-averaged
ventilation and its flat healthy capnogram; the variable demo has real
intra-expiratory pressure recovery. The shape and estimate are reduced-order
teaching instruments.

The displayed value remains a **time-weighted plateau estimate**, as chosen
for this prototype. Clinical end-tidal CO2 conventionally denotes the end of
expiration, not the average of the entire respiratory cycle.

### References and calibration boundary

- Calabrese and Lambert-Lacroix, [Inspiratory and expiratory sinus arrhythmia in
  healthy human](https://pmc.ncbi.nlm.nih.gov/articles/PMC11963900/),
  *Physiological Reports* (2025), doi:10.14814/phy2.70245. Supports
  respiratory-phase coupling and substantial interindividual and breath-pattern
  differences, not one universal RSA amplitude.
- Mortola, [Respiratory sinus arrhythmia in humans: Correlation analysis with
  breathing-specific heart rate](https://doi.org/10.36922/bh.3956),
  *Brain & Heart* (2024). Describes peak-to-trough RSA and its dependence on the
  relationship between heart rate and breathing frequency.
- Anderson and Breen, [Carbon dioxide kinetics and capnography during critical
  care](https://pmc.ncbi.nlm.nih.gov/articles/PMC150038/), *Critical Care* (2000),
  doi:10.1186/cc696. Describes gas production, ventilation, perfusion, CO2
  stores, capnogram phases, and the distinction between end-tidal and averaged
  alveolar CO2.

These references motivate the mechanisms. The chosen stochastic coefficients,
25 bpm target, and fixed inspiratory fraction are illustrative teaching settings,
not distributions fitted to these studies or a validated model of an individual.

## Six-second twelve-lead capture

All twelve raw leads are recorded simultaneously at 1,000 Hz for exactly six
simulated seconds, then frozen independently of the live history. The separate
window displays two columns of six leads on pink 1 mm / 5 mm ECG grids;
**every lead spans the same full six seconds**, rather than sequential short
segments. Labels include start time, sweep, and gain. Recording stops advancing
while the model is paused. Model failure explicitly marks a partial capture
**INTERRUPTED**, not complete.

All twelve leads use the same fixed **10 mm/mV** default, preserving their
relative voltage magnitudes. Manual 5 or 20 mm/mV settings apply to all twelve
leads together and never alter stored voltages. Limb potentials now use effective
torso connection sites rather than treating wrists and ankles as points in
infinite space. This reduces excessive limb attenuation at the source, before
deriving the limb leads and Wilson reference; it is not per-lead normalization.
See the [conduction approximation](physiology/cardiac/waveform.md#ten-electrode-geometry-and-volume-conductor).
Source calibration still needs development before diagnostic voltage criteria
can be trusted. Grid dimensions use logical screen millimeters, not calibrated
print or physical monitor dimensions; fixed gain does not make the model diagnostic.
**New 6 s capture** replaces the sole retained recording; closing the window
does not cancel it or delete the result. Reopen with **12L ECG**. The window has
scrollbars on smaller desktops and an embedded fallback for egui backends
without native multi-window support.

## Timing and freshness

The default window is 1180x800 logical points, constrained to 900x650 through
1920x1200. Content has a maximum width; scrollbars preserve access when the
available viewport is smaller. Native controls and rendering share one
thread, with no background sample queue or independently running patient.
Rendering and egui's extra layout passes do not advance physiology.

Elapsed wall time advances the existing solver in whole 1 ms steps, retaining
sub-millisecond remainder. At most 100 ms of simulated work is permitted per
update. Excess wall-clock lag is dropped and shown as **REAL-TIME LIMITED**,
not accumulated for later catch-up; the simulated clock remains authoritative.

Stale HR becomes `--` three seconds after the last ventricular activation.
Calculated saturation requires an ejection in the last three seconds and
systemic flow above 0.1 L/min. ETCO2 and RR become unavailable ten seconds after
the last valid capnographic breath; **NIBP is deliberately held**, not subject to
that timeout. Pause freezes all simulated ages and acquisition timers. These are
explicit display-freshness heuristics, not validated
clinical detectors. A model error pauses simulation, hides numerical readouts,
and displays the error and a reset requirement rather than silently continuing.

## Bounded memory and work

The history ring retains **12,000 samples / twelve seconds** at the full
1,000 Hz solver cadence. All twelve ECG leads, estimated expired CO2, and
sample time share each entry. Oldest entries are evicted **before** appending.
The ring never grows during monitoring. One equally bounded preconditioned
snapshot is cached for instant reset: combined waveform payload is about
3 MB, excluding egui, rendering-driver, and other model allocations. A single
six-second capture holds at most **6,000 simultaneous twelve-lead frames**
(about 0.7 MB). New capture replaces old capture; recordings cannot accumulate.
Cuff and capnographic averages use fixed-size accumulators, not growing vectors.

Each plotted trace is reduced to per-column extrema, retaining narrow peaks
with at most **4,096 points**, regardless of viewport width. This is display
rasterization, not an acquisition or anti-alias filter. The raw ECG remains
unfiltered and must not be interpreted as a diagnostic recording.

The ECG engine also rejects custom geometries above **128 strands** and pending
activation histories above **64 wavefronts per strand**. These engineering
limits return explicit `InputError`s and preserve state atomically rather than
discarding activations or allowing unbounded growth.

Tests check normal readouts during continued simulation, shared ECG identities,
volume conservation, pause/reset, stale/error handling, frame-time limits,
constrained rendering with visible vital labels, and constant ring allocation
after a million insertions. Instrument tests cover five-minute held readings,
timed cuff success/failure, plateau weighting, square capnogram morphology and
apnea. Capture/sweep tests cover exact duration, lead identities, fixed
allocation, freezing/replacement, all twelve paper strips, stationary sample
positions, gap/wrap separation, and display-only rendering.
