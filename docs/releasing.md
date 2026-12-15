# Releasing

`.github/workflows/release.yml` builds the release packages of every
platform in two variants, smoke-tests each package on the runner that built
it, and collects them with a checksum file into a **draft** GitHub release.
Nothing is published by the workflow: a person reviews the draft and
publishes it.

## Variants

| Variant | Build | Native libraries in the package |
| --- | --- | --- |
| `standard` | the default build (`pnpm tauri build`, `cargo build --release -p ov-cli`) | none |
| `full` | `--features opencv,onnx` on the application and the CLI | OpenCV 4.14.0 and what vcpkg builds with it, linked statically (docs/opencv.md); the pinned ONNX Runtime of `native/onnxruntime/manifest.json`, loaded at run time from beside the executable (docs/onnxruntime.md) |

A full package needs nothing downloaded or installed at run time: `ov-onnx`
looks for the library beside the executable (and nowhere on the system's
library path) and refuses one that no longer matches its `<library>.sha256`.
The ONNX Runtime licence and third-party notices, the `copyright` file vcpkg
installs with each port linked into OpenCV, and a combined
`THIRD-PARTY-NOTICES.txt` travel in `licences/`. A standard package carries
neither library nor their notices.

## Platforms and packages

GitHub's standard runners: Windows x64 (`windows-latest`), macOS arm64
(`macos-latest`) and Linux x64 (`ubuntu-latest`, Ubuntu 24.04, so the Linux
programs need its glibc or newer). Intel macOS, Windows arm64 and Linux
aarch64 are not built (no Intel macOS ONNX Runtime archive is pinned).

Every file name states version, OS, architecture and variant:

| File | What |
| --- | --- |
| `openvision-studio-<v>-windows-x64-<variant>-setup.exe`, `.msi` | the desktop application, NSIS and MSI installers |
| `openvision-studio-<v>-macos-arm64-<variant>.dmg` | the desktop application, disk image |
| `openvision-studio-<v>-linux-x64-<variant>.deb`, `.rpm`, `.AppImage` | the desktop application |
| `openvision-cli-<v>-<os>-<arch>-<variant>.zip` / `.tar.gz` | `ov`, the licence, a README and, full, the runtime library and notices |
| `openvision-<v>-<os>-x64-full-portable.zip` / `.tar.gz` | Windows and Linux, full only: the portable folder of `native/onnxruntime/package.mjs` (application, `ov`, runtime; on Windows the Visual C++ runtime app-local) |
| `openvision-<v>-SHA256SUMS.txt` | the SHA-256 of every other file (`sha256sum -c`) |

Where the full variant puts the runtime library, beside the executable:
Windows installers in the installation folder (Tauri resources); the macOS
application in `Contents/MacOS` (`bundle.macOS.files`), notices in
`Contents/Resources/licences`; deb, rpm and AppImage in `/usr/bin` next to
`openvision-studio`, notices in `/usr/share/doc/openvision-studio/licences`.
The AppImage carries the library without its `.sha256` record: linuxdeploy
rewrites the search path of every library it packs, so the bytes differ from
the digest taken before. The image is read-only and listed in the checksum
file as a whole.
`native/release/release.mjs stage` writes this as a Tauri configuration that
the build merges with `--config`; `tauri.conf.json` itself is unchanged.

Not done: code signing and notarisation (Windows SmartScreen and macOS
Gatekeeper warn; the CLI README says how to clear macOS's quarantine), an
updater, and the Visual C++ runtime in the Windows installers and CLI archive
(only the portable folder carries it; most Windows systems have it).

## How a release is made

1. Set the version in `Cargo.toml` (`[workspace.package]`),
   `apps/desktop/src-tauri/tauri.conf.json` and `apps/desktop/package.json`;
   they must agree, or the workflow stops.
2. Push a tag naming it: `v0.2.0`, or `v0.2.0-rc.1` for a pre-release of it.
   A tag that names another version stops the workflow.
3. The workflow builds the six combinations, smoke-tests them and creates a
   draft release for the tag (a pre-release when the version has a `-`). Run
   again for the same tag, it replaces the files of that draft; a published
   release is never changed.
4. Review the draft (files, checksums, notes) and publish it by hand.

Run by hand (*Actions → Release → Run workflow*, any branch the workflow file
exists on) it builds a development version `<version>-dev.<commit>`; the
packages are the run's artifacts, and only with *draft_release* ticked also a
draft pre-release named `v<version>-dev.<commit>`. A pull request that changes
the release machinery (the workflow, the shared setup actions,
`native/release`, the portable package scripts, `tauri.conf.json`) runs the
same builds and smoke tests without a release.

## Smoke tests

On each runner, after the build:

- `native/release/smoke.mjs`: the CLI archive unpacked into a temporary folder
  and run with an environment that names no ONNX Runtime and has only the
  system on PATH: `ov --version` is the workspace version; `ov backends`
  finds ONNX Runtime beside `ov` (full) or none (standard); the
  `foreground-ratio` suite passes, and for full also the ONNX Runtime
  (`onnx_inference`, `classify_brightness`) and OpenCV (`opencv_edges`)
  suites; on Linux `ldd` resolves every library. The application bundles
  unpacked — Windows: NSIS installed silently into a temporary folder, MSI
  extracted; macOS: the disk image mounted; Linux: deb and AppImage
  extracted, the rpm listed — hold the executable and, full, the runtime
  library beside it with a matching digest (the AppImage: present, without a
  record), none in standard.
- Full, Windows and Linux: `native/onnxruntime/package.mjs` and
  `smoke.mjs` (docs/onnxruntime.md, "A portable package"): discovery, three
  ONNX suites, a tampered library refused, and on Windows the packaged
  release application started and opening its window. Driving it to run
  inference is reported as skipped there (`OV_SMOKE_APP=window`): a release
  build opens its debugging endpoint only through
  `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`, which hosted runners do not honour.
  Run `smoke.mjs` without the variable on a Windows desktop for that check.

The applications are not started on Linux and macOS (no display on the
runners), so a bundle there is checked for its contents, not driven.

## Shared setup

`release.yml` and `ci.yml` set up the same toolchains through composite
actions in `.github/actions/`:

- `setup-desktop`: the Tauri system libraries on Linux (plus packages the
  caller names), pnpm at the version of `package.json`, Node 24.
- `setup-opencv`: libclang (the pinned, checksum-verified LLVM on Windows,
  apt's on Linux, Xcode's on macOS) and the OpenCV of
  `native/opencv/vcpkg.json`, cached by the manifest's hash; sets
  `OV_OPENCV_ROOT` and `OV_LLVM_BIN` for `native/opencv/env.sh`.
- `setup-onnxruntime`: `native/onnxruntime/fetch.sh` with the archive cached
  by the manifest's hash.

Release builds use no Rust build cache: each package is built from clean
sources. The OpenCV install tree and the ONNX Runtime archive are cached
(restored from the default branch's caches when a tag builds).

## Locally

The scripts run on a developer machine as in CI (from the repository root,
after `native/onnxruntime/fetch.sh` and with `OV_OPENCV_ROOT` set for the
full variant):

```sh
node native/release/release.mjs stage --variant full --stage target/release-stage
(cd apps/desktop && pnpm tauri build --features opencv,onnx --config ../../target/release-stage/tauri.release.json)
cargo build --release -p ov-cli --features opencv,onnx
node native/release/release.mjs collect --variant full --version 0.1.0 --stage target/release-stage --out target/release-out
node native/release/smoke.mjs --variant full --version 0.1.0 --out target/release-out
```

On Windows the smoke test installs the NSIS package into a temporary folder
and uninstalls it again.
