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
        super::coupling::finite(
            "bp.systolic",
            Pressure::new::<millimeter_of_mercury>(self.bp[0]).value,
        )?;
        super::coupling::finite(
            "bp.diastolic",
            Pressure::new::<millimeter_of_mercury>(self.bp[1]).value,
        )?;
        if self.bp[0] < self.bp[1] {
            return Err(InputError { field: "bp" });
        }
        Ok(())
    }
}

/// Circulatory system owning the anatomical graph and its latest flow allocation.
/// Monitor outputs remain configured constants until pressure dynamics exist.
#[derive(Debug, Clone, PartialEq)]
pub struct Circulation {
    parameters: CirculationParameters,
    state: CirculationParameters,
    elapsed: Duration,
    graph: CirculatoryGraph,
    last_input: Option<CirculationInput>,
    left_lung: NodeId,
    right_lung: NodeId,
    left_coronary: NodeId,
    right_coronary: NodeId,
}

impl Circulation {
    #[tracing::instrument(name = "circulation.new", skip_all, err(level = "WARN"))]
    pub fn new(parameters: CirculationParameters) -> Result<Self, InputError> {
        parameters.validate()?;
        let mut graph = CirculatoryGraph::adult();
        graph.refresh(parameters.co);
        let left_lung = graph
            .find("left lung")
            .expect("adult topology includes left lung");
        let right_lung = graph
            .find("right lung")
            .expect("adult topology includes right lung");
        let left_coronary = graph
            .find("left coronary artery")
            .expect("adult topology includes left coronary artery");
        let right_coronary = graph
            .find("right coronary artery")
            .expect("adult topology includes right coronary artery");
        tracing::info!("Circulatory system initialized");
        Ok(Self {
            parameters,
            state: parameters,
            elapsed: Duration::ZERO,
            graph,
            last_input: None,
            left_lung,
            right_lung,
            left_coronary,
            right_coronary,
        })
    }

    pub fn parameters(&self) -> CirculationParameters {
        self.parameters
    }

    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }

    pub fn graph(&self) -> &CirculatoryGraph {
        &self.graph
    }

    /// Refresh the latest output after advancing simulated time by 1 ms.
    pub fn sample(&mut self) -> &CirculationParameters {
        self.last_input = None;
        self.refresh(Duration::from_millis(1));
        &self.state
    }

    fn refresh(&mut self, dt: Duration) {
        self.elapsed += dt;
        self.state = self.parameters;
        self.graph.refresh(self.state.co);
        tracing::trace!(
            elapsed_ms = self.elapsed.as_millis(),
            dt_us = dt.as_micros(),
            "Sample refreshed"
        );
    }

    /// Coupling entry point. Configured CO/BP still override the future pump model.
    #[tracing::instrument(name = "circulation.advance", level = "trace", skip_all, fields(elapsed_ms = self.elapsed.as_millis(), dt_us = dt.as_micros()), err(level = "WARN"))]
    pub fn advance(
        &mut self,
        dt: Duration,
        input: &CirculationInput,
    ) -> Result<CirculationOutput, InputError> {
        input.validate()?;
        crate::physiology::coupling::next_time(self.elapsed, dt)?;
        if dt.is_zero() {
            return Ok(self.output());
        }
        self.last_input = Some(*input);
        self.refresh(dt);
        Ok(self.output())
    }

    pub fn last_input(&self) -> Option<&CirculationInput> {
        self.last_input.as_ref()
    }

    pub fn output(&self) -> CirculationOutput {
        let flow = |id| {
            VolumeRate::new::<liter_per_minute>(
                self.graph
                    .node(id)
                    .expect("boundary node belongs to immutable topology")
                    .flow_l_min,
            )
        };
        CirculationOutput {
            elapsed: self.elapsed,
            cardiac_output: VolumeRate::new::<liter_per_minute>(self.state.co),
            systolic_pressure: Pressure::new::<millimeter_of_mercury>(self.state.bp[0]),
            diastolic_pressure: Pressure::new::<millimeter_of_mercury>(self.state.bp[1]),
            stroke_volume: None,
            loading: None,
            pulmonary_perfusion: PulmonaryPerfusion {
                left: flow(self.left_lung),
                right: flow(self.right_lung),
            },
            coronary_flow: flow(self.left_coronary) + flow(self.right_coronary),
            mixed_venous_blood_gas: None,
            monitor: self.state,
        }
    }

    /// Validate and replace configuration; outputs change on the next sample.
    #[tracing::instrument(
        name = "circulation.simulation_parameters",
        skip_all,
        err(level = "WARN")
    )]
    pub fn simulation_parameters(
        &mut self,
        input: CirculationParameters,
    ) -> Result<(), InputError> {
        input.validate()?;
        self.parameters = input;
        tracing::info!("Simulation parameters updated");
        Ok(())
    }

    /// Direct parameter override, pending physiological intervention models.
    #[tracing::instrument(name = "circulation.intervention", skip_all)]
    pub fn intervention(&mut self, input: CirculationParameters) -> Result<(), InputError> {
        tracing::debug!("Intervention requested");
        self.simulation_parameters(input)
    }
}
use std::time::Duration;

use super::{InputError, input::nonnegative};
pub mod model;
pub use model::{
    CirculationModel, CirculationModelOutput, HemodynamicParameters, HemodynamicState,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_tracks_configuration_on_next_sample_without_resetting_clock() {
        let mut circulation = Circulation::new(CirculationParameters {
            co: 5.0,
            bp: [120.0, 80.0],
        })
        .unwrap();
        let pump = circulation.graph().find("left ventricle").unwrap();
        assert_eq!(circulation.graph().node(pump).unwrap().flow_l_min, 5.0);
        circulation
            .intervention(CirculationParameters {
                co: 3.0,
                bp: [90.0, 60.0],
            })
            .unwrap();
        assert_eq!(circulation.graph().node(pump).unwrap().flow_l_min, 5.0);
        assert_eq!(circulation.sample().co, 3.0);
        assert_eq!(circulation.graph().node(pump).unwrap().flow_l_min, 3.0);
        assert_eq!(circulation.elapsed(), Duration::from_millis(1));
        let before = circulation.clone();
        assert!(
            circulation
                .intervention(CirculationParameters {
                    co: -1.0,
                    bp: [90.0, 60.0]
                })
                .is_err()
        );
        assert_eq!(circulation, before);
    }
}
pub mod graph;
pub mod interface;

use crate::physiology::coupling::{Pressure, PulmonaryPerfusion, VolumeRate};
pub use interface::{CirculationInput, CirculationOutput};
use uom::si::{pressure::millimeter_of_mercury, volume_rate::liter_per_minute};

pub use graph::{BloodConnection, BloodNode, CirculatoryGraph, NodeId, NodeKind};
