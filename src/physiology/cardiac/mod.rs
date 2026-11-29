/// Configured cardiac outputs; dynamics are not implemented yet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardiacParameters {
    /// Heart rate in beats per minute.
    pub hr: f64,
    pub twelve_lead: TwelveLead,
}

impl CardiacParameters {
    pub(crate) fn validate(&self) -> Result<(), InputError> {
        nonnegative("hr", self.hr)?;
        self.twelve_lead.validate()
    }
}

/// Standalone cardiac interface. Outputs remain constant until reconfigured.
#[derive(Debug, Clone, PartialEq)]
pub struct Cardiac {
    parameters: CardiacParameters,
    state: CardiacParameters,
    elapsed: Duration,
    graph: ConductionGraph,
}

impl Cardiac {
    pub fn new(parameters: CardiacParameters) -> Result<Self, InputError> {
        parameters.validate()?;
        Ok(Self {
            parameters,
            state: parameters,
            elapsed: Duration::ZERO,
            graph: ConductionGraph::adult(),
        })
    }

    pub fn parameters(&self) -> CardiacParameters {
        self.parameters
    }

    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }

    pub fn graph(&self) -> &ConductionGraph {
        &self.graph
    }

    /// Refresh the latest output after advancing simulated time by 1 ms.
    pub fn sample(&mut self) -> &CardiacParameters {
        self.elapsed += Duration::from_millis(1);
        self.state = self.parameters;
        &self.state
    }

    /// Validate and replace configuration; outputs change on the next sample.
    pub fn simulation_parameters(&mut self, input: CardiacParameters) -> Result<(), InputError> {
        input.validate()?;
        self.parameters = input;
        Ok(())
    }

    /// Direct parameter override, pending physiological intervention models.
    pub fn intervention(&mut self, input: CardiacParameters) -> Result<(), InputError> {
        self.simulation_parameters(input)
    }
}
pub mod twelve_lead;

pub use twelve_lead::TwelveLead;

use std::time::Duration;

use super::{InputError, input::nonnegative};
pub mod graph;

pub use graph::{
    ConductionConnection, ConductionGraph, ConductionNode, ElectricalState, NodeId, NodeKind,
};
