# Render settings

Pass a JSON or YAML settings file to `sandvis render` or `sandvis preview` with `--config`. Explicit CLI flags override the file. Omitted settings use the defaults below. Use `snake_case` for config keys and quote `#RRGGBB` colors in YAML.

## Output

| Key | Default | Accepted values |
|---|---|---|
| `resolution` | `1920x1080` | `1280x720`, `1920x1080`, `2560x1440`, `3840x2160` |
| `fps` | `30` | `24`, `25`, `30`, `50`, `60` |
| `background` | `#101722` | Canvas color in `#RRGGBB` |
| `font_family` | Renderer defaults | An installed font family for the title, Tempo–Unit, and tile labels. An empty or unavailable name causes an error. |

Use any combination of resolution and FPS. The whole score must fit within the [renderer limits](hardcoded-options.md#output-and-style), including when you request an excerpt or a preview.

## Padding and height

Set padding under `canvas` or directly under any island in `islands`. All sizes use whole pixels. Each side uses its directional value (`padding_top`, `padding_right`, `padding_bottom`, or `padding_left`), then `padding`, then its default. Use `0` to remove padding.

| Area | Default padding | Default content height |
|---|---|---|
| `canvas` | 64 px on each side | Output height before padding |
| `islands.title` | 16 px at the bottom | 40 px |
| `islands.sandwich` | 0 px | Remaining space |
| `islands.tempo_unit` | 16 px at the top | 32 px |
| `islands.progress_bar` | 28 px at the top | 12 px |

Unlisted island sides default to zero. Adjacent islands add their facing padding. Hidden islands take up no space. Set `height` on the title, Tempo–Unit, or progress bar to change its content height before padding. A short content area can clip text.

```yaml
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

## Island settings

### `islands.title`

| Key | Default | Behavior |
|---|---|---|
| `show` | `true` | Show the score's title when present. `--no-title` hides it. |
| `font_size` | `32` | Title font size in pixels. |
| `text_color` | `#f5f6f7` | Title color. |

### `islands.tempo_unit`

| Key | Default | Behavior |
|---|---|---|
| `show_tempo` | `false` | Show the current scene's quarter-note tempo. `--show-tempo` turns it on. |
| `show_unit` | `false` | Show the current scene's tile unit. `--show-unit` turns it on. |
| `font_size` | `22` | Font size in pixels before the renderer fits the note and text to the available width. |
| `text_color` | `#f5f6f7` | Color shared by the note and text. |

Both values appear below the sandwich. With both enabled, the row reads `♩ = 120 | Unit = 1/8`.

### `islands.progress_bar`

| Key | Default | Behavior |
|---|---|---|
| `show` | `false` | Show progress through the score. `--show-progress-bar` turns it on. |
| `fill_color` | `#f2c763` | Color of the elapsed portion. |
| `track_color` | `#34445a` | Color of the track behind the fill. |

### `islands.sandwich`

| Key | Default | Behavior |
|---|---|---|
| `show_tile_labels` | `true` | Show numbers on tiles where they fit. `--no-tile-labels` hides them. |
| `active_fill_color` | `#f2c763` | Fill of active tiles. |
| `inactive_fill_color` | `#34445a` | Fill of inactive tiles. |
| `active_text_color` | `#101722` | Label color on active tiles. |
| `inactive_text_color` | `#f5f6f7` | Label color on inactive tiles. |
| `max_label_font_size` | `24` | Maximum label size in pixels. The renderer hides a label if it fits only below 10 px. |
| `max_border_width` | `2` | Maximum border width in pixels, capped at a quarter of the tile's shorter side. Set it to `0` to hide borders. |
| `border_color` | `#101722` | Tile border color. |

Font sizes must be positive.
