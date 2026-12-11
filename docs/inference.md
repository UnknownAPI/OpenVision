# Inference

How workflows run models. Decision and alternatives:
[ADR 0047](adr/0047-inference-backends.md). Tensors are described in
[tensors.md](tensors.md). Implemented in M6.5-B with one backend: the
example extension's reference interpreter, which is **not** a neural
network. ONNX Runtime follows in M6.5-C.

## Backends

- **What a backend is.** An extension registers a backend with
  `Registrar::register_inference_backend`. A backend describes:
  - its formats and the file suffixes that go with them;
  - the element types it accepts and its support for dynamic shapes and
    batches;
  - whether it runs remotely, and its limitations;
  - its availability (or the reason it is unavailable);
  - its devices, each with a kind, provider, memory and whether it is
    usable now.
- **Naming.** A backend's id is in its extension's namespace
  (`example.reference`). Discovery calls are contained: a backend that
  panics is reported unavailable.
- **Discovery** runs nothing. Three ways to list the backends:

  ```sh
  ov backends            # text; --json for programs (schema openvision.backends)
  ```

  - `Catalog::backends` for the desktop;
  - MCP `search_catalog` with kind `backends`;
  - `ov nodes --json` (`backends`).
- **Stages of a backend.** Reports distinguish:
  1. registered;
  2. available, meaning loadable;
  3. a device available.

  Whether a model is compatible is known only from `ai.model.inspect`.
  Whether it actually ran, and where, is known only from `ai.infer`'s
  `backend`, `device`, `provider` and `notes` outputs.

## Nodes (`openvision.ai`)

| Node | What it does |
| --- | --- |
| `ai.model.load` | Reads a model file (≤ 2 GiB, not through a symbolic link) with a checksum. The format comes from the suffix or is given. External data is read only by plain name from the model's folder. |
| `ai.model.inspect` | Inputs and outputs as `ai.tensor_spec` structures (name, element type, fixed lengths with −1 where they vary, dimension names), and the backend that read them. Prepares nothing. |
| `ai.tensor_map.single`, `make`, `insert`, `get`, `names` | Build and read named tensors. |
| `ai.infer` | Runs a model on a tensor map (described below). |

`ai.infer` does the following, in order:
1. **Chooses a backend:** the one named, or the first available one that
   reads the model's format, in id order.
2. **Requires the device** (`cpu` by default) to exist and be usable. It
   never falls back to another device.
3. **Reuses a prepared session or prepares one.** At most four per node,
   least recently used first out, cleared by a reset.
4. **Checks the inputs:** names, element types, ranks, fixed dimensions,
   and symbolic dimensions consistent across inputs.
5. **Runs the model.**
6. **Checks the outputs** the same way.
7. **Reports** the backend, device, provider and notes.

A failure is an invalid run. A cancelled run never publishes outputs.

## Cancellation

Each session says what it can do:
- `between_runs`: an inference in progress runs to its end;
- `during_run`: the backend checks the token while it runs. The reference
  backend checks between its steps.

`ai.infer` checks before it starts and again after the backend returns.
A result that finishes after cancellation is discarded.

## Models are untrusted

- **Reading.** `ai.model.load` bounds the file size and refuses symbolic
  links.
- **External data.**
  - A backend reads external data only through
    `ModelArtifact::companion`. It accepts plain file names in the model's
    folder: no directories, `..`, absolute or drive paths, and no links.
  - Tested with `../outside.npy`, `/etc/passwd` and `C:\x.npy`
    (`models_are_read_safely`).
- **Not a sandbox.** In-process native inference cannot be sandboxed. The
  limits above stop file escapes, not a malicious native runtime. Isolated
  workers remain possible behind the same contract.

## Example

[`examples/inference`](../examples/inference) runs
`affine.exmodel.json`, a program of the reference backend:
- `y = x · scale + bias`, with the bias read from `bias.npy` beside the
  model;
- `total = Σ y` over the last axis.

It has two named inputs (`scale` is not an image) and two outputs, with a
symbolic `batch` dimension. Its test suite expects totals [322.5, 655.5],
worked out by hand. It also expects `device-unavailable` for the declared
but unusable `example-accelerator:0`, and `model-not-found`.

## Not yet

- **Real neural networks.** ONNX Runtime arrives in M6.5-C.
- **Model resources and typed functions.** Versioned model resources and
  a generated typed function per model arrive in M6.5-D. Until then,
  workflows build tensor maps explicitly.
- **Device policies.** Fallback policies with reporting arrive in M6.5-J.
- **Remote backends.** Remote backends at contract level arrive in
  M6.5-J.
