//! Illustrative training setups, not clinically calibrated reference patients.
use super::{
    InputError, Patient, PatientControls, PatientParameters, RespiratoryControls,
    cardiac::{CardiacControls, Rhythm},
    circulation::{HemodynamicParameters, HemodynamicState},
    respiratory::{GasModelParameters, GasModelState},
};

/// Resting adult setup intended to settle within normal teaching ranges.
/// Starts at time zero with variability disabled; callers choose preconditioning.
pub fn normal_sinus() -> Result<Patient, InputError> {
    Patient::new(
        PatientParameters {
            cardiac: Rhythm::NormalSinus.parameters(),
            circulation: HemodynamicParameters {
                arterial_compliance_l_mmhg: 0.00175,
                venous_compliance_l_mmhg: 0.2,
                arterial_unstressed_volume_l: 0.3,
                venous_unstressed_volume_l: 3.7,
                systemic_resistance_mmhg_min_l: 17.0,
                stroke_volume_l: 0.07,
            },
            circulation_initial: HemodynamicState {
                arterial_volume_l: 0.475,
                venous_volume_l: 4.525,
            },
            respiratory: GasModelParameters {
                alveolar_volume_l: 3.0,
                blood_volume_l: 5.0,
                dry_gas_pressure_mmhg: 713.0,
                hemoglobin_mmol_l: 2.3,
                oxygen_p50_mmhg: 26.8,
                oxygen_hill_coefficient: 2.7,
                co2_capacity_mmol_l_mmhg: 0.5,
                exchange_efficiency: 0.98,
            },
            respiratory_initial: GasModelState {
                alveolar_o2_mmhg: 103.7,
                alveolar_co2_mmhg: 36.8,
                blood_o2_mmol_l: 7.0,
                blood_co2_mmol_l: 20.1,
            },
        },
        PatientControls {
            autonomic: CardiacControls {
                sympathetic: 0.3,
                parasympathetic: 0.3,
            },
            baroreflex: None,
            respiratory: RespiratoryControls {
                frequency_bpm: 12.0,
                tidal_volume_l: 0.5,
                dead_space_l: 0.15,
                inspired_o2_fraction: 0.21,
                inspired_co2_fraction: 0.0,
                oxygen_consumption_mmol_min: 10.0,
                co2_production_mmol_min: 8.0,
            },
        },
    )
}
