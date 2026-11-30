# SandVis Sleuth Audit SA-001

- Status is Complete.
- The baseline was `bc96a942933d4e198adcf4d562a86228c63fa1a0`. The working tree was clean at the start.
- The review covered tracked source, tests, Cargo configuration, the specification, and repository documentation. Generated `target/` files, `.audit/`, Git internals, dependency source, and remote metadata were outside its scope.

## Summary

The audit confirmed two defects, one Important (Should Fix) and one Minor (Nice to Have). A separate check ruled out one suspected defect.

## Confirmed defects

### SA-001-001. Frames select the preceding interval at beat boundaries

- Severity and confidence are Important (Should Fix) and Confirmed.
- Locations are `src/time.rs:20-36`, `src/time.rs:56-65`, `src/compiler.rs:206-219`, and `src/compiler.rs:278-285`.
- The caller queries a Score at `frame_index / 30.0` with BPM 150 and Unit `1/16`. Each Unit lasts exactly 0.1 seconds.
- In a Score that plays a three-Unit Scene twice before advancing, frame 9 should resolve to `(Scene 0, repetition 1, Unit 0)` but returns `(0, 0, 2)`. Frame 18 should resolve to `(1, 0, 0)` but returns `(0, 1, 2)`. In a single four-Unit Scene, frame 9 also selects Unit 2 instead of Unit 3.
- `SPEC.md:1013-1031` requires the following interval to activate at a boundary. A temporary Rust program called the public API after building with `cargo build --offline --locked --lib` and linking with `rustc --edition 2024 - --extern sandvis=target/debug/libsandvis.rlib -L dependency=target/debug/deps`. The values for `9 / 30.0` and `18 / 30.0` were `0.29999999999999999` and `0.59999999999999998`, while the compiled boundaries were `0.30000000000000004` and `0.60000000000000009`. In the other direction, ten 0.1-second Scenes accumulated to `0.99999999999999989`. Tests deriving boundaries from compiled values miss this difference. The reproduction used frame times directly with the Resolver. The baseline predates video output.

### SA-001-002. The compiler accepts JSON arrays in place of Score or Scene objects

- Severity and confidence are Minor (Nice to Have) and Confirmed.
- Locations are `src/compiler.rs:146-165`, `src/compiler.rs:190-197`, and `src/compiler.rs:230-238`.
- Pass a positional array in place of the top-level Score object or an object in `measures`.
- Compilation succeeds with input that violates the specification, masking malformed output from upstream tools.
- `SPEC.md:135-169` defines the Score and each `measures` entry as objects. The same Rust program submitted `["demo",[{"rhythm":"1","bpm":120,"unit":"1/8"}]]` and `{"measures":[["1",120,"1/8",1]]}`. Both compiled to a one-Scene Score. The two `Deserialize` structs accept positional values, and the caller does not check the JSON container type.

## Ruled-out defects

- **SA-001-003.** The compiler emits one rectangle with the full `layer_span`, and the Resolver visits it once. An existing repeat test also checks that an extended Node ID is returned exactly once. `src/compiler.rs:370-395`, `src/time.rs:38-42`

## Scope and limits

- The Score Compiler review covered JSON shape, inheritance, length and ID invariants, rectangle decomposition, ordering, and resource limits. Measuring memory use for the largest input requires large allocations and was outside this run.
- The Rhythm DSL review covered token boundaries, parentheses, top-level separators, UTF-8 byte offsets, integer expansion, and depth limits.
- The Time and Layout Resolver review covered time boundaries, ID reuse across repetitions, query-order independence, shared pixel boundaries, vertical extension, and empty viewports.
- The review also covered Cargo metadata, the public API, the shared project description, and implementation status. The baseline had a CLI entry point and no renderer, so video integration testing was unavailable.
- `cargo test --offline --locked --quiet` passed 18 integration tests and one doctest. The temporary reproducer ran separately.
