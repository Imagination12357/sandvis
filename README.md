# SandVis

SandVis stacks layers of musical meter like a sandwich and renders them as a silent video.

## Command line

Build with the `render` feature to turn a JSON or YAML score into a silent MP4.

```sh
cargo run --features render -- render input.json -o output.mp4
```

Use `-` in place of the input path to read from standard input. SandVis tries YAML when the stream fails JSON syntax parsing. Use `--overwrite` to replace an existing output after encoding succeeds. Use `--show-progress-bar` to add a progress bar below the sandwich. The command prints the final path to standard output and errors to standard error.

The score's optional `title` appears above the sandwich throughout the video. Use `--no-title` to hide it and reclaim the space.

Use `--no-tile-labels` to hide the numbers on sandwich tiles.

Use `--show-tempo` to show the current scene's quarter-note tempo and `--show-unit` to show its tile unit. Both appear below the sandwich. With both enabled, the row reads `♩ = 120 | Unit = 1/8`.

### Render a video excerpt

```sh
sandvis render score.yaml --start 12 --end 18 -o clip.mp4
```

Enter times in seconds. Omit `--start` to start at 0. The excerpt includes the frame visible at the start. An end time before the score's duration excludes frames starting at or after that time. Omit `--end` or set it to the score's duration in seconds to include the actual last frame, even if that frame starts at the rounded duration. The progress bar and scene state follow the original score timeline.

### YAML scores

Use a `.yaml` or `.yml` extension for a YAML file. YAML uses the same fields as JSON.

```yaml
title: Example
measures:
  - rhythm: "(2 3);(3 2)"
    bpm: 120.5
    unit: 1/8
  - rhythm: "3"
```

Keep `bpm` unquoted to enter a decimal number. Quote a `rhythm` such as `"3"` so YAML reads it as a string.

### PNG preview

```sh
sandvis preview score.json --at 12.5 -o preview.png --config render.json
```

The preview saves the video frame visible at `--at` seconds. Omit `--at` for the first frame. The time must be finite and lie within the score, before its end. The command uses the same render settings and CLI overrides as `render`, reads from standard input with `-`, and replaces an existing PNG only with `--overwrite`. Build with the same `render` feature.

### Render settings

Use `--resolution` (`1280x720`, `1920x1080`, `2560x1440`, or `3840x2160`) and `--fps` (`24`, `25`, `30`, `50`, or `60`) to change the output preset. The default is `1920x1080` at `30` fps. The `--config` file can be JSON or YAML. Explicit CLI options override the file, and omitted fields use the defaults.

```sh
sandvis render input.json -o output.mp4 --config render.json --fps 60
```

```json
{
  "resolution": "1280x720",
  "fps": 30,
  "background": "#101722",
  "islands": {
    "title": {
      "show": true,
      "text_color": "#f5f6f7",
      "font_size": 32
    },
    "tempo_unit": {
      "show_tempo": false,
      "show_unit": false,
      "text_color": "#f5f6f7",
      "font_size": 22
    },
    "progress_bar": {
      "show": false,
      "fill_color": "#f2c763",
      "track_color": "#34445a"
    },
    "sandwich": {
      "show_tile_labels": true,
      "active_fill_color": "#f2c763",
      "inactive_fill_color": "#34445a",
      "active_text_color": "#101722",
      "inactive_text_color": "#f5f6f7",
      "max_label_font_size": 24,
      "max_border_width": 2,
      "border_color": "#101722"
    }
  }
}
```

Colors use `#RRGGBB`. The background setting colors the canvas behind the islands. Set `islands.progress_bar.show` to `true` to display the progress bar or `islands.title.show` to `false` to hide the title. The CLI flags `--show-progress-bar` and `--no-title` override those settings.

Quote colors in YAML so that `#` stays part of the value.

```yaml
resolution: 1280x720
background: "#101722"
canvas:
  padding: 64
  padding_bottom: 48
islands:
  sandwich:
    padding_top: 8
  progress_bar:
    show: true
    height: 10
```

The canvas and each island accept `padding`, `padding_top`, `padding_right`, `padding_bottom`, and `padding_left` in pixels. Each side uses its own setting first, then `padding`, then its default. Use `0` to remove padding. The canvas defaults to 64 pixels on each side. The title defaults to 16 pixels of bottom padding, Tempo–Unit to 16 pixels of top padding, and the progress bar to 28 pixels of top padding. All other island sides default to zero.

Adjacent islands add their facing padding values. Hidden islands take up no space. The title, Tempo–Unit, and progress bar accept a content `height` in pixels before padding. Their defaults are 40, 32, and 12 pixels respectively. The sandwich uses the remaining space. Very short content heights can clip text.

Set `islands.tempo_unit.show_tempo` and `islands.tempo_unit.show_unit` independently. Both default to `false`. The CLI flags `--show-tempo` and `--show-unit` enable their corresponding fields even if the config file sets them to `false`.

Tile labels are shown by default wherever they fit. Set `islands.sandwich.show_tile_labels` to `false` to hide them. The `--no-tile-labels` flag overrides the config file.

The title and Tempo–Unit use `font_size` and `text_color`. Tempo–Unit scales the note and text together to fit the available width and draws both in the same color. The sandwich uses `max_label_font_size` as the largest tile label size and hides labels when the fitted size falls below 10 pixels. Use `border_color` and `max_border_width` to style tile borders. The border width is limited to one quarter of the tile's shorter side, and `0` hides borders. Specify sizes in whole pixels and use positive values for font sizes.

Set the optional top-level `font_family` to the name of a font family installed where SandVis runs. It applies to the title, tile labels, and Tempo–Unit text in both PNG and MP4 output. An empty or unavailable name produces an error before SandVis writes the output. Omit the setting to use the default fonts.

## Render from Rust

Enable the `render` Cargo feature to render a score. Use `compile_score` for JSON and `compile_score_yaml` for YAML. Pass `RenderOptions::default()` or custom options to either output function. Set `overwrite` to `true` to replace an existing file. The maximum score duration for rendering is one hour.

Set `RenderOptions.video_range` to a `VideoTimeRange` to render a video excerpt.

```rust
use std::path::Path;
use sandvis::{RenderOptions, compile_score, render_preview, render_video};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input = r#"{"measures":[{"rhythm":"(2 3);(3 2)","bpm":120,"unit":"1/8"}]}"#;
    let score = compile_score(input)?;
    let options = RenderOptions::default();
    render_video(&score, Path::new("score.mp4"), options.clone())?;
    render_preview(&score, Path::new("preview.png"), 0.0, options)?;
    Ok(())
}
```

Rendering needs the [fframes native build dependencies](https://github.com/dmtrKovalenko/fframes#requirements) and an H.264 encoder. On Windows, point `FFMPEG_DIR` at a shared FFmpeg 9 SDK, point `LIBCLANG_PATH` at the directory containing `libclang.dll`, and add the SDK's `bin` directory to `PATH`. When using only the compiler and resolvers in a Rust dependency, set `default-features = false` to omit the CLI.

See the [implementation specification](SPEC.md) for the full score grammar and rendering model.
