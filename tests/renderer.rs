#![cfg(feature = "render")]

use std::{fs, path::Path, process::Command};

use sandvis::{
    RenderError, RenderOptions, RenderResolution, RgbColor, compile_score, render_preview,
    render_video,
};

const SHORT_SCORE: &str = r#"{"measures":[
    {"rhythm":"(1 (1 1));((1 1) 1)","bpm":150,"unit":"1/16","repeat":2},
    {"rhythm":"1"}
]}"#;

const DEMO_SCORE: &str = r#"{"measures":[
    {"rhythm":"((3 3 3 3) (2 3 3 3))","bpm":120,"unit":"1/8","repeat":2},
    {"rhythm":"((2 3) (2 3));((3 2) (3 2))","bpm":150},
    {"rhythm":"(1 (1 1));((1 1) 1)","unit":"1/16"}
]}"#;

#[test]
fn render_config_preserves_defaults_and_checks_colors_and_keys() {
    let options: RenderOptions = serde_json::from_str(
        r##"{
        "resolution": "1280x720",
        "fps": 24,
        "background": "#1234Ab",
        "islands": {"sandwich": {"active_fill_color": "#ABCDEF"}}
    }"##,
    )
    .unwrap();
    assert_eq!(options.resolution, RenderResolution::Hd720);
    assert_eq!(options.fps, 24);
    assert_eq!(options.background, RgbColor([0x12, 0x34, 0xab]));
    assert_eq!(
        options.islands.sandwich.active_fill_color,
        RgbColor([0xab, 0xcd, 0xef])
    );
    assert_eq!(
        options.islands.sandwich.inactive_fill_color,
        RgbColor([0x34, 0x44, 0x5a])
    );
    assert!(!options.islands.progress_bar.show);
    assert!(options.islands.title.show);
    assert_eq!(
        options.islands.title.text_color,
        RgbColor([0xf5, 0xf6, 0xf7])
    );
    assert_eq!(
        options.islands.progress_bar.fill_color,
        RgbColor([0xf2, 0xc7, 0x63])
    );
    assert_eq!(
        options.islands.progress_bar.track_color,
        RgbColor([0x34, 0x44, 0x5a])
    );

    let custom: RenderOptions =
        serde_json::from_str(r##"{"islands":{"progress_bar":{"fill_color":"#010203"}}}"##).unwrap();
    assert!(!custom.islands.progress_bar.show);
    assert_eq!(custom.islands.progress_bar.fill_color, RgbColor([1, 2, 3]));
    assert_eq!(
        custom.islands.progress_bar.track_color,
        options.islands.progress_bar.track_color
    );
    assert!(serde_json::from_str::<RenderOptions>(r##"{"background":"#12한4"}"##).is_err());
    assert!(
        serde_json::from_str::<RenderOptions>(
            r##"{"islands":{"sandwich":{"active_fll":"#ffffff"}}}"##
        )
        .is_err()
    );
    assert!(serde_json::from_str::<RenderOptions>(r#"{"overwrite":true}"#).is_err());
}

#[test]
fn render_config_accepts_nested_island_visibility() {
    for (json, title, progress_bar) in [
        (r#"{"islands":{"title":{},"progress_bar":{}}}"#, true, false),
        (
            r#"{"islands":{"title":{"show":false},"progress_bar":{"show":true}}}"#,
            false,
            true,
        ),
        (
            r#"{"islands":{"title":{},"progress_bar":{"show":false}}}"#,
            true,
            false,
        ),
    ] {
        let options: RenderOptions = serde_json::from_str(json).unwrap();
        assert_eq!(options.islands.title.show, title);
        assert_eq!(options.islands.progress_bar.show, progress_bar);
    }
    for json in [
        r#"{"islands":{"title":{"shown":true}}}"#,
        r#"{"islands":{"progress_bar":{"shown":true}}}"#,
        r##"{"islands":{"title":{"text_color":"#FFF"}}}"##,
        r#"{"islands":{"progress_bar":{"track_color":"blue"}}}"#,
    ] {
        assert!(serde_json::from_str::<RenderOptions>(json).is_err());
    }
}

#[test]
fn render_config_accepts_independent_tempo_and_unit_toggles() {
    for (json, tempo, unit) in [
        (r#"{"islands":{"tempo_unit":{}}}"#, false, false),
        (
            r#"{"islands":{"tempo_unit":{"show_tempo":true}}}"#,
            true,
            false,
        ),
        (
            r#"{"islands":{"tempo_unit":{"show_unit":true}}}"#,
            false,
            true,
        ),
        (
            r#"{"islands":{"tempo_unit":{"show_tempo":true,"show_unit":true}}}"#,
            true,
            true,
        ),
    ] {
        let options: RenderOptions = serde_json::from_str(json).unwrap();
        assert_eq!(options.islands.tempo_unit.show_tempo, tempo);
        assert_eq!(options.islands.tempo_unit.show_unit, unit);
    }
}

#[test]
fn unavailable_font_family_leaves_existing_outputs_intact() {
    let score = compile_score(SHORT_SCORE).unwrap();
    let directory = tempfile::tempdir().unwrap();
    for (filename, preview) in [("video.mp4", false), ("preview.png", true)] {
        let output = directory.path().join(filename);
        fs::write(&output, b"existing output").unwrap();
        for family in ["   ", "SandVis Test Nonexistent Family 5c827a"] {
            let json = serde_json::json!({"font_family": family});
            let mut options: RenderOptions = serde_json::from_value(json).unwrap();
            options.overwrite = true;
            let result = if preview {
                render_preview(&score, &output, 0.0, options)
            } else {
                render_video(&score, &output, options)
            };
            assert!(result.unwrap_err().to_string().contains("font family"));
            assert_eq!(fs::read(&output).unwrap(), b"existing output");
        }
    }
}

#[test]
fn default_render_options_preserve_existing_output() {
    let score = compile_score(SHORT_SCORE).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let video = directory.path().join("output.mp4");
    let preview = directory.path().join("output.png");
    fs::write(&video, b"existing video").unwrap();
    fs::write(&preview, b"existing preview").unwrap();

    for result in [
        render_video(&score, &video, RenderOptions::default()),
        render_preview(&score, &preview, 0.0, RenderOptions::default()),
    ] {
        assert!(matches!(
            result,
            Err(RenderError::Io(error)) if error.kind() == std::io::ErrorKind::AlreadyExists
        ));
    }
    assert_eq!(fs::read(video).unwrap(), b"existing video");
    assert_eq!(fs::read(preview).unwrap(), b"existing preview");
}

#[test]
fn renderer_checks_the_output_format_and_frame_limit() {
    let score = compile_score(SHORT_SCORE).unwrap();
    assert!(matches!(
        render_video(&score, Path::new("out.txt"), RenderOptions::default()),
        Err(RenderError::UnsupportedOutput)
    ));

    let oversized =
        compile_score(r#"{"measures":[{"rhythm":"1","bpm":60,"unit":"1/4","repeat":3601}]}"#)
            .unwrap();
    assert!(matches!(
        render_video(&oversized, Path::new("out.mp4"), RenderOptions::default()),
        Err(RenderError::FrameLimit { .. })
    ));
}

#[test]
#[ignore = "requires ffmpeg and ffprobe"]
fn exports_the_expected_frames_without_an_audio_stream() {
    let directory =
        std::env::temp_dir().join(format!("sandvis-render-test-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    for (name, input, frames) in [("repeat", SHORT_SCORE, "21"), ("demo", DEMO_SCORE, "414")] {
        let score = compile_score(input).unwrap();
        let path = directory.join(format!("{name}.mp4"));
        render_video(&score, &path, RenderOptions::default()).unwrap();
        let result = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-count_frames",
                "-show_streams",
                "-of",
                "json",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let metadata: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        let streams = metadata["streams"].as_array().unwrap();
        assert_eq!(streams.len(), 1);
        let video = &streams[0];
        assert_eq!(video["codec_type"], "video");
        assert!(
            matches!(video["codec_name"].as_str(), Some("h264" | "mpeg4")),
            "unexpected MP4 codec: {}",
            video["codec_name"]
        );
        assert_eq!(video["width"], 1920);
        assert_eq!(video["height"], 1080);
        assert_eq!(video["avg_frame_rate"], "30/1");
        assert_eq!(video["nb_read_frames"], frames);
        if name == "repeat" {
            assert_highlights_across_boundaries(&path);
        }
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(directory).unwrap();
}

fn assert_highlights_across_boundaries(path: &Path) {
    let result = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args([
            "-vf",
            r"select=eq(n\,0)+eq(n\,3)+eq(n\,9)+eq(n\,18),crop=2:2:800:850",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout.len(), 4 * 2 * 2 * 3);
    let highlighted = result
        .stdout
        .chunks_exact(12)
        .map(|pixels| pixels[0] > 180 && pixels[1] > 140 && pixels[2] < 140)
        .collect::<Vec<_>>();
    assert_eq!(highlighted, [false, true, false, true]);
}
