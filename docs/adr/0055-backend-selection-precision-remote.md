# ADR 0055 — Device selection, fallback, precision and remote backends

Status: accepted (2026-12-11, M6.5-J). Specification:
[m6.5-deep-learning-inference.md](../specifications/m6.5-deep-learning-inference.md)
§6, "Hardware and backend selection". Builds on ADR 0047 and 0048.

## Context

Until now `ai.infer` took one device id and refused any other: correct,
but a workflow could not say "use the GPU if there is one". Three needs
follow from the specification:

- **Selection.** Workflows must state a policy (CPU only, a device, a
  provider, preferred with fallback, automatic). A fallback must be
  visible, and a required device must never silently become the CPU.
- **Precision.** Lower-precision and quantised models must be evaluated
  with numbers, not assumed equivalent.
- **Remote inference.** Any future remote backend must obey one contract:
  models referenced rather than uploaded, named tensors in binary,
  timeouts, cancellation, explicit permission, no secrets in workflows,
  and no fallback to another service.

There is no accelerator runtime in this environment: the ONNX Runtime
archive used is CPU-only, and no GPU execution provider can be verified.

## Alternatives

- **A device "auto" string.** It would hide the rule and give no place for
  a fallback reason. Rejected in favour of a policy enum and explicit
  outputs.
- **Fallback inside each backend.** Every backend would invent its own
  rules. Rejected: the policy is applied in one SDK function, the same for
  every backend.
- **A concrete remote protocol** (gRPC, HTTP, a vendor API). This would
  couple the SDK to a provider. Rejected: the SDK defines messages and a
  transport trait, and hosts supply the transport.

## Decision

- **`ov_core::inference::DevicePolicy`** (SDK 0.9.0):
  - `Exact(device)`: that device or `device-unavailable`.
  - `CpuOnly`: the first available CPU device.
  - `Provider(name)`: the first available device of that execution
    provider, or `device-unavailable`.
  - `Prefer(device)`: that device if available, else the first available
    CPU, with the reason recorded as the fallback.
  - `Automatic`: the documented rule is the first available device of
    kind GPU, then NPU, then other, in the backend's order; else the CPU.
    It never picks a remote device: a local workflow stays local.
- **`choose_device`** applies a policy to a backend's devices and returns
  a `DeviceChoice`:
  - the requested policy, in words;
  - the chosen device;
  - the fallback reason, if any;
  - why each other device was passed over.

  Only `Prefer` and `Automatic` allow a fallback (`allows_fallback`).
  When preparing the session on the chosen non-CPU device fails, `ai.infer`
  retries on the CPU only under those two policies, and records the
  preparation error as the fallback.
- **The six stages are reported where they are known:**

  | Stage | Where it is reported |
  | --- | --- |
  | installed, loadable | backend availability |
  | device available | `DeviceDescription::available` and its detail |
  | model compatible | `inspect`, schema checks |
  | session prepared | `prepare`, or the fallback reason |
  | actually executed | `ExecutionInfo` (device, provider, notes) after the run |

  `ai.infer` outputs the requested policy, the device it actually ran on,
  the provider, the fallback (empty when there was none) and the backend's
  notes. A backend never claims an operator placement it cannot see.
- **Precision.**
  - Quantisation stays inside the model: QDQ or QLinear operators, with
    their scale and zero point as initialisers. Tensors keep their own
    quantisation metadata (ADR 0046).
  - Nothing is quantised implicitly.
  - Evaluation compares outputs and predictions of the f32 and
    lower-precision forms of one model against hand values. A constructed
    model with 8-bit activations is in `ov_onnx::fixtures`, and the
    numbers are in `docs/inference.md`.
- **`ov_core::inference::remote`:**
  - **Messages.** A binary envelope (`OVRI`, version, a JSON header,
    `.npy` tensors) with three exchanges:
    - `status`: capabilities, devices, and the models the server holds,
      with their checksum and schema;
    - `run`: a model referenced by checksum, and named input tensors;
    - an error reply with a stable code.
  - **`RemoteTransport`**, supplied by the host: one call, given the
    request bytes, a timeout and a cancellation token. It fails with
    `unreachable`, `timeout`, `cancelled` or `refused`.
  - **`RemoteBackend`** is an `InferenceBackend` with `remote: true` and
    devices of kind `remote`.
    - It is created only from a `RemoteConfig`:
      - an endpoint;
      - the *name* of a credential the host resolves, never the secret;
      - a timeout;
      - request and response size limits;
      - an explicit data-sharing acknowledgement (`remote-not-permitted`
        without it).
    - It never uploads a model: a model the server does not hold is
      `remote-model-unknown`.
    - Transport failures are `remote-unavailable` and `remote-timeout`.
      Nothing selects another backend after a failure.
  - **`RemoteServer`** answers these messages from any local backend. It
    is the reference against which the contract is tested over a loopback
    transport; it is not a production service. Nothing in OpenVision
    registers a remote backend by itself.

## Consequences

- **Compatibility.** `ai.infer` gains a `policy` input (default `exact`,
  the earlier behaviour), a `provider` input, and `requested` and
  `fallback` outputs. Existing workflows run unchanged.
- **Accelerated inference** has its architecture (policy, stages,
  fallback, reporting) but no verified hardware. The ONNX backend lists
  the devices ONNX Runtime reports, as unavailable, because no execution
  provider other than the CPU is enabled in this build. The missing
  pieces, stated precisely:
  - a GPU-enabled ONNX Runtime package (CUDA, DirectML or Core ML);
  - a machine with that hardware;
  - session options that append the provider.
- **SDK 0.9.0.** The example extension proves the remote contract: its
  reference backend is served over a loopback transport and run through
  `ai.infer`.

## Open questions

- Appending execution providers in `ov-onnx` once a GPU build and hardware
  are available (M17 for advanced GPU work).
- Per-operator placement reports from ONNX Runtime profiling.
- Streaming and chunked transfer for very large tensors over a remote
  transport.
