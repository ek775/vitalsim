use std::time::Duration;

use super::CirculationParameters;
use crate::physiology::{
    cardiac::interface::VentricularActivation,
    coupling::{
        BloodGasState, Frequency, Pressure, PulmonaryPerfusion, Ratio, VentricularLoading, Volume,
        VolumeRate,
    },
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CirculationInput {
    pub heart_rate: Frequency,
    pub ventricular_activation: Option<VentricularActivation>,
    pub contractility: Option<Ratio>,
    pub intrathoracic_pressure: Option<Pressure>,
    pub arterial_blood_gas: Option<BloodGasState>,
}

impl CirculationInput {
    pub(crate) fn validate(&self) -> Result<(), crate::physiology::InputError> {
        use crate::physiology::{coupling::finite, input::nonnegative};
        nonnegative("heart_rate", self.heart_rate.value)?;
        if let Some(contractility) = self.contractility {
            nonnegative("contractility", contractility.value)?;
        }
        if let Some(pressure) = self.intrathoracic_pressure {
            finite("intrathoracic_pressure", pressure.value)?;
        }
        if let Some(gas) = self.arterial_blood_gas {
            gas.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CirculationOutput {
    pub elapsed: Duration,
    pub cardiac_output: VolumeRate,
    pub systolic_pressure: Pressure,
    pub diastolic_pressure: Pressure,
    pub stroke_volume: Option<Volume>,
    pub loading: Option<VentricularLoading>,
    pub pulmonary_perfusion: PulmonaryPerfusion,
    pub coronary_flow: VolumeRate,
    pub mixed_venous_blood_gas: Option<BloodGasState>,
    /// Explicit legacy scaffold overrides, not pressure-model drivers.
    pub monitor: CirculationParameters,
}
