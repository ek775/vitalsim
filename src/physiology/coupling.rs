use std::time::Duration;

pub use uom::si::f64::{MolarConcentration, Pressure, Ratio};

use super::{InputError, input::nonnegative};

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
