use std::process::Command;

fn pulse_bin() -> &'static str {
    env!("CARGO_BIN_EXE_pulse")
}

#[test]
fn help_and_version_exit_cleanly() {
    let help = Command::new(pulse_bin())
        .arg("--help")
        .output()
        .expect("run --help");
    assert!(help.status.success());
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(stdout.contains("USAGE:"));
    assert!(stdout.contains("--once"));
    assert!(stdout.contains("--benchmark"));

    let version = Command::new(pulse_bin())
        .arg("--version")
        .output()
        .expect("run --version");
    assert!(version.status.success());
    assert!(String::from_utf8_lossy(&version.stdout)
        .contains(concat!("pulse ", env!("CARGO_PKG_VERSION"))));
}

#[test]
fn once_live_and_demo_output_expected_sections() {
    let demo = Command::new(pulse_bin())
        .args(["--once", "--demo", "--sort", "mem"])
        .output()
        .expect("run --once --demo");
    assert!(demo.status.success());
    let text = String::from_utf8_lossy(&demo.stdout);
    assert!(text.contains("CPU     :"));
    assert!(text.contains("Memory  :"));
    assert!(text.contains("Disks   :"));
    assert!(text.contains("Network :"));
    assert!(text.contains("sorted by MEM"));

    let live = Command::new(pulse_bin())
        .args(["--once"])
        .output()
        .expect("run --once");
    assert!(live.status.success());
    let live_text = String::from_utf8_lossy(&live.stdout);
    assert!(live_text.contains("Windows"));
    assert!(live_text.contains("CPU     :"));
    assert!(live_text.contains("Memory  :"));
    assert!(live_text.contains("Disks   :"));
    assert!(live_text.contains("Network :"));
}

#[test]
fn benchmark_mode_reports_latency() {
    let out = Command::new(pulse_bin())
        .args(["--benchmark", "4", "--demo"])
        .output()
        .expect("run --benchmark");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("pulse benchmark (4 samples"));
    assert!(text.contains("collect latency :"));
}

#[test]
fn rejects_unknown_flags() {
    let out = Command::new(pulse_bin())
        .arg("--no-such-flag")
        .output()
        .expect("run unknown flag");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown argument"));
}
