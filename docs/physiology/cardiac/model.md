# Cardiac rhythm presets

The backend exposes **61 educational presets** spanning the major sinus,
atrial, junctional, conduction, ventricular and paced rhythm families. This is
an explicit finite catalog, **not all known clinical arrhythmias or a diagnostic
classifier**. Numerical choices and ECG morphologies are not clinically validated.

`Rhythm::ALL` lists the catalog; `name()` supplies the display name and
`parameters()` returns editable `PacingParameters`. The `rhythm` parameter
selects dynamics as well as a label: retaining it is necessary when editing
rates/timing. `Patient::new()` honors the supplied rhythm parameters, and
`patient.set_rhythm(Rhythm::...)` applies the whole preset.

```rust
use vitalsim::physiology::cardiac::{CardiacControls, CardiacModel, Rhythm};

let rhythm: Rhythm = "AFib-RVR".parse()?;
let mut parameters = rhythm.parameters();
parameters.av_escape_rate_bpm = 140.0;
let mut pacing = CardiacModel::new(parameters)?;
let output = pacing.advance(CardiacControls { sympathetic: 0.5, parasympathetic: 0.5 })?;
assert_eq!(output.rhythm, Rhythm::AtrialFibrillationRapid);
# Ok::<(), Box<dyn std::error::Error>>(())
```

Parsing is case-insensitive and normalizes whitespace, hyphens, and underscores.
Every display name round-trips. Common aliases include NSR, AFib, AFib RVR/SVR,
SVT, AVNRT, AVRT, PAC/PJC/PVC, WAP, MAT, Wenckebach, Mobitz I/II, AIVR, NSVT,
VT, VF, torsades, PEA, RBBB/LBBB/LAFB/LPFB and WPW. Unknown names fail explicitly;
ambiguous `PVT` is not guessed to mean polymorphic or pulseless VT.

## Catalog

Rates below are illustrative bpm with neutral autonomic drive. An atrial clock
can represent sinus, ectopic atrial, flutter, or atrial pacing activity. The
historical `av_escape_rate_bpm` field is also the nominal independent ventricular
clock for AF, junctional/ventricular tachycardias, and ventricular pacing.

| `Rhythm` | Default behavior |
| --- | --- |
| `NormalSinus` | Sinus 75, 1:1 AV conduction |
| `SinusBradycardia` | Sinus 45 |
| `SinusTachycardia` | Sinus 130 |
| `SinusArrhythmia` | Sinus 75, smooth interval variation |
| `SinusPause` | Sinus 75, every fifth interval prolonged to 2.5 cycles |
| `SinusArrest` | No sinus impulses; junctional escape 45 |
| `SinoatrialExitBlock` | Sinus 75, every fifth interval doubled |
| `AtrialEscape` | Ectopic atrial 50 |
| `EctopicAtrialRhythm` | Ectopic atrial 80 |
| `WanderingAtrialPacemaker` | Irregular atrial 70, three alternating foci |
| `AtrialTachycardia` | Focal atrial 150 |
| `MultifocalAtrialTachycardia` | Irregular atrial 130, three alternating foci |
| `AtrialFlutter` | Atrial 300, 2:1 AV conduction, ventricular 150 |
| `AtrialFlutter3To1` | Atrial 300, 3:1 conduction, ventricular 100 |
| `AtrialFlutter4To1` | Atrial 300, 4:1 conduction, ventricular 75 |
| `AtrialFlutterVariableBlock` | Atrial 300, repeating 2/3/4/2/4/3:1 groups |
| `AtrialFibrillation` | Disorganized regional atrial activity, irregular ventricular clock 80 |
| `AtrialFibrillationRapid` | AF with irregular ventricular clock 150 |
| `AtrialFibrillationSlow` | AF with irregular ventricular clock 45 |
| `SupraventricularTachycardia` | Regular narrow-complex 180; no inferred specific circuit |
| `AvNodalReentrantTachycardia` | Ventricular 190, retrograde atrial activation after 20 ms |
| `AvReentrantTachycardia` | Orthodromic pattern 210, retrograde atrial activation after 100 ms |
| `JunctionalEscape` | Junctional 45; no organized atrial activity |
| `AcceleratedJunctional` | Junctional 80 |
| `JunctionalTachycardia` | Junctional 130 |
| `PrematureAtrialContractions` | Sinus 75, every fifth atrial interval shortened to 55%, ectopic P |
| `BlockedPrematureAtrialContractions` | Same atrial ectopy, premature impulse not conducted |
| `PrematureJunctionalContractions` | Premature narrow beat after every fourth conducted beat |
| `PrematureVentricularContractions` | Premature ventricular beat after every fourth conducted beat |
| `VentricularBigeminy` | One conducted beat followed by one PVC |
| `VentricularTrigeminy` | Two conducted beats followed by one PVC |
| `VentricularCouplets` | Two consecutive PVCs after every fourth conducted beat |
| `VentricularTriplets` | Three consecutive PVCs after every fourth conducted beat |
| `NonsustainedVentricularTachycardia` | Five-beat ventricular runs after every fourth conducted beat |
| `FirstDegreeAvBlock` | Sinus 75, fixed AV delay 280 ms |
| `MobitzI` | AV delays 150/230/270 ms, fourth impulse blocked, repeating |
| `MobitzII` | Fixed AV delay 150 ms, every third impulse blocked |
| `AvBlock2To1` | Sinus 75, every second impulse conducted |
| `HighGradeAvBlock` | Sinus 75, every fourth impulse conducted |
| `CompleteAvBlock` | Independent sinus 75 and junctional escape 45 |
| `CompleteAvBlockVentricularEscape` | Independent sinus 75 and wide ventricular escape 30 |
| `Idioventricular` | Wide ventricular escape 30 |
| `AcceleratedIdioventricular` | Wide ventricular rhythm 80 |
| `VentricularTachycardia` | Monomorphic ventricular 180, effective ejection enabled |
| `PulselessVentricularTachycardia` | Same electrical clock, no effective ejection |
| `PolymorphicVentricularTachycardia` | Ventricular 220, irregular intervals and changing spatial foci |
| `TorsadesDePointes` | Ventricular 220, smoothly changing foci and amplitude envelope |
| `VentricularFlutter` | Rapid wide ventricular activity 300, no effective ejection |
| `VentricularFibrillation` | Disorganized regional ventricular activation; no coherent QRS/ejection |
| `FineVentricularFibrillation` | Same regional dynamics, one tenth the coarse VF voltage |
| `Asystole` | No new atrial or ventricular activation |
| `VentricularStandstill` | Sinus 75 with no ventricular activation (P-only) |
| `PulselessElectricalActivity` | Organized sinus 75 with no effective ejection |
| `RightBundleBranchBlock` | Sinus 75, delayed/slower right ventricular recruitment |
| `LeftBundleBranchBlock` | Sinus 75, delayed/slower left ventricular recruitment and altered septal sequence |
| `LeftAnteriorFascicularBlock` | Sinus 75, altered left anterior recruitment |
| `LeftPosteriorFascicularBlock` | Sinus 75, altered left posterior recruitment |
| `WolffParkinsonWhite` | AV delay 90 ms, early slow basal recruitment followed by later bulk activation |
| `AtrialPaced` | Atrial pacing 70 with intrinsic AV conduction |
| `VentricularPaced` | Ventricular pacing 70 with wide recruitment |
| `DualChamberPaced` | Atrial and ventricular pacing 70 with AV sequencing |

Bundle/fascicular block and WPW are conduction **patterns**, not separate
automatic rhythms. PEA and pulseless VT are explicit **clinical scenario
settings**: pulse status cannot be diagnosed from ECG morphology alone.
Polymorphic VT and torsades default to effective ejection here; pulse status is
not inferred from QRS shape. These scenarios do not supply a clinical diagnosis.

## Timing, morphology, and mechanical output

All clocks advance in simulated 1 ms steps. Most presets use AV delay 150 ms
and AV refractory time 300 ms. Flutter uses delay 100 ms and refractoriness
150 ms; MAT uses 200 ms refractoriness. Normal sinus/brady/tachy and sinus
variability/pause presets have autonomic gains 0.5; legacy complete AV block
also retains these gains. Fixed atrial tachyarrhythmias do not vary with the
sinus autonomic controller by default.

SA/atrial rates accept 0..=600 bpm and independent ventricular clock rates
0..=300 bpm. AV delays accept 0..=1,000 ms and refractory times 0..=10,000 ms.
Numbers must be finite; gains are fractions. A minimum 150 ms ventricular
interval suppresses competing impulses. Simultaneous events are consumed in
chronological order rather than left overdue; coincident sinus/retrograde
impulses resolve to one global atrial event per step. Custom rates can therefore
interact with refractory limits and change a nominal conduction pattern.

Irregular intervals use deterministic, decorrelated integer-hash variation;
AF RRs are 0.6..1.4 times the nominal interval, not a clinically fitted
distribution. Sinus arrhythmia uses a beat-index sinusoid, not the respiratory
model's actual phase. Ectopic ventricular/junctional beats couple 350 ms after
the triggering conducted beat; burst spacing is 220 ms. One subsequent sinus
conduction is suppressed to provide a compensatory pause. Atrial PACs reset the
next atrial interval rather than applying a ventricular compensatory pause.
The junctional escape clock can fire during prolonged sinus pauses/exit block.

`CardiacModelOutput` reports organized event counts/flags, `atrial_source`,
`ventricular_source`, and `effective_ejection`. AF regional atrial activity and
VF regional ventricular activity do **not** increment organized chamber-event
counts. `last_ventricular_rate_bpm` is a last-interval measurement, not a pulse
detector: it can be stale during arrest or after switching to VF.

The [ECG forward model](waveform.md) consumes these events and rhythm context:
ectopic/retrograde foci alter activation direction and delay; wide beats slow
myocardial recruitment; BBB/fascicular patterns alter regional recruitment;
polymorphic/torsades patterns change ventricular foci over beats. AF/VF use
independently timed regional sources, not sinus QRS templates plus noise.
Paced events add idealized 1 ms stimulus dipoles. All leads still derive from
the same electrode potentials and obey the lead identities.

`Patient` drives ejection from `effective_ejection`, not merely an electrical
ventricular flag. PEA, pulseless VT, VF and ventricular flutter produce no new
ejection. Stored pressure and passive flow can remain briefly after transition.
Other organized beats retain the configured baseline stroke volume, optionally
scaled by [seeded per-ejection variability](../stochastic/mod.md#patient-pattern-integration);
rate-dependent filling/hemodynamic deterioration is not modeled.

Applying a preset resets atrial phase, AV-block cycles, pending conduction,
scheduled ectopy and retrograde events, but not elapsed time, chamber event
counts, pressure/gases, electrode geometry or ongoing myocardial action
potentials. Invalid edits leave state unchanged. Switching from VF stops new
regional discharges while existing tissue recovery completes naturally.

## Coverage limits and references

There is no finite universal list of "all known rhythms." This catalog omits
many combinations, etiologic subtypes, congenital/accessory pathways,
parasystole, bidirectional VT, pre-excited AF, pacemaker malfunction, and
drug/electrolyte-specific patterns. Reentry is represented by timed event
sequences, **not a closed-loop electrophysiological circuit**. Flutter is an
atrial recruitment pattern, not a solved macroreentrant circuit. Torsades does
not model the preceding long-QT substrate or early afterdepolarizations.
WPW is a qualitative pre-excitation pattern, not an accessory-pathway solver.
No ECG template has been fitted to clinical recordings. See the forward
model's additional geometric and acquisition limitations.

Clinical distinctions were grounded in the MSD Manual Professional
[Overview of Arrhythmias](https://www.msdmanuals.com/professional/cardiovascular-disorders/overview-of-arrhythmias-and-conduction-disorders/overview-of-arrhythmias)
and [Atrioventricular Block](https://www.msdmanuals.com/professional/cardiovascular-disorders/specific-cardiac-arrhythmias/atrioventricular-block),
and the electrophysiology references in [waveform.md](waveform.md).
These ground the qualitative distinctions, not the chosen numerical defaults
or the accuracy of this simulator. Do not use for clinical decisions.
