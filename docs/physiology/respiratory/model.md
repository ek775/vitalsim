# Breathing and blood gases

`respiratory::RespiratoryModel` can be used independently and is also used by
`Patient`. It does not drive the anatomical graph. The interpreter is not
implemented; callers must supply physiological
estimates and initial state explicitly. No parameter set or output is
clinically validated.

- `GasModelParameters` defines fixed alveolar and blood volumes, dry gas
  pressure, hemoglobin concentration, O2 dissociation curve, a linear CO2
  content coefficient, and pulmonary exchange efficiency.
- `GasModelState` specifies initial alveolar O2/CO2 partial pressures and
  blood O2/CO2 contents. These are starting conditions, not monitor overrides.
- `BreathingControls` specifies respiratory frequency, tidal and dead-space
  volumes, inspired O2/CO2 fractions, pulmonary flow, O2 consumption, and CO2
  production. Controls are validated on each `advance` and can change between
  steps; `advance` does not mutate state on an error.
- Output includes alveolar pressures, mixed-venous blood gases, and arterial
  blood gases when pulmonary flow is nonzero. The arterial saturation is a
  model-derived estimate, not a pulse-oximeter sensor simulation. Breath rate
  is the rate from the last two completed breaths; it is unavailable before
  two completions and remains the last measured value during apnea.

The model has one well-mixed alveolar compartment and one systemic blood
reservoir. Alveolar ventilation is `(tidal volume - dead space) * frequency`;
gas in that compartment approaches inspired concentrations exponentially.
Cycle-averaged ventilation remains the default. Calling
`set_breath_resolved_ventilation(true)` on the respiratory model or `Patient`
instead applies that alveolar volume during the inspiratory portion of each
actual breath (first 38% by default; see `BreathingMorphology`). An integrated
phase window accounts for partial and multiple breaths: under constant controls
the same alveolar volume is ventilated per full cycle, but inspiration dilutes
CO2 and blood-gas exchange restores it during expiration. Changing mode
preserves phase, gas stores, and time; it does not draw randomness. The live
demo and CSV example opt into this mode; fixed reference setups do not.
Breathing-flow morphology (`BreathingMorphology`, set with
`set_morphology`/`Patient::set_breathing_morphology`) prescribes the shape of
the displayed airflow trace and capnogram: normal rounded half-sine flow with
I:E about 1:1.6, or obstructive morphology with a shorter inspiration,
prolonged expiration, broader expiratory shoulder, and sharkfin capnogram
(sloping phase III). The model additionally publishes instantaneous `airflow_l_s`
and `air_volume_l` in its output. Morphology changes preserve phase, gas
stores, and time. Blood passes the lung according to the supplied pulmonary flow; exchange
approaches alveolar equilibrium with the configured efficiency and is limited
by the gas available in each compartment. Gas removed from one compartment is
added to the other. Tissue metabolism removes O2 from the blood reservoir and
adds CO2. If available O2 is insufficient for the requested consumption, CO2
production is reduced by the same fraction; when requested O2 consumption is
zero, configured CO2 production is independent. A Hill curve and dissolved-O2
term convert between oxygen content and saturation/pressure; CO2 content
is approximated as a linear function of partial pressure. Gas amounts use an
ideal-gas approximation at 37 C.

This is deliberately not a detailed lung, blood, or tissue model: even the
breath-resolved option uses prescribed inspiratory timing and morphology rather
than pressure, effort, compliance, or airway-flow mechanics. Transit delay, pH,
temperature variation, hemoglobin chemistry, pressure regulation, and nitrogen
balance are not modeled. In extreme states the modeled O2 and CO2 partial pressures
can sum to more than dry gas pressure. The core does not produce ETCO2 or an
expired-gas sensor waveform; the [student monitor](../../ui.md) estimates a
capnogram from its phase and alveolar pressure, and displays the prescribed
airflow morphology as an AIRFLOW trace. The blood reservoir includes all blood and
is not a separate arterial and venous transport network. Results depend on
step size; tests check phase-integrated ventilation volume and refinement in
both modes for a representative configuration,
not numerical accuracy for every input. Small steps and independent validation
are required before interpreting results.

```rust
use std::time::Duration;
use vitalsim::physiology::respiratory::{
    BreathingControls, GasModelParameters, GasModelState, RespiratoryModel,
};

// Illustrative values only, not a calibrated or clinically validated patient.
let mut model = RespiratoryModel::new(
    GasModelParameters {
        alveolar_volume_l: 3.0, blood_volume_l: 5.0,
        dry_gas_pressure_mmhg: 713.0, hemoglobin_mmol_l: 2.3,
        oxygen_p50_mmhg: 26.8, oxygen_hill_coefficient: 2.7,
        co2_capacity_mmol_l_mmhg: 0.5, exchange_efficiency: 0.9,
    },
    GasModelState {
        alveolar_o2_mmhg: 100.0, alveolar_co2_mmhg: 40.0,
        blood_o2_mmol_l: 7.0, blood_co2_mmol_l: 23.0,
    },
)?;
let controls = BreathingControls {
    frequency_bpm: 12.0, tidal_volume_l: 0.5, dead_space_l: 0.15,
    inspired_o2_fraction: 0.21, inspired_co2_fraction: 0.0,
    pulmonary_flow_l_min: 5.0, oxygen_consumption_mmol_min: 10.0,
    co2_production_mmol_min: 8.0,
};
let output = model.advance(Duration::from_millis(1), &controls)?;
assert!(output.arterial_blood_gas.is_some());
# Ok::<(), vitalsim::physiology::InputError>(())
```
