# Development

## Prerequisites

- Rust stable ≥ 1.85 with `rustfmt` and `clippy`.
- Nothing else for the backend: no industrial hardware, no system libraries.
- (Desktop increment) Node.js and pnpm, plus the Tauri 2 platform prerequisites.

## Commands

```sh
cargo build --workspace
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p ov-cli -- --help
```

## Layout

```
crates/ov-core              SDK contracts
crates/ov-engine            workflow, compile, execute, testing, bench
crates/ov-std               standard node library (an extension)
crates/ov-cli               `ov` binary
examples/extensions         example extensions (SDK only)
examples/foreground-ratio   demo workflow, test suite and image
docs/                       documentation and ADRs
```

## Lints

Workspace-wide: `unsafe_code = forbid`; Clippy `unwrap_used` and
`expect_used` = deny (allowed in tests via `clippy.toml`; integration test
files opt out with a crate-level `allow`).

## Dependencies

| Crate | Used by | Why | Licence |
| --- | --- | --- | --- |
| serde | core, engine, cli | serialization | MIT OR Apache-2.0 |
| serde_json | engine, cli | workflow/test files, reports | MIT OR Apache-2.0 |
| thiserror | core, engine | error types | MIT OR Apache-2.0 |
| image (png, jpeg, bmp, pnm) | std | decoding image files | MIT OR Apache-2.0 |
| clap | cli | argument parsing | MIT OR Apache-2.0 |

Transitive dependencies were listed with `cargo tree --format "{p} {l}"` on
2026-12-08: every one offers MIT, Apache-2.0, BSD-3-Clause, Zlib, 0BSD or
Unlicense terms (plus Unicode-3.0 for the data in `unicode-ident`).

Not yet adopted, deliberately: Tokio, Rayon, tracing, OpenCV, SQLite, ONNX
Runtime, WebAssembly runtimes. Each is added with the first feature that
needs it.
