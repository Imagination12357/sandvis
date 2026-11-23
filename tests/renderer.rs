#![cfg(feature = "render")]

use std::{fs, path::Path, process::Command};

use sandvis::{RenderError, compile_score, render_video};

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
fn renderer_checks_the_output_format_and_frame_limit() {
    let score = compile_score(SHORT_SCORE).unwrap();
    assert!(matches!(
        render_video(&score, Path::new("out.txt")),
        Err(RenderError::UnsupportedOutput)
    ));

    let oversized =
        compile_score(r#"{"measures":[{"rhythm":"1","bpm":60,"unit":"1/4","repeat":3601}]}"#)
            .unwrap();
    assert!(matches!(
        render_video(&oversized, Path::new("out.mp4")),
        Err(RenderError::FrameLimit { .. })
    ));
}

#[test]
#[ignore = "requires ffmpeg, ffprobe and an FFmpeg build with an H.264 encoder"]
fn exports_the_expected_frames_without_an_audio_stream() {
    let directory =
        std::env::temp_dir().join(format!("sandvis-render-test-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    for (name, input, frames) in [("repeat", SHORT_SCORE, "21"), ("demo", DEMO_SCORE, "414")] {
        let score = compile_score(input).unwrap();
        let path = directory.join(format!("{name}.mp4"));
        render_video(&score, &path).unwrap();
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
        assert_eq!(video["codec_name"], "h264");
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
