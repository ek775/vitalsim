use std::process::Command;

#[test]
fn executable_initializes_module_qualified_stderr_logging() {
    let output = Command::new(env!("CARGO_BIN_EXE_vitalsim"))
        .arg("--check")
        .env_remove("RUST_LOG")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("INFO vitalsim::logging:"), "{stderr}");
    assert!(stderr.contains("INFO vitalsim:"), "{stderr}");
    assert!(!stderr.contains('\u{1b}'), "{stderr}");
}

#[test]
fn executable_respects_filter_and_rejects_malformed_configuration() {
    let output = Command::new(env!("CARGO_BIN_EXE_vitalsim"))
        .arg("--check")
        .env("RUST_LOG", "off")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());

    let output = Command::new(env!("CARGO_BIN_EXE_vitalsim"))
        .arg("--check")
        .env("RUST_LOG", "vitalsim=not-a-level")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("[vitalsim] Logging initialization failed:"),
        "{stderr}"
    );
}
