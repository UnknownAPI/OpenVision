# Security review: models, resources and native inference (M6.5)

What OpenVision does with model files, model resources and the native
inference runtime it loads, what is checked, by which test, and what is
not protected. Reviewed on 2026-12-11 against the code of the M6.5
branch.

**In-process native inference is not an isolation boundary.** ONNX
Runtime, its plugin execution providers and OpenCV run inside the
OpenVision process with its rights. OpenVision checks what it can see
before handing a file over (format, size, links, names, checksums) and
contains Rust panics; it cannot make a native library safe against a
file crafted to exploit it, and a crash there ends the process. A model
from an untrusted source should be opened in a process (or machine) that
may be lost.

## Model files and resources

| Threat | Protection | Evidence |
| --- | --- | --- |
| A model file that runs code when imported | ONNX models are data: OpenVision reads the protobuf itself (`ov_onnx::proto`) and hands the bytes to ONNX Runtime. No pickle, Python, TorchScript or other executable format is read. No custom-operator library is ever registered, so an operator of a custom domain has no implementation: ONNX Runtime refuses the session and the error is mapped to `unsupported-operator` | `unsupported_models_are_refused_with_their_reason` (ov-onnx); backend limitations in `ov backends` |
| Malformed or truncated models | Parsed by OpenVision's reader first (`invalid-model`); what passes is handed to ONNX Runtime, whose errors are mapped to stable codes; panics in Rust are contained | `malformed_models_are_refused_with_a_code_and_never_panic` (ov-onnx, `--features runtime`): 420 truncations, byte corruptions and random files of a real model → 369 `invalid-model`, 8 `unsupported-operator`, 5 `inference-failed`, 38 still valid (and run); no panic, no crash |
| Oversized files | A model is read with a bound (2 GiB, `MAX_MODEL_BYTES`), refused from its size before reading (`model-too-large`), and also if it grows while read; resource files have their own bound | `a_model_file_is_bounded_and_never_read_through_a_link` (ov-ai) |
| Symbolic links | A model or resource file that is a link is refused, never followed (`external-data-refused`; resource files: "links are not followed") | the same test; its link case needs the privilege to create links (Windows: Developer Mode or administrator) and was **skipped** on the development machine, which lacks it: it runs in the Linux CI |
| External-data paths (`../x`, absolute, drive letters, `\`) | External data is read only as a plain file name beside the model, through a confined reader, and given to ONNX Runtime in memory: ONNX Runtime never opens a path from the model | `external_data_is_read_only_beside_the_model_and_handed_over_in_memory`, `companion_files_are_plain_names_only` |
| Path traversal in resources | A resource's companion files must be plain names (`ov_core::persistence::is_plain_file_name`), checked when the resource is read and written | `ov-engine/src/resource_files.rs`; tests in `ov-core` persistence |
| Corrupted or replaced resources | Every file of a model resource (the model and each external-data file) is verified by SHA-256 against the resource file when opened (`checksum-mismatch`), and served from memory afterwards: a file changed after opening is never read. Whether an opened model may be used again is decided by the content of its files, never by size and times (`ov_core::file_key`) | `ov-ai/tests/inference.rs` (`checksum-mismatch` for a changed model and a changed external file) |
| Model metadata granting rights | Nothing reads permissions, paths or settings from a model: its metadata fills descriptive fields only (labels, licence, task). What an agent may do comes from the host (docs/agent-permissions.md); resources a node acts on come from the host (`RunOptions::resources`), never from a name in a model or workflow; the network is never used by inference | code review; ADR 0055 (remote backends exist only when the host creates one, with an explicit data-sharing acknowledgement) |
| Unsupported operators and types | Refused with their reason before or at session creation (`unsupported-operator`, `unsupported-model` for strings, sequences, maps, optionals) | `unsupported_models_are_refused_with_their_reason` |
| A runtime giving wrong results | The CPU runtime's pooling self-check refuses models using a defective operator (`runtime-defect`; macOS arm64, docs/onnxruntime.md) | `a_model_using_a_defective_operator_is_refused`, CI on macOS |

## The native runtime and plugins

| Threat | Protection | Evidence |
| --- | --- | --- |
| Loading an unexpected library | ONNX Runtime and plugin execution providers are loaded only from a path named by a variable (`OV_ONNXRUNTIME`, `ORT_DYLIB_PATH`, `OV_ONNXRUNTIME_EP_WEBGPU`) or from beside the executable; the system's library search is never used for them | `library_path`, `register_plugins` (ov-onnx) |
| A packaged library replaced or damaged | A library found beside the executable is hashed and refused if it no longer matches its `<library>.sha256` | `a_packaged_library_must_match_its_recorded_digest`; `native/onnxruntime/smoke.mjs` (a one-byte change is refused). The digest is **not a signature**: whoever can write the folder can rewrite it too |
| Downloads | Nothing is downloaded at build or run time. `fetch.sh` and `fetch-ep.mjs` are run explicitly and verify size and SHA-256 / SHA-512 recorded from GitHub and nuget.org | `native/onnxruntime/manifest.json` |
| Telemetry | ONNX Runtime's telemetry is disabled when the environment is created | `load` (ov-onnx) |
| A strict GPU request silently on the CPU | A session on a non-CPU device runs every node there or is refused (`device-unsupported-model`); only `prefer`/`automatic` fall back, recorded | ADR 0060; `a_gpu_session_runs_every_node_on_the_gpu_or_is_refused`; `verify.mjs devices` |
| Native code writing into a protocol stream | `ov --json` isolates a run with a plugin in a child process; `ov-mcp` registers no plugin | ADR 0060 |

## Training (M8.5)

| Threat | Protection | Evidence |
| --- | --- | --- |
| A dataset, workflow or model bringing a program with it | Workers are found beside the program and in `OV_TRAINING_WORKERS` only, never in the current folder or an opened file | `find` (`ov-train/src/worker.rs`) |
| Code in a checkpoint or in weights to begin with | Checkpoints are read with `weights_only`; networks come from ONNX files and are rebuilt from their operators; nothing of a model repository is run | `graph.py`, `train.py`; `test_worker.py` |
| Something fetched unasked | The worker opens no connection; weights are files the user has, checked by SHA-256; `setup` names addresses and sizes and needs `--yes` | `test_worker.py` |
| Pictures leaving the computer | A remote backend needs a person's leave for that backend and that data, by checksum; both ends accept the own computer only, so that another one needs a tunnel | `ov-train/tests/remote.rs` |
| Locked samples in a training | Refused before anything is read; the worker's folder does not contain them | `a_locked_partition_is_never_learned_from` |
| Agents training or releasing | `--allow-training`; releasing, deleting and sending need a person | `ov-mcp/tests/training.rs` |
| Processes left behind | The worker ends when its input closes, and with its children after a cancellation it does not answer | `ov-train/tests/worker.rs` |

**A worker is not a sandbox.** It runs with the rights of the user; the clean
environment and the working folder prevent accidents only.

## Not protected, or not verified

- Exploits of ONNX Runtime, its providers, GPU drivers or OpenCV through a
  crafted file (see the first paragraph). The mutation test is a smoke
  test, not fuzzing: it does not use coverage guidance, sanitizers or
  large corpora.
- Resource exhaustion inside ONNX Runtime: a valid model can ask for large
  intermediate tensors; the size bound applies to files, not to what a
  graph allocates. Run budgets (`--max-duration-ms`) and cancellation stop
  a run between and during inferences, not an allocation.
- Code signing of the packaged executables and libraries.
- Symbolic links on Windows (the test case was skipped, see above).
