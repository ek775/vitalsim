/// Configured circulatory outputs; dynamics are not implemented yet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CirculationParameters {
    /// Cardiac output in liters per minute (not carbon monoxide).
    pub co: f64,
    /// Blood pressure in mmHg, ordered [systolic, diastolic].
    pub bp: [f64; 2],
}

impl CirculationParameters {
    pub(crate) fn validate(&self) -> Result<(), InputError> {
        nonnegative("co", self.co)?;
        nonnegative("bp.systolic", self.bp[0])?;
        nonnegative("bp.diastolic", self.bp[1])?;
        if self.bp[0] < self.bp[1] {
            return Err(InputError { field: "bp" });
        }
        Ok(())
    }
}

/// Standalone circulation interface. Outputs remain constant until reconfigured.
#[derive(Debug, Clone, PartialEq)]
pub struct Circulation {
    parameters: CirculationParameters,
    state: CirculationParameters,
    elapsed: Duration,
}

impl Circulation {
    pub fn new(parameters: CirculationParameters) -> Result<Self, InputError> {
        parameters.validate()?;
        Ok(Self {
            parameters,
            state: parameters,
            elapsed: Duration::ZERO,
        })
    }

    pub fn parameters(&self) -> CirculationParameters {
        self.parameters
    }

    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// Refresh the latest output after advancing simulated time by 1 ms.
    pub fn sample(&mut self) -> &CirculationParameters {
        self.elapsed += Duration::from_millis(1);
        self.state = self.parameters;
        &self.state
    }

    /// Validate and replace configuration; outputs change on the next sample.
    pub fn simulation_parameters(
        &mut self,
        input: CirculationParameters,
    ) -> Result<(), InputError> {
        input.validate()?;
        self.parameters = input;
        Ok(())
    }

    /// Direct parameter override, pending physiological intervention models.
    pub fn intervention(&mut self, input: CirculationParameters) -> Result<(), InputError> {
        self.simulation_parameters(input)
    }
}
use std::time::Duration;

use super::{InputError, input::nonnegative};
