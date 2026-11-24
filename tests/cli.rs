#![cfg(feature = "cli")]

use std::process::Command;

fn sandvis() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sandvis"))
}

#[test]
fn help_and_version_describe_the_render_command() {
    let help = sandvis().arg("--help").output().unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("render"));
    assert!(help.stderr.is_empty());

    let command_help = sandvis().args(["render", "--help"]).output().unwrap();
    assert!(command_help.status.success());
    let help = String::from_utf8_lossy(&command_help.stdout);
    assert!(help.contains("--output"));
    assert!(help.contains("--overwrite"));
    assert!(help.contains("--no-progress-bar"));

    let version = sandvis().arg("--version").output().unwrap();
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        concat!("sandvis ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn usage_errors_exit_two_and_report_on_stderr() {
    for args in [
        &[][..],
        &["render", "score.json"],
        &["compile", "score.json"],
        &["render", "score.json", "-o", "out.mp4", "-y"],
        &["render", "score.json", "-o", "out.mp4", "--force"],
    ] {
        let result = sandvis().args(args).output().unwrap();
        assert_eq!(result.status.code(), Some(2), "{args:?}");
        assert!(result.stdout.is_empty());
        assert!(!result.stderr.is_empty());
    }
}

#[cfg(not(feature = "render"))]
#[test]
fn a_build_without_the_renderer_explains_how_to_enable_it() {
    let result = sandvis()
        .args(["render", "missing.json", "-o", "out.mp4"])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("--features render"));
}

#[cfg(feature = "render")]
#[test]
fn renders_from_stdin_and_only_replaces_existing_output_with_overwrite() {
    use std::{fs, io::Write, process::Stdio};

    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("출력 예제.mp4");
    fs::write(&output, b"existing output").unwrap();
    let valid = br#"{"measures":[{"rhythm":"1","bpm":150,"unit":"1/16"}]}"#;
    let invoke = |json: &[u8], overwrite: bool| {
        let mut command = sandvis();
        command.args(["render", "-", "-o"]).arg(&output);
        if overwrite {
            command.arg("--overwrite");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(json).unwrap();
        child.wait_with_output().unwrap()
    };

    let existing = invoke(valid, false);
    assert_eq!(existing.status.code(), Some(1));
    assert!(existing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&existing.stderr).contains("--overwrite"));
    assert_eq!(fs::read(&output).unwrap(), b"existing output");

    let invalid = invoke(b"{", true);
    assert_eq!(invalid.status.code(), Some(1));
    assert!(invalid.stdout.is_empty());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("stdin"));
    assert_eq!(fs::read(&output).unwrap(), b"existing output");

    let updated = invoke(valid, true);
    assert!(
        updated.status.success(),
        "{}",
        String::from_utf8_lossy(&updated.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&updated.stdout).trim(),
        output.display().to_string()
    );
    assert!(updated.stderr.is_empty());
    assert_eq!(&fs::read(&output).unwrap()[4..8], b"ftyp");
}

#[cfg(feature = "render")]
#[test]
fn renders_a_json_file_to_a_new_output() {
    use std::fs;

    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("입력 예제.json");
    let output = directory.path().join("out.mp4");
    fs::write(
        &input,
        br#"{"measures":[{"rhythm":"1","bpm":150,"unit":"1/16"}]}"#,
    )
    .unwrap();
    let result = sandvis()
        .arg("render")
        .arg(input)
        .arg("--output")
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(&fs::read(output).unwrap()[4..8], b"ftyp");
}
