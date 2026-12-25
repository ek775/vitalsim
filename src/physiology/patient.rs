//! Coordinated reduced-order patient simulation. Not clinically validated.
use std::time::Duration;

use super::{
    InputError,
    acquisition::{EcgAcquisitionParameters, PatientAcquisition},
    cardiac::{
        CardiacControls, CardiacModel, CardiacModelOutput, EcgArtifactParameters, EcgModel,
        EcgModelParameters, PacingParameters, Rhythm,
        ecg::{EcgSample, TorsoModel},
    },
    circulation::{
        CirculationModel, CirculationModelOutput, HemodynamicParameters, HemodynamicState,
    },
    coupling::next_time,
    input::nonnegative,
    respiratory::{
        BreathingControls, GasModelParameters, GasModelState, RespiratoryModel,
        RespiratoryModelOutput,
    },
    stochastic::RandomSeed,
    variability::{PatientVariability, PatientVariabilityParameters, PatientVariation},
};

/// Pressure feedback toward autonomic targets, using a first-order time constant.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct BaroreflexParameters {
    pub target_pressure_mmhg: f64,
    pub gain_per_mmhg: f64,
    pub time_constant_s: f64,
}

impl BaroreflexParameters {
    fn validate(&self) -> Result<(), InputError> {
        nonnegative("baroreflex_target_pressure_mmhg", self.target_pressure_mmhg)?;
        nonnegative("baroreflex_gain_per_mmhg", self.gain_per_mmhg)?;
        nonnegative("baroreflex_time_constant_s", self.time_constant_s)?;
        if self.time_constant_s == 0.0 {
            return Err(InputError {
                field: "baroreflex_time_constant_s",
            });
        }
        Ok(())
    }
}

/// Fixed patient properties and explicit initial conditions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PatientParameters {
    pub cardiac: PacingParameters,
    pub circulation: HemodynamicParameters,
    pub circulation_initial: HemodynamicState,
    pub respiratory: GasModelParameters,
    pub respiratory_initial: GasModelState,
}

/// External breathing and metabolic inputs. Pulmonary flow comes from circulation.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct RespiratoryControls {
    pub frequency_bpm: f64,
    pub tidal_volume_l: f64,
    pub dead_space_l: f64,
    pub inspired_o2_fraction: f64,
    pub inspired_co2_fraction: f64,
    pub oxygen_consumption_mmol_min: f64,
    pub co2_production_mmol_min: f64,
}

impl RespiratoryControls {
    fn with_flow(self, pulmonary_flow_l_min: f64) -> BreathingControls {
        BreathingControls {
            frequency_bpm: self.frequency_bpm,
            tidal_volume_l: self.tidal_volume_l,
            dead_space_l: self.dead_space_l,
            inspired_o2_fraction: self.inspired_o2_fraction,
            inspired_co2_fraction: self.inspired_co2_fraction,
            pulmonary_flow_l_min,
            oxygen_consumption_mmol_min: self.oxygen_consumption_mmol_min,
            co2_production_mmol_min: self.co2_production_mmol_min,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PatientControls {
    /// Baseline autonomic input; also the reference point when baroreflex is enabled.
    pub autonomic: CardiacControls,
    pub baroreflex: Option<BaroreflexParameters>,
    pub respiratory: RespiratoryControls,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PatientOutput {
    pub elapsed: Duration,
    pub cardiac: CardiacModelOutput,
    pub ecg: EcgSample,
    pub circulation: CirculationModelOutput,
    pub respiratory: RespiratoryModelOutput,
    pub autonomic: CardiacControls,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Patient {
    cardiac: CardiacModel,
    ecg: EcgModel,
    circulation: CirculationModel,
    respiratory: RespiratoryModel,
    controls: PatientControls,
    autonomic: CardiacControls,
    variability: Option<PatientVariability>,
}

impl Patient {
    #[tracing::instrument(name = "patient.new", skip_all, err(level = "WARN"))]
    pub fn new(
        parameters: PatientParameters,
        controls: PatientControls,
    ) -> Result<Self, InputError> {
        Self::new_with_ecg(parameters, controls, EcgModelParameters::default())
    }

    /// Construct with explicit myocardial strands and electrode geometry.
    #[tracing::instrument(name = "patient.new_with_ecg", skip_all, err(level = "WARN"))]
    pub fn new_with_ecg(
        parameters: PatientParameters,
        controls: PatientControls,
        ecg_parameters: EcgModelParameters,
    ) -> Result<Self, InputError> {
        let total = parameters.circulation_initial.arterial_volume_l
            + parameters.circulation_initial.venous_volume_l;
        nonnegative("total_blood_volume_l", total)?;
        if (total - parameters.respiratory.blood_volume_l).abs() > 1e-9 * total.max(1.0) {
            return Err(InputError {
                field: "blood_volume_mismatch",
            });
        }
        let cardiac = CardiacModel::new(parameters.cardiac)?;
        let ecg = EcgModel::new(ecg_parameters)?;
        let circulation =
            CirculationModel::new(parameters.circulation, parameters.circulation_initial)?;
        let respiratory =
            RespiratoryModel::new(parameters.respiratory, parameters.respiratory_initial)?;
        validate_controls(controls, &respiratory)?;
        tracing::info!("Patient initialized");
        Ok(Self {
            cardiac,
            ecg,
            circulation,
            respiratory,
            controls,
            autonomic: controls.autonomic,
            variability: None,
        })
    }

    pub fn output(&self) -> PatientOutput {
        PatientOutput {
            elapsed: self.cardiac.output().elapsed,
            cardiac: self.cardiac.output(),
            ecg: self.ecg.output(),
            circulation: self.circulation.output(),
            respiratory: self.respiratory.output(),
            autonomic: self.autonomic,
        }
    }

    pub fn controls(&self) -> PatientControls {
        self.controls
    }

    /// Start/reseed optional variability without resetting physiological state or time.
    #[tracing::instrument(name = "patient.variability", skip_all, err(level = "WARN"))]
    pub fn set_variability(
        &mut self,
        seed: RandomSeed,
        parameters: PatientVariabilityParameters,
    ) -> Result<(), InputError> {
        let variability = PatientVariability::new(seed, parameters)?;
        self.variability = Some(variability);
        tracing::info!("Patient variability configured");
        Ok(())
    }

    pub fn disable_variability(&mut self) {
        self.variability = None;
        tracing::info!("Patient variability disabled");
    }

    /// Generated input modulation, not measured vital signs or sensor artifacts.
    pub fn variability(&self) -> Option<PatientVariation> {
        self.variability.as_ref().map(PatientVariability::output)
    }

    pub fn variability_configuration(&self) -> Option<(RandomSeed, PatientVariabilityParameters)> {
        self.variability
            .as_ref()
            .map(PatientVariability::configuration)
    }
    pub fn cardiac(&self) -> &CardiacModel {
        &self.cardiac
    }
    pub fn ecg(&self) -> &EcgModel {
        &self.ecg
    }

    /// Change the idealized capture geometry without resetting cardiac excitation.
    #[tracing::instrument(name = "patient.ecg_torso", skip_all, err(level = "WARN"))]
    pub fn set_ecg_torso(&mut self, torso: TorsoModel) -> Result<(), InputError> {
        self.ecg.set_torso(torso)?;
        tracing::info!("Patient ECG capture geometry updated");
        Ok(())
    }

    /// Enable or reseed optional sensor artifacts on published ECG voltages.
    ///
    /// Artifacts use their own random stream and never alter pacing, pressure,
    /// gas exchange, or variability. Disabling returns to raw voltages without
    /// resetting physiology or time.
    #[tracing::instrument(name = "patient.ecg_artifacts", skip_all, err(level = "WARN"))]
    pub fn set_ecg_artifacts(
        &mut self,
        seed: RandomSeed,
        parameters: EcgArtifactParameters,
    ) -> Result<(), InputError> {
        self.ecg.set_artifacts(seed, parameters)?;
        Ok(())
    }

    pub fn disable_ecg_artifacts(&mut self) {
        self.ecg.disable_artifacts();
    }

    pub fn circulation(&self) -> &CirculationModel {
        &self.circulation
    }
    pub fn respiratory(&self) -> &RespiratoryModel {
        &self.respiratory
    }

    /// Opt into inspiratory gas wash-in without resetting phase, gases, or time.
    pub fn set_breath_resolved_ventilation(&mut self, enabled: bool) {
        self.respiratory.set_breath_resolved_ventilation(enabled);
        tracing::info!(enabled, "Patient breath-resolved ventilation updated");
    }

    /// Replace all controls atomically; values take effect on the next step.
    #[tracing::instrument(name = "patient.controls", skip_all, err(level = "WARN"))]
    pub fn set_controls(&mut self, controls: PatientControls) -> Result<(), InputError> {
        validate_controls(controls, &self.respiratory)?;
        self.controls = controls;
        tracing::info!("Patient controls updated");
        Ok(())
    }

    /// Apply a preset, restarting pacing timing but not resetting simulated time.
    #[tracing::instrument(name = "patient.rhythm", skip_all, err(level = "WARN"))]
    pub fn set_rhythm(&mut self, rhythm: Rhythm) -> Result<(), InputError> {
        self.set_pacing_parameters(rhythm.parameters())
    }

    /// Apply an edited preset or custom pacing parameters.
    #[tracing::instrument(name = "patient.pacing", skip_all, err(level = "WARN"))]
    pub fn set_pacing_parameters(
        &mut self,
        parameters: PacingParameters,
    ) -> Result<(), InputError> {
        self.cardiac.set_parameters(parameters)?;
        tracing::info!("Patient pacing parameters updated");
        Ok(())
    }

    /// Update circulation properties without changing blood volume.
    #[tracing::instrument(name = "patient.hemodynamics", skip_all, err(level = "WARN"))]
    pub fn set_hemodynamic_parameters(
        &mut self,
        parameters: HemodynamicParameters,
    ) -> Result<(), InputError> {
        self.circulation.set_parameters(parameters)?;
        tracing::info!("Patient hemodynamic parameters updated");
        Ok(())
    }

    /// Atomically advance all coupled systems one simulated millisecond.
    #[tracing::instrument(
        name = "patient.try_sample",
        level = "trace",
        skip_all,
        fields(elapsed_ms = self.output().elapsed.as_millis(), dt_us = 1000_u64),
        err(level = "WARN")
    )]
    pub fn try_sample(&mut self) -> Result<PatientOutput, InputError> {
        let mut next = self.clone();
        next.step()?;
        *self = next;
        tracing::trace!(
            elapsed_ms = self.output().elapsed.as_millis(),
            "Patient sample published"
        );
        Ok(self.output())
    }

    pub fn sample(&mut self) -> PatientOutput {
        self.try_sample()
            .expect("patient state and simulation time must remain valid")
    }

    /// Acquire a snapshot at 125, 250, or 500 Hz without changing the 1 ms solver.
    /// Bandwidth is metadata, not filtering. Errors leave the patient unchanged.
    #[tracing::instrument(
        name = "patient.try_acquire",
        level = "trace",
        skip_all,
        fields(sample_rate_hz = parameters.sample_rate_hz),
        err(level = "WARN")
    )]
    pub fn try_acquire(
        &mut self,
        parameters: EcgAcquisitionParameters,
    ) -> Result<PatientAcquisition, InputError> {
        let period = parameters.sample_period()?;
        let before = self.output().cardiac;
        let mut next = self.clone();
        for _ in 0..period.as_millis() {
            next.step()?;
        }
        let output = next.output();
        *self = next;
        Ok(PatientAcquisition {
            parameters,
            output,
            atrial_activations: output.cardiac.atrial_activations - before.atrial_activations,
            ventricular_activations: output.cardiac.ventricular_activations
                - before.ventricular_activations,
        })
    }

    fn step(&mut self) -> Result<(), InputError> {
        let dt = Duration::from_millis(1);
        next_time(self.output().elapsed, dt)?;
        let mut respiratory = self.controls.respiratory;
        let variation = if let Some(variability) = &mut self.variability {
            variability.advance(
                dt,
                self.respiratory.breath_phase(),
                respiratory.frequency_bpm > 0.0
                    && respiratory.tidal_volume_l > respiratory.dead_space_l,
            )
        } else {
            PatientVariation::default()
        };
        let baseline = CardiacControls {
            sympathetic: (self.controls.autonomic.sympathetic + variation.autonomic_balance)
                .clamp(0.0, 1.0),
            parasympathetic: (self.controls.autonomic.parasympathetic
                - variation.autonomic_balance)
                .clamp(0.0, 1.0),
        };
        respiratory.frequency_bpm *= variation.respiratory_rate_factor;
        if variation.tidal_volume_factor != 1.0 {
            respiratory.tidal_volume_l = respiratory.dead_space_l
                + (respiratory.tidal_volume_l - respiratory.dead_space_l)
                    * variation.tidal_volume_factor;
        }
        self.autonomic = if let Some(reflex) = self.controls.baroreflex {
            let error =
                reflex.target_pressure_mmhg - self.circulation.output().arterial_pressure_mmhg;
            let adjustment = reflex.gain_per_mmhg * error;
            if !adjustment.is_finite() {
                return Err(InputError {
                    field: "baroreflex_adjustment",
                });
            }
            let target_sympathetic = (baseline.sympathetic + adjustment).clamp(0.0, 1.0);
            let target_parasympathetic = (baseline.parasympathetic - adjustment).clamp(0.0, 1.0);
            let weight = -(-dt.as_secs_f64() / reflex.time_constant_s).exp_m1();
            CardiacControls {
                sympathetic: self.autonomic.sympathetic
                    + weight * (target_sympathetic - self.autonomic.sympathetic),
                parasympathetic: self.autonomic.parasympathetic
                    + weight * (target_parasympathetic - self.autonomic.parasympathetic),
            }
        } else {
            baseline
        };
        let cardiac = self.cardiac.advance(self.autonomic)?;
        self.ecg.advance_cardiac_in_place(cardiac)?;
        let mut stroke_volume_l = self.circulation.parameters().stroke_volume_l;
        if cardiac.effective_ejection
            && let Some(variability) = &mut self.variability
        {
            stroke_volume_l *= variability.next_stroke_factor()?;
        }
        let circulation = self
            .circulation
            .advance_with_stroke_volume(cardiac.effective_ejection, stroke_volume_l)?;
        self.respiratory
            .advance(dt, &respiratory.with_flow(circulation.systemic_flow_l_min))?;
        Ok(())
    }
}

fn validate_controls(
    controls: PatientControls,
    respiratory: &RespiratoryModel,
) -> Result<(), InputError> {
    controls.autonomic.validate()?;
    if let Some(reflex) = controls.baroreflex {
        reflex.validate()?;
    }
    let mut candidate = respiratory.clone();
    candidate.advance(Duration::ZERO, &controls.respiratory.with_flow(0.0))?;
    Ok(())
}
