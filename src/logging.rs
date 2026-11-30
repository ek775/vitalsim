//! Application-owned logging setup. Library consumers may install their own subscriber.

use std::{env, error::Error, io};

use tracing::Subscriber;
use tracing_subscriber::{EnvFilter, fmt::MakeWriter};

pub const DEFAULT_FILTER: &str = "warn,vitalsim=info";

/// Build a module-qualified subscriber for a custom sink or scoped dispatcher.
/// Does not install a global subscriber or read environment variables.
pub fn subscriber<W>(
    directives: &str,
    writer: W,
) -> Result<impl Subscriber + Send + Sync, tracing_subscriber::filter::ParseError>
where
    W: for<'writer> MakeWriter<'writer> + Send + Sync + 'static,
{
    let filter = EnvFilter::builder().with_regex(false).parse(directives)?;
    Ok(tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_target(true)
        .with_level(true)
        .with_ansi(false)
        .finish())
}

/// Install timestamped, module-qualified logs on stderr.
/// Invalid RUST_LOG values and an already-installed subscriber are errors.
pub fn init() -> Result<(), Box<dyn Error + Send + Sync>> {
    let directives = match env::var("RUST_LOG") {
        Ok(value) => value,
        Err(env::VarError::NotPresent) => DEFAULT_FILTER.to_owned(),
        Err(error) => return Err(error.into()),
    };
    tracing::subscriber::set_global_default(subscriber(&directives, io::stderr)?)?;
    tracing::info!("Logging initialized");
    Ok(())
}
