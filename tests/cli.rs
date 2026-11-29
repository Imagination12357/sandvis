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
    assert!(help.contains("--show-progress-bar"));
    assert!(help.contains("--show-tempo"));
    assert!(help.contains("--show-unit"));
    assert!(help.contains("--no-title"));
    assert!(help.contains("--no-tile-labels"));
    assert!(help.contains("--config"));
    assert!(help.contains("--resolution"));
    assert!(help.contains("--fps"));
    assert!(help.contains("--start"));
    assert!(help.contains("--end"));

    let version = sandvis().arg("--version").output().unwrap();
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        concat!("sandvis ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn preview_help_lists_the_timestamp_and_shared_render_options() {
    let result = sandvis().args(["preview", "--help"]).output().unwrap();
    assert!(result.status.success());
    let help = String::from_utf8_lossy(&result.stdout);
    for flag in ["--at", "--config", "--fps", "--overwrite", "--show-tempo"] {
        assert!(help.contains(flag), "{flag}");
    }
}

#[test]
fn usage_errors_exit_two_and_report_on_stderr() {
    for args in [
        &[][..],
        &["render", "score.json"],
        &["preview", "score.json"],
        &["preview", "score.json", "-o", "out.png", "--start", "0"],
        &["preview", "score.json", "-o", "out.png", "--end", "1"],
        &["render", "score.json", "-o", "out.mp4", "--at", "0"],
        &["compile", "score.json"],
        &["render", "score.json", "-o", "out.mp4", "-y"],
        &["render", "score.json", "-o", "out.mp4", "--force"],
        &["render", "score.json", "-o", "out.mp4", "--fps", "48"],
        &[
            "render",
            "score.json",
            "-o",
            "out.mp4",
            "--resolution",
            "800x600",
        ],
    ] {
        let result = sandvis().args(args).output().unwrap();
        assert_eq!(result.status.code(), Some(2), "{args:?}");
        assert!(result.stdout.is_empty());
        assert!(!result.stderr.is_empty());
    }
}

#[cfg(feature = "render")]
#[test]
#[ignore = "requires ffmpeg and ffprobe"]
fn renders_only_the_selected_frames_with_original_score_progress() {
    use std::{fs, path::Path};

    let directory = tempfile::tempdir().unwrap();
    let score = directory.path().join("score.json");
    fs::write(
        &score,
        br#"{"measures":[{"rhythm":"1","bpm":150,"unit":"1/16"},{"rhythm":"2"}]}"#,
    )
    .unwrap();
    let render = |name: &str, range: &[&str]| {
        let output = directory.path().join(format!("{name}.mp4"));
        let result = sandvis()
            .arg("render")
            .arg(&score)
            .arg("-o")
            .arg(&output)
            .args([
                "--resolution",
                "1280x720",
                "--fps",
                "30",
                "--show-progress-bar",
            ])
            .args(range)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        output
    };
    let read_frame = |path: &Path, index| {
        let filter = format!("select=eq(n\\,{index})");
        let output = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(path)
            .args([
                "-vf",
                &filter,
                "-frames:v",
                "1",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
                "-",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout.len(), 1280 * 720);
        output.stdout
    };
    let mean_delta = |actual: &[u8], expected: &[u8]| {
        actual
            .iter()
            .zip(expected)
            .map(|(&actual, &expected)| f64::from(actual.abs_diff(expected)))
            .sum::<f64>()
            / actual.len() as f64
    };

    let full = render("full", &[]);
    for (name, args, first, count) in [
        ("start", &["--start", "0.1"][..], 3, "6"),
        ("end", &["--end", "0.1"][..], 0, "3"),
        ("both", &["--start", "0.05", "--end", "0.08"][..], 1, "2"),
        ("score-end", &["--start", "0.1", "--end", "0.3"][..], 3, "6"),
    ] {
        let excerpt = render(name, args);
        let probe = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-count_frames",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=nb_read_frames",
                "-of",
                "csv=p=0",
            ])
            .arg(&excerpt)
            .output()
            .unwrap();
        assert!(probe.status.success());
        assert_eq!(
            String::from_utf8_lossy(&probe.stdout).trim(),
            count,
            "{name}"
        );

        let expected = read_frame(&full, first);
        let actual = read_frame(&excerpt, 0);
        let progress = (1280 * 644)..(1280 * 656);
        assert!(mean_delta(&actual, &expected) < 3.0, "{name}: first frame");
        assert!(
            mean_delta(&actual[progress.clone()], &expected[progress]) < 5.0,
            "{name}: progress"
        );
    }
}

#[cfg(feature = "render")]
#[test]
fn rejects_invalid_render_times_before_replacing_existing_output() {
    use std::fs;

    let directory = tempfile::tempdir().unwrap();
    let score = directory.path().join("score.json");
    let output = directory.path().join("excerpt.mp4");
    fs::write(
        &score,
        br#"{"measures":[{"rhythm":"3","bpm":150,"unit":"1/16"}]}"#,
    )
    .unwrap();
    fs::write(&output, b"original").unwrap();
    for (start, end) in [
        ("-1", "0.2"),
        ("0.2", "0.1"),
        ("0.1", "0.1"),
        ("0", "0.31"),
        ("NaN", "0.1"),
    ] {
        let result = sandvis()
            .arg("render")
            .arg(&score)
            .arg("-o")
            .arg(&output)
            .args(["--overwrite", "--start", start, "--end", end])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1), "{start}..{end}");
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8_lossy(&result.stderr).contains("invalid render range"));
        assert_eq!(fs::read(&output).unwrap(), b"original");
    }
}

#[cfg(not(feature = "render"))]
#[test]
fn a_build_without_the_renderer_explains_how_to_enable_it() {
    for (command, output) in [("render", "out.mp4"), ("preview", "out.png")] {
        let result = sandvis()
            .args([command, "missing.json", "-o", output])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8_lossy(&result.stderr).contains("--features render"));
    }
}

#[cfg(feature = "render")]
#[test]
fn preview_writes_a_png_and_only_replaces_it_after_success() {
    use std::fs;

    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("score.json");
    let output = directory.path().join("preview.PNG");
    let config = directory.path().join("render.json");
    fs::write(
        &input,
        br#"{"measures":[{"rhythm":"3","bpm":150,"unit":"1/16"}]}"#,
    )
    .unwrap();
    fs::write(&config, br#"{"resolution":"1280x720","fps":30}"#).unwrap();
    let preview = |args: &[&str]| {
        sandvis()
            .arg("preview")
            .arg(&input)
            .arg("-o")
            .arg(&output)
            .arg("--config")
            .arg(&config)
            .args(args)
            .output()
            .unwrap()
    };

    let first = preview(&[]);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(first.stderr.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&first.stdout).trim(),
        output.display().to_string()
    );
    let first_png = fs::read(&output).unwrap();
    assert_eq!(&first_png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&first_png[16..20], &1280_u32.to_be_bytes());
    assert_eq!(&first_png[20..24], &720_u32.to_be_bytes());

    let existing = preview(&["--at", "0.1"]);
    assert_eq!(existing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&existing.stderr).contains("--overwrite"));
    for seconds in ["-0.01", "NaN", "inf", "0.3"] {
        let invalid = preview(&["--overwrite", "--at", seconds]);
        assert_eq!(invalid.status.code(), Some(1));
        assert!(invalid.stdout.is_empty());
        assert!(String::from_utf8_lossy(&invalid.stderr).contains("invalid preview time"));
    }
    assert!(fs::read(&output).unwrap() == first_png);
    let next = preview(&["--overwrite", "--at", "0.1", "--resolution", "2560x1440"]);
    assert!(
        next.status.success(),
        "{}",
        String::from_utf8_lossy(&next.stderr)
    );
    let next_png = fs::read(&output).unwrap();
    assert_eq!(&next_png[16..20], &2560_u32.to_be_bytes());
    assert_eq!(&next_png[20..24], &1440_u32.to_be_bytes());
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
fn overwrite_preserves_the_input_score_and_config() {
    use std::fs;

    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("score.mp4");
    let config = directory.path().join("config.mp4");
    let subdirectory = directory.path().join("subdir");
    fs::create_dir(&subdirectory).unwrap();
    let score_json = br#"{"measures":[{"rhythm":"1","bpm":150,"unit":"1/16"}]}"#;
    fs::write(&input, score_json).unwrap();
    fs::write(&config, b"{}").unwrap();

    for (output, protected_file) in [
        (input.clone(), "input score"),
        (config.clone(), "render config"),
        (subdirectory.join("..").join("score.mp4"), "input score"),
    ] {
        for command in ["render", "preview"] {
            let result = sandvis()
                .arg(command)
                .arg(&input)
                .arg("--config")
                .arg(&config)
                .arg("--output")
                .arg(&output)
                .arg("--overwrite")
                .output()
                .unwrap();
            assert!(fs::read(&input).unwrap() == score_json, "{output:?}");
            assert_eq!(fs::read(&config).unwrap(), b"{}", "{output:?}");
            assert_eq!(result.status.code(), Some(1), "{output:?}");
            assert!(result.stdout.is_empty());
            assert!(String::from_utf8_lossy(&result.stderr).contains(protected_file));
        }
    }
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

#[cfg(feature = "render")]
#[test]
fn previews_yaml_files_and_yaml_on_stdin_with_yaml_settings() {
    use std::{fs, io::Write, process::Stdio};

    let directory = tempfile::tempdir().unwrap();
    let score = directory.path().join("score.YML");
    let config = directory.path().join("render.yaml");
    let file_preview = directory.path().join("file.png");
    let pipe_preview = directory.path().join("pipe.png");
    fs::write(
        &score,
        "measures:\n  - rhythm: '3'\n    bpm: 150\n    unit: 1/16\n",
    )
    .unwrap();
    fs::write(
        &config,
        "resolution: 1280x720\nbackground: '#2020a0'\ncanvas:\n  padding: 32\n  padding_top: 0\nislands:\n  tempo_unit:\n    show_tempo: true\n    padding_top: 8\n    height: 36\n    font_size: 20\n    text_color: '#70e090'\n",
    )
    .unwrap();
    let file = sandvis()
        .arg("preview")
        .arg(&score)
        .arg("--config")
        .arg(&config)
        .arg("-o")
        .arg(&file_preview)
        .output()
        .unwrap();
    assert!(
        file.status.success(),
        "{}",
        String::from_utf8_lossy(&file.stderr)
    );

    let preview_stdin = |input: &[u8]| {
        let mut child = sandvis()
            .args(["preview", "-"])
            .arg("--config")
            .arg(&config)
            .arg("-o")
            .arg(&pipe_preview)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    };
    let invalid_json = preview_stdin(br#"{"measures":[["3",150,"1/16"]]}"#);
    assert_eq!(invalid_json.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&invalid_json.stderr).contains("scene must be a JSON object"));
    let pipe = preview_stdin(b"{ measures: [{ rhythm: '3', bpm: 150, unit: 1/16 }] }");
    assert!(
        pipe.status.success(),
        "{}",
        String::from_utf8_lossy(&pipe.stderr)
    );

    let png = fs::read(file_preview).unwrap();
    assert_eq!(&png[16..20], &1280_u32.to_be_bytes());
    assert_eq!(&png[20..24], &720_u32.to_be_bytes());
    assert!(png == fs::read(pipe_preview).unwrap());
}

#[cfg(feature = "render")]
#[test]
fn render_config_requires_objects_at_each_options_path() {
    use std::fs;

    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("score.json");
    let config = directory.path().join("render.json");
    let output = directory.path().join("out.mp4");
    fs::write(
        &input,
        br#"{"measures":[{"rhythm":"1","bpm":150,"unit":"1/16"}]}"#,
    )
    .unwrap();

    for (json, error) in [
        ("[]", "render config must be a JSON object"),
        (r#"{"canvas":[]}"#, "canvas must be a JSON object"),
        (r#"{"islands":[]}"#, "islands must be a JSON object"),
        (
            r#"{"islands":{"title":[false]}}"#,
            "islands.title must be a JSON object",
        ),
        (
            r#"{"islands":{"tempo_unit":[false,true]}}"#,
            "islands.tempo_unit must be a JSON object",
        ),
        (
            r#"{"islands":{"progress_bar":[true]}}"#,
            "islands.progress_bar must be a JSON object",
        ),
        (
            r#"{"islands":{"sandwich":[false]}}"#,
            "islands.sandwich must be a JSON object",
        ),
        (
            r#"{"islands":{"tempo_unit":null}}"#,
            "islands.tempo_unit must be a JSON object",
        ),
        (r#"{"islands":{},"islands":{}}"#, "duplicate field"),
    ] {
        fs::write(&config, json).unwrap();
        let result = sandvis()
            .arg("render")
            .arg(&input)
            .arg("--config")
            .arg(&config)
            .arg("--output")
            .arg(&output)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1), "{json}");
        assert!(result.stdout.is_empty(), "{json}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains(error), "{json}: {stderr}");
        assert!(!output.exists(), "{json}");
    }
}

#[cfg(feature = "render")]
#[test]
#[ignore = "requires ffmpeg and ffprobe"]
fn renders_all_presets_with_config_colors_and_cli_overrides() {
    use std::fs;

    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("score.json");
    let config = directory.path().join("render.json");
    fs::write(
        &input,
        r#"{"measures":[{"rhythm":"1","bpm":150,"unit":"1/16"}]}"#,
    )
    .unwrap();
    fs::write(
        &config,
        r##"{"resolution":"1280x720","fps":24,"background":"#2020A0",
        "islands":{"sandwich":{"active_fill_color":"#20A020"}}}"##,
    )
    .unwrap();

    for (resolution, width, height) in [
        ("1280x720", 1280, 720),
        ("1920x1080", 1920, 1080),
        ("2560x1440", 2560, 1440),
        ("3840x2160", 3840, 2160),
    ] {
        for (fps, frames) in [
            ("24", "3"),
            ("25", "3"),
            ("30", "3"),
            ("50", "5"),
            ("60", "6"),
        ] {
            let output = directory.path().join(format!("{resolution}-{fps}.mp4"));
            let mut cli = sandvis();
            cli.arg("render")
                .arg(&input)
                .arg("-o")
                .arg(&output)
                .arg("--config")
                .arg(&config);
            if resolution != "1280x720" {
                cli.args(["--resolution", resolution]);
            }
            if fps != "24" {
                cli.args(["--fps", fps]);
            }
            let result = cli.output().unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            let probe = Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-count_frames",
                    "-show_streams",
                    "-of",
                    "json",
                ])
                .arg(&output)
                .output()
                .unwrap();
            assert!(probe.status.success());
            let metadata: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
            let streams = metadata["streams"].as_array().unwrap();
            assert_eq!(streams.len(), 1);
            assert_eq!(streams[0]["codec_type"], "video");
            assert_eq!(streams[0]["width"], width);
            assert_eq!(streams[0]["height"], height);
            assert_eq!(streams[0]["avg_frame_rate"], format!("{fps}/1"));
            assert_eq!(streams[0]["nb_read_frames"], frames);

            if resolution == "1280x720" && fps == "24" {
                for (crop, channel) in [("crop=2:2:2:2", 2), ("crop=2:2:100:100", 1)] {
                    let pixels = Command::new("ffmpeg")
                        .args(["-v", "error", "-i"])
                        .arg(&output)
                        .args([
                            "-vf",
                            crop,
                            "-frames:v",
                            "1",
                            "-pix_fmt",
                            "rgb24",
                            "-f",
                            "rawvideo",
                            "-",
                        ])
                        .output()
                        .unwrap();
                    assert!(pixels.status.success() && pixels.stdout.len() == 12);
                    assert!(pixels.stdout[channel] > 120);
                    assert!(
                        pixels.stdout[..3]
                            .iter()
                            .enumerate()
                            .all(|(index, &value)| index == channel || value < 75)
                    );
                }
            }
        }
    }
}
