# ADR 0060 — Plugin execution providers: WebGPU, all nodes or none

- Status: accepted (M6.5 completion)
- Refines: ADR 0055 (device selection, fallback), ADR 0048 (ONNX Runtime)

## Context

ADR 0055 gave inference its device policies (`exact`, `cpu_only`,
`provider`, `prefer`, `automatic`), the recorded fallback and the stages
of reporting, but no hardware: the official ONNX Runtime package is CPU
only, and the devices ONNX Runtime reported were listed as unavailable.

ONNX Runtime 1.32 distributes its GPU providers as *plugin* execution
providers, libraries registered at run time with
`RegisterExecutionProviderLibrary`. The WebGPU plugin 0.6.0 is matched to
1.32.0, MIT-licensed, published on nuget.org with a recorded SHA-512, and
runs on any Direct3D 12 (Windows), Vulkan (Linux) or Metal (macOS) GPU,
including the integrated Intel GPU of the development machine. `ort`
2.0.0-rc.15 wraps registration (`Environment::register_ep_library`) and
appending a device (`SessionBuilder::with_devices`) without `unsafe` on
our side.

ONNX Runtime, given a device, places on it the nodes its provider
supports and silently places the rest on the CPU. The brief requires that
a strict GPU request never executes on the CPU silently.

## Alternatives

1. **DirectML** (`Microsoft.ML.OnnxRuntime.DirectML`): Windows only, in
   sustained engineering, a separate runtime build rather than a plugin;
   no 1.32 package was found.
2. **CUDA plugin** (0.4.0): needs an NVIDIA GPU and the CUDA runtime;
   none on the development machine.
3. **Partial placement, reported.** Allow ONNX Runtime to put unsupported
   nodes on the CPU and report it. ONNX Runtime does not name them in
   its error or through an API `ort` wraps; the assignment API would need
   `unsafe` calls. A report could only say "some nodes may be on the CPU",
   which is not a placement report.
4. **All nodes or none** (chosen): a session on a non-CPU device is
   created with `session.disable_cpu_ep_fallback = 1`.

## Decision

- **Registration.** `ov-onnx` registers a known plugin when its library is
  named by its variable (`OV_ONNXRUNTIME_EP_WEBGPU`) or lies beside the
  executable (checked against `<library>.sha256` like the runtime). Never
  a search of the system. Nothing is downloaded at build or run time:
  `native/onnxruntime/fetch-ep.mjs webgpu` fetches the pinned package
  (`manifest.json`, `execution_providers`) and verifies size and SHA-512.
  A plugin that fails to register is reported in the availability detail.
- **Devices.** Devices of a registered plugin are available, with ids
  `<short>:<n>` (`webgpu:0`: provider short name, index among its
  devices) and the vendor as name; others ONNX Runtime reports stay
  listed as unavailable.
- **All nodes or none.** A session on such a device disables the CPU
  fallback. If ONNX Runtime cannot place every node there, preparation
  fails with **`device-unsupported-model`**. `ai.infer` then follows its
  policy: `exact` and `provider` fail; `prefer` and `automatic` retry on
  the CPU and record the reason in `fallback` (ADR 0055). A session that
  exists reports its device and provider, and its notes say every node is
  on that provider.
- **The CPU self-check** (pooling, ADR 0048 known issues) applies to CPU
  sessions; GPU kernels are compared against the CPU in the tests.
- **Standard output.** A plugin is native code and may print to standard
  output (the WebGPU plugin prints an Agility SDK note when Windows
  Developer Mode is off). Through the shared C runtime that cannot be
  redirected without `unsafe`. Therefore:
  - `ov … --json`, when a plugin is configured, runs the command as a
    child whose standard output goes to standard error and whose JSON
    document comes back through a file (`OV_JSON_TO`); the parent prints
    exactly that document and returns the child's exit code
    (`isolation-failed` if it could not);
  - `ov-mcp`, whose standard output is the protocol, registers no plugin
    (`ov_onnx::disable_plugins`): its inference is CPU only;
  - the desktop application has no protocol on standard output.

## Consequences

- Verified on Windows x64 with an Intel integrated GPU (Core Ultra 7
  356H, driver 32.0.101.8356): docs/onnxruntime.md, "Execution
  providers". Only models every node of which WebGPU supports run there:
  of the pretrained models only SqueezeNet f32 does; int8 SqueezeNet,
  FCN, SSD, Mask R-CNN and PP-OCRv5 are refused under `exact` and fall
  back, recorded, under `prefer`.
- The portable package stays CPU only; the plugin is optional and is not
  packaged by default.
- macOS: the plugin exists for osx-arm64, but the runtime is refused there
  (ADR 0048 known issues), so nothing is claimed.

## Open questions

- Partial placement with a per-node report, once the assignment API is
  reachable without `unsafe` (a safe wrapper in `ort`).
- Packaging the plugin (with `dxcompiler.dll`, and
  `msvcp140_atomic_wait.dll` which it imports) as an option of
  `package.mjs`.
- CUDA on NVIDIA hardware, which was not available.
