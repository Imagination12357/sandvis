# Sleuth Audit — SandVis — SA-004

- Status is **Complete**.
- The baseline is `0db34ab`. The review focused on PNG previews, the render API, system fonts, YAML, video excerpts, and paths affected by two fixes since audit commit `ab3c9ad`.
- The review covered source, tests and fixtures, package configuration and lockfile, documentation, and licenses. Earlier audits, personal test files, build output, remote metadata, and dependency internals were outside its scope. It checked dependency contracts relevant to the calling code.

## Summary

The audit reproduced one Minor (Nice to Have) defect. SandVis rejects some positive decimal BPM spellings in YAML. Including the last frame at the score end is an intentional exception in excerpt rendering.

## Findings

### SA-004-002. SandVis rejects some positive decimal BPM values in YAML

**Minor (Nice to Have) · Confirmed**

YAML accepts `bpm: +120.5`, `bpm: 120.`, and `bpm: .5` as unquoted positive decimals. After YAML deserialization, SandVis checks the original numeric spelling against JSON grammar even though it only needs that spelling for exact timing. The error `bpm must be an unquoted decimal number` misses the cause. [Input specification](../../../SPEC.md#L178) · [BPM spelling check](../../../src/compiler.rs#L380) · [YAML 1.2.2 Core Schema](https://yaml.org/spec/1.2.2/#1032-tag-resolution)

A 720p PNG reproduction changed only the BPM in the same score. `120.5` and `1.20e2` returned status 0 and a PNG. `+120.5`, `120.`, `.5`, and `0120` returned status 1 and the error above.

## Ruled-out defects

- **SA-004-001 · Disproven.** At 30 fps with BPM `149.99999999999999999`, Rhythm `1`, and Unit `1/16`, both the full render and `--end 0.1` produced four frames. `--end 0.09999999999999999` produced three. The exact duration slightly exceeds 0.1 seconds and the public API reports 0.1 seconds. Commit `0db34ab` tests the intended exception that an end equal to the reported score duration includes the last frame. The project owner selected this rule as option A1. [End-time calculation](../../../src/time.rs#L78) · [Original test](../../../src/time.rs#L173)

- **SA-004-003 · Disproven.** Passing the same `source.png` as input and output to `preview` with `--overwrite` returned status 1 and preserved the JSON. The existing MP4 input and config collision tests also passed. [Shared CLI path check](../../../src/main.rs#L117)
- **SA-004-004 · Disproven.** A YAML config containing two `resolution` keys failed during YAML parsing with `duplicate mapping key: resolution`. Existing CLI tests passed, including nested config object checks. [Config parsing](../../../src/main.rs#L225)

## Scope and limits

- The compiler review covered object boundaries in JSON and YAML, scalar types, BPM and Unit inheritance, exact timing, and Rhythm DSL expansion limits. Temporary files exercised YAML aliases and merges, UTF-8 BOMs, CRLF, and rejection of multiple YAML documents.
- The time and layout review covered active IDs across repeats, shared rectangle boundaries, frame selection at the requested start, and frame counts for explicit end times.
- The render review traced frame ranges passed to fframes, progress against the original score, SVG caching, and PNG and MP4 staging and replacement. On Windows, switching between Arial and Courier New changed decoded title pixels in both formats. A score of one hour and 0.5 seconds exceeded the documented full-score limit even for a preview at 0 seconds or a 0.1-second excerpt.
- The CLI and package review covered shared settings, format selection, public API feature gates, Cargo settings, documentation, and license declarations.
- On Windows x64 with FFmpeg 9, `cargo test --offline --locked --features render -- --include-ignored` passed 57 tests, `cargo test --offline --locked` passed 33, and `cargo test --offline --locked --no-default-features` passed 29. Counts include doctests.
- Linux, macOS, and systems without system fonts were outside this test run. It did not measure render time or memory use for the largest score.
