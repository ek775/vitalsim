use std::time::Duration;

use super::RespiratoryParameters;
use crate::physiology::coupling::{BloodGasState, Frequency, Pressure, PulmonaryPerfusion};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RespiratoryInput {
    pub pulmonary_perfusion: PulmonaryPerfusion,
    pub mixed_venous_blood_gas: Option<BloodGasState>,
    pub respiratory_drive: Option<Frequency>,
}

impl RespiratoryInput {
    pub(crate) fn validate(&self) -> Result<(), crate::physiology::InputError> {
        use crate::physiology::input::nonnegative;
        nonnegative(
            "left_pulmonary_perfusion",
            self.pulmonary_perfusion.left.value,
        )?;
        nonnegative(
            "right_pulmonary_perfusion",
            self.pulmonary_perfusion.right.value,
        )?;
        if let Some(gas) = self.mixed_venous_blood_gas {
            gas.validate()?;
        }
        if let Some(drive) = self.respiratory_drive {
            nonnegative("respiratory_drive", drive.value)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RespiratoryOutput {
    pub elapsed: Duration,
    pub intrathoracic_pressure: Option<Pressure>,
    pub arterial_blood_gas: Option<BloodGasState>,
    /// Explicit legacy scaffold overrides, not gas transport state.
    pub monitor: RespiratoryParameters,
}
