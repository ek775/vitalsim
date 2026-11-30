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
    last_input: Option<CardiacInput>,
}

impl Cardiac {
    #[tracing::instrument(name = "cardiac.new", skip_all, err(level = "WARN"))]
    pub fn new(parameters: CardiacParameters) -> Result<Self, InputError> {
        parameters.validate()?;
        let graph = ConductionGraph::adult();
        tracing::info!("Cardiac system initialized");
        Ok(Self {
            parameters,
            state: parameters,
            elapsed: Duration::ZERO,
            graph,
            last_input: None,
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
        self.last_input = None;
        self.refresh(Duration::from_millis(1));
        &self.state
    }

    fn refresh(&mut self, dt: Duration) {
        self.elapsed += dt;
        self.state = self.parameters;
        tracing::trace!(
            elapsed_ms = self.elapsed.as_millis(),
            dt_us = dt.as_micros(),
            "Sample refreshed"
        );
    }

    /// Coupling entry point. Inputs are retained but equations are not implemented.
    #[tracing::instrument(name = "cardiac.advance", level = "trace", skip_all, fields(elapsed_ms = self.elapsed.as_millis(), dt_us = dt.as_micros()), err(level = "WARN"))]
    pub fn advance(
        &mut self,
        dt: Duration,
        input: &CardiacInput,
    ) -> Result<CardiacOutput, InputError> {
        input.validate()?;
        crate::physiology::coupling::next_time(self.elapsed, dt)?;
        if dt.is_zero() {
            return Ok(self.output());
        }
        self.last_input = Some(*input);
        self.refresh(dt);
        Ok(self.output())
    }

    pub fn last_input(&self) -> Option<&CardiacInput> {
        self.last_input.as_ref()
    }

    pub fn output(&self) -> CardiacOutput {
        CardiacOutput {
            elapsed: self.elapsed,
            heart_rate: Frequency::new::<hertz>(self.state.hr / 60.0),
            ventricular_activation: None,
            contractility: None,
            monitor: self.state,
        }
    }

    /// Validate and replace configuration; outputs change on the next sample.
    #[tracing::instrument(name = "cardiac.simulation_parameters", skip_all, err(level = "WARN"))]
    pub fn simulation_parameters(&mut self, input: CardiacParameters) -> Result<(), InputError> {
        input.validate()?;
        self.parameters = input;
        tracing::info!("Simulation parameters updated");
        Ok(())
    }

    /// Direct parameter override, pending physiological intervention models.
    #[tracing::instrument(name = "cardiac.intervention", skip_all)]
    pub fn intervention(&mut self, input: CardiacParameters) -> Result<(), InputError> {
        tracing::debug!("Intervention requested");
        self.simulation_parameters(input)
    }
}
pub mod twelve_lead;

pub use twelve_lead::TwelveLead;

use std::time::Duration;

use super::{InputError, input::nonnegative};
pub mod graph;
pub mod interface;
pub mod model;

use crate::physiology::coupling::Frequency;
pub use interface::{CardiacInput, CardiacOutput, VentricularActivation};
pub use model::{
    CardiacControls, CardiacModel, CardiacModelOutput, PacingParameters, Rhythm, RhythmParseError,
    VentricularSource,
};
use uom::si::frequency::hertz;

pub use graph::{
    ConductionConnection, ConductionGraph, ConductionNode, ElectricalState, NodeId, NodeKind,
};
