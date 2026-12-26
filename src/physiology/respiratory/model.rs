//! A reduced-order breathing and closed-loop blood-gas model.
//!
//! This model is for simulation development, not clinical use. It uses one
//! well-mixed alveolar compartment and one well-mixed systemic blood reservoir.

use std::time::Duration;

use uom::si::{
    molar_concentration::mole_per_cubic_meter, pressure::millimeter_of_mercury, ratio::ratio,
};

use crate::physiology::{
    InputError,
    coupling::{BloodGasState, MolarConcentration, Pressure, Ratio, fraction, next_time},
    input::nonnegative,
    respiratory::morphology::BreathingMorphology,
};

// Ideal gas at 37 C: mmHg * L per mmol.
const GAS_VOLUME_FACTOR: f64 = 19.341;
// Dissolved oxygen in mmol/(L blood * mmHg); hemoglobin binding is modeled separately.
const DISSOLVED_OXYGEN: f64 = 0.00134;

/// Fixed compartment and blood properties. Concentrations are in mmol/L.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct GasModelParameters {
    pub alveolar_volume_l: f64,
    pub blood_volume_l: f64,
    /// Effective dry inspired-gas pressure, in mmHg.
    pub dry_gas_pressure_mmhg: f64,
    /// Hemoglobin tetramer concentration, in mmol/L of blood.
    pub hemoglobin_mmol_l: f64,
    pub oxygen_p50_mmhg: f64,
    pub oxygen_hill_coefficient: f64,
    /// Linear CO2 content approximation, in mmol/(L blood * mmHg).
    pub co2_capacity_mmol_l_mmhg: f64,
    /// Fraction of the difference from alveolar equilibrium exchanged per lung passage.
    pub exchange_efficiency: f64,
}

impl GasModelParameters {
    fn validate(&self) -> Result<(), InputError> {
        positive("alveolar_volume_l", self.alveolar_volume_l)?;
        positive("blood_volume_l", self.blood_volume_l)?;
        positive("dry_gas_pressure_mmhg", self.dry_gas_pressure_mmhg)?;
        nonnegative("hemoglobin_mmol_l", self.hemoglobin_mmol_l)?;
        nonnegative(
            "hemoglobin_oxygen_capacity_mmol_l",
            4.0 * self.hemoglobin_mmol_l,
        )?;
        positive("oxygen_p50_mmhg", self.oxygen_p50_mmhg)?;
        positive("oxygen_hill_coefficient", self.oxygen_hill_coefficient)?;
        positive("co2_capacity_mmol_l_mmhg", self.co2_capacity_mmol_l_mmhg)?;
        fraction("exchange_efficiency", self.exchange_efficiency)
    }
}

/// Initial state; subsequently gas amounts change only through modeled fluxes.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct GasModelState {
    pub alveolar_o2_mmhg: f64,
    pub alveolar_co2_mmhg: f64,
    pub blood_o2_mmol_l: f64,
    pub blood_co2_mmol_l: f64,
}

/// Time-varying external controls and the circulation's pulmonary flow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BreathingControls {
    pub frequency_bpm: f64,
    pub tidal_volume_l: f64,
    pub dead_space_l: f64,
    pub inspired_o2_fraction: f64,
    pub inspired_co2_fraction: f64,
    pub pulmonary_flow_l_min: f64,
    pub oxygen_consumption_mmol_min: f64,
    pub co2_production_mmol_min: f64,
}

impl BreathingControls {
    fn validate(&self) -> Result<(), InputError> {
        nonnegative("frequency_bpm", self.frequency_bpm)?;
        nonnegative("tidal_volume_l", self.tidal_volume_l)?;
        nonnegative("dead_space_l", self.dead_space_l)?;
        if self.dead_space_l > self.tidal_volume_l {
            return Err(InputError {
                field: "dead_space_l",
            });
        }
        fraction("inspired_o2_fraction", self.inspired_o2_fraction)?;
        fraction("inspired_co2_fraction", self.inspired_co2_fraction)?;
        if self.inspired_o2_fraction + self.inspired_co2_fraction > 1.0 {
            return Err(InputError {
                field: "inspired_gas_fractions",
            });
        }
        nonnegative("pulmonary_flow_l_min", self.pulmonary_flow_l_min)?;
        nonnegative(
            "oxygen_consumption_mmol_min",
            self.oxygen_consumption_mmol_min,
        )?;
        nonnegative("co2_production_mmol_min", self.co2_production_mmol_min)
    }
}

/// The latest model state; arterial gas is unavailable when pulmonary flow is zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RespiratoryModelOutput {
    pub elapsed: Duration,
    pub completed_breaths: u64,
    /// Rate calculated from the last two breath completions, if available.
    pub last_breath_rate_bpm: Option<f64>,
    pub alveolar_o2_mmhg: f64,
    pub alveolar_co2_mmhg: f64,
    pub mixed_venous_blood_gas: BloodGasState,
    pub arterial_blood_gas: Option<BloodGasState>,
    /// Instantaneous airflow in L/s at the last advance; positive during
    /// inspiration, negative during expiration, zero during apnea.
    pub airflow_l_s: f64,
    /// Instantaneous inspired/expired tidal volume moved since the previous step, in L.
    pub air_volume_l: f64,
}

/// Closed-loop lung, blood reservoir, and lumped tissue metabolism.
#[derive(Debug, Clone, PartialEq)]
pub struct RespiratoryModel {
    parameters: GasModelParameters,
    elapsed: Duration,
    alveolar_o2_mmol: f64,
    alveolar_co2_mmol: f64,
    blood_o2_mmol_l: f64,
    blood_co2_mmol_l: f64,
    breath_phase: f64,
    breath_resolved_ventilation: bool,
    morphology: BreathingMorphology,
    completed_breaths: u64,
    last_breath_seconds: Option<f64>,
    last_breath_rate_bpm: Option<f64>,
    arterial_blood_gas: Option<BloodGasState>,
    airflow_l_s: f64,
    air_volume_l: f64,
}

impl RespiratoryModel {
    pub fn new(parameters: GasModelParameters, initial: GasModelState) -> Result<Self, InputError> {
        parameters.validate()?;
        nonnegative("alveolar_o2_mmhg", initial.alveolar_o2_mmhg)?;
        nonnegative("alveolar_co2_mmhg", initial.alveolar_co2_mmhg)?;
        nonnegative("blood_o2_mmol_l", initial.blood_o2_mmol_l)?;
        nonnegative("blood_co2_mmol_l", initial.blood_co2_mmol_l)?;
        if initial.alveolar_o2_mmhg + initial.alveolar_co2_mmhg > parameters.dry_gas_pressure_mmhg {
            return Err(InputError {
                field: "alveolar_gas_pressures",
            });
        }
        let model = Self {
            parameters,
            elapsed: Duration::ZERO,
            alveolar_o2_mmol: initial.alveolar_o2_mmhg * parameters.alveolar_volume_l
                / GAS_VOLUME_FACTOR,
            alveolar_co2_mmol: initial.alveolar_co2_mmhg * parameters.alveolar_volume_l
                / GAS_VOLUME_FACTOR,
            blood_o2_mmol_l: initial.blood_o2_mmol_l,
            blood_co2_mmol_l: initial.blood_co2_mmol_l,
            breath_phase: 0.0,
            breath_resolved_ventilation: false,
            morphology: BreathingMorphology::default(),
            completed_breaths: 0,
            last_breath_seconds: None,
            last_breath_rate_bpm: None,
            arterial_blood_gas: None,
            airflow_l_s: 0.0,
            air_volume_l: 0.0,
        };
        model.validate_state()?;
        Ok(model)
    }

    pub fn parameters(&self) -> GasModelParameters {
        self.parameters
    }

    pub fn state(&self) -> GasModelState {
        GasModelState {
            alveolar_o2_mmhg: self.alveolar_pressure(self.alveolar_o2_mmol),
            alveolar_co2_mmhg: self.alveolar_pressure(self.alveolar_co2_mmol),
            blood_o2_mmol_l: self.blood_o2_mmol_l,
            blood_co2_mmol_l: self.blood_co2_mmol_l,
        }
    }

    pub fn breath_resolved_ventilation(&self) -> bool {
        self.breath_resolved_ventilation
    }

    /// Fraction of the current breath cycle, in [0, 1); frozen during apnea.
    pub fn breath_phase(&self) -> f64 {
        self.breath_phase
    }

    /// Apply alveolar ventilation during inspiration instead of averaging it over the cycle.
    /// Preserves phase and gas stores; the default remains cycle-averaged ventilation.
    pub fn set_breath_resolved_ventilation(&mut self, enabled: bool) {
        self.breath_resolved_ventilation = enabled;
    }

    /// Current breathing-flow/capnogram morphology (I:E ratio and obstruction).
    #[must_use]
    pub fn morphology(&self) -> BreathingMorphology {
        self.morphology
    }

    /// Change breathing morphology. Invalid values leave the model unchanged;
    /// phase, gas stores, and time are preserved and no randomness is drawn.
    pub fn set_morphology(&mut self, morphology: BreathingMorphology) -> Result<(), InputError> {
        morphology.validate()?;
        self.morphology = morphology;
        Ok(())
    }

    /// Instantaneous airflow at the mouth in L/s from the last advance.
    #[must_use]
    pub fn airflow_l_s(&self) -> f64 {
        self.airflow_l_s
    }

    pub fn output(&self) -> RespiratoryModelOutput {
        RespiratoryModelOutput {
            elapsed: self.elapsed,
            completed_breaths: self.completed_breaths,
            last_breath_rate_bpm: self.last_breath_rate_bpm,
            alveolar_o2_mmhg: self.alveolar_pressure(self.alveolar_o2_mmol),
            alveolar_co2_mmhg: self.alveolar_pressure(self.alveolar_co2_mmol),
            mixed_venous_blood_gas: self.blood_gas(self.blood_o2_mmol_l, self.blood_co2_mmol_l),
            arterial_blood_gas: self.arterial_blood_gas,
            airflow_l_s: self.airflow_l_s,
            air_volume_l: self.air_volume_l,
        }
    }

    /// Advance with fixed controls. Validation and numerical failures leave state unchanged.
    pub fn advance(
        &mut self,
        dt: Duration,
        controls: &BreathingControls,
    ) -> Result<RespiratoryModelOutput, InputError> {
        controls.validate()?;
        let next = next_time(self.elapsed, dt)?;
        if dt.is_zero() {
            return Ok(self.output());
        }
        let mut candidate = self.clone();
        candidate.step(dt.as_secs_f64(), controls)?;
        candidate.elapsed = next;
        candidate.validate_state()?;
        *self = candidate;
        Ok(self.output())
    }

    fn step(&mut self, seconds: f64, controls: &BreathingControls) -> Result<(), InputError> {
        let minutes = seconds / 60.0;
        let cycles = controls.frequency_bpm * minutes;
        let previous_phase = self.breath_phase;
        let total_phase = self.breath_phase + cycles;
        if !total_phase.is_finite() || total_phase >= u64::MAX as f64 {
            return Err(InputError {
                field: "breath_count",
            });
        }
        let completed = total_phase.floor() as u64;
        if completed > 0 {
            self.completed_breaths =
                self.completed_breaths
                    .checked_add(completed)
                    .ok_or(InputError {
                        field: "breath_count",
                    })?;
            let period = 60.0 / controls.frequency_bpm;
            let last = self.elapsed.as_secs_f64() + (completed as f64 - self.breath_phase) * period;
            let previous = if completed > 1 {
                Some(last - period)
            } else {
                self.last_breath_seconds
            };
            if let Some(previous) = previous {
                let interval = last - previous;
                positive("breath_interval", interval)?;
                self.last_breath_rate_bpm = Some(60.0 / interval);
            }
            self.last_breath_seconds = Some(last);
        }
        self.breath_phase = total_phase - completed as f64;

        let ventilation_l = if self.breath_resolved_ventilation {
            // Integrate the inspiratory window, including partial and multiple breaths.
            let ti = self.morphology.inspiratory_fraction;
            let ventilated_cycles = completed as f64
                + (self.breath_phase / ti).min(1.0)
                - (previous_phase / ti).min(1.0);
            (controls.tidal_volume_l - controls.dead_space_l) * ventilated_cycles
        } else {
            (controls.tidal_volume_l - controls.dead_space_l) * controls.frequency_bpm * minutes
        };
        nonnegative("alveolar_ventilation", ventilation_l)?;
        // Instantaneous mouth airflow and moved air volume for the breathing trace.
        let ventilating = controls.frequency_bpm > 0.0 && controls.tidal_volume_l > 0.0;
        if ventilating {
            // Peak flow scaled so each half-breath moves exactly one tidal volume:
            // mean(sin^2) over a half cycle is 1/2, so peak = VT / (0.5 * phase_duration).
            let ti = self.morphology.inspiratory_fraction;
            let period_s = 60.0 / controls.frequency_bpm;
            let inspiratory_peak = controls.tidal_volume_l / (0.5 * ti * period_s);
            let expiratory_peak = controls.tidal_volume_l / (0.5 * (1.0 - ti) * period_s);
            let shape = self.morphology.flow_shape(self.breath_phase);
            let direction = self.morphology.flow_direction(self.breath_phase);
            let peak = if direction > 0.0 {
                inspiratory_peak
            } else {
                expiratory_peak
            };
            self.airflow_l_s = direction * shape * peak;
        } else {
            self.airflow_l_s = 0.0;
        }
        // Signed volume moved during this step; zero under apnea.
        self.air_volume_l = if ventilating {
            self.airflow_l_s * seconds
        } else {
            0.0
        };
        let mixing = -(-ventilation_l / self.parameters.alveolar_volume_l).exp_m1();
        let capacity = self.parameters.dry_gas_pressure_mmhg * self.parameters.alveolar_volume_l
            / GAS_VOLUME_FACTOR;
        self.alveolar_o2_mmol +=
            mixing * (capacity * controls.inspired_o2_fraction - self.alveolar_o2_mmol);
        self.alveolar_co2_mmol +=
            mixing * (capacity * controls.inspired_co2_fraction - self.alveolar_co2_mmol);

        let circulated_volume = self.parameters.blood_volume_l
            * -(-controls.pulmonary_flow_l_min * minutes / self.parameters.blood_volume_l).exp_m1();
        let exchanged_volume = circulated_volume * self.parameters.exchange_efficiency;
        nonnegative("pulmonary_exchange_volume", exchanged_volume)?;
        self.arterial_blood_gas = None;
        if controls.pulmonary_flow_l_min > 0.0 {
            let equilibrium_o2 = self.oxygen_content(self.alveolar_pressure(self.alveolar_o2_mmol));
            let equilibrium_co2 = self.alveolar_pressure(self.alveolar_co2_mmol)
                * self.parameters.co2_capacity_mmol_l_mmhg;
            let o2 = transfer(
                (equilibrium_o2 - self.blood_o2_mmol_l) * exchanged_volume,
                self.alveolar_o2_mmol,
                self.blood_o2_mmol_l * self.parameters.blood_volume_l,
            )?;
            let co2 = transfer(
                (equilibrium_co2 - self.blood_co2_mmol_l) * exchanged_volume,
                self.alveolar_co2_mmol,
                self.blood_co2_mmol_l * self.parameters.blood_volume_l,
            )?;
            if circulated_volume > 0.0 {
                self.arterial_blood_gas = Some(self.blood_gas(
                    self.blood_o2_mmol_l + o2 / circulated_volume,
                    self.blood_co2_mmol_l + co2 / circulated_volume,
                ));
            } else {
                self.arterial_blood_gas =
                    Some(self.blood_gas(self.blood_o2_mmol_l, self.blood_co2_mmol_l));
            }
            self.alveolar_o2_mmol -= o2;
            self.alveolar_co2_mmol -= co2;
            self.blood_o2_mmol_l += o2 / self.parameters.blood_volume_l;
            self.blood_co2_mmol_l += co2 / self.parameters.blood_volume_l;
        }

        let requested_o2 = controls.oxygen_consumption_mmol_min * minutes;
        let requested_co2 = controls.co2_production_mmol_min * minutes;
        nonnegative("oxygen_consumption", requested_o2)?;
        nonnegative("co2_production", requested_co2)?;
        let consumed = requested_o2.min(self.blood_o2_mmol_l * self.parameters.blood_volume_l);
        let metabolic_fraction = if requested_o2 > 0.0 {
            consumed / requested_o2
        } else {
            1.0
        };
        self.blood_o2_mmol_l -= consumed / self.parameters.blood_volume_l;
        self.blood_co2_mmol_l +=
            requested_co2 * metabolic_fraction / self.parameters.blood_volume_l;
        Ok(())
    }

    fn alveolar_pressure(&self, amount: f64) -> f64 {
        amount / self.parameters.alveolar_volume_l * GAS_VOLUME_FACTOR
    }

    fn saturation(&self, pressure: f64) -> f64 {
        if pressure == 0.0 {
            0.0
        } else {
            1.0 / (1.0
                + (self.parameters.oxygen_p50_mmhg / pressure)
                    .powf(self.parameters.oxygen_hill_coefficient))
        }
    }

    fn oxygen_content(&self, pressure: f64) -> f64 {
        self.parameters.hemoglobin_mmol_l * 4.0 * self.saturation(pressure)
            + DISSOLVED_OXYGEN * pressure
    }

    fn blood_gas(&self, oxygen: f64, co2: f64) -> BloodGasState {
        let mut low = 0.0;
        let mut high = oxygen / DISSOLVED_OXYGEN;
        for _ in 0..64 {
            let mid = low + (high - low) / 2.0;
            if self.oxygen_content(mid) < oxygen {
                low = mid;
            } else {
                high = mid;
            }
        }
        let po2 = low + (high - low) / 2.0;
        BloodGasState {
            oxygen_content: MolarConcentration::new::<mole_per_cubic_meter>(oxygen),
            carbon_dioxide_content: MolarConcentration::new::<mole_per_cubic_meter>(co2),
            oxygen_partial_pressure: Pressure::new::<millimeter_of_mercury>(po2),
            carbon_dioxide_partial_pressure: Pressure::new::<millimeter_of_mercury>(
                co2 / self.parameters.co2_capacity_mmol_l_mmhg,
            ),
            hemoglobin_concentration: MolarConcentration::new::<mole_per_cubic_meter>(
                self.parameters.hemoglobin_mmol_l,
            ),
            oxygen_saturation: Ratio::new::<ratio>(self.saturation(po2)),
        }
    }

    fn validate_state(&self) -> Result<(), InputError> {
        nonnegative("alveolar_o2_mmol", self.alveolar_o2_mmol)?;
        nonnegative("alveolar_co2_mmol", self.alveolar_co2_mmol)?;
        nonnegative("blood_o2_mmol_l", self.blood_o2_mmol_l)?;
        nonnegative("blood_co2_mmol_l", self.blood_co2_mmol_l)?;
        nonnegative(
            "alveolar_o2_mmhg",
            self.alveolar_pressure(self.alveolar_o2_mmol),
        )?;
        nonnegative(
            "alveolar_co2_mmhg",
            self.alveolar_pressure(self.alveolar_co2_mmol),
        )?;
        self.output().mixed_venous_blood_gas.validate()?;
        if let Some(arterial) = self.arterial_blood_gas {
            arterial.validate()?;
        }
        Ok(())
    }
}

fn positive(field: &'static str, value: f64) -> Result<(), InputError> {
    nonnegative(field, value)?;
    if value == 0.0 {
        return Err(InputError { field });
    }
    Ok(())
}

fn transfer(requested: f64, alveolar: f64, blood: f64) -> Result<f64, InputError> {
    if !requested.is_finite() || !alveolar.is_finite() || !blood.is_finite() {
        return Err(InputError {
            field: "gas_transfer",
        });
    }
    Ok(requested.max(-blood).min(alveolar))
}
