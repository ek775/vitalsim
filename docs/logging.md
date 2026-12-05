# Logging

[src/logging.rs](../src/logging.rs) configures the existing `tracing` and
`tracing-subscriber` dependencies. The executable calls `logging::init()` once
at startup. Library users may call it themselves or install their own tracing
subscriber; constructing a patient never installs a global subscriber.
`logging::subscriber(filter, writer)` builds the same formatter for a custom
sink or scoped dispatcher without installing it globally.

Logs go to **stderr**, leaving stdout available for application data. Each
line includes a timestamp, severity, full Rust module target (such as
`vitalsim::physiology::respiratory`), active operation spans, and structured
fields. ANSI coloring is disabled for readable redirected logs.

| Level | Convention |
| --- | --- |
| `ERROR` | Unrecoverable application failures (returned startup errors also appear on stderr) |
| `WARN` | Rejected inputs or failed operations; the error is still returned |
| `INFO` | Patient/system initialization and accepted parameter updates |
| `DEBUG` | Graph sizes and random stream/noise setup |
| `TRACE` | Per-step patient samples |

Default filtering is `warn,vitalsim=info`: normal operation does not log every
millisecond or dump the complete patient state. Operation spans correlate nested
patient/system calls. Sampling fields explicitly label simulated elapsed
milliseconds and step microseconds; the line timestamp is wall-clock time.
Patient-level errors are logged at instrumented public operation boundaries,
not repeatedly in low-level validators. Standalone model methods return errors
without necessarily emitting logs.

After validating an LLM response, the interpreter emits an `INFO` event,
`LLM scenario parameters selected`, with a `parameters` JSON field containing
the chosen controls and values. Null fields and empty parameter groups are
omitted; zero and false values are retained. Empty/all-null agent responses are
rejected before this event is emitted. This records the validated proposal
before the caller applies it, not a second application. The prompt and free-text explanation are not
included in this parameter log.

```sh
cargo run
RUST_LOG=debug cargo run
RUST_LOG='warn,vitalsim::physiology::patient=trace' cargo run
cargo run 2>vitalsim.log
```

The executable initializes a normal-sinus patient and opens the student monitor;
`cargo run -- --check` exercises patient initialization without opening a window.
Pause/resume and reset operations log accepted state changes. `RUST_LOG=off` disables logs.
Malformed or non-Unicode `RUST_LOG` values and duplicate global subscriber
initialization return errors rather than silently falling back. Filtering is
configured at startup; runtime reload, log rotation, and file persistence are
not implemented.

For new modules, use `tracing::info!`, `debug!`, etc. without overriding
`target`; tracing automatically uses the calling Rust module. Use named fields
and `#[tracing::instrument(skip_all, ...)]` operation spans rather than dumping
input structs, credentials, scenario text, or complete patient state. Keep hot
sampling events at `TRACE`. New async work should carry tracing spans into
spawned tasks so operation context remains available.
