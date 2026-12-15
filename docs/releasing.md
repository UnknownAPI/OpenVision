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

Every application bundle also installs `ov` beside the application's
executable (a Tauri sidecar), so an installation has the CLI and, in the full
variant, the CLI uses the same runtime library as the application.

Where the full variant puts the runtime library, beside the executables:
Windows installers in the installation folder (Tauri resources); the macOS
application in `Contents/MacOS` (`bundle.macOS.files`), notices in
`Contents/Resources/licences`; deb, rpm and AppImage in `/usr/bin` next to
`openvision-studio` and `ov`, notices in
`/usr/share/doc/openvision-studio/licences`.
`native/release/release.mjs stage` writes this as a Tauri configuration that
the build merges with `--config`; `tauri.conf.json` itself is unchanged.

## Integrity

- **Upstream.** `native/onnxruntime/fetch.sh` checks the ONNX Runtime archive
  against the size and SHA-256 pinned in `manifest.json`; `release.mjs
  stage` checks it once more before taking the library from it and records
  the library's digest (`upstream.json` in the stage folder). OpenCV is built
  from the vcpkg baseline pinned in `native/opencv/vcpkg.json`.
- **In the packages.** Beside the library, `<library>.sha256` holds that
  digest; `ov-onnx` refuses a library that does not match it. This holds for
  the Windows installers, the macOS application, deb, rpm, the CLI archives and
  the portable folders.
- **The AppImage is transformed.** linuxdeploy rewrites the search path
  (`RUNPATH`) of every library it packs, so the library in the AppImage is
  not the upstream file, and it carries no `.sha256` record (a record of the
  upstream digest would refuse it; one of the transformed file would vouch for
  nothing upstream). Instead the smoke test proves the transformation: every
  section of the upstream library other than the dynamic tables is in the
  AppImage's library with the same bytes (code, data, relocations, hash
  tables); the dynamic symbols (name, binding, type, section, value, size, in
  order) and the symbol versions are the same by name; and the dynamic entries
  are the same but the search path (`$ORIGIN/../lib`) and the addresses of
  the tables linuxdeploy's patchelf moved (it moves `.dynsym` and
  `.gnu.hash` and rebuilds `.dynstr`, run 49560985171). And the AppImage's
  own `ov` runs inference with it. The AppImage file as a whole is in the checksum
  file.
- **The release files.** Each build job records the SHA-256 of exactly the
  files it smoke-tested; the release job checks the downloaded files against
  those records before it writes `openvision-<v>-SHA256SUMS.txt`, and after
  creating or updating the draft it downloads the draft's files again and
  checks them against that file (`sha256sum -c --strict`).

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

On each runner, after the build, every package is used the way a person would
get it, with an environment that names no ONNX Runtime and has only the
system on PATH (no Rust, Node, repository or vcpkg tree):

| Package | How it is opened | Started |
| --- | --- | --- |
| CLI archive | unpacked | — |
| Windows NSIS | installed silently into a temporary folder, uninstalled after | yes: the window must open |
| Windows MSI | administrative installation (extracted) | no |
| macOS disk image | mounted read-only | yes: must still run after 20 s (no window check) |
| deb, rpm | extracted (`dpkg-deb`, `rpm2cpio`) | deb: yes, under Xvfb, the window must open |
| AppImage | `--appimage-extract` | yes, under Xvfb, the window must open |

The `ov` of each package then runs from where the package put it
(`native/release/smoke.mjs`):

- `ov --version` is the version of the sources;
- **discovery**: `ov backends` loads ONNX Runtime from beside that `ov`
  (full) or has none (standard);
- **ONNX Runtime inference** (full): the `onnx_inference` and
  `classify_brightness` suites, with their expected outputs;
- **OpenCV** (full): the `opencv_edges` suite (Canny edges), and
  `hybrid-ai/segment_and_measure` (a model segments, OpenCV measures);
- core suites (`foreground_ratio`, `dimensional_inspection`) in both
  variants; in standard, an OpenCV workflow is refused with an answer (exit 1
  or 2), not a crash; standard jobs never fetch ONNX Runtime or build
  OpenCV, so nothing optional is on those runners;
- the runtime library matches its digest record (the AppImage: see
  Integrity); on Linux `ldd` resolves every library of `ov`.

The application itself, on Windows (NSIS installation, MSI, portable folder),
in its check mode `openvision-studio --check <workflow>`: one run without a
window through the session the application uses (its registry and
extensions, ONNX Runtime found beside the executable, OpenCV as linked),
printing one `openvision.desktop-check` document (the run report with
`schema` and `schema_version`; exit 0 completed, 1 not, 2 not carried out). It
takes one workflow path and nothing else. Full: ONNX Runtime classification
(`dark`, 0.96705, computed by hand) and OpenCV Canny edges (122 px), and in a
copy of the installation without the runtime library the classification
fails, so the bundled library is the one that ran it. Standard: the
foreground-ratio example (12 px, 0.75), and an OpenCV workflow refused with
an answer.

For the full variant on Windows and Linux also `native/onnxruntime/package.mjs`
and `smoke.mjs` (docs/onnxruntime.md, "A portable package"): discovery, three
ONNX suites, a tampered library refused, and on Windows the packaged
application classifying with ONNX Runtime in its check mode and opening its
window.

## Verification limits

- **The user interface of a release build is verified by start-up only.**
  Its web view is not driven in CI: a release build opens no debugging
  endpoint of its own (`lib.rs` `context` adds one only to debug builds,
  deliberately, so that nothing ships a remote-debugging switch), and on the
  hosted Windows runners WebView2 took none from outside either. Run
  49547966837 recorded the browser process of the packaged application
  started with the application's own arguments only
  (`--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection`) and no
  `DevToolsActivePort`, both with `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`
  and with WebView2's registry loader override
  (`HKCU\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments`).
  What is verified instead: the application binary runs workflows with its
  bundled libraries in its headless check mode (`openvision-studio --check
  <workflow>`, below), and the installed application starts and opens its
  window (Windows, Linux) or keeps running (macOS). The UI path itself is
  covered by the debug-build end-to-end scenarios of ci.yml, and on a Windows
  desktop `node native/onnxruntime/smoke.mjs` (without `OV_SMOKE_APP`)
  drives the packaged release application's UI through inference.
- The check mode runs on Windows packages only (NSIS, MSI, portable); on
  Linux and macOS the inference and OpenCV checks run through the `ov`
  installed beside the application, with the same library.
- macOS: the application is checked to keep running, not for its window.
- The MSI and rpm are extracted, not installed with `msiexec /i` or `rpm -i`.
- **Unsigned.** Nothing is code-signed or notarised: Windows SmartScreen and
  macOS Gatekeeper warn, and macOS quarantines a downloaded file (the CLI
  README says how to clear it). There is no updater.
- **Not built:** Intel macOS (no Intel macOS ONNX Runtime archive is pinned),
  Windows arm64 and Linux aarch64.
- Linux packages need Ubuntu 24.04's glibc or newer.
- The Visual C++ runtime is in the portable Windows folder only; the
  installers and the CLI archive need it installed (most Windows systems
  have it; the runners do, so its absence is not tested).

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
cargo build --release -p ov-cli --features opencv,onnx
node native/release/release.mjs stage --variant full --stage target/release-stage
(cd apps/desktop && pnpm tauri build --features opencv,onnx --config ../../target/release-stage/tauri.release.json)
node native/release/release.mjs collect --variant full --version 0.1.0 --stage target/release-stage --out target/release-out
node native/release/smoke.mjs --variant full --version 0.1.0 --out target/release-out --stage target/release-stage
```

On Windows the smoke test installs the NSIS package into a temporary folder
and uninstalls it again.
