fn main() -> Result<(), Box<dyn std::error::Error>> {
    vitalsim::logging::init()
        .inspect_err(|error| {
            eprintln!(
                "[{}] Logging initialization failed: {error}",
                module_path!()
            );
        })
        .map_err(|error| -> Box<dyn std::error::Error> { error })?;
    let mut args = std::env::args().skip(1);
    let mode = args.next();
    if args.next().is_some() {
        return Err("usage: vitalsim [--check | --help]".into());
    }
    match mode.as_deref() {
        None => {
            tracing::info!("Starting student monitor with the normal-sinus scenario");
            vitalsim::ui::run(vitalsim::ui::MonitorApp::new()?)?;
        }
        Some("--check") => {
            let monitor = vitalsim::ui::model::MonitorModel::resting_demo()?;
            tracing::info!(vitals = ?monitor.vitals(), "Headless monitor initialization complete");
        }
        Some("--help") => println!(
            "VitalSim student monitor\n\nUsage: vitalsim [--check | --help]\n  --check  Initialize the normal-sinus monitor without opening a window"
        ),
        Some(_) => return Err("usage: vitalsim [--check | --help]".into()),
    }
    Ok(())
}
