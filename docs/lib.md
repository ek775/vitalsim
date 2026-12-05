# Project dependencies and development

## Libraries

Dependencies are declared in [Cargo.toml](../Cargo.toml):

| Library | Intended role |
| --- | --- |
| `eframe` | Cross-platform egui monitor UI, with OpenGL rendering and Linux X11/Wayland support |
| `egui_plot` | Scrolling EKG and other vital-sign waveform plots |
| `tokio` | Async LLM requests, timers, and channels between application components |
| `reqwest` | JSON-over-HTTPS structured scenario requests to Ollama, using Rustls |
| `serde`, `serde_json` | Structured scenario parameters and JSON request/response handling |
| `schemars` | Generate the agent's complete JSON schema from typed patient configuration |
| `ode_solvers` | Numerical integration of physiological differential equations |
| `petgraph` | Anatomical graph validation, reachability tests, and traversal ordering |
| `uom` | Unit-safe physical quantities using double-precision SI units |
| `rand`, `rand_distr` | Random events and Gaussian variability |
| `rand_chacha` | Seeded, independent random streams for reproducible scenarios |
| `thiserror` | Typed errors for simulation and interpreter failures |
| `tracing`, `tracing-subscriber` | Diagnostics and configurable logging |

Some libraries remain foundations for future implementation. The executable
now uses `eframe` for the student monitor and the coupled physiology library;
`eframe` exposes egui through `eframe::egui`;
`egui_plot` 0.38 uses the matching egui 0.37 release.

## Development

Install Rust 1.95 or newer with Cargo (the GUI libraries require this minimum).
Native builds need a platform C/C++ toolchain and C standard-library development
headers (on Debian/Ubuntu, the `build-essential` and `libc6-dev` packages).
Reqwest's Rustls backend uses AWS-LC, which compiles native code. Errors about
missing `stdlib.h`, `sys/types.h`, or `bits/libc-header-start.h` indicate missing
or inaccessible development headers. Linux GUI execution will also need an
OpenGL-capable graphical environment.

```sh
cargo build
cargo run
cargo run -- --check
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

Tests cover rhythm event sources, circulation and gas conservation, arrest,
pressure feedback, input rejection, anatomical graph topology, live monitor
readouts/rendering, and bounded history/work queues. Next
steps include physiological validation and richer heart/lung models before
adding clinical instrument models and validated scenario updates. See the
[student monitor](ui.md) for current controls and limitations.

This project is intended for simulation and education, not clinical monitoring
or medical decision-making. No physiological accuracy has been validated.
