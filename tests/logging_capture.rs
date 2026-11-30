use std::{
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

use tracing_subscriber::fmt::MakeWriter;
use vitalsim::{
    logging::{DEFAULT_FILTER, subscriber},
    physiology::{
        cardiac::{Cardiac, CardiacInput, CardiacParameters, TwelveLead},
        circulation::{Circulation, CirculationParameters},
        coupling::{AutonomicDrive, Ratio},
        respiratory::{Respiratory, RespiratoryParameters},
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
    let parameters = CardiacParameters {
        hr: 80.0,
        twelve_lead: TwelveLead::default(),
    };
    let mut cardiac = Cardiac::new(parameters).unwrap();
    cardiac.sample();
    cardiac.simulation_parameters(parameters).unwrap();
    assert!(
        cardiac
            .intervention(CardiacParameters {
                hr: -1.0,
                ..parameters
            })
            .is_err()
    );
    Respiratory::new(RespiratoryParameters {
        etco2: 35.0,
        spo2: 98.0,
        rr: 16.0,
    })
    .unwrap()
    .sample();
    Circulation::new(CirculationParameters {
        co: 5.0,
        bp: [120.0, 80.0],
    })
    .unwrap()
    .sample();
}

// Keep scoped subscriber/filter changes separate from concurrent simulation tests.
#[test]
fn module_targets_levels_filters_and_errors_follow_logging_policy() {
    let output = capture(DEFAULT_FILTER, exercise);
    for module in ["cardiac", "respiratory", "circulation"] {
        assert!(
            output.contains(&format!("vitalsim::physiology::{module}")),
            "{output}"
        );
    }
    assert!(output.contains("INFO"), "{output}");
    assert!(output.contains("WARN"), "{output}");
    assert!(
        output.contains("invalid simulation parameter: hr"),
        "{output}"
    );
    assert!(output.contains("cardiac.intervention"), "{output}");
    assert!(!output.contains("Sample refreshed"), "{output}");
    assert!(!output.contains("twelve_lead"), "{output}");

    let output = capture("off,vitalsim::physiology::respiratory=trace", exercise);
    assert!(output.contains("Sample refreshed"), "{output}");
    assert!(
        output.contains("vitalsim::physiology::respiratory"),
        "{output}"
    );
    assert!(
        !output.contains("vitalsim::physiology::cardiac"),
        "{output}"
    );
    assert!(
        !output.contains("vitalsim::physiology::circulation"),
        "{output}"
    );

    let output = capture("warn", || {
        use uom::si::ratio::ratio;
        let mut cardiac = Cardiac::new(CardiacParameters {
            hr: 80.0,
            twelve_lead: TwelveLead::default(),
        })
        .unwrap();
        let input = CardiacInput {
            autonomic_drive: Some(AutonomicDrive {
                sympathetic: Ratio::new::<ratio>(2.0),
                parasympathetic: Ratio::new::<ratio>(0.0),
            }),
            ..CardiacInput::default()
        };
        assert!(cardiac.advance(Duration::from_millis(1), &input).is_err());
    });
    assert!(
        output.contains("WARN vitalsim::physiology::cardiac:"),
        "{output}"
    );
    assert!(
        output.contains("invalid simulation parameter: sympathetic"),
        "{output}"
    );
    assert!(!output.contains("initialized"), "{output}");
    assert!(subscriber("vitalsim=not-a-level", io::sink).is_err());
}
