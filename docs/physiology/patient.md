# Patient interface

`vitalsim::physiology::Patient` takes physiological parameters, explicit
initial conditions, and external controls.

- `Patient::new(parameters: PatientParameters, controls: PatientControls)`
  validates the models and requires identical total blood volume in circulation
  and respiratory gas parameters.
- `try_sample()` atomically advances all models by exactly 1 ms and returns a
  `PatientOutput`; `sample()` is the convenience wrapper that panics on failure.
  Neither sleeps nor schedules wall-clock time.
- `set_controls()` changes autonomic baseline, optional baroreflex, respiration
  and metabolism. `set_rhythm()` applies a named pacing preset;
  `set_pacing_parameters()` accepts edited/custom pacing parameters.
  `set_hemodynamic_parameters()` changes vascular properties and stroke volume
  without changing stored blood volumes. Invalid changes leave state unchanged.
- `set_variability(seed, parameters)` enables/restarts optional seeded
  autonomic, respiratory, and per-ejection variation; `disable_variability()`
  restores deterministic inputs on subsequent steps. Baseline controls,
  properties, time, and stored physiological state are preserved.
  `variability()` reports current modulation separately from vital signs.
  See [statistical integration](stochastic/mod.md#patient-pattern-integration).
- `output()` gives the latest snapshot. Its `cardiac`, `circulation`, and
  `respiratory` fields contain events, pressure and flow, and gases.
  `ecg` contains experimental, unfiltered electrode potentials and twelve-lead
  voltages from the [cardiac forward model](cardiac/waveform.md).
  The core does not implement expired-gas or pulse-oximeter sensors. The
  [student monitor](../ui.md) adds an explicitly estimated capnogram from
  alveolar CO2 and breath phase, plus reduced-order intermittent cuff acquisition;
  neither is a validated physical sensor model.
- `set_breath_resolved_ventilation(true)` opts into inspiratory gas wash-in
  and expiratory recovery without changing gas stores, breath phase, time, or
  RNG state. Default ventilation remains cycle-averaged; see the
  [respiratory model](respiratory/model.md).

Parameters use explicit suffixes for units; rates, volumes, pressures and
concentrations are finite and nonnegative, compliances/resistances are positive,
and fractions are in 0..=1. See the executable setup in
[tests/cardiopulmonary_model.rs](../../tests/cardiopulmonary_model.rs).

```rust
use vitalsim::physiology::{
    Patient, PatientParameters, PatientControls, RespiratoryControls,
    cardiac::{CardiacControls, Rhythm},
    circulation::{HemodynamicParameters, HemodynamicState},
    respiratory::{GasModelParameters, GasModelState},
};

// Illustrative values only; not a calibrated or clinically validated patient.
let parameters = PatientParameters {
    cardiac: Rhythm::NormalSinus.parameters(),
    circulation: HemodynamicParameters {
        arterial_compliance_l_mmhg: 0.015, venous_compliance_l_mmhg: 0.2,
        arterial_unstressed_volume_l: 0.3, venous_unstressed_volume_l: 2.4,
        systemic_resistance_mmhg_min_l: 18.0, stroke_volume_l: 0.07,
    },
    circulation_initial: HemodynamicState { arterial_volume_l: 1.8, venous_volume_l: 3.2 },
    respiratory: GasModelParameters {
        alveolar_volume_l: 3.0, blood_volume_l: 5.0, dry_gas_pressure_mmhg: 713.0,
        hemoglobin_mmol_l: 2.3, oxygen_p50_mmhg: 26.8, oxygen_hill_coefficient: 2.7,
        co2_capacity_mmol_l_mmhg: 0.5, exchange_efficiency: 0.9,
    },
    respiratory_initial: GasModelState {
        alveolar_o2_mmhg: 100.0, alveolar_co2_mmhg: 40.0,
        blood_o2_mmol_l: 7.0, blood_co2_mmol_l: 23.0,
    },
};
let controls = PatientControls {
    autonomic: CardiacControls { sympathetic: 0.3, parasympathetic: 0.3 },
    baroreflex: None,
    respiratory: RespiratoryControls {
        frequency_bpm: 12.0, tidal_volume_l: 0.5, dead_space_l: 0.15,
        inspired_o2_fraction: 0.21, inspired_co2_fraction: 0.0,
        oxygen_consumption_mmol_min: 10.0, co2_production_mmol_min: 8.0,
    },
};
let mut patient = Patient::new(parameters, controls)?;
patient.set_rhythm(Rhythm::CompleteAvBlock)?;
let sample = patient.try_sample()?;
assert_eq!(sample.elapsed.as_millis(), 1);
# Ok::<(), vitalsim::physiology::InputError>(())
```

## Acquisition rate and ECG bandwidth

The existing `try_sample()` / `sample()` API advances **1 ms per call (1,000 Hz
in simulated time)**. This is the numerical integration cadence, not a device
ECG sampling specification or a wall-clock scheduler. It remains unchanged.

`Patient::try_acquire(parameters)` instead advances 2, 4, or 8 internal steps
and publishes one snapshot at 500, 250, or 125 Hz, respectively. All internal
physiology updates still run at 1,000 Hz. An invalid configuration or failed
internal step leaves the entire patient unchanged. The returned
`PatientAcquisition` includes the settings, final snapshot, and counts of atrial
and ventricular activations over the acquisition interval so that events
between acquisition boundaries are not lost. The snapshot itself is identical
to `output()`; its event flags, source, ejected volume and instantaneous flow
still describe only the final 1 ms step.

The following presets encode the supplied device comparison, **not independently
verified manufacturer specifications or clinically validated device emulation**:

| `EcgMode` | LIFEPAK 35 rate / band | ZOLL rate / band |
| --- | --- | --- |
| `Diagnostic` | 500 Hz / 0.05-150 Hz | 500 Hz / 0.05-150 Hz |
| `DiagnosticFiltered` | 500 Hz / 0.05-40 Hz | 500 Hz / 0.05-40 Hz |
| `ArchivedRhythm` | 125 Hz / 0.5-40 Hz | 250 Hz / 0.67-40 Hz |
| `ArchivedRhythmLimited` | 125 Hz / 1.0-30 Hz | 250 Hz / 0.67-20 Hz |
| `Pads` | 125 Hz / 2.5-30 Hz | 250 Hz / 0.67-20 Hz |

Rhythm/pads presets pair the listed stored-waveform cadence with the requested
monitoring/pads band; they do not assert the device's internal ADC rate. ZOLL
defaults to the 250 Hz archive variant; set `sample_rate_hz = 500` for a 500 Hz
variant, and `high_cutoff_hz = 40.0` for the wider pads band. Settings are
independently editable and validated on acquisition: the rate must be
125/250/500 Hz, and finite cutoffs must satisfy
`0 < low_cutoff_hz < high_cutoff_hz < sample_rate_hz / 2`.
For example, a 150 Hz diagnostic band cannot be represented at 125 or 250 Hz.

```rust
use vitalsim::physiology::acquisition::{
    EcgAcquisitionParameters, EcgDevice, EcgMode,
};

let settings =
    EcgAcquisitionParameters::for_device(EcgDevice::Lifepak35, EcgMode::ArchivedRhythm);
assert_eq!(settings.sample_period()?.as_millis(), 8);
// With a configured Patient: let acquired = patient.try_acquire(settings)?;
# Ok::<(), vitalsim::physiology::InputError>(())
```

**Bandwidth is requested metadata only.** The snapshot includes raw,
experimental twelve-lead ECG voltages, but no frequency response, anti-alias
filter or device-specific transfer function is implemented. An instrument
acquisition pipeline must filter before decimation; reducing snapshot cadence
alone is not anti-alias filtering and does not produce a validated diagnostic
ECG or device archive.

## Cardiopulmonary coupling

The modeled patient advances in this order on every 1 ms step:

1. Optional seeded variability advances autonomic and breathing inputs;
   respiratory sinus modulation uses the current breath phase.
   The optional baroreflex reads the previous arterial pressure and relaxes
   autonomic drive toward pressure-dependent targets.
2. The SA/AV model advances, using that drive. Its activations drive the
   myocardial ECG sources. `effective_ejection` triggers ejection from the
   venous into the arterial reservoir; electrical activity alone does not
   create a pulse in PEA, pulseless VT, VF or ventricular flutter presets.
   Optional per-ejection variability scales the baseline stroke volume.
3. Pressure-driven systemic flow transfers blood back to the venous reservoir,
   conserving total circulating volume. The current average systemic outflow
   supplies the respiratory model's pulmonary flow.
4. The respiratory model updates its single well-mixed blood-gas reservoir
   and alveolar gases. All changes are committed together only on success.

Pressure is the nonnegative stressed volume divided by compliance. Systemic
outflow is proportional to the positive arterial-venous pressure gradient and
limited to prevent reversal or negative volumes in a step. Each ejection is
the configured stroke volume, optionally modulated by a seeded factor and
capped by available venous blood. Cardiac
output is estimated from ejected volume with a five-second exponential time
constant; it is unavailable before the first beat and decays during arrest.
Instantaneous flow is **not** a beat-averaged cardiac-output measurement. Systolic and
diastolic pressures are extrema of the previous completed beat interval and
are unavailable until the second beat. Like last-interval heart rate, they can
be stale during arrest.

This is a minimal, reduced-order loop: the pulmonary flow approximation is
systemic outflow, not a separate right-heart/pulmonary circuit; stroke volume
does not respond to loading or contractility; and the blood-gas reservoir is
well mixed rather than separate arterial and venous volumes. Blood gases do not
feed back into cardiac function or respiratory drive. The optional baroreflex
only controls SA rate, not vascular resistance or contractility. The ECG is an
idealized forward model, not an instrument/sensor simulation, and the
anatomical graphs are not driven by this model. Results are not clinically
validated.
