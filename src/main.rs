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
    let prompt = if mode.as_deref() == Some("--scenario") {
        Some(args.next().ok_or("--scenario requires a quoted prompt")?)
    } else {
        None
    };
    if args.next().is_some() {
        return Err("usage: vitalsim [--check | --scenario \"prompt\" | --help]".into());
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
        Some("--scenario") => {
            let mut patient = vitalsim::physiology::scenarios::normal_sinus()?;
            patient.set_breath_resolved_ventilation(true);
            let agent = vitalsim::interpreter::OllamaAgent::new()?;
            let scenario = tokio::runtime::Runtime::new()?
                .block_on(agent.interpret(prompt.as_deref().unwrap(), &patient))?;
            scenario.apply(&mut patient)?;
            tracing::info!(explanation = %scenario.explanation, "Opening generated training scenario");
            let model = vitalsim::ui::model::MonitorModel::from_patient(patient)?;
            vitalsim::ui::run(vitalsim::ui::MonitorApp::from_model(model))?;
        }
        Some("--help") => println!(
            "VitalSim student monitor\n\nUsage: vitalsim [--check | --scenario \"prompt\" | --help]\n  --check  Initialize the normal-sinus monitor without opening a window\n  --scenario \"prompt\"  Generate a training scenario with Ollama and open the monitor"
        ),
        Some(_) => return Err("usage: vitalsim [--check | --scenario \"prompt\" | --help]".into()),
    }
    Ok(())
}
