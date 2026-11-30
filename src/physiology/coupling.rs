use std::time::Duration;

pub use uom::si::f64::{Frequency, MolarConcentration, Pressure, Ratio, Volume, VolumeRate};

use super::{InputError, input::nonnegative};
use super::{
    cardiac::interface::{CardiacInput, CardiacOutput},
    circulation::interface::{CirculationInput, CirculationOutput},
    respiratory::interface::{RespiratoryInput, RespiratoryOutput},
};

pub(crate) fn finite(field: &'static str, value: f64) -> Result<(), InputError> {
    if !value.is_finite() {
        return Err(InputError { field });
    }
    Ok(())
}

pub(crate) fn fraction(field: &'static str, value: f64) -> Result<(), InputError> {
    nonnegative(field, value)?;
    if value > 1.0 {
        return Err(InputError { field });
    }
    Ok(())
}

pub(crate) fn next_time(elapsed: Duration, dt: Duration) -> Result<Duration, InputError> {
    elapsed
        .checked_add(dt)
        .ok_or(InputError { field: "elapsed" })
}

/// Blood gas content is exchanged independently of monitor saturation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BloodGasState {
    pub oxygen_content: MolarConcentration,
    pub carbon_dioxide_content: MolarConcentration,
    pub oxygen_partial_pressure: Pressure,
    pub carbon_dioxide_partial_pressure: Pressure,
    pub hemoglobin_concentration: MolarConcentration,
    pub oxygen_saturation: Ratio,
}

impl BloodGasState {
    pub(crate) fn validate(self) -> Result<(), InputError> {
        nonnegative("oxygen_content", self.oxygen_content.value)?;
        nonnegative("carbon_dioxide_content", self.carbon_dioxide_content.value)?;
        nonnegative(
            "oxygen_partial_pressure",
            self.oxygen_partial_pressure.value,
        )?;
        nonnegative(
            "carbon_dioxide_partial_pressure",
            self.carbon_dioxide_partial_pressure.value,
        )?;
        nonnegative(
            "hemoglobin_concentration",
            self.hemoglobin_concentration.value,
        )?;
        fraction("oxygen_saturation", self.oxygen_saturation.value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutonomicDrive {
    pub sympathetic: Ratio,
    pub parasympathetic: Ratio,
}

/// Side-level boundary matches the circulation graph's lumped lung beds.
/// Lobar allocation belongs to the respiratory model, not the coordinator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PulmonaryPerfusion {
    pub left: VolumeRate,
    pub right: VolumeRate,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VentricularLoading {
    pub left_end_diastolic_volume: Volume,
    pub right_end_diastolic_volume: Volume,
    pub left_transmural_filling_pressure: Pressure,
    pub right_transmural_filling_pressure: Pressure,
    pub systemic_afterload: Pressure,
    pub pulmonary_afterload: Pressure,
}

impl VentricularLoading {
    pub(crate) fn validate(self) -> Result<(), InputError> {
        nonnegative(
            "left_end_diastolic_volume",
            self.left_end_diastolic_volume.value,
        )?;
        nonnegative(
            "right_end_diastolic_volume",
            self.right_end_diastolic_volume.value,
        )?;
        finite(
            "left_transmural_filling_pressure",
            self.left_transmural_filling_pressure.value,
        )?;
        finite(
            "right_transmural_filling_pressure",
            self.right_transmural_filling_pressure.value,
        )?;
        nonnegative("systemic_afterload", self.systemic_afterload.value)?;
        nonnegative("pulmonary_afterload", self.pulmonary_afterload.value)
    }
}

/// Frozen exchanged state. None means a quantity is not modeled, not zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardiopulmonaryState {
    pub elapsed: Duration,
    pub cardiac: CardiacOutput,
    pub circulation: CirculationOutput,
    pub respiratory: RespiratoryOutput,
    /// Reserved for an explicit time-dependent baroreflex controller.
    pub autonomic_drive: Option<AutonomicDrive>,
    pub respiratory_drive: Option<Frequency>,
}

impl CardiopulmonaryState {
    pub fn cardiac_input(&self) -> CardiacInput {
        CardiacInput {
            autonomic_drive: self.autonomic_drive,
            loading: self.circulation.loading,
            arterial_blood_gas: self.respiratory.arterial_blood_gas,
            coronary_flow: Some(self.circulation.coronary_flow),
        }
    }

    pub fn circulation_input(&self) -> CirculationInput {
        CirculationInput {
            heart_rate: self.cardiac.heart_rate,
            ventricular_activation: self.cardiac.ventricular_activation,
            contractility: self.cardiac.contractility,
            intrathoracic_pressure: self.respiratory.intrathoracic_pressure,
            arterial_blood_gas: self.respiratory.arterial_blood_gas,
        }
    }

    pub fn respiratory_input(&self) -> RespiratoryInput {
        RespiratoryInput {
            pulmonary_perfusion: self.circulation.pulmonary_perfusion,
            mixed_venous_blood_gas: self.circulation.mixed_venous_blood_gas,
            respiratory_drive: self.respiratory_drive,
        }
    }
}
