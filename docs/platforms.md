# Platforms

What runs where, what verifies it, and how to check a platform no CI job
drives. A build is not an interaction check: nothing here claims a platform
works because it compiles.

| Platform | Headless crates | Frontend | Desktop build | Desktop interaction |
| --- | --- | --- | --- | --- |
| Windows (CI `windows-latest`, development machine) | fmt, clippy, tests, example suites | check, test, build | `pnpm tauri build --debug --no-bundle`, adapter tests | the seventeen e2e scenarios over WebView2's DevTools protocol |
| Linux (CI `ubuntu-latest`, cloud container) | as on Windows | as on Windows | CI only (the container lacks GTK/WebKit) | none: WebKitGTK offers no DevTools protocol the scenarios can use |
| macOS (CI `macos-latest`, since 2026-12-09) | as on Windows | as on Windows (the frontend job runs on Linux; the desktop job builds it again on macOS) | CI only | none automated; the manual procedure below |

## Why there is no automated macOS interaction test

The scenarios in `apps/desktop/e2e` drive the application through the
Chrome DevTools protocol that WebView2 opens on a port in debug builds
(`OV_E2E_DEVTOOLS_PORT`). WKWebView on macOS has no such protocol; its Web
Inspector speaks a private protocol, and `tauri-driver` (WebDriver) is not
available for macOS. Driving the macOS application would need a different
harness (native UI automation), which is not part of Milestone 5.

## Manual procedure on macOS

Prerequisites: Xcode command line tools, Rust stable, Node 24, pnpm 12.

```sh
cd apps/desktop
pnpm install --frozen-lockfile
pnpm build
pnpm tauri build --debug --no-bundle
cd ../..
cargo build -p ov-cli
./target/debug/openvision-studio examples/vision-studio/part_check.ovflow.json examples/vision-studio/parts.ovdata.json
```

Check, and record the macOS version, the Mac model and the display scaling
with the result in `docs/roadmap.md`:

1. The graph shows the workflow; **Run** completes; the viewer shows the
   image with its overlay layers.
2. Zoom with the trackpad and the wheel, pan, `1` for 100 %: the readout
   under the pointer matches the pixel (Retina: ratio 2).
3. Drag an ROI handle; hold Shift (constraint); Cmd+Z undoes it (the
   shortcuts use Cmd where Windows uses Ctrl).
4. Dataset tab: rows show thumbnails; clicking a sample runs it; a batch
   keeps accepted, rejected and invalid apart.
5. Debug: a breakpoint pauses, F10 steps, the Debug tab shows values.
6. Graph: group, note, align, Cmd+C/Cmd+V, undo; save; the layout file
   holds the group and the note, the workflow file is unchanged.
7. Open and Save As use the native dialogs; paths with spaces work.

Until someone has done this, macOS is **untested**.
