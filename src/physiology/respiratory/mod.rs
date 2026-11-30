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
    last_input: Option<RespiratoryInput>,
}

impl Respiratory {
    #[tracing::instrument(name = "respiratory.new", skip_all, err(level = "WARN"))]
    pub fn new(parameters: RespiratoryParameters) -> Result<Self, InputError> {
        parameters.validate()?;
        let graph = RespiratoryGraph::adult();
        tracing::info!("Respiratory system initialized");
        Ok(Self {
            parameters,
            state: parameters,
            elapsed: Duration::ZERO,
            graph,
            last_input: None,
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

    /// Coupling entry point. Gas transport and breathing mechanics remain unmodeled.
    #[tracing::instrument(name = "respiratory.advance", level = "trace", skip_all, fields(elapsed_ms = self.elapsed.as_millis(), dt_us = dt.as_micros()), err(level = "WARN"))]
    pub fn advance(
        &mut self,
        dt: Duration,
        input: &RespiratoryInput,
    ) -> Result<RespiratoryOutput, InputError> {
        input.validate()?;
        crate::physiology::coupling::next_time(self.elapsed, dt)?;
        if dt.is_zero() {
            return Ok(self.output());
        }
        self.last_input = Some(*input);
        self.refresh(dt);
        Ok(self.output())
    }

    pub fn last_input(&self) -> Option<&RespiratoryInput> {
        self.last_input.as_ref()
    }

    pub fn output(&self) -> RespiratoryOutput {
        RespiratoryOutput {
            elapsed: self.elapsed,
            intrathoracic_pressure: None,
            arterial_blood_gas: None,
            monitor: self.state,
        }
    }

    /// Validate and replace configuration; outputs change on the next sample.
    #[tracing::instrument(
        name = "respiratory.simulation_parameters",
        skip_all,
        err(level = "WARN")
    )]
    pub fn simulation_parameters(
        &mut self,
        input: RespiratoryParameters,
    ) -> Result<(), InputError> {
        input.validate()?;
        self.parameters = input;
        tracing::info!("Simulation parameters updated");
        Ok(())
    }

    /// Direct parameter override, pending physiological intervention models.
    #[tracing::instrument(name = "respiratory.intervention", skip_all)]
    pub fn intervention(&mut self, input: RespiratoryParameters) -> Result<(), InputError> {
        tracing::debug!("Intervention requested");
        self.simulation_parameters(input)
    }
}
use std::time::Duration;

use super::{InputError, input::nonnegative};
pub mod graph;
pub mod interface;
pub mod model;

pub use interface::{RespiratoryInput, RespiratoryOutput};

pub use model::{
    BreathingControls, GasModelParameters, GasModelState, RespiratoryModel, RespiratoryModelOutput,
};

pub use graph::{
    Gas, GasPressures, LungLobe, LungSide, NodeId, NodeKind, RespiratoryConnection,
    RespiratoryGraph, RespiratoryNode, Transport,
};
