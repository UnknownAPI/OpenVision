//! The ONNX Runtime backend (ADR 0048), compiled with the `runtime`
//! feature. ONNX Runtime is loaded once, at first use, from an explicit
//! path; a failure makes the backend unavailable with its reason.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ort::session::{RunOptions, Session, SessionInputValue};
use ort::value::{DynValue, TensorElementType, TensorRef, ValueType};
use ov_core::inference::contained;
use ov_core::{
    Availability, BackendDescription, Cancellation, CancellationToken, DeviceDescription,
    DeviceKind, Dim, ElementType, ExecutionInfo, HostData, HostSlice, InferenceBackend,
    InferenceError, InferenceSession, ModelArtifact, ModelFormatSupport, ModelSchema,
    SessionOptions, Tensor, TensorSpec,
};

use crate::proto::read_model_info;

pub const BACKEND: &str = "openvision.onnx";

/// The library file name per platform.
fn library_name() -> &'static str {
    if cfg!(windows) {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    }
}

/// A packaged library's integrity: when `<library>.sha256` lies beside it
/// (written by `native/onnxruntime/package.mjs`), the library's SHA-256
/// must be the one it records, or the library is not loaded. Without the
/// file nothing is checked (a developer's own library).
pub fn check_packaged_digest(library: &Path) -> Result<(), String> {
    let mut record = library.as_os_str().to_owned();
    record.push(".sha256");
    let record = PathBuf::from(record);
    let Ok(expected) = std::fs::read_to_string(&record) else {
        return Ok(());
    };
    let expected = expected.trim();
    let bytes =
        std::fs::read(library).map_err(|e| format!("cannot read {}: {e}", library.display()))?;
    let actual = ov_core::checksum::sha256_text(&bytes);
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "the packaged ONNX Runtime {} does not match its recorded digest ({} records {expected}, the file is {actual}); it is not loaded",
            library.display(),
            record.display()
        ))
    }
}

/// Where the library is: `OV_ONNXRUNTIME`, `ORT_DYLIB_PATH`, or beside the
/// executable (checked against its packaged digest). Never a bare-name
/// search of the system's library paths.
fn library_path() -> Result<PathBuf, String> {
    let mut tried = Vec::new();
    for var in ["OV_ONNXRUNTIME", "ORT_DYLIB_PATH"] {
        if let Some(value) = std::env::var_os(var).filter(|v| !v.is_empty()) {
            let path = PathBuf::from(value);
            if path.is_file() {
                return Ok(path);
            }
            tried.push(format!("{var}={} (no such file)", path.display()));
        }
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        let path = dir.join(library_name());
        if path.is_file() {
            check_packaged_digest(&path)?;
            return Ok(path);
        }
        tried.push(path.display().to_string());
    }
    Err(format!(
        "ONNX Runtime was not found ({}); set OV_ONNXRUNTIME to the library file, \
         or fetch it with native/onnxruntime/fetch.sh and source native/onnxruntime/env.sh",
        if tried.is_empty() {
            "nothing to try".to_string()
        } else {
            format!("tried {}", tried.join(", "))
        }
    ))
}

#[cfg(test)]
mod packaged {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::check_packaged_digest;

    #[test]
    fn a_packaged_library_must_match_its_recorded_digest() {
        let dir = std::env::temp_dir().join(format!("ov-onnx-digest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lib = dir.join("onnxruntime.dll");
        std::fs::write(&lib, b"library bytes").unwrap();
        // No record: a developer's library, not checked.
        assert!(check_packaged_digest(&lib).is_ok());
        let digest = ov_core::checksum::sha256_text(b"library bytes");
        std::fs::write(dir.join("onnxruntime.dll.sha256"), format!("{digest}\n")).unwrap();
        assert!(check_packaged_digest(&lib).is_ok());
        std::fs::write(&lib, b"library bytes, changed").unwrap();
        let refused = check_packaged_digest(&lib).unwrap_err();
        assert!(refused.contains("does not match"), "{refused}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

struct Runtime {
    environment: ort::environment::Environment,
    path: PathBuf,
    version: String,
    plugins: Vec<Plugin>,
}

/// A plugin execution provider library (ADR 0060): registered with the
/// environment when it is found, never searched for on the system.
struct Plugin {
    /// The execution provider it adds, as ONNX Runtime names it.
    provider: &'static str,
    /// The short name of its devices' ids (`webgpu:0`).
    short: &'static str,
    path: PathBuf,
    /// Registered, or why not.
    status: Result<(), String>,
}

/// The plugin execution providers OpenVision knows how to find: the
/// variable naming the library, and the file name beside the executable.
const PLUGINS: &[(&str, &str, &str, &str)] = &[(
    "WebGpuExecutionProvider",
    "webgpu",
    "OV_ONNXRUNTIME_EP_WEBGPU",
    if cfg!(windows) {
        "onnxruntime_providers_webgpu.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime_providers_webgpu.dylib"
    } else {
        "libonnxruntime_providers_webgpu.so"
    },
)];

static PLUGINS_DISABLED: AtomicBool = AtomicBool::new(false);

pub fn disable_plugins() {
    PLUGINS_DISABLED.store(true, Ordering::SeqCst);
}

pub fn plugins_configured() -> bool {
    if PLUGINS_DISABLED.load(Ordering::SeqCst) {
        return false;
    }
    let beside = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf));
    PLUGINS.iter().any(|&(_, _, var, file)| {
        std::env::var_os(var).is_some_and(|v| !v.is_empty())
            || beside.as_ref().is_some_and(|d| d.join(file).is_file())
    })
}

fn register_plugins(environment: &ort::environment::Environment) -> Vec<Plugin> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf));
    let mut plugins = Vec::new();
    if PLUGINS_DISABLED.load(Ordering::SeqCst) {
        return plugins;
    }
    for &(provider, short, var, file) in PLUGINS {
        let named = std::env::var_os(var)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let (path, packaged) = match (named, &beside) {
            (Some(path), _) => (path, false),
            (None, Some(dir)) if dir.join(file).is_file() => (dir.join(file), true),
            _ => continue,
        };
        let status = if !path.is_file() {
            Err(format!("{var}={} (no such file)", path.display()))
        } else if let Err(e) = if packaged {
            check_packaged_digest(&path)
        } else {
            Ok(())
        } {
            Err(e)
        } else {
            contained("registering an execution provider", || {
                environment
                    .register_ep_library(short, &path)
                    .map_err(|e| format!("ONNX Runtime refused `{}`: {e}", path.display()))
            })
            .map_err(|e| e.message)
            .and_then(|r| r)
        };
        plugins.push(Plugin {
            provider,
            short,
            path,
            status,
        });
    }
    plugins
}

/// A device of an execution provider other than the CPU's, with the id
/// OpenVision gives it: the provider's short name and its index among that
/// provider's devices.
struct EpDevice {
    id: String,
    /// Its position in the environment's enumeration.
    position: usize,
    provider: String,
    kind: DeviceKind,
    vendor: String,
    /// Its provider was registered by OpenVision (a plugin that loaded).
    enabled: bool,
}

fn ep_devices(runtime: &Runtime) -> Vec<EpDevice> {
    contained("devices", || {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        runtime
            .environment
            .devices()
            .enumerate()
            .filter_map(|(position, d)| {
                let ep = d.ep().ok()?.to_string();
                if ep == "CPUExecutionProvider" {
                    return None;
                }
                let plugin = runtime.plugins.iter().find(|p| p.provider == ep);
                let short = plugin.map_or_else(
                    || ep.trim_end_matches("ExecutionProvider").to_lowercase(),
                    |p| p.short.to_string(),
                );
                let n = counts.entry(short.clone()).or_default();
                let id = format!("{short}:{n}");
                *n += 1;
                let hardware = d.hardware_device();
                let kind = match hardware.ty() {
                    ort::memory::DeviceType::GPU => DeviceKind::Gpu,
                    ort::memory::DeviceType::NPU => DeviceKind::Npu,
                    ort::memory::DeviceType::CPU => DeviceKind::Cpu,
                    #[allow(unreachable_patterns)]
                    _ => DeviceKind::Other,
                };
                Some(EpDevice {
                    id,
                    vendor: hardware.vendor().unwrap_or("unknown vendor").to_string(),
                    position,
                    provider: ep,
                    kind,
                    enabled: plugin.is_some_and(|p| p.status.is_ok()),
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();

fn load() -> Result<Runtime, String> {
    let path = library_path()?;
    let environment = contained("loading ONNX Runtime", || {
        ort::init_from(&path)
            .map_err(|e| format!("cannot load `{}`: {e}", path.display()))?
            .with_name("openvision")
            .with_telemetry(false)
            .build()
            .map_err(|e| format!("cannot create the ONNX Runtime environment: {e}"))
    })
    .map_err(|e| e.message)??;
    // ort refuses a library older than the API it was built for (1.24
    // here) and does not expose the exact version without `unsafe`; the
    // build string names the commit ("ORT Build Info: git-branch=…,
    // git-commit-id=fab30a4, …").
    let commit = contained("ort::info", ort::info)
        .ok()
        .and_then(|info| {
            info.split(',')
                .find_map(|p| p.trim().strip_prefix("git-commit-id=").map(str::to_string))
        })
        .unwrap_or_else(|| "unknown".into());
    let version = format!("≥ 1.24 (commit {commit})");
    let plugins = register_plugins(&environment);
    Ok(Runtime {
        environment,
        path,
        version,
        plugins,
    })
}

fn runtime() -> Result<&'static Runtime, InferenceError> {
    RUNTIME
        .get_or_init(load)
        .as_ref()
        .map_err(|reason| InferenceError::new("backend-unavailable", reason.clone()))
}

fn element(ty: TensorElementType) -> Result<ElementType, String> {
    Ok(match ty {
        TensorElementType::Bool => ElementType::Bool,
        TensorElementType::Uint8 => ElementType::U8,
        TensorElementType::Int8 => ElementType::I8,
        TensorElementType::Uint16 => ElementType::U16,
        TensorElementType::Int16 => ElementType::I16,
        TensorElementType::Uint32 => ElementType::U32,
        TensorElementType::Int32 => ElementType::I32,
        TensorElementType::Uint64 => ElementType::U64,
        TensorElementType::Int64 => ElementType::I64,
        TensorElementType::Float16 => ElementType::F16,
        TensorElementType::Bfloat16 => ElementType::Bf16,
        TensorElementType::Float32 => ElementType::F32,
        TensorElementType::Float64 => ElementType::F64,
        other => return Err(format!("{other:?} tensor").to_lowercase()),
    })
}

fn spec(name: &str, ty: &ValueType) -> TensorSpec {
    let unsupported = |what: &str| TensorSpec {
        name: name.to_string(),
        element: None,
        unsupported: Some(what.to_string()),
        shape: None,
        description: String::new(),
    };
    match ty {
        ValueType::Tensor {
            ty,
            shape,
            dimension_symbols,
        } => {
            let dims = shape
                .iter()
                .enumerate()
                .map(|(i, &d)| {
                    if d >= 0 {
                        Dim::Fixed(d as u64)
                    } else {
                        match dimension_symbols.get(i).filter(|s| !s.is_empty()) {
                            Some(s) => Dim::Symbolic(s.clone()),
                            None => Dim::Dynamic,
                        }
                    }
                })
                .collect();
            match element(*ty) {
                Ok(e) => TensorSpec::new(name, e, dims),
                Err(what) => TensorSpec {
                    shape: Some(Vec::new()),
                    ..unsupported(&what)
                },
            }
        }
        ValueType::Sequence(_) => unsupported("sequence"),
        ValueType::Map { .. } => unsupported("map"),
        ValueType::Optional(_) => unsupported("optional"),
    }
}

fn ort_error(context: &str, e: impl std::fmt::Display) -> InferenceError {
    let message = e.to_string();
    let lower = message.to_lowercase();
    let code = if lower.contains("terminate") {
        "cancelled"
    } else if lower.contains("bad_alloc") || lower.contains("out of memory") {
        "out-of-memory"
    } else if lower.contains("no opset import for domain")
        || lower.contains("could not find an implementation")
        || lower.contains("is not a registered function")
        || lower.contains("unrecognized attribute")
        || lower.contains("not implemented")
    {
        "unsupported-operator"
    } else if context == "prepare" {
        "invalid-model"
    } else {
        "inference-failed"
    };
    InferenceError::new(code, format!("ONNX Runtime ({context}): {message}"))
}

/// Builds a session; ONNX Runtime gets the model and its external data
/// from memory and never opens a file.
/// ONNX Runtime's graph optimisation levels, by the name a session option
/// `optimization` gives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Optimization {
    Disable,
    Basic,
    Extended,
    /// Extended plus layout transformations (NCHWc): ORT_ENABLE_LAYOUT.
    Layout,
    All,
}

impl Optimization {
    pub const NAMES: [&'static str; 5] = ["disable", "basic", "extended", "layout", "all"];

    pub fn parse(name: &str) -> Result<Self, InferenceError> {
        Ok(match name {
            "disable" => Self::Disable,
            "basic" => Self::Basic,
            "extended" => Self::Extended,
            "layout" => Self::Layout,
            "all" => Self::All,
            other => {
                return Err(InferenceError::new(
                    "invalid-option",
                    format!(
                        "optimization `{other}` is not one of {}",
                        Self::NAMES.join(", ")
                    ),
                ));
            }
        })
    }

    fn level(self) -> ort::session::builder::GraphOptimizationLevel {
        use ort::session::builder::GraphOptimizationLevel as L;
        match self {
            Self::Disable => L::Disable,
            Self::Basic => L::Level1,
            Self::Extended => L::Level2,
            Self::Layout => L::Level3,
            Self::All => L::All,
        }
    }
}

fn commit(
    model: &ModelArtifact,
    optimization: Optimization,
    threads: u32,
) -> Result<Session, InferenceError> {
    commit_with(runtime()?, model, optimization, threads, None)
}

fn commit_with(
    runtime: &Runtime,
    model: &ModelArtifact,
    optimization: Optimization,
    threads: u32,
    device: Option<&EpDevice>,
) -> Result<Session, InferenceError> {
    let info = read_model_info(&model.bytes)
        .map_err(|e| InferenceError::new("invalid-model", format!("`{}`: {}", model.name, e.0)))?;
    // Every external file is read through the confined companion reader
    // before ONNX Runtime sees the model.
    let mut external = Vec::new();
    for file in &info.external_files {
        external.push((file.clone(), model.companion(file)?));
    }
    let prepare =
        |e: ort::Error<ort::session::builder::SessionBuilder>| ort_error("prepare", e.message());
    let mut builder =
        Session::builder(&runtime.environment).map_err(|e| ort_error("prepare", e))?;
    builder = builder
        .with_optimization_level(optimization.level())
        .map_err(prepare)?;
    // Its threads wait for work by turning in place, which is fast between the
    // operators of a run; after a run they would keep the processors from
    // everything else (measured: docs/performance.md).
    builder = builder
        .with_config_entry("session.force_spinning_stop", "1")
        .map_err(prepare)?;
    // ONNX Runtime would take one per processor, also where the process may not.
    let capacity = ov_core::threads::capacity();
    let threads = match threads as usize {
        0 if std::thread::available_parallelism().is_ok_and(|all| capacity < all.get()) => capacity,
        n => n,
    };
    if threads > 0 {
        builder = builder.with_intra_threads(threads).map_err(prepare)?;
    }
    for (name, bytes) in external {
        builder = builder
            .with_external_initializer_file_in_memory(&name, Arc::from(bytes))
            .map_err(prepare)?;
    }
    if let Some(device) = device {
        // Every node on that device or no session: ONNX Runtime must not
        // move a node it cannot place there to the CPU (ADR 0060).
        builder = builder.with_disable_cpu_fallback().map_err(prepare)?;
        let Some(found) = runtime.environment.devices().nth(device.position) else {
            return Err(InferenceError::new(
                "device-unavailable",
                format!("`{}` is no longer reported by ONNX Runtime", device.id),
            ));
        };
        builder = contained("appending an execution provider", || {
            builder
                .with_devices([found], None)
                .map_err(|e| e.message().to_string())
        })
        .map_err(|e| InferenceError::new("device-unavailable", e.message))?
        .map_err(|e| {
            InferenceError::new(
                "device-unavailable",
                format!("cannot use `{}` ({}): {e}", device.id, device.provider),
            )
        })?;
        return builder.commit_from_memory(&model.bytes).map_err(|e| {
            InferenceError::new(
                "device-unsupported-model",
                format!(
                    "`{}` cannot run every node of `{}` on {} and falling back to the CPU is \
                     disabled: {e}",
                    device.id, model.name, device.provider
                ),
            )
        });
    }
    builder
        .commit_from_memory(&model.bytes)
        .map_err(|e| ort_error("prepare", e))
}

/// The self-check's input: channel `c`, row `y`, column `x` of a
/// `[1, 2, 9, 9]` tensor, distinct values so that reading a wrong element
/// shows.
fn check_pixel(c: usize, y: usize, x: usize) -> f32 {
    ((c * 81 + y * 9 + x) % 23) as f32 * 0.25 + c as f32
}

/// The reference values of the self-check, computed here in f64.
fn check_reference(op: &str) -> Vec<f64> {
    let px = |c, y, x| f64::from(check_pixel(c, y, x));
    let mut out = Vec::new();
    for c in 0..2 {
        match op {
            "gap" | "gmp" => {
                let all = (0..9).flat_map(|y| (0..9).map(move |x| (y, x)));
                let values: Vec<f64> = all.map(|(y, x)| px(c, y, x)).collect();
                out.push(if op == "gap" {
                    values.iter().sum::<f64>() / 81.0
                } else {
                    values.iter().copied().fold(f64::MIN, f64::max)
                });
            }
            _ => {
                for oy in 0..4 {
                    for ox in 0..4 {
                        let window: Vec<f64> = (0..3)
                            .flat_map(|dy| (0..3).map(move |dx| (dy, dx)))
                            .map(|(dy, dx)| px(c, 2 * oy + dy, 2 * ox + dx))
                            .collect();
                        out.push(if op == "ap" {
                            window.iter().sum::<f64>() / 9.0
                        } else {
                            window.iter().copied().fold(f64::MIN, f64::max)
                        });
                    }
                }
            }
        }
    }
    out
}

/// Operators the loaded runtime computed wrongly, by ONNX operator name,
/// with what it gave: found once per process by running
/// [`crate::fixtures::pooling_self_check`] at two optimisation levels.
/// An error of the check itself counts against every operator it covers.
/// Runs a self-check model once at an optimisation level.
fn run_check(
    runtime: &Runtime,
    model: &ModelArtifact,
    level: Optimization,
    input: &str,
    shape: &[usize],
    data: Vec<f32>,
) -> Result<BTreeMap<String, Tensor>, String> {
    let x = Tensor::from_host(shape, HostData::from(data)).map_err(|e| e.to_string())?;
    let session = commit_with(runtime, model, level, 1, None).map_err(|e| e.message)?;
    let schema = schema(&session, model);
    let mut session = OnnxSession {
        session,
        schema,
        version: runtime.version.clone(),
        runs: 0,
        device: "cpu".into(),
        provider: "CPUExecutionProvider".into(),
        others: 0,
    };
    session
        .run(
            &BTreeMap::from([(input.to_string(), x)]),
            &CancellationToken::new(),
        )
        .map_err(|e| e.message)
}

/// Where a self-check output differs from its reference by more than
/// 1e-4, a description of it.
fn compare(
    outputs: &Result<BTreeMap<String, Tensor>, String>,
    port: &str,
    want: &[f64],
    what: &str,
) -> Option<String> {
    match outputs {
        Err(e) => Some(format!("the self-check could not run: {e}")),
        Ok(out) => match out.get(port).map(|t| t.head(usize::MAX)) {
            Some(Ok(v)) => {
                let got: Vec<f64> = v.into_iter().map(ov_core::Element::as_f64).collect();
                let wrong = got.len() != want.len()
                    || got.iter().zip(want).any(|(g, w)| (g - w).abs() > 1e-4);
                wrong.then(|| {
                    format!(
                        "gave {:?} for {:?} ({what})",
                        &got[..got.len().min(4)],
                        &want[..want.len().min(4)]
                    )
                })
            }
            _ => Some(format!("no output `{port}`")),
        },
    }
}

/// Checks the pooling operators of the loaded runtime once against
/// references worked out here (M6.5-M, docs/onnxruntime.md): a model with
/// a fixed `[1, 2, 9, 9]` input, and the probe model of the macOS arm64
/// defect, whose spatial size is symbolic, at 8×8 with three channels and
/// 7×7 with one. Each at optimisation levels `disable` and `layout`.
/// Returns, per ONNX operator found wrong, what it gave.
fn self_check(runtime: &Runtime) -> &'static BTreeMap<String, String> {
    static DEFECTS: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    DEFECTS.get_or_init(|| {
        let mut defects = BTreeMap::new();
        let fixed = ModelArtifact::new(
            "onnx",
            "pooling_self_check.onnx",
            crate::fixtures::pooling_self_check(),
            "self-check",
        );
        let mut data = Vec::with_capacity(162);
        for c in 0..2 {
            for y in 0..9 {
                for x in 0..9 {
                    data.push(check_pixel(c, y, x));
                }
            }
        }
        let probe = ModelArtifact::new(
            "onnx",
            "pool_probe.onnx",
            crate::fixtures::pool_probe(),
            "self-check",
        );
        for level in [Optimization::Disable, Optimization::Layout] {
            let outputs = run_check(runtime, &fixed, level, "x", &[1, 2, 9, 9], data.clone());
            for (port, op) in [
                ("gap", "GlobalAveragePool"),
                ("gmp", "GlobalMaxPool"),
                ("ap", "AveragePool"),
                ("mp", "MaxPool"),
            ] {
                let what = format!("fixed 1×2×9×9, optimisation {level:?}");
                if let Some(problem) = compare(&outputs, port, &check_reference(port), &what) {
                    defects.entry(op.to_string()).or_insert(problem);
                }
            }
            for (channels, size) in [(3usize, 8usize), (1, 7)] {
                let mut image = Vec::with_capacity(channels * size * size);
                let (mut mean, mut max) = (Vec::new(), Vec::new());
                for c in 0..channels {
                    let plane: Vec<f32> = (0..size * size)
                        .map(|i| check_pixel(c, i / size, i % size))
                        .collect();
                    mean.push(
                        plane.iter().map(|v| f64::from(*v)).sum::<f64>() / plane.len() as f64,
                    );
                    max.push(plane.iter().map(|v| f64::from(*v)).fold(f64::MIN, f64::max));
                    image.extend(plane);
                }
                let outputs = run_check(
                    runtime,
                    &probe,
                    level,
                    "image",
                    &[1, channels, size, size],
                    image,
                );
                let what = format!("symbolic 1×{channels}×{size}×{size}, optimisation {level:?}");
                for (port, op, want) in [
                    ("global", "GlobalAveragePool", &mean),
                    ("max", "GlobalMaxPool", &max),
                ] {
                    if let Some(problem) = compare(&outputs, port, want, &what) {
                        defects.entry(op.to_string()).or_insert(problem);
                    }
                }
            }
        }
        defects
    })
}

/// Refuses a model that uses an operator the runtime computed wrongly
/// (`runtime-defect`), so that a defective runtime never gives results
/// that look valid (M6.5-M, docs/onnxruntime.md).
pub fn refuse_defective(
    operators: &std::collections::BTreeSet<String>,
    defects: &BTreeMap<String, String>,
    runtime: &str,
) -> Result<(), InferenceError> {
    let affected: Vec<String> = operators
        .iter()
        .filter_map(|op| defects.get(op).map(|d| format!("{op} {d}")))
        .collect();
    if affected.is_empty() {
        return Ok(());
    }
    Err(InferenceError::new(
        "runtime-defect",
        format!(
            "ONNX Runtime {runtime} computes operators this model uses wrongly on this              platform, so it is not run: {}. Use the runtime pinned in              native/onnxruntime/manifest.json (docs/onnxruntime.md, known issues)",
            affected.join("; ")
        ),
    ))
}

fn schema(session: &Session, model: &ModelArtifact) -> ModelSchema {
    let mut metadata = BTreeMap::new();
    let mut external_files = Vec::new();
    if let Ok(info) = read_model_info(&model.bytes) {
        external_files = info.external_files.clone();
        metadata.insert("ir_version".into(), info.ir_version.to_string());
        if !info.producer.is_empty() {
            metadata.insert(
                "producer".into(),
                format!("{} {}", info.producer, info.producer_version)
                    .trim()
                    .to_string(),
            );
        }
        for (domain, version) in info.opsets {
            let domain = if domain.is_empty() {
                "ai.onnx".into()
            } else {
                domain
            };
            metadata.insert(format!("opset:{domain}"), version.to_string());
        }
    }
    ModelSchema {
        inputs: session
            .inputs()
            .iter()
            .map(|o| spec(o.name(), o.dtype()))
            .collect(),
        outputs: session
            .outputs()
            .iter()
            .map(|o| spec(o.name(), o.dtype()))
            .collect(),
        metadata,
        external_files,
    }
}

fn refuse_unsupported(schema: &ModelSchema) -> Result<(), InferenceError> {
    for s in schema.inputs.iter().chain(&schema.outputs) {
        if s.element.is_none() {
            return Err(InferenceError::new(
                "unsupported-model",
                format!(
                    "`{}` is a {}, which OpenVision's tensors cannot hold",
                    s.name,
                    s.unsupported.as_deref().unwrap_or("value")
                ),
            ));
        }
    }
    Ok(())
}

pub struct OnnxSession {
    session: Session,
    schema: ModelSchema,
    version: String,
    runs: u64,
    /// The device id and its execution provider.
    device: String,
    provider: String,
    /// The threads ONNX Runtime uses for a run besides the calling one.
    others: usize,
}

/// What is counted of the process's threads while a session of `threads` runs
/// on the processor; 0 threads: ONNX Runtime takes one per core.
fn others(threads: u32) -> usize {
    let capacity = ov_core::threads::capacity();
    let used = match threads as usize {
        0 => capacity,
        n => n.min(capacity),
    };
    used.saturating_sub(1)
}

fn shape_i64(t: &Tensor) -> Vec<i64> {
    t.shape().iter().map(|&d| d as i64).collect()
}

/// A host tensor from an ONNX Runtime output (copied: the runtime owns
/// its output buffers).
fn output(name: &str, value: &DynValue) -> Result<Tensor, InferenceError> {
    let fail = |e: ort::Error| ort_error("reading outputs", e);
    let ValueType::Tensor { ty, .. } = value.dtype() else {
        return Err(InferenceError::new(
            "unsupported-model",
            format!("output `{name}` is not a tensor"),
        ));
    };
    macro_rules! take {
        ($t:ty) => {{
            let (shape, data) = value.try_extract_tensor::<$t>().map_err(fail)?;
            (
                shape.iter().map(|&d| d as usize).collect::<Vec<_>>(),
                HostData::from(data.to_vec()),
            )
        }};
    }
    let (shape, data) = match ty {
        TensorElementType::Bool => take!(bool),
        TensorElementType::Uint8 => take!(u8),
        TensorElementType::Int8 => take!(i8),
        TensorElementType::Uint16 => take!(u16),
        TensorElementType::Int16 => take!(i16),
        TensorElementType::Uint32 => take!(u32),
        TensorElementType::Int32 => take!(i32),
        TensorElementType::Uint64 => take!(u64),
        TensorElementType::Int64 => take!(i64),
        TensorElementType::Float32 => take!(f32),
        TensorElementType::Float64 => take!(f64),
        TensorElementType::Float16 => {
            let (shape, data) = value.try_extract_tensor::<half::f16>().map_err(fail)?;
            let bits: Vec<u16> = data.iter().map(|v| v.to_bits()).collect();
            (
                shape.iter().map(|&d| d as usize).collect(),
                HostData::F16(Arc::new(bits)),
            )
        }
        TensorElementType::Bfloat16 => {
            let (shape, data) = value.try_extract_tensor::<half::bf16>().map_err(fail)?;
            let bits: Vec<u16> = data.iter().map(|v| v.to_bits()).collect();
            (
                shape.iter().map(|&d| d as usize).collect(),
                HostData::Bf16(Arc::new(bits)),
            )
        }
        other => {
            return Err(InferenceError::new(
                "unsupported-model",
                format!("output `{name}` is a {other:?} tensor"),
            ));
        }
    };
    Tensor::from_host(&shape, data)
        .map_err(|e| InferenceError::new("inference-failed", format!("output `{name}`: {e}")))
}

impl InferenceSession for OnnxSession {
    fn schema(&self) -> &ModelSchema {
        &self.schema
    }

    fn execution(&self) -> ExecutionInfo {
        let placement = if self.provider == "CPUExecutionProvider" {
            "every node on the CPU execution provider: no other was appended to this session"
                .to_string()
        } else {
            format!(
                "every node on {}: the session was created with falling back to the CPU \
                 disabled, so ONNX Runtime refused it unless it could place them all there",
                self.provider
            )
        };
        ExecutionInfo {
            device: self.device.clone(),
            provider: Some(self.provider.clone()),
            notes: vec![
                format!("ONNX Runtime {}", self.version),
                placement,
                format!("inference {} of this session", self.runs),
            ],
        }
    }

    fn cancellation(&self) -> Cancellation {
        Cancellation::DuringRun
    }

    fn run(
        &mut self,
        inputs: &BTreeMap<String, Tensor>,
        cancel: &CancellationToken,
    ) -> Result<BTreeMap<String, Tensor>, InferenceError> {
        self.runs += 1;
        // Contiguous host tensors whose buffers ONNX Runtime reads in place.
        let held: Vec<(String, Tensor)> = inputs
            .iter()
            .map(|(name, t)| {
                t.contiguous()
                    .map(|c| (name.clone(), c))
                    .map_err(|e| InferenceError::new("input-mismatch", format!("`{name}`: {e}")))
            })
            .collect::<Result<_, _>>()?;
        let mut halves: Vec<(String, Vec<i64>, Vec<half::f16>)> = Vec::new();
        let mut bhalves: Vec<(String, Vec<i64>, Vec<half::bf16>)> = Vec::new();
        for (name, t) in &held {
            match t.as_host_slice() {
                Some(HostSlice::F16(v)) => halves.push((
                    name.clone(),
                    shape_i64(t),
                    v.iter().map(|&b| half::f16::from_bits(b)).collect(),
                )),
                Some(HostSlice::Bf16(v)) => bhalves.push((
                    name.clone(),
                    shape_i64(t),
                    v.iter().map(|&b| half::bf16::from_bits(b)).collect(),
                )),
                _ => {}
            }
        }
        let fail = |e: ort::Error| ort_error("passing inputs", e);
        let mut values: Vec<(String, SessionInputValue<'_>)> = Vec::new();
        for (name, t) in &held {
            let shape = shape_i64(t);
            macro_rules! view {
                ($v:expr) => {
                    TensorRef::from_array_view((shape, &$v[..]))
                        .map_err(fail)?
                        .into()
                };
            }
            let value: SessionInputValue<'_> = match t.as_host_slice() {
                Some(HostSlice::Bool(v)) => view!(v),
                Some(HostSlice::U8(v)) => view!(v),
                Some(HostSlice::I8(v)) => view!(v),
                Some(HostSlice::U16(v)) => view!(v),
                Some(HostSlice::I16(v)) => view!(v),
                Some(HostSlice::U32(v)) => view!(v),
                Some(HostSlice::I32(v)) => view!(v),
                Some(HostSlice::U64(v)) => view!(v),
                Some(HostSlice::I64(v)) => view!(v),
                Some(HostSlice::F32(v)) => view!(v),
                Some(HostSlice::F64(v)) => view!(v),
                Some(HostSlice::F16(_) | HostSlice::Bf16(_)) => continue,
                None => {
                    return Err(InferenceError::new(
                        "inference-failed",
                        format!("`{name}` is not on the host"),
                    ));
                }
            };
            values.push((name.clone(), value));
        }
        for (name, shape, v) in &halves {
            values.push((
                name.clone(),
                TensorRef::from_array_view((shape.clone(), &v[..]))
                    .map_err(fail)?
                    .into(),
            ));
        }
        for (name, shape, v) in &bhalves {
            values.push((
                name.clone(),
                TensorRef::from_array_view((shape.clone(), &v[..]))
                    .map_err(fail)?
                    .into(),
            ));
        }
        let options = RunOptions::new().map_err(|e| ort_error("run options", e))?;
        let finished = AtomicBool::new(false);
        let names: Vec<String> = self.schema.outputs.iter().map(|o| o.name.clone()).collect();
        let session = &mut self.session;
        // A watcher asks ONNX Runtime to stop when the run is cancelled;
        // it stops at its next check between kernels.
        let _busy = ov_core::threads::occupy(self.others);
        let result = std::thread::scope(|scope| {
            let watcher = scope.spawn(|| {
                while !finished.load(Ordering::Acquire) {
                    if cancel.is_cancelled() {
                        let _ = options.terminate();
                        return;
                    }
                    std::thread::park_timeout(Duration::from_millis(5));
                }
            });
            let outcome = session
                .run_with_options(values, &options)
                .map_err(|e| ort_error("run", e))
                .and_then(|outputs| {
                    names
                        .iter()
                        .map(|name| {
                            let value = outputs.get(name).ok_or_else(|| {
                                InferenceError::new(
                                    "unexpected-output",
                                    format!("ONNX Runtime returned no `{name}`"),
                                )
                            })?;
                            Ok((name.clone(), output(name, value)?))
                        })
                        .collect::<Result<BTreeMap<_, _>, _>>()
                });
            finished.store(true, Ordering::Release);
            // Not at the end of its nap: that would be added to every inference.
            watcher.thread().unpark();
            outcome
        });
        if cancel.is_cancelled() {
            return Err(InferenceError::new("cancelled", "the run was cancelled"));
        }
        result
    }
}

/// The backend; ONNX Runtime is loaded on first use.
pub struct OnnxBackend;

impl InferenceBackend for OnnxBackend {
    fn describe(&self) -> BackendDescription {
        BackendDescription {
            id: BACKEND.into(),
            name: "ONNX Runtime".into(),
            version: format!(
                "ov-onnx {}, ort 2.0.0-rc.15 (ONNX Runtime ≥ 1.24)",
                env!("CARGO_PKG_VERSION")
            ),
            description:
                "Runs ONNX models with Microsoft ONNX Runtime, loaded at run time from an \
                          explicit path (ADR 0048). CPU execution provider."
                    .into(),
            formats: vec![ModelFormatSupport {
                format: "onnx".into(),
                suffixes: vec![".onnx".into()],
            }],
            element_types: vec![
                ElementType::Bool,
                ElementType::U8,
                ElementType::I8,
                ElementType::U16,
                ElementType::I16,
                ElementType::U32,
                ElementType::I32,
                ElementType::U64,
                ElementType::I64,
                ElementType::F16,
                ElementType::Bf16,
                ElementType::F32,
                ElementType::F64,
            ],
            dynamic_shapes: true,
            dynamic_batch: true,
            quantized_models: true,
            remote: false,
            limitations: vec![
                "the CPU execution provider, and the WebGPU plugin execution provider when its library is supplied (ADR 0060); a non-CPU device runs every node or none".into(),
                "string, sequence, map and optional values are refused".into(),
                "no custom-operator libraries are loaded".into(),
            ],
        }
    }

    fn availability(&self) -> Availability {
        match runtime() {
            Ok(r) => {
                let defects = self_check(r);
                let check = if defects.is_empty() {
                    "pooling self-check passed".to_string()
                } else {
                    format!(
                        "pooling self-check FAILED for {}: models using them are refused",
                        defects.keys().cloned().collect::<Vec<_>>().join(", ")
                    )
                };
                let plugins: Vec<String> = r
                    .plugins
                    .iter()
                    .map(|p| match &p.status {
                        Ok(()) => format!("{} registered from {}", p.provider, p.path.display()),
                        Err(e) => format!("{} not registered: {e}", p.provider),
                    })
                    .collect();
                Availability::Available {
                    detail: format!(
                        "ONNX Runtime {} from {}; {check}{}",
                        r.version,
                        r.path.display(),
                        if plugins.is_empty() {
                            String::new()
                        } else {
                            format!("; {}", plugins.join("; "))
                        }
                    ),
                }
            }
            Err(e) => Availability::Unavailable { reason: e.message },
        }
    }

    fn devices(&self) -> Vec<DeviceDescription> {
        let Ok(runtime) = runtime() else {
            return Vec::new();
        };
        let mut devices = vec![DeviceDescription {
            id: "cpu".into(),
            kind: DeviceKind::Cpu,
            name: "CPU".into(),
            provider: Some("CPUExecutionProvider".into()),
            memory_bytes: None,
            available: true,
            detail: String::new(),
        }];
        let reported = ep_devices(runtime).into_iter().map(|d| {
            let plugin = runtime.plugins.iter().find(|p| p.provider == d.provider);
            DeviceDescription {
                detail: match plugin {
                    Some(p) if p.status.is_ok() => format!(
                        "{} from {} (plugin execution provider, ADR 0060)",
                        d.provider,
                        p.path.display()
                    ),
                    _ => format!(
                        "reported by ONNX Runtime; {} is not enabled by OpenVision (ADR 0060)",
                        d.provider
                    ),
                },
                id: d.id,
                kind: d.kind,
                name: d.vendor,
                provider: Some(d.provider),
                memory_bytes: None,
                available: d.enabled,
            }
        });
        devices.extend(reported);
        devices
    }

    fn inspect(&self, model: &ModelArtifact) -> Result<ModelSchema, InferenceError> {
        let session = commit(model, Optimization::Disable, 1)?;
        Ok(schema(&session, model))
    }

    fn prepare(
        &self,
        model: &ModelArtifact,
        options: &SessionOptions,
    ) -> Result<Box<dyn InferenceSession>, InferenceError> {
        let runtime = runtime()?;
        let device = if options.device == "cpu" {
            None
        } else {
            let found = ep_devices(runtime)
                .into_iter()
                .find(|d| d.id == options.device);
            match found {
                Some(d) if d.enabled => Some(d),
                Some(d) => {
                    return Err(InferenceError::new(
                        "device-unavailable",
                        format!(
                            "device `{}` ({}) is not enabled by OpenVision",
                            d.id, d.provider
                        ),
                    ));
                }
                None => {
                    return Err(InferenceError::new(
                        "device-unavailable",
                        format!("ONNX Runtime reports no device `{}`", options.device),
                    ));
                }
            }
        };
        let optimization = match options.extra.get("optimization") {
            Some(name) => Optimization::parse(name)?,
            None => Optimization::Layout,
        };
        let info = read_model_info(&model.bytes).map_err(|e| {
            InferenceError::new("invalid-model", format!("`{}`: {}", model.name, e.0))
        })?;
        // The self-check is of the CPU provider; another device's kernels
        // are its own and are compared against the CPU in the tests.
        if device.is_none() {
            refuse_defective(&info.operators, self_check(runtime), &runtime.version)?;
        }
        let session = commit_with(
            runtime,
            model,
            optimization,
            options.threads,
            device.as_ref(),
        )?;
        let schema = schema(&session, model);
        refuse_unsupported(&schema)?;
        Ok(Box::new(OnnxSession {
            session,
            schema,
            version: runtime.version.clone(),
            runs: 0,
            others: if device.is_none() {
                others(options.threads)
            } else {
                0
            },
            device: device
                .as_ref()
                .map_or_else(|| "cpu".to_string(), |d| d.id.clone()),
            provider: device.map_or_else(|| "CPUExecutionProvider".to_string(), |d| d.provider),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_using_a_defective_operator_is_refused() {
        let defects = BTreeMap::from([(
            "GlobalAveragePool".to_string(),
            "gave [0.0] for [1.0]".to_string(),
        )]);
        let uses = |ops: &[&str]| ops.iter().map(|s| (*s).to_string()).collect();
        let err = refuse_defective(&uses(&["Conv", "GlobalAveragePool"]), &defects, "1.32.0")
            .unwrap_err();
        assert_eq!(err.code, "runtime-defect");
        assert!(err.message.contains("GlobalAveragePool"), "{}", err.message);
        assert!(refuse_defective(&uses(&["Conv", "ReduceMean"]), &defects, "1.32.0").is_ok());
        assert!(
            refuse_defective(&uses(&["GlobalAveragePool"]), &BTreeMap::new(), "1.32.0").is_ok()
        );
    }

    #[test]
    fn the_self_check_references_are_worked_out_independently() {
        // Channel 0 holds (y·9 + x) mod 23 · 0.25: the first 3 × 3 window
        // holds 0, 1, 2, 9, 10, 11, 18, 19, 20 (all < 23) · 0.25.
        let ap = check_reference("ap");
        assert!((ap[0] - 90.0 * 0.25 / 9.0).abs() < 1e-12);
        let mp = check_reference("mp");
        assert!((mp[0] - 20.0 * 0.25).abs() < 1e-12);
        assert_eq!(check_reference("gap").len(), 2);
    }
}
