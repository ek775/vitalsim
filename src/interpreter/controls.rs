use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::physiology::{
    BaroreflexParameters, Patient, PatientParameters, RespiratoryControls,
    cardiac::{
        CardiacControls, EcgArtifactParameters, PacingParameters, Rhythm, ecg::TorsoModel,
        waveform::MyocardialStrand,
    },
    circulation::{HemodynamicParameters, HemodynamicState},
    respiratory::{GasModelParameters, GasModelState},
    stochastic::{RandomSeed},
    variability::PatientVariabilityParameters,
};

use super::AgentError;

macro_rules! parameter_patch {
    ($name:ident, $parameters:ty, { $($(#[$attribute:meta])* $field:ident: $type:ty),+ $(,)? }) => {
        #[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            $($(#[$attribute])* pub $field: Option<$type>),+
        }

        impl $name {
            fn is_empty(&self) -> bool {
                $(self.$field.is_none())&&+
            }

            pub fn resolve(&self, mut current: $parameters) -> $parameters {
                $(if let Some(value) = self.$field { current.$field = value; })+
                current
            }
        }

        impl From<$parameters> for $name {
            fn from(value: $parameters) -> Self {
                Self { $($field: Some(value.$field)),+ }
            }
        }
    };
}

parameter_patch!(PacingUpdate, PacingParameters, {
    rhythm: Rhythm,
    sa_rate_bpm: f64,
    av_escape_rate_bpm: f64,
    av_conduction_enabled: bool,
    av_delay_ms: f64,
    av_refractory_ms: f64,
    /// Rate sensitivity coefficient, NOT sympathetic drive. Leave null unless a gain change is explicitly requested.
    sympathetic_gain: f64,
    /// Rate sensitivity coefficient, NOT parasympathetic drive. Leave null unless a gain change is explicitly requested.
    parasympathetic_gain: f64,
});
parameter_patch!(AutonomicUpdate, CardiacControls, {
    /// Sympathetic drive level, from 0 to 1; independent of the pacing gain coefficient.
    sympathetic: f64,
    /// Parasympathetic drive level, from 0 to 1; independent of the pacing gain coefficient.
    parasympathetic: f64,
});
parameter_patch!(RespiratoryUpdate, RespiratoryControls, {
    frequency_bpm: f64,
    tidal_volume_l: f64,
    dead_space_l: f64,
    inspired_o2_fraction: f64,
    inspired_co2_fraction: f64,
    oxygen_consumption_mmol_min: f64,
    co2_production_mmol_min: f64,
});
parameter_patch!(HemodynamicUpdate, HemodynamicParameters, {
    arterial_compliance_l_mmhg: f64,
    venous_compliance_l_mmhg: f64,
    arterial_unstressed_volume_l: f64,
    venous_unstressed_volume_l: f64,
    systemic_resistance_mmhg_min_l: f64,
    stroke_volume_l: f64,
});
parameter_patch!(GasExchangeUpdate, GasModelParameters, {
    alveolar_volume_l: f64,
    blood_volume_l: f64,
    dry_gas_pressure_mmhg: f64,
    hemoglobin_mmol_l: f64,
    oxygen_p50_mmhg: f64,
    oxygen_hill_coefficient: f64,
    co2_capacity_mmol_l_mmhg: f64,
    exchange_efficiency: f64,
});
parameter_patch!(CirculationStateUpdate, HemodynamicState, {
    arterial_volume_l: f64,
    venous_volume_l: f64,
});
parameter_patch!(GasStateUpdate, GasModelState, {
    alveolar_o2_mmhg: f64,
    alveolar_co2_mmhg: f64,
    blood_o2_mmol_l: f64,
    blood_co2_mmol_l: f64,
});
parameter_patch!(TorsoUpdate, TorsoModel, {
    conductivity_s_m: f64,
    electrodes_m: [[f64; 3]; 10],
});
parameter_patch!(StrandParametersUpdate, MyocardialStrand, {
    trigger: crate::physiology::cardiac::waveform::ActivationTrigger,
    start_m: [f64; 3],
    end_m: [f64; 3],
    activation_delay_ms: f64,
    conduction_velocity_m_s: f64,
    cross_section_m2: f64,
    intracellular_conductivity_s_m: f64,
    action_potential_amplitude_mv: f64,
    resting_potential_gradient_mv: f64,
    action_potential_amplitude_gradient_mv: f64,
    upstroke_ms: f64,
    proximal_apd_ms: f64,
    distal_apd_ms: f64,
    repolarization_ms: f64,
});

/// Omitted/null groups and individual fields preserve existing inputs.
/// Agent responses must choose at least one concrete control value.
#[derive(Debug, Default, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub explanation: String,
    /// Optional rhythm preset; applied before custom pacing parameters.
    #[schemars(with = "Option<Rhythm>")]
    pub rhythm: Option<String>,
    /// Compatibility alias for respiratory.frequency_bpm.
    pub respiratory_rate_bpm: Option<f64>,
    /// Compatibility alias for respiratory.tidal_volume_l.
    pub tidal_volume_l: Option<f64>,
    /// Compatibility alias for respiratory.inspired_o2_fraction.
    pub inspired_o2_fraction: Option<f64>,
    pub pacing: Option<PacingUpdate>,
    pub autonomic: Option<AutonomicUpdate>,
    pub baroreflex: Option<BaroreflexSetting>,
    pub respiratory: Option<RespiratoryUpdate>,
    pub hemodynamics: Option<HemodynamicUpdate>,
    /// Gas model properties. Changes require a patient at simulation time zero.
    pub gas_exchange: Option<GasExchangeUpdate>,
    /// Initial conserved compartment volumes. Changes require simulation time zero.
    pub initial_circulation: Option<CirculationStateUpdate>,
    /// Initial alveolar pressures and blood gas stores. Changes require time zero.
    pub initial_gases: Option<GasStateUpdate>,
    pub ecg: Option<EcgSetting>,
    /// Agent responses must enable bounded variability with an explicit seed.
    pub variability: Option<VariabilitySetting>,
    pub breath_resolved_ventilation: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum BaroreflexSetting {
    Disabled,
    Enabled { parameters: BaroreflexParameters },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum VariabilitySetting {
    Disabled,
    Enabled {
        seed: u64,
        parameters: PatientVariabilityParameters,
    },
}

impl VariabilitySetting {
    pub(super) fn has_variation(&self) -> bool {
        let Self::Enabled { parameters, .. } = self else {
            return false;
        };
        parameters.respiratory_sinus_arrhythmia > 0.0
            || [
                (
                    parameters.autonomic_balance.standard_deviation,
                    parameters.autonomic_balance.bounds,
                ),
                (
                    parameters.stroke_volume_factor.standard_deviation,
                    parameters.stroke_volume_factor.bounds,
                ),
                (
                    parameters.respiratory_rate_factor.standard_deviation,
                    parameters.respiratory_rate_factor.bounds,
                ),
                (
                    parameters.tidal_volume_factor.standard_deviation,
                    parameters.tidal_volume_factor.bounds,
                ),
            ]
            .into_iter()
            .any(|(deviation, bounds)| deviation > 0.0 && bounds.min < bounds.max)
    }
}

/// Electrode geometry can change live; myocardial changes require time zero.
#[derive(Debug, Default, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EcgSetting {
    pub torso: Option<TorsoUpdate>,
    /// Replace all strands, preserving none of the previous geometry.
    #[schemars(length(min = 1, max = 128))]
    pub strands: Option<Vec<MyocardialStrand>>,
    /// Edit selected current strands without copying the entire strand array.
    pub strand_updates: Option<Vec<StrandUpdate>>,
    /// Optional sensor artifacts (noise/baseline wander/motion) on published
    /// ECG voltages. Omitted or null leaves the current artifact setting unchanged;
    /// an explicit object enables or replaces them with its own seed below.
    pub artifacts: Option<EcgArtifactSetting>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum EcgArtifactSetting {
    Disabled,
    Enabled {
        seed: u64,
        parameters: EcgArtifactParameters,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StrandUpdate {
    /// Zero-based index in current_configuration.ecg.strands.
    pub index: usize,
    pub parameters: StrandParametersUpdate,
}

impl Scenario {
    pub(super) fn has_parameter_choices(&self) -> bool {
        self.rhythm.is_some()
            || self.respiratory_rate_bpm.is_some()
            || self.tidal_volume_l.is_some()
            || self.inspired_o2_fraction.is_some()
            || self.pacing.is_some_and(|value| !value.is_empty())
            || self.autonomic.is_some_and(|value| !value.is_empty())
            || self.baroreflex.is_some()
            || self.respiratory.is_some_and(|value| !value.is_empty())
            || self.hemodynamics.is_some_and(|value| !value.is_empty())
            || self.gas_exchange.is_some_and(|value| !value.is_empty())
            || self
                .initial_circulation
                .is_some_and(|value| !value.is_empty())
            || self.initial_gases.is_some_and(|value| !value.is_empty())
            || self.ecg.as_ref().is_some_and(|value| {
                value.torso.is_some_and(|torso| !torso.is_empty())
                    || value.strands.is_some()
                    || value.artifacts.is_some()
                    || value.strand_updates.as_ref().is_some_and(|updates| {
                        updates.iter().any(|update| !update.parameters.is_empty())
                    })
            })
            || self.variability.is_some()
            || self.breath_resolved_ventilation.is_some()
    }

    /// Validate and apply atomically; failed changes never alter the patient.
    #[tracing::instrument(skip_all, err(level = "WARN"))]
    pub fn apply(&self, patient: &mut Patient) -> Result<(), AgentError> {
        if self.explanation.trim().is_empty() {
            return Err(AgentError::Response("missing explanation".into()));
        }
        let circulation = patient.circulation().output();
        let current = PatientParameters {
            cardiac: patient.cardiac().parameters(),
            circulation: patient.circulation().parameters(),
            circulation_initial: HemodynamicState {
                arterial_volume_l: circulation.arterial_volume_l,
                venous_volume_l: circulation.venous_volume_l,
            },
            respiratory: patient.respiratory().parameters(),
            respiratory_initial: patient.respiratory().state(),
        };
        let mut parameters = current;
        let rhythm = self
            .rhythm
            .as_ref()
            .map(|name| {
                name.parse::<Rhythm>()
                    .map_err(|_| AgentError::Rhythm(name.clone()))
            })
            .transpose()?;
        let pacing_rhythm = self.pacing.and_then(|pacing| pacing.rhythm);
        if let Some(rhythm) = rhythm.or(pacing_rhythm) {
            if pacing_rhythm.is_some_and(|value| value != rhythm) {
                return Err(AgentError::Response(
                    "rhythm and pacing.rhythm disagree".into(),
                ));
            }
            if rhythm != parameters.cardiac.rhythm {
                parameters.cardiac = rhythm.parameters();
            }
        }
        if let Some(pacing) = self.pacing {
            parameters.cardiac = pacing.resolve(parameters.cardiac);
        }
        if let Some(value) = self.hemodynamics {
            parameters.circulation = value.resolve(parameters.circulation);
        }
        if let Some(value) = self.gas_exchange {
            parameters.respiratory = value.resolve(parameters.respiratory);
        }
        if let Some(value) = self.initial_circulation {
            parameters.circulation_initial = value.resolve(parameters.circulation_initial);
        }
        if let Some(value) = self.initial_gases {
            parameters.respiratory_initial = value.resolve(parameters.respiratory_initial);
        }

        let mut controls = patient.controls();
        if let Some(value) = self.autonomic {
            controls.autonomic = value.resolve(controls.autonomic);
        }
        if let Some(value) = &self.baroreflex {
            controls.baroreflex = match value {
                BaroreflexSetting::Disabled => None,
                BaroreflexSetting::Enabled { parameters } => Some(*parameters),
            };
        }
        if let Some(value) = self.respiratory {
            controls.respiratory = value.resolve(controls.respiratory);
        }
        for (alias, nested, target, name) in [
            (
                self.respiratory_rate_bpm,
                self.respiratory.and_then(|value| value.frequency_bpm),
                &mut controls.respiratory.frequency_bpm,
                "respiratory_rate_bpm",
            ),
            (
                self.tidal_volume_l,
                self.respiratory.and_then(|value| value.tidal_volume_l),
                &mut controls.respiratory.tidal_volume_l,
                "tidal_volume_l",
            ),
            (
                self.inspired_o2_fraction,
                self.respiratory
                    .and_then(|value| value.inspired_o2_fraction),
                &mut controls.respiratory.inspired_o2_fraction,
                "inspired_o2_fraction",
            ),
        ] {
            if let Some(value) = alias {
                if nested.is_some_and(|nested| value != nested) {
                    return Err(AgentError::Response(format!(
                        "{name} disagrees with respiratory"
                    )));
                }
                *target = value;
            }
        }

        let mut ecg = patient.ecg().parameters().clone();
        if let Some(setting) = &self.ecg {
            if setting.strands.is_some() && setting.strand_updates.is_some() {
                return Err(AgentError::Response(
                    "use either ecg.strands or ecg.strand_updates, not both".into(),
                ));
            }
            if let Some(value) = setting.torso {
                ecg.torso = value.resolve(ecg.torso);
            }
            if let Some(value) = &setting.strands {
                ecg.strands = value.clone();
            }
            if let Some(updates) = &setting.strand_updates {
                for (offset, update) in updates.iter().enumerate() {
                    if updates[..offset]
                        .iter()
                        .any(|other| other.index == update.index)
                    {
                        return Err(AgentError::Response("duplicate ECG strand index".into()));
                    }
                    let strand = ecg.strands.get_mut(update.index).ok_or_else(|| {
                        AgentError::Response(format!("unknown ECG strand index: {}", update.index))
                    })?;
                    *strand = update.parameters.resolve(*strand);
                }
            }
        }

        let rebuild = parameters.respiratory != current.respiratory
            || parameters.circulation_initial != current.circulation_initial
            || parameters.respiratory_initial != current.respiratory_initial
            || ecg.strands != patient.ecg().parameters().strands;
        let mut next = if rebuild {
            if !patient.output().elapsed.is_zero() {
                return Err(AgentError::Response(
                    "gas properties, initial conditions, and myocardial changes require simulation time zero"
                        .into(),
                ));
            }
            let mut next = Patient::new_with_ecg(parameters, controls, ecg)?;
            if let Some((seed, parameters)) = patient.variability_configuration() {
                next.set_variability(seed, parameters)?;
            }
            next
        } else {
            let mut next = patient.clone();
            if parameters.cardiac != current.cardiac {
                next.set_pacing_parameters(parameters.cardiac)?;
            }
            if parameters.circulation != current.circulation {
                next.set_hemodynamic_parameters(parameters.circulation)?;
            }
            if controls != next.controls() {
                next.set_controls(controls)?;
            }
            if ecg.torso != patient.ecg().parameters().torso {
                next.set_ecg_torso(ecg.torso)?;
            }
            next
        };
        next.set_breath_resolved_ventilation(
            self.breath_resolved_ventilation
                .unwrap_or(patient.respiratory().breath_resolved_ventilation()),
        );
        if let Some(setting) = &self.variability {
            match setting {
                VariabilitySetting::Disabled => next.disable_variability(),
                VariabilitySetting::Enabled { seed, parameters } => {
                    let configuration = (RandomSeed(*seed), *parameters);
                    if next.variability_configuration() != Some(configuration) {
                        next.set_variability(configuration.0, configuration.1)?;
                    }
                }
            }
        }
        if let Some(EcgArtifactSetting::Enabled { seed, parameters }) =
            self.ecg.as_ref().and_then(|setting| setting.artifacts.as_ref())
        {
            next.set_ecg_artifacts(RandomSeed(*seed), *parameters)?;
        } else if matches!(
            self.ecg.as_ref().and_then(|setting| setting.artifacts.as_ref()),
            Some(EcgArtifactSetting::Disabled)
        ) {
            next.disable_ecg_artifacts();
        }
        *patient = next;
        Ok(())
    }
}

pub(super) fn current_configuration(patient: &Patient) -> serde_json::Value {
    let circulation = patient.circulation().output();
    serde_json::json!({
        "pacing": patient.cardiac().parameters(),
        "autonomic": patient.controls().autonomic,
        "baroreflex": match patient.controls().baroreflex {
            Some(parameters) => BaroreflexSetting::Enabled { parameters },
            None => BaroreflexSetting::Disabled,
        },
        "respiratory": patient.controls().respiratory,
        "hemodynamics": patient.circulation().parameters(),
        "gas_exchange": patient.respiratory().parameters(),
        "initial_circulation": HemodynamicState {
            arterial_volume_l: circulation.arterial_volume_l,
            venous_volume_l: circulation.venous_volume_l,
        },
        "initial_gases": patient.respiratory().state(),
        "ecg": patient.ecg().parameters(),
        "ecg_artifacts": match patient.ecg().artifact_configuration() {
            Some((seed, parameters)) => EcgArtifactSetting::Enabled { seed: seed.0, parameters },
            None => EcgArtifactSetting::Disabled,
        },
        "default_ecg_artifact_parameters": EcgArtifactParameters::default(),
        "variability": match patient.variability_configuration() {
            Some((seed, parameters)) => VariabilitySetting::Enabled { seed: seed.0, parameters },
            None => VariabilitySetting::Disabled,
        },
        "default_variability_parameters": PatientVariabilityParameters::default(),
        "breath_resolved_ventilation": patient.respiratory().breath_resolved_ventilation(),
        "elapsed_ms": patient.output().elapsed.as_millis(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physiology::{cardiac::EcgModelParameters, scenarios};

    fn configured_scenario(patient: &Patient) -> Scenario {
        let mut pacing = Rhythm::NormalSinus.parameters();
        pacing.sa_rate_bpm = 95.0;
        pacing.av_delay_ms = 170.0;
        let mut respiratory = patient.controls().respiratory;
        respiratory.frequency_bpm = 18.0;
        respiratory.tidal_volume_l = 0.6;
        respiratory.dead_space_l = 0.2;
        respiratory.inspired_o2_fraction = 0.3;
        respiratory.inspired_co2_fraction = 0.01;
        respiratory.oxygen_consumption_mmol_min = 9.0;
        respiratory.co2_production_mmol_min = 7.0;
        let mut hemodynamics = patient.circulation().parameters();
        hemodynamics.systemic_resistance_mmhg_min_l = 20.0;
        hemodynamics.stroke_volume_l = 0.06;
        let mut gas = patient.respiratory().parameters();
        gas.blood_volume_l = 4.5;
        gas.hemoglobin_mmol_l = 1.9;
        gas.exchange_efficiency = 0.8;
        let mut tissue = patient.ecg().parameters().strands[4];
        tissue.conduction_velocity_m_s = 0.6;
        tissue.resting_potential_gradient_mv = 5.0;
        tissue.action_potential_amplitude_gradient_mv = -20.0;
        Scenario {
            explanation: "Custom inputs across all available model domains".into(),
            pacing: Some(pacing.into()),
            autonomic: Some(
                CardiacControls {
                    sympathetic: 0.5,
                    parasympathetic: 0.1,
                }
                .into(),
            ),
            baroreflex: Some(BaroreflexSetting::Enabled {
                parameters: BaroreflexParameters {
                    target_pressure_mmhg: 90.0,
                    gain_per_mmhg: 0.01,
                    time_constant_s: 2.0,
                },
            }),
            respiratory: Some(respiratory.into()),
            hemodynamics: Some(hemodynamics.into()),
            gas_exchange: Some(gas.into()),
            initial_circulation: Some(
                HemodynamicState {
                    arterial_volume_l: 0.4,
                    venous_volume_l: 4.1,
                }
                .into(),
            ),
            initial_gases: Some(
                GasModelState {
                    alveolar_o2_mmhg: 100.0,
                    alveolar_co2_mmhg: 40.0,
                    blood_o2_mmol_l: 6.0,
                    blood_co2_mmol_l: 22.0,
                }
                .into(),
            ),
            ecg: Some(EcgSetting {
                torso: Some(
                    TorsoModel {
                        conductivity_s_m: 0.22,
                        ..TorsoModel::default()
                    }
                    .into(),
                ),
                strand_updates: Some(vec![StrandUpdate {
                    index: 4,
                    parameters: tissue.into(),
                }]),
                artifacts: Some(EcgArtifactSetting::Enabled {
                    seed: 11,
                    parameters: EcgArtifactParameters::mild(),
                }),
                ..EcgSetting::default()
            }),
            variability: Some(VariabilitySetting::Enabled {
                seed: 7,
                parameters: PatientVariabilityParameters::default(),
            }),
            breath_resolved_ventilation: Some(false),
            ..Scenario::default()
        }
    }

    #[test]
    fn full_control_groups_round_trip_apply_and_drive_the_patient() {
        let mut patient = scenarios::normal_sinus().unwrap();
        let before = patient.clone();
        patient.set_breath_resolved_ventilation(true);
        let proposal = configured_scenario(&patient);
        let proposal: Scenario =
            serde_json::from_str(&serde_json::to_string(&proposal).unwrap()).unwrap();
        proposal.apply(&mut patient).unwrap();
        assert_eq!(
            patient.cardiac().parameters(),
            PacingParameters {
                sa_rate_bpm: 95.0,
                av_delay_ms: 170.0,
                ..Rhythm::NormalSinus.parameters()
            }
        );
        assert_eq!(
            patient.controls().autonomic,
            CardiacControls {
                sympathetic: 0.5,
                parasympathetic: 0.1,
            }
        );
        assert_eq!(
            patient.controls().respiratory,
            RespiratoryControls {
                frequency_bpm: 18.0,
                tidal_volume_l: 0.6,
                dead_space_l: 0.2,
                inspired_o2_fraction: 0.3,
                inspired_co2_fraction: 0.01,
                oxygen_consumption_mmol_min: 9.0,
                co2_production_mmol_min: 7.0,
            }
        );
        assert_eq!(
            patient.controls().baroreflex.unwrap().target_pressure_mmhg,
            90.0
        );
        assert_eq!(
            patient.circulation().parameters(),
            HemodynamicParameters {
                systemic_resistance_mmhg_min_l: 20.0,
                stroke_volume_l: 0.06,
                ..before.circulation().parameters()
            }
        );
        assert_eq!(patient.circulation().output().arterial_volume_l, 0.4);
        assert_eq!(patient.circulation().output().venous_volume_l, 4.1);
        assert_eq!(
            patient.respiratory().parameters(),
            GasModelParameters {
                blood_volume_l: 4.5,
                hemoglobin_mmol_l: 1.9,
                exchange_efficiency: 0.8,
                ..before.respiratory().parameters()
            }
        );
        let gases = patient.respiratory().state();
        assert!((gases.alveolar_o2_mmhg - 100.0).abs() < 1e-10);
        assert_eq!(gases.blood_o2_mmol_l, 6.0);
        assert_eq!(patient.ecg().parameters().torso.conductivity_s_m, 0.22);
        assert_eq!(
            patient.ecg().parameters().strands[4].action_potential_amplitude_gradient_mv,
            -20.0
        );
        assert_eq!(
            patient.ecg().parameters().strands[3],
            EcgModelParameters::default().strands[3]
        );
        assert_eq!(
            patient.variability_configuration(),
            Some((RandomSeed(7), PatientVariabilityParameters::default()))
        );
        assert_eq!(
            patient.ecg().artifact_configuration(),
            Some((
                RandomSeed(11),
                EcgArtifactParameters::mild()
            ))
        );
        assert!(!patient.respiratory().breath_resolved_ventilation());
        for _ in 0..1_000 {
            let output = patient.try_sample().unwrap();
            assert!(output.ecg.leads_mv.iter().all(|value| value.is_finite()));
        }
        assert!(patient.output().cardiac.ventricular_activations > 0);

        Scenario {
            explanation: "Disable feedback and variability".into(),
            baroreflex: Some(BaroreflexSetting::Disabled),
            variability: Some(VariabilitySetting::Disabled),
            ..Scenario::default()
        }
        .apply(&mut patient)
        .unwrap();
        assert!(patient.controls().baroreflex.is_none());
        assert!(patient.variability().is_none());
    }

    #[test]
    fn omitted_and_unchanged_groups_preserve_running_state_and_random_history() {
        let mut patient = scenarios::normal_sinus().unwrap();
        let variability = PatientVariabilityParameters::default();
        patient
            .set_variability(RandomSeed(42), variability)
            .unwrap();
        for _ in 0..1_000 {
            patient.try_sample().unwrap();
        }
        let before = patient.clone();
        Scenario {
            explanation: "No changes needed".into(),
            ..Scenario::default()
        }
        .apply(&mut patient)
        .unwrap();
        assert_eq!(patient, before);
        Scenario {
            explanation: "Explicitly preserve the current configuration".into(),
            pacing: Some(patient.cardiac().parameters().into()),
            autonomic: Some(patient.controls().autonomic.into()),
            respiratory: Some(patient.controls().respiratory.into()),
            hemodynamics: Some(patient.circulation().parameters().into()),
            variability: Some(VariabilitySetting::Enabled {
                seed: 42,
                parameters: variability,
            }),
            ..Scenario::default()
        }
        .apply(&mut patient)
        .unwrap();
        assert_eq!(patient, before);
        let mut replay = before;
        assert_eq!(patient.try_sample().unwrap(), replay.try_sample().unwrap());
    }

    #[test]
    fn invalid_expanded_controls_leave_every_subsystem_unchanged() {
        let before = scenarios::normal_sinus().unwrap();
        let valid = configured_scenario(&before);
        let mut invalid_tissue = before.ecg().parameters().strands[4];
        invalid_tissue.action_potential_amplitude_gradient_mv = -200.0;
        for scenario in [
            Scenario {
                initial_circulation: Some(
                    HemodynamicState {
                        arterial_volume_l: 0.4,
                        venous_volume_l: 3.0,
                    }
                    .into(),
                ),
                ..valid.clone()
            },
            Scenario {
                ecg: Some(EcgSetting {
                    strand_updates: Some(vec![StrandUpdate {
                        index: 4,
                        parameters: invalid_tissue.into(),
                    }]),
                    ..EcgSetting::default()
                }),
                ..valid.clone()
            },
            Scenario {
                ecg: Some(EcgSetting {
                    strand_updates: Some(vec![StrandUpdate {
                        index: 99,
                        parameters: invalid_tissue.into(),
                    }]),
                    ..EcgSetting::default()
                }),
                ..valid.clone()
            },
            Scenario {
                respiratory_rate_bpm: Some(30.0),
                ..valid.clone()
            },
            Scenario {
                variability: Some(VariabilitySetting::Enabled {
                    seed: 7,
                    parameters: PatientVariabilityParameters {
                        respiratory_sinus_arrhythmia: 2.0,
                        ..PatientVariabilityParameters::default()
                    },
                }),
                ..valid
            },
        ] {
            let mut patient = before.clone();
            assert!(scenario.apply(&mut patient).is_err());
            assert_eq!(patient, before);
        }
        let mut invalid = serde_json::to_value(configured_scenario(&before)).unwrap();
        invalid["gas_exchange"]["unknown_control"] = serde_json::json!(1);
        assert!(serde_json::from_value::<Scenario>(invalid).is_err());
    }

    #[test]
    fn construction_only_changes_reject_running_patients_but_live_controls_work() {
        let mut patient = scenarios::normal_sinus().unwrap();
        for _ in 0..2_000 {
            if patient
                .try_sample()
                .unwrap()
                .ecg
                .leads_mv
                .iter()
                .any(|value| value.abs() > 1e-6)
            {
                break;
            }
        }
        assert!(
            patient
                .output()
                .ecg
                .leads_mv
                .iter()
                .any(|value| value.abs() > 1e-6)
        );
        let before = patient.clone();
        let mut gas = patient.respiratory().parameters();
        gas.exchange_efficiency = 0.8;
        let error = Scenario {
            explanation: "Change gas properties after startup".into(),
            gas_exchange: Some(gas.into()),
            ..Scenario::default()
        }
        .apply(&mut patient)
        .unwrap_err();
        assert!(error.to_string().contains("simulation time zero"));
        assert_eq!(patient, before);
        let mut hemodynamics = patient.circulation().parameters();
        hemodynamics.stroke_volume_l = 0.05;
        Scenario {
            explanation: "Change vascular and electrode parameters live".into(),
            hemodynamics: Some(hemodynamics.into()),
            ecg: Some(EcgSetting {
                torso: Some(
                    TorsoModel {
                        conductivity_s_m: 0.3,
                        ..TorsoModel::default()
                    }
                    .into(),
                ),
                ..EcgSetting::default()
            }),
            ..Scenario::default()
        }
        .apply(&mut patient)
        .unwrap();
        assert_eq!(patient.output().elapsed, before.output().elapsed);
        assert_eq!(
            patient.ecg().last_activations(),
            before.ecg().last_activations()
        );
        assert_eq!(patient.circulation().parameters().stroke_volume_l, 0.05);
        assert_ne!(patient.output().ecg, before.output().ecg);
    }
}
