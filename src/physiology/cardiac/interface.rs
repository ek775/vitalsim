use std::time::Duration;

use super::CardiacParameters;
use crate::physiology::coupling::{
    AutonomicDrive, BloodGasState, Frequency, Ratio, VentricularLoading, VolumeRate,
};

/// Activation events during this step, not cumulative beat counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VentricularActivation {
    pub left: bool,
    pub right: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CardiacInput {
    pub autonomic_drive: Option<AutonomicDrive>,
    pub loading: Option<VentricularLoading>,
    pub arterial_blood_gas: Option<BloodGasState>,
    pub coronary_flow: Option<VolumeRate>,
}

impl CardiacInput {
    pub(crate) fn validate(&self) -> Result<(), crate::physiology::InputError> {
        use crate::physiology::{coupling::fraction, input::nonnegative};
        if let Some(drive) = self.autonomic_drive {
            fraction("sympathetic", drive.sympathetic.value)?;
            fraction("parasympathetic", drive.parasympathetic.value)?;
        }
        if let Some(loading) = self.loading {
            loading.validate()?;
        }
        if let Some(gas) = self.arterial_blood_gas {
            gas.validate()?;
        }
        if let Some(flow) = self.coronary_flow {
            nonnegative("coronary_flow", flow.value)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardiacOutput {
    pub elapsed: Duration,
    pub heart_rate: Frequency,
    pub ventricular_activation: Option<VentricularActivation>,
    pub contractility: Option<Ratio>,
    /// Explicit legacy scaffold overrides, not derived ECG/rhythm outputs yet.
    pub monitor: CardiacParameters,
}
