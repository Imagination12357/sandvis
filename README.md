# SandVis

SandVis stacks layers of musical meter like a sandwich and renders them as a silent video.

![SandVis preview showing seven eighth notes grouped as 2 + 5 and 3 + (2 + 2)](docs/sandvis-preview.png)

## Quick start

[Install SandVis](#install), then save this score as `score.yaml`.

```yaml
title: Seven Eighth Notes
measures:
  - rhythm: "(2 5); (3 (2 2))"
    bpm: 120
    unit: 1/8
    repeat: 4
  - rhythm: "5"
```

The first scene groups the same seven eighth notes two ways. The semicolon separates the rhythms. In `(3 (2 2))`, the inner parentheses keep the two pairs together as a group of four. The second scene inherits the tempo and note length. Quote a rhythm such as `"5"` so YAML reads it as a string, and leave `bpm` unquoted.

```sh
sandvis render score.yaml -o score.mp4
```

Open `score.mp4` to see the highlight move through the score. Use `.yaml` or `.yml` for YAML input, or supply the same fields in a JSON file. Use `-` as the input path to read from standard input. SandVis tries YAML when the stream fails JSON syntax parsing.

SandVis writes H.264 MP4 when its FFmpeg build provides `libx264` and can fall back to MPEG-4 Part 2.

## Usage

### Preview a frame

```sh
sandvis preview score.yaml --at 0.75 -o preview.png
```

Use seconds for `--at`. Omit it to save the first frame. The timestamp must be finite and fall within the score, before its end. The screenshot above uses the same score at 0.75 seconds with `--resolution 1280x720 --show-tempo --show-unit --show-progress-bar`.

### Render an excerpt

```sh
sandvis render score.yaml --start 1 --end 3 -o clip.mp4
```

The clip starts with the frame visible at `--start` and stops before frames that start at or after `--end`. Omit either value to use the corresponding score boundary. An end equal to the reported score duration includes the last frame. The progress bar still measures playback against the full score.

Both commands print the output path to standard output and errors to standard error. Use `--overwrite` to replace an existing file after rendering succeeds.

### Change the render settings

Save this as `render.yaml`.

```yaml
resolution: 1280x720
fps: 30
islands:
  progress_bar:
    show: true
```

```sh
sandvis render score.yaml --config render.yaml --fps 60 -o styled.mp4
```

Both commands accept JSON or YAML settings. Explicit CLI flags take precedence, so this example renders at 60 fps. See the [render settings reference](docs/render-settings.md) for the supported presets, defaults, and style options.

## Install

With [cargo-binstall](https://github.com/cargo-bins/cargo-binstall#installation), install a prebuilt binary.

```sh
cargo binstall sandvis
```

You can also download an archive and its SHA-256 checksum from [GitHub Releases](https://github.com/Imagination12357/sandvis/releases). Binaries are available for Windows x64 (MSVC), Linux x64 (glibc), and macOS on Apple Silicon and Intel.

On Windows, install the [FFmpeg 9.0 x64 shared build](https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/tag/autobuild-2026-11-26-12-56) separately. Download the `win64-gpl-shared-9.0.zip` variant and add its `bin` directory to `PATH` so SandVis can load the DLLs. The Linux and macOS binaries link FFmpeg statically.

### Build from source

Rendering needs the [fframes native build dependencies](https://github.com/dmtrKovalenko/fframes#requirements). On Windows, point `FFMPEG_DIR` at a shared FFmpeg 9 SDK, point `LIBCLANG_PATH` at the directory containing `libclang.dll`, and add the SDK's `bin` directory to `PATH`.

Install from crates.io with Cargo.

```sh
cargo install sandvis --locked
```

To build from a local checkout, run this from the repository root.

```sh
cargo install --path . --locked
```

## Use from Rust

The default features enable the CLI and renderer. Set `default-features = false` to use the compiler and resolvers without the CLI or FFmpeg. For MP4 and PNG output without the CLI, set `default-features = false` and `features = ["render"]`. The same native dependencies apply when rendering is enabled.

```rust
use std::path::Path;
use sandvis::{RenderOptions, compile_score_yaml, render_video};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let score = compile_score_yaml(include_str!("score.yaml"))?;
    render_video(&score, Path::new("score.mp4"), RenderOptions::default())?;
    Ok(())
}
```

Place `score.yaml` alongside the Rust source for this example. Use `compile_score` for JSON and `render_preview` for PNG output. Set `RenderOptions.video_range` to a `VideoTimeRange` to render an excerpt, or set `overwrite` to replace an existing output.

## Reference

- [Implementation specification](SPEC.md) covers the score format, rhythm grammar, and rendering model.
- [Render settings](docs/render-settings.md) lists config keys and defaults.
- Run `sandvis render --help` or `sandvis preview --help` for CLI flags.
