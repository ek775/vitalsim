use std::{
    io,
    sync::{Arc, Mutex},
};

use tracing_subscriber::fmt::MakeWriter;
use vitalsim::{
    logging::{DEFAULT_FILTER, subscriber},
    physiology::{
        Patient, PatientControls, PatientParameters, RespiratoryControls,
        cardiac::{CardiacControls, Rhythm},
        circulation::{HemodynamicParameters, HemodynamicState},
        respiratory::{GasModelParameters, GasModelState},
    },
};

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl io::Write for Capture {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Capture {
    type Writer = Self;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

fn capture(directives: &str, action: impl FnOnce()) -> String {
    let capture = Capture::default();
    let logs = subscriber(directives, capture.clone()).unwrap();
    tracing::subscriber::with_default(logs, action);
    String::from_utf8(capture.0.lock().unwrap().clone()).unwrap()
}

fn exercise() {
    let parameters = PatientParameters {
        cardiac: Rhythm::NormalSinus.parameters(),
        circulation: HemodynamicParameters {
            arterial_compliance_l_mmhg: 0.015,
            venous_compliance_l_mmhg: 0.2,
            arterial_unstressed_volume_l: 0.3,
            venous_unstressed_volume_l: 2.4,
            systemic_resistance_mmhg_min_l: 18.0,
            stroke_volume_l: 0.07,
        },
        circulation_initial: HemodynamicState {
            arterial_volume_l: 1.8,
            venous_volume_l: 3.2,
        },
        respiratory: GasModelParameters {
            alveolar_volume_l: 3.0,
            blood_volume_l: 5.0,
            dry_gas_pressure_mmhg: 713.0,
            hemoglobin_mmol_l: 2.3,
            oxygen_p50_mmhg: 26.8,
            oxygen_hill_coefficient: 2.7,
            co2_capacity_mmol_l_mmhg: 0.5,
            exchange_efficiency: 0.9,
        },
        respiratory_initial: GasModelState {
            alveolar_o2_mmhg: 100.0,
            alveolar_co2_mmhg: 40.0,
            blood_o2_mmol_l: 7.0,
            blood_co2_mmol_l: 23.0,
        },
    };
    let controls = PatientControls {
        autonomic: CardiacControls {
            sympathetic: 0.3,
            parasympathetic: 0.3,
        },
        baroreflex: None,
        respiratory: RespiratoryControls {
            frequency_bpm: 12.0,
            tidal_volume_l: 0.5,
            dead_space_l: 0.15,
            inspired_o2_fraction: 0.21,
            inspired_co2_fraction: 0.0,
            oxygen_consumption_mmol_min: 10.0,
            co2_production_mmol_min: 8.0,
        },
    };
    let mut patient = Patient::new(parameters, controls).unwrap();
    patient.try_sample().unwrap();
    patient.set_rhythm(Rhythm::SinusBradycardia).unwrap();
    let mut invalid = controls;
    invalid.autonomic.sympathetic = 2.0;
    assert!(patient.set_controls(invalid).is_err());
}

#[test]
fn module_targets_levels_filters_and_errors_follow_logging_policy() {
    let output = capture(DEFAULT_FILTER, exercise);
    assert!(
        output.contains(" INFO ") && output.contains("vitalsim::physiology::patient:"),
        "{output}"
    );
    assert!(output.contains(" WARN "), "{output}");
    assert!(
        output.contains("invalid simulation parameter: sympathetic"),
        "{output}"
    );
    assert!(output.contains("patient.controls"), "{output}");
    assert!(!output.contains("Patient sample published"), "{output}");

    let output = capture("off,vitalsim::physiology::patient=trace", exercise);
    assert!(output.contains("Patient sample published"), "{output}");
    assert!(output.contains("vitalsim::physiology::patient"), "{output}");

    let output = capture("warn", exercise);
    assert!(
        output.contains(" WARN ") && output.contains("vitalsim::physiology::patient:"),
        "{output}"
    );
    assert!(!output.contains("Patient initialized"), "{output}");
    assert!(subscriber("vitalsim=not-a-level", io::sink).is_err());
}
