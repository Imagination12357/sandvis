# SandVis

SandVis stacks layers of musical meter like a sandwich and renders them as a silent video.

## Command line

Build with the `render` feature to turn a JSON score into a silent MP4.

```sh
cargo run --features render -- render input.json -o output.mp4
```

Use `-` in place of the input path to read JSON from standard input. Use `--overwrite` to replace an existing output after encoding succeeds. Use `--no-progress-bar` to hide the progress bar in the video. The command prints the final path to standard output and errors to standard error.

## Render from Rust

Enable the `render` Cargo feature and compile the input before rendering it. The renderer writes a 1920×1080 MP4 at 30 fps, with a maximum duration of one hour.

```rust
use std::path::Path;
use sandvis::{compile_score, render_video};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input = r#"{"measures":[{"rhythm":"(2 3);(3 2)","bpm":120,"unit":"1/8"}]}"#;
    let score = compile_score(input)?;
    render_video(&score, Path::new("score.mp4"))?;
    Ok(())
}
```

Rendering needs the [fframes native build dependencies](https://github.com/dmtrKovalenko/fframes#requirements) and an H.264 encoder. On Windows, point `FFMPEG_DIR` at a shared FFmpeg 9 SDK, point `LIBCLANG_PATH` at the directory containing `libclang.dll`, and add the SDK's `bin` directory to `PATH`. When using only the compiler and resolvers in a Rust dependency, set `default-features = false` to omit the CLI.
