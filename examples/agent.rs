//! Generate and validate a scenario without a display; stdout is the scenario JSON.
use vitalsim::{interpreter::OllamaAgent, physiology::scenarios};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    vitalsim::logging::init()?;
    let mut args = std::env::args().skip(1);
    let prompt = args
        .next()
        .ok_or("usage: cargo run --example agent -- \"scenario prompt\"")?;
    if args.next().is_some() {
        return Err("usage: cargo run --example agent -- \"scenario prompt\"".into());
    }
    let mut patient = scenarios::normal_sinus()?;
    patient.set_breath_resolved_ventilation(true);
    let scenario = OllamaAgent::new()?.interpret(&prompt, &patient).await?;
    scenario.apply(&mut patient)?;
    for _ in 0..1_000 {
        patient.try_sample()?;
    }
    println!("{}", serde_json::to_string_pretty(&scenario)?);
    Ok(())
}
