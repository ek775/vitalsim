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

/// Circulatory system owning the anatomical graph and its latest flow allocation.
/// Monitor outputs remain configured constants until pressure dynamics exist.
#[derive(Debug, Clone, PartialEq)]
pub struct Circulation {
    parameters: CirculationParameters,
    state: CirculationParameters,
    elapsed: Duration,
    graph: CirculatoryGraph,
}

impl Circulation {
    pub fn new(parameters: CirculationParameters) -> Result<Self, InputError> {
        parameters.validate()?;
        let mut graph = CirculatoryGraph::adult();
        graph.refresh(parameters.co);
        Ok(Self {
            parameters,
            state: parameters,
            elapsed: Duration::ZERO,
            graph,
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
        self.elapsed += Duration::from_millis(1);
        self.state = self.parameters;
        self.graph.refresh(self.state.co);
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

pub use graph::{BloodConnection, BloodNode, CirculatoryGraph, NodeId, NodeKind};
