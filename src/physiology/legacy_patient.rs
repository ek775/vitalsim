//! Test-only historical patient scaffold, retained for standalone-interface regression tests.
use std::time::Duration;

pub use super::InputError;

use super::{
    cardiac::{Cardiac, CardiacParameters, TwelveLead},
    circulation::{Circulation, CirculationParameters},
    coupling::CardiopulmonaryState,
    respiratory::{Respiratory, RespiratoryParameters},
};

/// Explicit monitor overrides for the scaffold, not physiological model drivers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimulationParameters {
    pub respiratory: RespiratoryParameters,
    pub cardiac: CardiacParameters,
    pub circulation: CirculationParameters,
}

/// A direct system-parameter override, pending physiological intervention models.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Intervention {
    pub respiratory: Option<RespiratoryParameters>,
    pub cardiac: Option<CardiacParameters>,
    pub circulation: Option<CirculationParameters>,
}

impl SimulationParameters {
    fn validate(&self) -> Result<(), InputError> {
        self.respiratory.validate()?;
        self.cardiac.validate()?;
        self.circulation.validate()
    }
}

/// Latest patient sample. Outputs are snapshots, not accumulated waveform history.
#[derive(Debug, Clone, PartialEq)]
pub struct Patient {
    pub etco2: [f64; 1],
    pub spo2: [f64; 1],
    pub co: [f64; 1],
    pub hr: [f64; 1],
    pub bp: [f64; 2],
    pub rr: [f64; 1],
    pub twelve_lead: TwelveLead,
    pub elapsed: Duration,
    respiratory: Respiratory,
    cardiac: Cardiac,
    circulation: Circulation,
    coupling: CardiopulmonaryState,
}

impl Patient {
    pub fn coupling(&self) -> &CardiopulmonaryState {
        &self.coupling
    }
    /// Read-only graph access keeps system sampling under patient control.
    pub fn respiratory(&self) -> &Respiratory {
        &self.respiratory
    }

    pub fn cardiac(&self) -> &Cardiac {
        &self.cardiac
    }

    /// Read-only access preserves synchronization with the patient's sample clock.
    pub fn circulation(&self) -> &Circulation {
        &self.circulation
    }

    #[tracing::instrument(name = "patient.new", skip_all, err(level = "WARN"))]
    pub fn new(parameters: SimulationParameters) -> Result<Self, InputError> {
        parameters.validate()?;
        let respiratory = Respiratory::new(parameters.respiratory)?;
        let cardiac = Cardiac::new(parameters.cardiac)?;
        let circulation = Circulation::new(parameters.circulation)?;
        let coupling = CardiopulmonaryState {
            elapsed: Duration::ZERO,
            cardiac: cardiac.output(),
            circulation: circulation.output(),
            respiratory: respiratory.output(),
            autonomic_drive: None,
            respiratory_drive: None,
        };
        tracing::info!("Patient initialized");
        Ok(Self {
            etco2: [parameters.respiratory.etco2],
            spo2: [parameters.respiratory.spo2],
            co: [parameters.circulation.co],
            hr: [parameters.cardiac.hr],
            bp: parameters.circulation.bp,
            rr: [parameters.respiratory.rr],
            twelve_lead: parameters.cardiac.twelve_lead,
            elapsed: Duration::ZERO,
            respiratory,
            cardiac,
            circulation,
            coupling,
        })
    }

    /// Advance simulated time by exactly 1 ms and refresh the output arrays.
    /// The caller controls pacing; this method does not sleep or use wall time.
    pub fn sample(&mut self) -> &Self {
        self.try_sample().expect(
            "patient coupling snapshot must contain valid quantities and representable time",
        )
    }

    /// Validate the entire frozen step before mutating any system.
    pub fn try_sample(&mut self) -> Result<&Self, InputError> {
        self.advance_snapshot()?;
        Ok(self)
    }

    #[tracing::instrument(name = "patient.try_sample", level = "trace", skip_all, fields(elapsed_ms = self.coupling.elapsed.as_millis()), err(level = "WARN"))]
    fn advance_snapshot(&mut self) -> Result<(), InputError> {
        let dt = Duration::from_millis(1);
        let previous = self.coupling;
        let cardiac_input = previous.cardiac_input();
        let circulation_input = previous.circulation_input();
        let respiratory_input = previous.respiratory_input();
        cardiac_input.validate()?;
        circulation_input.validate()?;
        respiratory_input.validate()?;
        let next = super::coupling::next_time(previous.elapsed, dt)?;
        super::coupling::next_time(self.cardiac.elapsed(), dt)?;
        super::coupling::next_time(self.circulation.elapsed(), dt)?;
        super::coupling::next_time(self.respiratory.elapsed(), dt)?;
        let cardiac_output = self.cardiac.advance(dt, &cardiac_input)?;
        let circulation_output = self.circulation.advance(dt, &circulation_input)?;
        let respiratory_output = self.respiratory.advance(dt, &respiratory_input)?;
        self.elapsed = next;
        self.coupling = CardiopulmonaryState {
            elapsed: self.elapsed,
            cardiac: cardiac_output,
            circulation: circulation_output,
            respiratory: respiratory_output,
            autonomic_drive: previous.autonomic_drive,
            respiratory_drive: previous.respiratory_drive,
        };
        let respiratory = respiratory_output.monitor;
        let cardiac = cardiac_output.monitor;
        let circulation = circulation_output.monitor;
        self.etco2 = [respiratory.etco2];
        self.spo2 = [respiratory.spo2];
        self.co = [circulation.co];
        self.hr = [cardiac.hr];
        self.bp = circulation.bp;
        self.rr = [respiratory.rr];
        self.twelve_lead = cardiac.twelve_lead;
        tracing::trace!(
            elapsed_ms = self.elapsed.as_millis(),
            "Coupling snapshot published"
        );
        Ok(())
    }

    /// Replace configuration atomically; outputs change on the next sample.
    #[tracing::instrument(name = "patient.simulation_parameters", skip_all, err(level = "WARN"))]
    pub fn simulation_parameters(
        &mut self,
        parameters: SimulationParameters,
    ) -> Result<(), InputError> {
        parameters.validate()?;
        self.respiratory
            .simulation_parameters(parameters.respiratory)?;
        self.cardiac.simulation_parameters(parameters.cardiac)?;
        self.circulation
            .simulation_parameters(parameters.circulation)?;
        tracing::info!("Patient simulation parameters updated");
        Ok(())
    }

    /// Apply selected system overrides atomically, retaining untouched systems.
    #[tracing::instrument(name = "patient.intervention", skip_all, fields(cardiac = input.cardiac.is_some(), circulation = input.circulation.is_some(), respiratory = input.respiratory.is_some()))]
    pub fn intervention(&mut self, input: Intervention) -> Result<(), InputError> {
        tracing::debug!("Intervention requested");
        self.simulation_parameters(SimulationParameters {
            respiratory: input.respiratory.unwrap_or(self.respiratory.parameters()),
            cardiac: input.cardiac.unwrap_or(self.cardiac.parameters()),
            circulation: input.circulation.unwrap_or(self.circulation.parameters()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parameters() -> SimulationParameters {
        SimulationParameters {
            respiratory: RespiratoryParameters {
                etco2: 35.0,
                spo2: 98.0,
                rr: 16.0,
            },
            cardiac: CardiacParameters {
                hr: 80.0,
                twelve_lead: TwelveLead {
                    i: 0.0,
                    ii: 0.1,
                    iii: -0.1,
                    avr: 0.2,
                    avl: -0.2,
                    avf: 0.3,
                    v1: 0.4,
                    v2: 0.5,
                    v3: 0.6,
                    v4: 0.7,
                    v5: 0.8,
                    v6: 0.9,
                },
            },
            circulation: CirculationParameters {
                co: 5.0,
                bp: [120.0, 80.0],
            },
        }
    }

    #[test]
    fn sampling_refreshes_all_arrays_at_one_millisecond_resolution() {
        let input = parameters();
        let mut patient = Patient::new(input).unwrap();
        assert_eq!(patient.elapsed, Duration::ZERO);
        for millisecond in 1..=1000 {
            let sample = patient.sample();
            assert_eq!(sample.elapsed, Duration::from_millis(millisecond));
            assert_eq!(sample.etco2, [35.0]);
            assert_eq!(sample.spo2, [98.0]);
            assert_eq!(sample.co, [5.0]);
            assert_eq!(sample.hr, [80.0]);
            assert_eq!(sample.bp, [120.0, 80.0]);
            assert_eq!(sample.rr, [16.0]);
            assert_eq!(sample.twelve_lead, input.cardiac.twelve_lead);
        }
        assert_eq!(patient.cardiac.elapsed(), patient.elapsed);
        assert_eq!(patient.circulation.elapsed(), patient.elapsed);
        assert_eq!(patient.respiratory.elapsed(), patient.elapsed);
        let graph = patient.circulation().graph();
        let pump = graph.find("left ventricle").unwrap();
        assert_eq!(graph.node(pump).unwrap().flow_l_min, patient.co[0]);
    }

    #[test]
    fn configuration_is_applied_on_next_sample_without_resetting_time() {
        let mut patient = Patient::new(parameters()).unwrap();
        patient.sample();
        let mut updated = parameters();
        updated.respiratory.etco2 = 45.0;
        updated.respiratory.spo2 = 92.0;
        updated.respiratory.rr = 24.0;
        updated.cardiac.hr = 100.0;
        updated.cardiac.twelve_lead.v2 = 0.5;
        updated.circulation.co = 4.0;
        updated.circulation.bp = [100.0, 60.0];
        patient.simulation_parameters(updated).unwrap();
        assert_eq!(patient.hr, [80.0]);
        let sample = patient.sample();
        assert_eq!(sample.elapsed, Duration::from_millis(2));
        assert_eq!(sample.etco2, [45.0]);
        assert_eq!(sample.spo2, [92.0]);
        assert_eq!(sample.rr, [24.0]);
        assert_eq!(sample.hr, [100.0]);
        assert_eq!(sample.twelve_lead, updated.cardiac.twelve_lead);
        assert_eq!(sample.co, [4.0]);
        assert_eq!(sample.bp, [100.0, 60.0]);
    }

    #[test]
    fn interventions_preserve_untouched_systems_and_reject_invalid_input_atomically() {
        let mut patient = Patient::new(parameters()).unwrap();
        let respiratory = RespiratoryParameters {
            spo2: 100.0,
            ..parameters().respiratory
        };
        patient
            .intervention(Intervention {
                respiratory: Some(respiratory),
                ..Intervention::default()
            })
            .unwrap();
        assert_eq!(patient.sample().spo2, [100.0]);
        assert_eq!(patient.hr, [80.0]);
        assert_eq!(patient.bp, [120.0, 80.0]);
        let before = patient.clone();
        assert!(
            patient
                .intervention(Intervention {
                    respiratory: Some(parameters().respiratory),
                    cardiac: Some(CardiacParameters {
                        hr: f64::NAN,
                        ..parameters().cardiac
                    }),
                    ..Intervention::default()
                })
                .is_err()
        );
        assert_eq!(patient, before);
        patient.intervention(Intervention::default()).unwrap();
        assert_eq!(patient, before);
    }

    #[test]
    fn rejects_invalid_parameters_without_mutating_patient() {
        let mut patient = Patient::new(parameters()).unwrap();
        let before = patient.clone();
        let mut invalid_inputs = Vec::new();
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, 101.0] {
            let mut input = parameters();
            input.respiratory.spo2 = value;
            invalid_inputs.push(input);
        }
        let mut input = parameters();
        input.circulation.bp = [60.0, 80.0];
        invalid_inputs.push(input);
        let mut input = parameters();
        input.cardiac.twelve_lead.v6 = f64::NAN;
        invalid_inputs.push(input);
        for input in invalid_inputs {
            assert!(Patient::new(input).is_err());
            assert!(patient.simulation_parameters(input).is_err());
            assert_eq!(patient, before);
        }
    }

    #[test]
    fn standalone_system_interfaces_apply_updates_and_interventions() {
        let input = parameters();
        let mut cardiac = Cardiac::new(input.cardiac).unwrap();
        let mut circulation = Circulation::new(input.circulation).unwrap();
        let mut respiratory = Respiratory::new(input.respiratory).unwrap();
        let cardiac_graph = cardiac.graph().clone();
        let respiratory_graph = respiratory.graph().clone();
        assert_eq!(cardiac.elapsed(), Duration::ZERO);
        assert_eq!(circulation.elapsed(), Duration::ZERO);
        assert_eq!(respiratory.elapsed(), Duration::ZERO);
        assert_eq!(*cardiac.sample(), input.cardiac);
        assert_eq!(*circulation.sample(), input.circulation);
        assert_eq!(*respiratory.sample(), input.respiratory);

        let cardiac_input = CardiacParameters {
            hr: 100.0,
            twelve_lead: TwelveLead {
                ii: -0.5,
                ..input.cardiac.twelve_lead
            },
        };
        let circulation_input = CirculationParameters {
            co: 4.0,
            bp: [100.0, 60.0],
        };
        let respiratory_input = RespiratoryParameters {
            etco2: 40.0,
            spo2: 95.0,
            rr: 20.0,
        };
        cardiac.simulation_parameters(cardiac_input).unwrap();
        circulation
            .simulation_parameters(circulation_input)
            .unwrap();
        respiratory
            .simulation_parameters(respiratory_input)
            .unwrap();
        assert_eq!(*cardiac.sample(), cardiac_input);
        assert_eq!(*circulation.sample(), circulation_input);
        assert_eq!(*respiratory.sample(), respiratory_input);
        cardiac.intervention(input.cardiac).unwrap();
        circulation.intervention(input.circulation).unwrap();
        respiratory.intervention(input.respiratory).unwrap();
        assert_eq!(cardiac.parameters(), input.cardiac);
        assert_eq!(circulation.parameters(), input.circulation);
        assert_eq!(respiratory.parameters(), input.respiratory);
        assert_eq!(*cardiac.sample(), input.cardiac);
        assert_eq!(*circulation.sample(), input.circulation);
        assert_eq!(*respiratory.sample(), input.respiratory);
        assert_eq!(cardiac.elapsed(), Duration::from_millis(3));
        assert_eq!(circulation.elapsed(), Duration::from_millis(3));
        assert_eq!(respiratory.elapsed(), Duration::from_millis(3));
        assert_eq!(cardiac.graph(), &cardiac_graph);
        assert_eq!(respiratory.graph(), &respiratory_graph);
    }

    #[test]
    fn standalone_systems_reject_invalid_updates_without_mutation() {
        let input = parameters();
        let mut cardiac = Cardiac::new(input.cardiac).unwrap();
        let mut circulation = Circulation::new(input.circulation).unwrap();
        let mut respiratory = Respiratory::new(input.respiratory).unwrap();
        let cardiac_before = cardiac.clone();
        let circulation_before = circulation.clone();
        let respiratory_before = respiratory.clone();
        let bad_cardiac = CardiacParameters {
            hr: -1.0,
            ..input.cardiac
        };
        let bad_circulation = CirculationParameters {
            co: f64::INFINITY,
            ..input.circulation
        };
        let bad_respiratory = RespiratoryParameters {
            spo2: 101.0,
            ..input.respiratory
        };
        assert!(Cardiac::new(bad_cardiac).is_err());
        assert!(Circulation::new(bad_circulation).is_err());
        assert!(Respiratory::new(bad_respiratory).is_err());
        assert!(cardiac.simulation_parameters(bad_cardiac).is_err());
        assert!(circulation.simulation_parameters(bad_circulation).is_err());
        assert!(respiratory.simulation_parameters(bad_respiratory).is_err());
        assert!(cardiac.intervention(bad_cardiac).is_err());
        assert!(circulation.intervention(bad_circulation).is_err());
        assert!(respiratory.intervention(bad_respiratory).is_err());
        assert_eq!(cardiac, cardiac_before);
        assert_eq!(circulation, circulation_before);
        assert_eq!(respiratory, respiratory_before);
    }

    #[test]
    fn patient_exposes_system_graphs_without_fabricating_transport_or_activation() {
        let mut patient = Patient::new(parameters()).unwrap();
        let respiratory_graph = patient.respiratory().graph().clone();
        let cardiac_graph = patient.cardiac().graph().clone();
        assert!(respiratory_graph.find("right middle alveoli").is_some());
        assert!(cardiac_graph.find("sinoatrial node").is_some());
        patient.sample();
        let mut input = parameters();
        input.respiratory.rr = 0.0;
        input.cardiac.hr = 0.0;
        patient.simulation_parameters(input).unwrap();
        patient.sample();
        assert_eq!(patient.rr, [0.0]);
        assert_eq!(patient.hr, [0.0]);
        assert_eq!(patient.respiratory().graph(), &respiratory_graph);
        assert_eq!(patient.cardiac().graph(), &cardiac_graph);
        assert_eq!(patient.respiratory().elapsed(), patient.elapsed);
        assert_eq!(patient.cardiac().elapsed(), patient.elapsed);
    }

    #[test]
    fn coupling_uses_previous_snapshot_and_publishes_new_outputs_atomically() {
        use uom::si::{
            frequency::hertz, pressure::millimeter_of_mercury, volume_rate::liter_per_minute,
        };
        let mut patient = Patient::new(parameters()).unwrap();
        let initial = *patient.coupling();
        assert_eq!(initial.elapsed, Duration::ZERO);
        assert_eq!(initial.cardiac.heart_rate.get::<hertz>(), 80.0 / 60.0);
        let perfusion = initial.circulation.pulmonary_perfusion;
        assert!(
            (perfusion.left.get::<liter_per_minute>() + perfusion.right.get::<liter_per_minute>()
                - 5.0)
                .abs()
                < 1e-12
        );
        let mut updated = parameters();
        updated.cardiac.hr = 100.0;
        updated.circulation.co = 4.0;
        updated.circulation.bp = [100.0, 60.0];
        patient.simulation_parameters(updated).unwrap();
        assert_eq!(*patient.coupling(), initial);
        patient.try_sample().unwrap();
        assert_eq!(patient.cardiac.last_input(), Some(&initial.cardiac_input()));
        assert_eq!(
            patient.circulation.last_input(),
            Some(&initial.circulation_input())
        );
        assert_eq!(
            patient.respiratory.last_input(),
            Some(&initial.respiratory_input())
        );
        let next = *patient.coupling();
        assert_eq!(next.elapsed, Duration::from_millis(1));
        assert_eq!(next.cardiac.elapsed, next.elapsed);
        assert_eq!(next.circulation.elapsed, next.elapsed);
        assert_eq!(next.respiratory.elapsed, next.elapsed);
        assert_eq!(next.cardiac.heart_rate.get::<hertz>(), 100.0 / 60.0);
        assert!(
            (next
                .circulation
                .systolic_pressure
                .get::<millimeter_of_mercury>()
                - 100.0)
                .abs()
                < 1e-12
        );
        assert!(next.circulation.loading.is_none());
        assert!(next.respiratory.arterial_blood_gas.is_none());
        patient.try_sample().unwrap();
        assert_eq!(
            patient.circulation.last_input(),
            Some(&next.circulation_input())
        );
        assert_eq!(
            patient.respiratory.last_input(),
            Some(&next.respiratory_input())
        );
    }

    #[test]
    fn frozen_step_is_independent_of_module_execution_order() {
        let patient = Patient::new(parameters()).unwrap();
        let previous = *patient.coupling();
        let dt = Duration::from_millis(1);
        let mut a = patient.clone();
        let mut b = patient.clone();
        let ca = a.cardiac.advance(dt, &previous.cardiac_input()).unwrap();
        let va = a
            .circulation
            .advance(dt, &previous.circulation_input())
            .unwrap();
        let ra = a
            .respiratory
            .advance(dt, &previous.respiratory_input())
            .unwrap();
        let rb = b
            .respiratory
            .advance(dt, &previous.respiratory_input())
            .unwrap();
        let vb = b
            .circulation
            .advance(dt, &previous.circulation_input())
            .unwrap();
        let cb = b.cardiac.advance(dt, &previous.cardiac_input()).unwrap();
        assert_eq!(ca, cb);
        assert_eq!(va, vb);
        assert_eq!(ra, rb);
        assert_eq!(a, b);
    }

    #[test]
    fn invalid_coupling_input_and_zero_steps_do_not_mutate_systems() {
        use super::super::coupling::{AutonomicDrive, Frequency, Ratio, VolumeRate};
        use uom::si::{frequency::hertz, ratio::ratio, volume_rate::liter_per_minute};
        let mut patient = Patient::new(parameters()).unwrap();
        let previous = *patient.coupling();
        let before = patient.clone();
        let mut cardiac_input = previous.cardiac_input();
        cardiac_input.autonomic_drive = Some(AutonomicDrive {
            sympathetic: Ratio::new::<ratio>(2.0),
            parasympathetic: Ratio::new::<ratio>(0.0),
        });
        let mut circulation_input = previous.circulation_input();
        circulation_input.heart_rate = Frequency::new::<hertz>(f64::NAN);
        let mut respiratory_input = previous.respiratory_input();
        respiratory_input.pulmonary_perfusion.left = VolumeRate::new::<liter_per_minute>(-1.0);
        let dt = Duration::from_millis(1);
        assert!(patient.cardiac.advance(dt, &cardiac_input).is_err());
        assert!(patient.circulation.advance(dt, &circulation_input).is_err());
        assert!(patient.respiratory.advance(dt, &respiratory_input).is_err());
        assert_eq!(patient, before);
        patient
            .cardiac
            .advance(Duration::ZERO, &previous.cardiac_input())
            .unwrap();
        patient
            .circulation
            .advance(Duration::ZERO, &previous.circulation_input())
            .unwrap();
        patient
            .respiratory
            .advance(Duration::ZERO, &previous.respiratory_input())
            .unwrap();
        assert_eq!(patient, before);
        patient
            .cardiac
            .advance(Duration::MAX, &previous.cardiac_input())
            .unwrap();
        let overflow_before = patient.clone();
        assert!(patient.try_sample().is_err());
        assert_eq!(patient, overflow_before);
    }

    #[test]
    fn coupling_carries_blood_content_loading_and_breathing_pressure_without_substituting_monitor_values()
     {
        use super::super::coupling::{
            AutonomicDrive, BloodGasState, Frequency, MolarConcentration, Pressure, Ratio,
            VentricularLoading, Volume,
        };
        use uom::si::{
            frequency::hertz, molar_concentration::mole_per_cubic_meter,
            pressure::millimeter_of_mercury, ratio::ratio, volume::milliliter,
        };
        let mut snapshot = *Patient::new(parameters()).unwrap().coupling();
        let gas = BloodGasState {
            oxygen_content: MolarConcentration::new::<mole_per_cubic_meter>(8.0),
            carbon_dioxide_content: MolarConcentration::new::<mole_per_cubic_meter>(20.0),
            oxygen_partial_pressure: Pressure::new::<millimeter_of_mercury>(90.0),
            carbon_dioxide_partial_pressure: Pressure::new::<millimeter_of_mercury>(40.0),
            hemoglobin_concentration: MolarConcentration::new::<mole_per_cubic_meter>(2.0),
            oxygen_saturation: Ratio::new::<ratio>(0.97),
        };
        let loading = VentricularLoading {
            left_end_diastolic_volume: Volume::new::<milliliter>(120.0),
            right_end_diastolic_volume: Volume::new::<milliliter>(120.0),
            left_transmural_filling_pressure: Pressure::new::<millimeter_of_mercury>(8.0),
            right_transmural_filling_pressure: Pressure::new::<millimeter_of_mercury>(4.0),
            systemic_afterload: Pressure::new::<millimeter_of_mercury>(90.0),
            pulmonary_afterload: Pressure::new::<millimeter_of_mercury>(15.0),
        };
        snapshot.circulation.loading = Some(loading);
        snapshot.circulation.mixed_venous_blood_gas = Some(gas);
        snapshot.respiratory.arterial_blood_gas = Some(gas);
        snapshot.respiratory.intrathoracic_pressure =
            Some(Pressure::new::<millimeter_of_mercury>(-5.0));
        snapshot.autonomic_drive = Some(AutonomicDrive {
            sympathetic: Ratio::new::<ratio>(0.3),
            parasympathetic: Ratio::new::<ratio>(0.2),
        });
        snapshot.respiratory_drive = Some(Frequency::new::<hertz>(0.3));
        let cardiac_input = snapshot.cardiac_input();
        let circulation_input = snapshot.circulation_input();
        let respiratory_input = snapshot.respiratory_input();
        cardiac_input.validate().unwrap();
        circulation_input.validate().unwrap();
        respiratory_input.validate().unwrap();
        assert_eq!(cardiac_input.loading, Some(loading));
        assert_eq!(cardiac_input.arterial_blood_gas, Some(gas));
        assert_eq!(
            circulation_input.intrathoracic_pressure,
            snapshot.respiratory.intrathoracic_pressure
        );
        assert_eq!(circulation_input.arterial_blood_gas, Some(gas));
        assert_eq!(respiratory_input.mixed_venous_blood_gas, Some(gas));
        assert_eq!(
            respiratory_input.respiratory_drive,
            snapshot.respiratory_drive
        );
        let mut invalid = cardiac_input;
        invalid.arterial_blood_gas = Some(BloodGasState {
            oxygen_saturation: Ratio::new::<ratio>(1.1),
            ..gas
        });
        assert!(invalid.validate().is_err());
    }
}
