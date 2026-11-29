/// Configured respiratory outputs; dynamics are not implemented yet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RespiratoryParameters {
    /// End-tidal carbon dioxide in mmHg.
    pub etco2: f64,
    /// Peripheral oxygen saturation in percent.
    pub spo2: f64,
    /// Respiratory rate in breaths per minute.
    pub rr: f64,
}

impl RespiratoryParameters {
    pub(crate) fn validate(&self) -> Result<(), InputError> {
        nonnegative("etco2", self.etco2)?;
        nonnegative("spo2", self.spo2)?;
        nonnegative("rr", self.rr)?;
        if self.spo2 > 100.0 {
            return Err(InputError { field: "spo2" });
        }
        Ok(())
    }
}

/// Standalone respiratory interface. Outputs remain constant until reconfigured.
#[derive(Debug, Clone, PartialEq)]
pub struct Respiratory {
    parameters: RespiratoryParameters,
    state: RespiratoryParameters,
    elapsed: Duration,
    graph: RespiratoryGraph,
}

impl Respiratory {
    pub fn new(parameters: RespiratoryParameters) -> Result<Self, InputError> {
        parameters.validate()?;
        Ok(Self {
            parameters,
            state: parameters,
            elapsed: Duration::ZERO,
            graph: RespiratoryGraph::adult(),
        })
    }

    pub fn parameters(&self) -> RespiratoryParameters {
        self.parameters
    }

    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }

    pub fn graph(&self) -> &RespiratoryGraph {
        &self.graph
    }

    /// Refresh the latest output after advancing simulated time by 1 ms.
    pub fn sample(&mut self) -> &RespiratoryParameters {
        self.elapsed += Duration::from_millis(1);
        self.state = self.parameters;
        &self.state
    }

    /// Validate and replace configuration; outputs change on the next sample.
    pub fn simulation_parameters(
        &mut self,
        input: RespiratoryParameters,
    ) -> Result<(), InputError> {
        input.validate()?;
        self.parameters = input;
        Ok(())
    }

    /// Direct parameter override, pending physiological intervention models.
    pub fn intervention(&mut self, input: RespiratoryParameters) -> Result<(), InputError> {
        self.simulation_parameters(input)
    }
}
use std::time::Duration;

use super::{InputError, input::nonnegative};
pub mod graph;

pub use graph::{
    Gas, GasPressures, LungLobe, LungSide, NodeId, NodeKind, RespiratoryConnection,
    RespiratoryGraph, RespiratoryNode, Transport,
};
