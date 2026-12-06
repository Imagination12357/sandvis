# SandVis defaults and limits

The original survey started at commit `9dbdc2c`. Most visible defaults live in the renderer. Resolution determines the canvas size, and FPS determines how many frames the renderer can generate for a one-hour score.

## Output and style

| Item | Default or limit | Behavior |
|---|---|---|
| Resolution and FPS | `1920x1080` at `30` fps | Choose `1280x720`, `1920x1080`, `2560x1440`, or `3840x2160` and `24`, `25`, `30`, `50`, or `60` fps. All 20 combinations are available through the CLI and config file. [Render settings](render-settings.md) |
| Score duration | One hour at the selected FPS | A score above the limit fails even when requesting only an excerpt or a preview. [Frame count check](../src/render.rs#L763) |
| Video excerpts | `--start` defaults to 0 seconds. `--end` defaults to the score end. | The excerpt starts with the frame visible at the start time. An end before the score ends excludes frames starting at or after that time. Progress is measured against the full score. [Frame range](../src/time.rs#L78) |
| Video format and encoder | MP4, with `libx264` preferred | If `libx264` is unavailable, fframes tries the MP4 muxer's default encoder. The Linux and macOS release rehearsal produced MPEG-4 Part 2 (`mp4v`) through this fallback. fframes 1.4.0 defaults to `yuv420p`, a BT.601 color matrix, a GOP of 24 frames, and no explicit bitrate. [Output path check](../src/render.rs#L497) · [Encoder setup](../src/render.rs#L566) |
| PNG preview | `--at` defaults to 0 seconds. | Saves the frame visible at that time at the selected FPS. The timestamp must fall before the score ends. [Frame selection](../src/time.rs#L57) · [PNG output](../src/render.rs#L429) |
| Canvas and island padding | Canvas `64px` on every side. Title bottom `16px`, Tempo–Unit top `16px`, progress bar top `28px`. Other island sides default to `0px`. | Use `padding` or a directional `padding_*` key on `canvas` or an island. Adjacent islands add their facing padding. Hidden islands take up no space. [Render settings](render-settings.md) · [Layout](../src/render.rs#L668) |
| Background and tile colors | Background `#101722`, active fill `#f2c763`, inactive fill `#34445a`, inactive text `#f5f6f7` | The config file can set the canvas color and the sandwich fill, label, and border colors. [Palette](../src/render.rs#L31) · [Tile colors](../src/render.rs#L1009) |
| Fonts | Arial, Liberation Sans, DejaVu Sans, then the system sans-serif family | The title, Tempo–Unit, and tile labels all use this fallback order. Set the top-level `font_family` to select an installed family. An empty or unavailable name causes an error before output. [Options](../src/render.rs#L145) · [Font validation](../src/render.rs#L763) |
| Tile borders and labels | Border width up to `2px`. Label size up to `24px`. | Set `max_border_width`, `border_color`, and `max_label_font_size` under `islands.sandwich`. Border width cannot exceed a quarter of the tile's shorter side. Use `0` to hide borders. Labels also fit within 55% of the tile height and the tile width divided by the digit count plus one. The renderer skips labels below `10px` and places the baseline 35% of the font size below center. Use `--no-tile-labels` or `show_tile_labels = false` to hide all labels. [Tile rendering](../src/render.rs#L1009) |
| Progress bar | Height `12px`, fill `#f2c763`, track `#34445a` | The bar ends `64px` above the bottom of the canvas by default. Set `height`, `fill_color`, and `track_color` under `islands.progress_bar`. Use `--show-progress-bar` or `islands.progress_bar.show = true` to display it. [Progress bar](../src/render.rs#L1056) |
| Title | Height `40px`, font size `32px`, color `#f5f6f7` | Set `height`, `font_size`, and `text_color` under `islands.title`. The renderer centers one line, clips overflow, and places the baseline 37.5% of the font size below the vertical center. Use `--no-title` or `islands.title.show = false` to hide it. [Title rendering](../src/render.rs#L929) |
| Tempo–Unit | Height `32px`, font size `22px`, color `#f5f6f7` | Set `height`, `font_size`, and `text_color` under `islands.tempo_unit`. The note and text scale together and share a color. At the default size, the notehead is `10x6px`, the stem is `15px` long and `2px` thick, and the note sits `7px` from the text. Both values are hidden by default. Turn them on independently with `--show-tempo` and `--show-unit`, or with `show_tempo` and `show_unit`. [Tempo–Unit rendering](../src/render.rs#L950) |

Each CPU worker has a text cache of 1,024 entries and a 64 MiB cache for static pixels. A visible title reserves one slot in the static cache. The sandwich can use the other slots. Set `FFRAMES_NUM_THREADS` to control the worker count. By default fframes uses the Rayon thread count.

## Input and resource limits

| Area | Limit | Notes |
|---|---|---|
| CLI and compiler | `16 MiB` of JSON or YAML input | Each declares the same limit separately. Changing one can make the CLI and library accept different input sizes. [CLI](../src/main.rs#L277) · [Compiler](../src/compiler.rs#L16) |
| Rhythm parser | Depth `128` and `1,000,000` expanded nodes per score | The parser limits and the numbers in diagnostics are declared separately. [Rhythm limits](../src/rhythm.rs#L142) |
| Compiler | `2^53` repeats per Scene, `512` significant digits of BPM, and an absolute normalized decimal exponent of `1024` | These limits apply even to syntactically valid input. [Repeat limit](../src/compiler.rs#L463) · [BPM validation](../src/compiler.rs#L560) |
| Exact timeline | `16,384` bits each for a numerator and denominator, `16 MiB` of stored rational integer data per score | Different BPM values can increase denominators and storage as durations accumulate. The total measures integer bits and excludes memory overhead. [Timeline limits](../src/compiler.rs#L121) |

## Output policy and score rules

Rust callers control output replacement and backend logging through `RenderOptions`. The CLI hides backend progress logs, and both interfaces preserve existing files by default. Enable overwrite to replace the destination after successful rendering. The renderer stages output under a `.sandvis-` directory as `video.mp4` or `preview.png`. [Render options](../src/render.rs#L145) · [CLI configuration](../src/main.rs#L95)

The specification defines a default repeat count of 1, BPM measured in quarter notes, Root and Leaf ID rules, and silent output. The implementation uses `ceil(duration × FPS)` frames and exact sample times to select active Nodes. [Scene properties](../SPEC.md#22-scene-properties) · [ID model](../SPEC.md#7-id-model) · [Frame timing](../src/time.rs#L46)
