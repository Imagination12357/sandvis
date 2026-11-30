# Sleuth Audit — SandVis — SA-003

- Status is **Complete**.
- The source matched baseline commit `36c02ed0aef718632dc411e9b05f684c167f43c5`. Earlier audits, personal test files, build output, and dependency internals were outside the review.

## Summary

The audit confirmed one Important (Should Fix) and one Minor (Nice to Have) defect. The most serious issue was that `--overwrite` could replace the original score or settings while reporting success. The fixed Tempo–Unit color was intentional at this baseline. The cache concern did not reproduce.

## Findings

### SA-003-001. `--overwrite` can replace the original score or settings

**Important (Should Fix) · Confirmed**

Input and config files can have any extension. If a JSON input or config file ends in `.mp4` and the output uses the same path, `--overwrite` replaces the JSON with the resulting MP4. The CLI reads the JSON before rendering, then the renderer moves the encoded temporary file to the destination. [CLI input handling](../../../src/main.rs#L74) · [Output replacement](../../../src/render.rs#L351)

Both commands below ran against temporary files and exited with status `0`. Bytes 4–7 at each original path contained the MP4 `ftyp` signature.

```text
sandvis render source.mp4 --output source.mp4 --overwrite
sandvis render score.json --config config.mp4 --output config.mp4 --overwrite
```

### SA-003-002. Nested render settings accept positional arrays

**Minor (Nice to Have) · Confirmed**

The README documents `islands.tempo_unit` as an object with named fields. The CLI checks that the top-level value is an object, but Serde accepts arrays inside it in `TempoUnitOptions` field order. The following config passes validation. [README example](../../../README.md#L30) · [CLI object check](../../../src/main.rs#L80) · [Settings struct](../../../src/render.rs#L182)

```json
{"resolution":"1280x720","islands":{"tempo_unit":[false,true]}}
```

With these settings, `sandvis render score.json --config config.json --output out.mp4` exited with status `0` and created an MP4.

When the first character is `[`, `serde_json` calls the struct visitor's `visit_seq` method. The derived `Deserialize` implementation reads elements in field declaration order. `deny_unknown_fields` applies to object keys, and `default` fills missing fields. Using an empty score separated config validation from score validation. The root array failed at config validation, while valid positional arrays for `islands`, `title`, `tempo_unit`, `progress_bar`, and `sandwich` all reached score validation. [Serde struct deserialization](https://serde.rs/deserialize-struct.html)

## Intentional behavior

- **SA-003-003.** Tempo–Unit text had a fixed color and matched the background when it was set to `#f5f6f7`. The project owner confirmed this behavior for the scope of that version. [Text color](../../../src/render.rs#L573)

## Ruled-out defects

- **SA-003-004 · Disproven.** After repeated states filled all cache slots, the tested frames matched the uncached output pixel for pixel. The renderer calculates the per-worker limit from the frame's RGBA size and draws states beyond the limit without caching. [Cache budget](../../../src/render.rs#L419) · [Cached and uncached output test](../../../src/render.rs#L968)

## Scope and limits

- The compiler and DSL review covered input shapes, tempo and Unit inheritance, repeat defaults, tree expansion limits, and Scene and Node IDs. It did not measure memory use or latency at the largest input size.
- The time and layout review covered rational frame boundaries, rounding in the public time API, ID reuse across repetitions, and coordinates for small viewports.
- The render and CLI review covered config deserialization, SVG composition and caching, frame encoding and output replacement, CLI argument precedence, and public API feature gates.
- On Windows x64, `cargo test --offline --locked --features render -- --include-ignored` passed 44 tests, including six output presets and MP4 checks with FFmpeg 9. `cargo test --offline --locked` passed 28 tests, and `cargo test --offline --locked --no-default-features` passed 25. Counts include doctests.
- Linux and macOS were outside this test run, as were cross-platform file replacement and rendering the longest supported score.
