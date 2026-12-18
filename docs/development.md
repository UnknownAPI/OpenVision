# Development

## Prerequisites

- Rust stable ≥ 1.85 with `rustfmt` and `clippy`.
- Nothing else for the backend: no industrial hardware, no system libraries.
- For the desktop application only: Node.js ≥ 22, pnpm (the version in
  `apps/desktop/package.json`), and the Tauri 2 platform prerequisites
  (Windows: WebView2 runtime; Linux: `libwebkit2gtk-4.1-dev` and the other
  packages listed in `.github/workflows/ci.yml`).

## Commands

Headless crates (the workspace's default members — no GUI libraries needed):

```sh
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
cargo run -p ov-cli -- --help
```

Desktop application, from `apps/desktop`:

```sh
pnpm install --frozen-lockfile
pnpm check        # svelte-check: TypeScript and Svelte
pnpm test         # Vitest unit and component tests
pnpm build        # frontend bundle (required before compiling ov-desktop)
pnpm tauri dev    # run with hot reload
pnpm tauri build --debug --no-bundle
pnpm e2e          # end-to-end test of the built binary (Windows)
```

Everything, including the Tauri shell (after `pnpm build`):

```sh
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Generated files — regenerate, never edit:

```sh
# TypeScript types in apps/desktop/src/lib/bindings
cargo test -p ov-session --features ts export_bindings
cargo test -p ov-calib-studio --features ts export_bindings
cargo test -p ov-eval --features ts export_bindings
cargo test -p ov-train --features ts export_bindings
cargo test -p ov-optimize --features ts export_bindings
cargo test -p ov-workbench --features ts export_bindings
# what the PyTorch worker says it can train
(cd training/torch && OV_UPDATE_GENERATED=1 .venv/Scripts/python -m unittest discover -s tests)
# frontend test fixtures in apps/desktop/src/test/fixtures
OV_UPDATE_FIXTURES=1 cargo test -p ov-cli --test frontend_fixtures
```

CI (`.github/workflows/ci.yml`) runs three independent jobs: `headless`
(format, Clippy, tests, example suite, bindings up to date), `frontend`
(check, test, build) and `desktop` (Clippy, adapter tests, application
build, end-to-end on Windows). It runs on every push to a pull request.

Release packages (installers, CLI archives, both variants, every platform) are
built by `.github/workflows/release.yml`: see [releasing.md](releasing.md).

## Layout

```
crates/ov-core              SDK contracts
crates/ov-expr              expression language: parse, type-check, evaluate
crates/ov-engine            workflow, compile, execute, testing, bench
crates/ov-std               standard node library (an extension)
crates/ov-session           editing session for frontends
crates/ov-calib             calibration and physical measurement (an extension)
crates/ov-calib-studio      the calibration studio as a headless service
crates/ov-metrics           metrics and statistics as pure functions
crates/ov-data              datasets, annotations, versions (headless service)
crates/ov-eval              evaluation studies, reports, the table of operations
crates/ov-train             training: workers, experiments, models, choice of samples
crates/ov-optimize          optimizations: search spaces, strategies, trials, candidates
crates/ov-tasks             the lifecycle of work that takes long
crates/ov-workbench         recordings, experiments, previews, projects: the table of operations
crates/ov-git               asks the installed git (docs/version-control.md)
crates/ov-learn             guides, notes, problems, demonstrations, examples, tutorial
crates/ov-cli               `ov` binary
apps/desktop                OpenVision Studio (src-tauri: Rust shell, src: Svelte)
examples/extensions         example extensions (SDK only)
examples/foreground-ratio   demo workflow, test suite and image
examples/dimensional-inspection   demo of structures, enums, variables, expressions and extension types
examples/dataset-validation real pictures annotated, evaluated and stressed; templates for physical studies
examples/calibration        seven calibration demonstrations, simulated pictures and OpenCV's sample photographs
examples/fixtured-inspection     demo of fixtures, part-frame ROIs, calibration and tolerances (images from make_images.py)
examples/model-training     models trained on real pictures, with their results
examples/optimization       searches for better settings on real pictures, with their results
examples/performance        how time and memory are measured, with the results
training/torch              the optional training worker (Python, PyTorch)
docs/                       documentation and ADRs
```

## Lints

Workspace-wide: `unsafe_code = forbid`; Clippy `unwrap_used` and
`expect_used` = deny (allowed in tests via `clippy.toml`; integration test
files opt out with a crate-level `allow`).

## Dependencies

| Crate | Used by | Why | Licence |
| --- | --- | --- | --- |
| serde | core, expr, engine, session, cli | serialization | MIT OR Apache-2.0 |
| serde_json | core (agent tool arguments, re-exported), engine, cli, mcp | workflow/test files, reports, agent tool JSON | MIT OR Apache-2.0 |
| thiserror | core, expr, engine | error types | MIT OR Apache-2.0 |
| image (png, jpeg, bmp, pnm) | std | decoding image files | MIT OR Apache-2.0 |
| png | ov-data | label images whose pixel values must not be converted (palette, 1 to 16 bits); a dependency of `image` already | MIT OR Apache-2.0 |
| nalgebra 0.33 (no default features, `std`) | std, calib | dense linear algebra: decompositions, solvers, least squares (ADR 0062). 0.33 is the last line for Rust 1.85 | Apache-2.0 |
| clap | cli | argument parsing | MIT OR Apache-2.0 |
| ts-rs (optional `ts` feature) | core, expr, engine, session | generates TypeScript types | MIT |
| schemars (optional `schema` feature; always in `ov-agent`) | core, expr, engine, session, data, eval, train, optimize, workbench, calibration studio, tasks, git, metrics | JSON Schemas of agent requests, derived from the types (ADR 0092) | MIT |
| tauri, tauri-build | desktop | application shell | Apache-2.0 OR MIT |
| tauri-plugin-dialog | desktop | native open/save/confirm dialogs | Apache-2.0 OR MIT |
| rmcp 3.12 (`server`, `transport-io`; `client`, `transport-child-process` in tests and examples) | mcp | the official Rust MCP SDK (modelcontextprotocol/rust-sdk); protocol versions to 2026-07-28 | Apache-2.0 |
| tokio (`rt-multi-thread`, `macros`, `io-std`, `sync`; `process`, `time` in tests) | mcp | async runtime that rmcp needs | MIT |
| opencv 0.102 (optional, `native` feature) | opencv | Rust bindings to OpenCV, generated with libclang at build time | MIT |
| rxing 0.9.4 (features qrcode, datamatrix, oned, decoders, encoders, multi_barcode_readers, encoding_rs) | codes | decoding QR, Data Matrix and 1D codes (ADR 0044) | Apache-2.0 |
| ort =2.0.0-rc.15 (optional, `runtime` feature of ov-onnx; features `std`, `load-dynamic`, `api-24`, `half`; no default features, so nothing is downloaded) | onnx | Rust bindings to ONNX Runtime, loading the library at run time (ADR 0048); brings ort-sys (MIT OR Apache-2.0), libloading 0.9 (ISC), smallvec (MIT OR Apache-2.0), zerocopy (BSD-2-Clause OR Apache-2.0 OR MIT) | MIT OR Apache-2.0 |
| half 2.1 (optional, with ort) | onnx | f16 and bf16 elements passed to and from ONNX Runtime | MIT OR Apache-2.0 |

The training worker has dependencies of its own, which no build and no
inspection needs: Python, PyTorch, ONNX, ONNX Script, ONNX Runtime, NumPy and
Pillow, pinned in `training/torch/uv.lock` and listed with their licences in
[training/torch/LICENCES.md](../training/torch/LICENCES.md). Nothing installs
them unasked (`ov train setup openvision.torch`).

Data from other projects in this repository:

| What | Where | Licence |
| --- | --- | --- |
| ArUco marker dictionaries of OpenCV | `crates/ov-calib/src/dictionaries.rs` | Apache-2.0 |
| thirteen chessboard photographs of OpenCV's samples (`left*.jpg`) | `examples/calibration/opencv-left`, with licence and attribution | Apache-2.0 |

`ov-mcp` brings 55 crates that the CLI does not use, all under MIT,
Apache-2.0, `MIT OR Apache-2.0`, `Unlicense OR MIT`, `Zlib OR Apache-2.0 OR
MIT` or `(MIT OR Apache-2.0) AND Unicode-3.0` (checked with
`cargo tree -p ov-mcp -f '{p} | {l}'`, December 2026).

The `native` feature of `ov-opencv` brings 34 crates besides `opencv` that `ov-core` does not use (build and normal dependencies), all under MIT,
Apache-2.0, `MIT OR Apache-2.0`, `Unlicense OR MIT`, `CC0-1.0 OR MIT-0 OR
Apache-2.0` or `(MIT OR Apache-2.0) AND Unicode-3.0` (`cargo tree -p
ov-opencv --features native -e normal,build -f '{p} | {l}'`, December 2026).

`ov-provider-http`, the transport of the assistant's model provider adapters
(`ov-provider-openai`, `-anthropic`, `-gemini`, which add no dependency of their own) and the
only crate that makes HTTP requests (ADR 0088, approved dependencies `reqwest`
with `rustls`), brings `reqwest` 0.13 (`MIT OR Apache-2.0`) with its default
TLS: `rustls`, `rustls-platform-verifier` and the `aws-lc-rs` cryptography
provider (`ISC AND (Apache-2.0 OR ISC)`; `aws-lc-sys` adds `MIT`,
`BSD-3-Clause` and `MIT-0` alternatives), plus `tokio` and `futures-util`
(`MIT`, `MIT OR Apache-2.0`). The rest of its tree is under the licences
listed for `ov-mcp`, `Apache-2.0 OR ISC OR MIT`, `ISC`, `BSD-3-Clause` and
`(Apache-2.0 OR MIT) AND BSD-3-Clause` (`cargo tree -p ov-provider-openai -e
normal -f '{l}'`, December 2026). `ov-assistant` names `keyring` (`MIT OR
Apache-2.0`) behind its feature `keyring`, for the platform credential store.

`rxing` brings about 30 further crates (num, regex, encoding_rs, chrono,
unicode-segmentation and their dependencies) under MIT, Apache-2.0,
Unlicense, BSD-3-Clause (encoding_rs data), Unicode-3.0 (unicode-ident) and
BSL-1.0 (ryu, alternatively Apache-2.0) — all compatible with Apache-2.0
(checked with `cargo metadata` on 2026-12-10).

Development tools outside the workspace (never a dependency of OpenVision,
never in a distributed binary):

| Tool | Used by | Why | Licence |
| --- | --- | --- | --- |
| tract-onnx =0.23.11, anyhow 1 (`tools/tract-reference`, its own workspace and `Cargo.lock`) | `fixtures/pretrained/verify.mjs` | an ONNX implementation independent of ONNX Runtime, the reference for the pretrained verification (M6.5) | MIT OR Apache-2.0 |

`tools/tract-reference` brings 122 crates, all under MIT, Apache-2.0, their
alternatives, `Unlicense OR MIT`, `Zlib`, `BlueOak-1.0.0 OR MIT OR
Apache-2.0`, `MIT OR Apache-2.0 OR LGPL-2.1-or-later` (used under MIT or
Apache-2.0) or `(MIT OR Apache-2.0) AND Unicode-3.0` (`cargo metadata`,
2026-12-11). The pretrained models and photographs it is run on are fetched
on purpose by `fixtures/pretrained/fetch.mjs` and never committed; their
licences are in `fixtures/pretrained/manifest.json`.

Tools that build the release packages (`.github/workflows/release.yml`,
[releasing.md](releasing.md)), fetched by the Tauri CLI at build time; a part
of some of them ends up in a package:

| Tool | Used by | In the package | Licence |
| --- | --- | --- | --- |
| NSIS | the Windows `-setup.exe` | the installer's own code | zlib/libpng; parts bzip2 and CPL-1.0 |
| WiX Toolset 3 | the Windows `.msi` | the MSI's custom-action helpers | MS-RL |
| linuxdeploy, AppImage runtime (appimagetool) | the Linux `.AppImage` | the AppImage runtime | MIT |

Native libraries of a build with OpenCV (`native/opencv/vcpkg.json`, linked
statically; a distributed binary carries their notices, docs/opencv.md):

| Library | Version | Why | Licence |
| --- | --- | --- | --- |
| OpenCV (core, imgproc, …) | 4.14.0 | the operations behind `opencv.*` nodes | Apache-2.0, with BSD-style notices for bundled code |
| quirc | from the vcpkg baseline | QR-code decoding inside OpenCV | ISC |
| zlib | 1.4 | compression inside OpenCV's core | Zlib |

Native library for AI inference (loaded at run time by `ov-onnx` with the
`runtime` feature, never linked; fetched explicitly by
`native/onnxruntime/fetch.sh`; docs/onnxruntime.md, ADR 0048):

| Library | Version | Why | Licence |
| --- | --- | --- | --- |
| ONNX Runtime (CPU, official release archives) | 1.32.0 | ONNX model inference behind the `openvision.onnx` backend | MIT; bundled third-party code listed in the archive's `ThirdPartyNotices.txt` |
| ONNX Runtime WebGPU plugin execution provider (`Microsoft.ML.OnnxRuntime.EP.WebGpu` on nuget.org; optional, fetched by `native/onnxruntime/fetch-ep.mjs webgpu`, registered at run time, ADR 0060) | 0.6.0 | inference on a GPU through Direct3D 12 / Vulkan / Metal | MIT (package `LICENSE`); Dawn and other components listed in its `ThirdPartyNotices.txt`; the Windows files include Microsoft's `dxcompiler.dll` and the preview D3D12 Agility SDK |
| Microsoft Visual C++ runtime (`msvcp140.dll`, `msvcp140_1.dll`, `vcruntime140.dll`, `vcruntime140_1.dll`) | 14.x from the installed Visual Studio | copied app-local into the portable Windows package by `native/onnxruntime/package.mjs`; never committed | Microsoft Visual Studio redistributable files ("Distributable Code" of the Visual Studio licence) |

Frontend packages (`apps/desktop/package.json`):

| Package | Why | Licence |
| --- | --- | --- |
| svelte, vite, @sveltejs/vite-plugin-svelte | UI framework and build | MIT |
| typescript, svelte-check | type checking | Apache-2.0, MIT |
| tailwindcss, @tailwindcss/vite, tailwind-variants, cn | styling | MIT |
| @xyflow/svelte | node graph canvas | MIT |
| paneforge | resizable panels (shadcn-svelte `resizable`) | MIT |
| @lucide/svelte | icons | ISC |
| @fontsource-variable/geist, @fontsource-variable/geist-mono | the typefaces Geist and Geist Mono, shipped with the application | OFL-1.1 |
| @tauri-apps/api, @tauri-apps/plugin-dialog, @tauri-apps/cli | Tauri bindings and tooling | Apache-2.0 OR MIT |
| vitest, happy-dom, @testing-library/svelte, @testing-library/jest-dom | tests | MIT |

shadcn-svelte is not a dependency: its `button`, `input` and `resizable`
components are copied into `src/lib/components/ui` (MIT).

The `@tauri-apps/*` packages are pinned to the minor versions of the Rust
crates (`~2.11`, `~2.7`); Tauri refuses to build when they differ.

Licence review, 2026-12-08, from the declared licence of every resolved
package (`cargo metadata`, `pnpm licenses list`); no tool such as
`cargo-deny` enforces it yet.

- Headless crates: every transitive dependency offers MIT, Apache-2.0,
  BSD-3-Clause, Zlib, 0BSD or Unlicense terms (plus Unicode-3.0 for the data
  in `unicode-ident`).
- With the desktop shell (463 crates): the same, plus Unicode-3.0 (ICU data)
  and five crates under **MPL-2.0** pulled in by Tauri's web view stack
  (`cssparser`, `cssparser-macros`, `selectors`, `dtoa-short`, `option-ext`).
  MPL-2.0 is file-level copyleft: using these crates unmodified in an
  Apache-2.0 application is permitted; changes to *their* files would have
  to be published. They are not linked into the engine, SDK or CLI.
- npm, shipped in the application: MIT, ISC, BSD-3-Clause, Apache-2.0.
  Build and test tooling only: additionally BSD-2-Clause, BlueOak-1.0.0
  (`graceful-fs`) and MPL-2.0 (`lightningcss`, used by Tailwind at build
  time).

Not yet adopted, deliberately: Tokio, Rayon, tracing, OpenCV, SQLite, ONNX
Runtime, WebAssembly runtimes. Each is added with the first feature that
needs it.
