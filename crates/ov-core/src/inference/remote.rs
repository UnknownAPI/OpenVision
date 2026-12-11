//! The contract a remote inference backend follows (ADR 0055).
//!
//! The SDK defines the messages, a transport trait the host implements,
//! a backend that speaks them and a reference server that answers them
//! from any local backend. It names no protocol and no provider; nothing
//! registers a remote backend by itself.
//!
//! - **Envelope:** `OVRI`, a little-endian `u16` protocol version, a `u32`
//!   header length, a JSON header, then each tensor as a `u64` length and
//!   its `.npy` bytes, in the order the header names them.
//! - **Models are referenced by checksum and never uploaded.**
//! - **Failures are final:** a transport failure is an error of this
//!   backend; nothing selects another backend after it.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::{
    Availability, BackendDescription, Cancellation, DeviceDescription, DeviceKind, ExecutionInfo,
    InferenceBackend, InferenceError, InferenceSession, ModelArtifact, ModelFormatSupport,
    ModelSchema, SessionOptions,
};
use crate::cancel::CancellationToken;
use crate::tensor::{ElementType, Tensor};

/// The envelope's first bytes.
pub const MAGIC: &[u8; 4] = b"OVRI";
/// The version of the messages; a server refuses others.
pub const PROTOCOL_VERSION: u16 = 1;

/// A request's header.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Request {
    /// Capabilities, devices and models.
    Status,
    /// Runs a model the server holds on named tensors.
    Run {
        /// The model's checksum.
        model: String,
        /// The input names, in the order of the tensors that follow.
        inputs: Vec<String>,
        device: String,
        threads: u32,
    },
}

/// A model a server holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RemoteModel {
    pub checksum: String,
    pub name: String,
    pub format: String,
    pub schema: ModelSchema,
}

/// What a server says about itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerStatus {
    /// The backend behind it and its version.
    pub backend: String,
    pub version: String,
    pub devices: Vec<DeviceDescription>,
    pub models: Vec<RemoteModel>,
}

/// A response's header.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Response {
    Status(ServerStatus),
    Outputs {
        /// The output names, in the order of the tensors that follow.
        names: Vec<String>,
        execution: RemoteExecution,
    },
    Error {
        code: String,
        message: String,
    },
}

/// Where the server ran a model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RemoteExecution {
    pub device: String,
    pub provider: Option<String>,
    pub notes: Vec<String>,
}

/// Writes an envelope.
pub fn encode<H: Serialize>(header: &H, tensors: &[&Tensor]) -> Result<Vec<u8>, InferenceError> {
    let json = serde_json::to_vec(header)
        .map_err(|e| InferenceError::new("remote-malformed", e.to_string()))?;
    let mut out = Vec::with_capacity(10 + json.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&PROTOCOL_VERSION.to_le_bytes());
    let length = u32::try_from(json.len())
        .map_err(|_| InferenceError::new("remote-malformed", "the header is too large"))?;
    out.extend_from_slice(&length.to_le_bytes());
    out.extend_from_slice(&json);
    for t in tensors {
        let npy = t
            .to_npy()
            .map_err(|e| InferenceError::new("remote-malformed", e.to_string()))?;
        out.extend_from_slice(&(npy.len() as u64).to_le_bytes());
        out.extend_from_slice(&npy);
    }
    Ok(out)
}

fn malformed(what: &str) -> InferenceError {
    InferenceError::new("remote-malformed", format!("malformed message: {what}"))
}

fn take<'a>(bytes: &mut &'a [u8], n: usize, what: &str) -> Result<&'a [u8], InferenceError> {
    if bytes.len() < n {
        return Err(malformed(what));
    }
    let (head, rest) = bytes.split_at(n);
    *bytes = rest;
    Ok(head)
}

/// Reads an envelope: its header and every tensor after it.
pub fn decode<H: DeserializeOwned>(mut bytes: &[u8]) -> Result<(H, Vec<Tensor>), InferenceError> {
    if take(&mut bytes, 4, "magic")? != MAGIC {
        return Err(malformed("not an OpenVision inference message"));
    }
    let version = take(&mut bytes, 2, "version")?;
    let version = u16::from_le_bytes([version[0], version[1]]);
    if version != PROTOCOL_VERSION {
        return Err(InferenceError::new(
            "remote-version",
            format!("protocol version {version}, expected {PROTOCOL_VERSION}"),
        ));
    }
    let length = take(&mut bytes, 4, "header length")?;
    let length = u32::from_le_bytes([length[0], length[1], length[2], length[3]]) as usize;
    let header: H = serde_json::from_slice(take(&mut bytes, length, "header")?)
        .map_err(|e| malformed(&e.to_string()))?;
    let mut tensors = Vec::new();
    while !bytes.is_empty() {
        let n = take(&mut bytes, 8, "tensor length")?;
        let mut le = [0u8; 8];
        le.copy_from_slice(n);
        let n = usize::try_from(u64::from_le_bytes(le)).map_err(|_| malformed("tensor length"))?;
        let npy = take(&mut bytes, n, "tensor")?;
        tensors.push(Tensor::from_npy(npy).map_err(|e| malformed(&e.to_string()))?);
    }
    Ok((header, tensors))
}

/// Why a transport could not deliver a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportError {
    /// No connection (network down, host unknown, refused connection).
    Unreachable(String),
    /// No answer within the timeout.
    Timeout,
    /// The caller cancelled.
    Cancelled,
    /// The other side refused the call (authentication, quota, policy).
    Refused(String),
}

/// Carries one request to a server and its response back. Supplied by the
/// host: HTTP, a socket, a queue … The SDK knows none of them.
pub trait RemoteTransport: Send + Sync {
    fn call(
        &self,
        request: Vec<u8>,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>, TransportError>;
}

/// What a host must state before anything leaves the machine.
#[derive(Clone)]
pub struct RemoteConfig {
    /// The backend's identifier in the registry (`acme.remote`).
    pub id: String,
    /// Where the transport connects; shown in reports.
    pub endpoint: String,
    /// The model formats the server runs (`onnx`).
    pub formats: Vec<String>,
    /// The *name* of a credential the host resolves for the transport;
    /// never the secret itself.
    pub credential: Option<String>,
    pub timeout: Duration,
    pub max_request_bytes: usize,
    pub max_response_bytes: usize,
    /// The person or policy accepted that input tensors are sent to the
    /// endpoint. Without it no backend is made (`remote-not-permitted`).
    pub data_sharing_acknowledged: bool,
}

impl fmt::Debug for RemoteConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteConfig")
            .field("id", &self.id)
            .field("endpoint", &self.endpoint)
            .field("credential", &self.credential)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

/// An inference backend whose models run on a server, through a
/// host-supplied transport.
pub struct RemoteBackend {
    config: RemoteConfig,
    transport: Arc<dyn RemoteTransport>,
}

fn transport_error(e: TransportError, endpoint: &str) -> InferenceError {
    match e {
        TransportError::Unreachable(why) => InferenceError::new(
            "remote-unavailable",
            format!("`{endpoint}` is unreachable: {why}"),
        ),
        TransportError::Timeout => InferenceError::new(
            "remote-timeout",
            format!("`{endpoint}` did not answer in time"),
        ),
        TransportError::Cancelled => InferenceError::new("cancelled", "the call was cancelled"),
        TransportError::Refused(why) => InferenceError::new(
            "remote-refused",
            format!("`{endpoint}` refused the call: {why}"),
        ),
    }
}

impl RemoteBackend {
    /// Fails with `remote-not-permitted` unless data sharing is
    /// acknowledged, and with `invalid-options` for an empty endpoint or
    /// a zero timeout or limit.
    pub fn new(
        config: RemoteConfig,
        transport: Arc<dyn RemoteTransport>,
    ) -> Result<Self, InferenceError> {
        if !config.data_sharing_acknowledged {
            return Err(InferenceError::new(
                "remote-not-permitted",
                format!(
                    "sending tensors to `{}` needs an explicit data-sharing acknowledgement",
                    config.endpoint
                ),
            ));
        }
        if config.endpoint.trim().is_empty()
            || config.timeout.is_zero()
            || config.max_request_bytes == 0
            || config.max_response_bytes == 0
        {
            return Err(InferenceError::new(
                "invalid-options",
                "a remote backend needs an endpoint, a timeout and size limits",
            ));
        }
        Ok(Self { config, transport })
    }

    fn call<H: Serialize>(
        &self,
        header: &H,
        tensors: &[&Tensor],
        cancel: &CancellationToken,
    ) -> Result<(Response, Vec<Tensor>), InferenceError> {
        let request = encode(header, tensors)?;
        if request.len() > self.config.max_request_bytes {
            return Err(InferenceError::new(
                "remote-request-too-large",
                format!(
                    "the request is {} bytes; the limit is {}",
                    request.len(),
                    self.config.max_request_bytes
                ),
            ));
        }
        let response = self
            .transport
            .call(request, self.config.timeout, cancel)
            .map_err(|e| transport_error(e, &self.config.endpoint))?;
        if response.len() > self.config.max_response_bytes {
            return Err(InferenceError::new(
                "remote-response-too-large",
                format!(
                    "the response is {} bytes; the limit is {}",
                    response.len(),
                    self.config.max_response_bytes
                ),
            ));
        }
        let (header, tensors) = decode::<Response>(&response)?;
        if let Response::Error { code, message } = header {
            return Err(InferenceError::new(
                "remote-failed",
                format!("`{}` answered `{code}`: {message}", self.config.endpoint),
            ));
        }
        Ok((header, tensors))
    }

    /// Asks the server for its status.
    pub fn status(&self) -> Result<ServerStatus, InferenceError> {
        match self.call(&Request::Status, &[], &CancellationToken::new())? {
            (Response::Status(s), _) => Ok(s),
            _ => Err(malformed("expected a status")),
        }
    }

    fn model(&self, model: &ModelArtifact) -> Result<(ServerStatus, RemoteModel), InferenceError> {
        let status = self.status()?;
        let found = status
            .models
            .iter()
            .find(|m| m.checksum == model.checksum)
            .cloned()
            .ok_or_else(|| {
                InferenceError::new(
                    "remote-model-unknown",
                    format!(
                        "`{}` does not hold `{}` ({}); models are never uploaded",
                        self.config.endpoint, model.name, model.checksum
                    ),
                )
            })?;
        Ok((status, found))
    }

    fn remote_devices(&self, status: &ServerStatus) -> Vec<DeviceDescription> {
        status
            .devices
            .iter()
            .map(|d| DeviceDescription {
                kind: DeviceKind::Remote,
                detail: format!(
                    "{} {} at `{}`{}",
                    d.name,
                    match d.kind {
                        DeviceKind::Cpu => "(CPU)",
                        DeviceKind::Gpu => "(GPU)",
                        DeviceKind::Npu => "(NPU)",
                        DeviceKind::Remote | DeviceKind::Other => "",
                    },
                    self.config.endpoint,
                    if d.detail.is_empty() {
                        String::new()
                    } else {
                        format!("; {}", d.detail)
                    }
                ),
                ..d.clone()
            })
            .collect()
    }
}

impl InferenceBackend for RemoteBackend {
    fn describe(&self) -> BackendDescription {
        BackendDescription {
            id: self.config.id.clone(),
            name: "Remote inference".into(),
            version: format!("protocol {PROTOCOL_VERSION}"),
            description: format!(
                "Runs models held by `{}` through a host-supplied transport. Input tensors \
                 leave this machine; models are referenced by checksum and never uploaded.",
                self.config.endpoint
            ),
            formats: self
                .config
                .formats
                .iter()
                .map(|f| ModelFormatSupport {
                    format: f.clone(),
                    suffixes: Vec::new(),
                })
                .collect(),
            element_types: ElementType::ALL.to_vec(),
            dynamic_shapes: true,
            dynamic_batch: true,
            quantized_models: true,
            remote: true,
            limitations: vec![
                "the server decides what it supports; this backend learns it from the status"
                    .into(),
            ],
        }
    }

    fn availability(&self) -> Availability {
        match self.status() {
            Ok(s) => Availability::Available {
                detail: format!("{} {} at `{}`", s.backend, s.version, self.config.endpoint),
            },
            Err(e) => Availability::Unavailable { reason: e.message },
        }
    }

    fn devices(&self) -> Vec<DeviceDescription> {
        self.status()
            .map(|s| self.remote_devices(&s))
            .unwrap_or_default()
    }

    fn inspect(&self, model: &ModelArtifact) -> Result<ModelSchema, InferenceError> {
        Ok(self.model(model)?.1.schema)
    }

    fn prepare(
        &self,
        model: &ModelArtifact,
        options: &SessionOptions,
    ) -> Result<Box<dyn InferenceSession>, InferenceError> {
        let (status, remote) = self.model(model)?;
        if !status
            .devices
            .iter()
            .any(|d| d.id == options.device && d.available)
        {
            return Err(InferenceError::new(
                "device-unavailable",
                format!(
                    "`{}` has no available device `{}`",
                    self.config.endpoint, options.device
                ),
            ));
        }
        Ok(Box::new(RemoteSession {
            backend: RemoteBackend {
                config: self.config.clone(),
                transport: self.transport.clone(),
            },
            checksum: remote.checksum,
            schema: remote.schema,
            options: options.clone(),
            execution: ExecutionInfo {
                device: options.device.clone(),
                provider: None,
                notes: vec![format!("runs remotely at `{}`", self.config.endpoint)],
            },
        }))
    }
}

struct RemoteSession {
    backend: RemoteBackend,
    checksum: String,
    schema: ModelSchema,
    options: SessionOptions,
    execution: ExecutionInfo,
}

impl InferenceSession for RemoteSession {
    fn schema(&self) -> &ModelSchema {
        &self.schema
    }

    fn execution(&self) -> ExecutionInfo {
        self.execution.clone()
    }

    fn cancellation(&self) -> Cancellation {
        Cancellation::DuringRun
    }

    fn run(
        &mut self,
        inputs: &BTreeMap<String, Tensor>,
        cancel: &CancellationToken,
    ) -> Result<BTreeMap<String, Tensor>, InferenceError> {
        let request = Request::Run {
            model: self.checksum.clone(),
            inputs: inputs.keys().cloned().collect(),
            device: self.options.device.clone(),
            threads: self.options.threads,
        };
        let tensors: Vec<&Tensor> = inputs.values().collect();
        match self.backend.call(&request, &tensors, cancel)? {
            (Response::Outputs { names, execution }, tensors) if names.len() == tensors.len() => {
                let endpoint = &self.backend.config.endpoint;
                let mut notes = vec![format!("ran remotely at `{endpoint}`")];
                notes.extend(execution.notes);
                self.execution = ExecutionInfo {
                    device: execution.device,
                    provider: execution.provider,
                    notes,
                };
                Ok(names.into_iter().zip(tensors).collect())
            }
            _ => Err(malformed("expected as many outputs as names")),
        }
    }
}

/// Prepared sessions by model checksum, device and threads.
type Sessions = BTreeMap<(String, String, u32), Box<dyn InferenceSession>>;

/// Answers the messages from a local backend and the models it holds: the
/// reference the contract is tested against, for example over a loopback
/// transport. Not a production service.
pub struct RemoteServer {
    backend: Arc<dyn InferenceBackend>,
    models: BTreeMap<String, ModelArtifact>,
    sessions: Mutex<Sessions>,
}

impl RemoteServer {
    pub fn new(backend: Arc<dyn InferenceBackend>, models: Vec<ModelArtifact>) -> Self {
        Self {
            backend,
            models: models
                .into_iter()
                .map(|m| (m.checksum.clone(), m))
                .collect(),
            sessions: Mutex::new(BTreeMap::new()),
        }
    }

    /// Answers one request; failures are error responses, never a panic.
    pub fn handle(&self, request: &[u8], cancel: &CancellationToken) -> Vec<u8> {
        let answer = self.answer(request, cancel).unwrap_or_else(|e| {
            (
                Response::Error {
                    code: e.code.to_string(),
                    message: e.message,
                },
                Vec::new(),
            )
        });
        let tensors: Vec<&Tensor> = answer.1.iter().collect();
        encode(&answer.0, &tensors).unwrap_or_default()
    }

    fn answer(
        &self,
        request: &[u8],
        cancel: &CancellationToken,
    ) -> Result<(Response, Vec<Tensor>), InferenceError> {
        let (header, tensors) = decode::<Request>(request)?;
        let description = super::contained("describe", || self.backend.describe())?;
        match header {
            Request::Status => {
                let devices = super::contained("devices", || self.backend.devices())?;
                let models = self
                    .models
                    .values()
                    .map(|m| {
                        Ok(RemoteModel {
                            checksum: m.checksum.clone(),
                            name: m.name.clone(),
                            format: m.format.clone(),
                            schema: super::contained("inspect", || self.backend.inspect(m))??,
                        })
                    })
                    .collect::<Result<Vec<_>, InferenceError>>()?;
                Ok((
                    Response::Status(ServerStatus {
                        backend: description.id,
                        version: description.version,
                        devices,
                        models,
                    }),
                    Vec::new(),
                ))
            }
            Request::Run {
                model,
                inputs,
                device,
                threads,
            } => {
                let artifact = self.models.get(&model).ok_or_else(|| {
                    InferenceError::new("remote-model-unknown", format!("no model `{model}`"))
                })?;
                if inputs.len() != tensors.len() {
                    return Err(malformed("as many input names as tensors"));
                }
                let inputs: BTreeMap<String, Tensor> = inputs.into_iter().zip(tensors).collect();
                let mut sessions = self
                    .sessions
                    .lock()
                    .map_err(|_| InferenceError::new("inference-failed", "session lock"))?;
                let key = (model.clone(), device.clone(), threads);
                if !sessions.contains_key(&key) {
                    let options = SessionOptions {
                        device,
                        threads,
                        extra: BTreeMap::new(),
                    };
                    let session =
                        super::contained("prepare", || self.backend.prepare(artifact, &options))??;
                    sessions.insert(key.clone(), session);
                }
                let session = sessions
                    .get_mut(&key)
                    .ok_or_else(|| InferenceError::new("inference-failed", "no session"))?;
                session.schema().check_inputs(&inputs)?;
                let outputs = super::contained("run", || session.run(&inputs, cancel))??;
                let execution = session.execution();
                let (names, tensors): (Vec<_>, Vec<_>) = outputs.into_iter().unzip();
                Ok((
                    Response::Outputs {
                        names,
                        execution: RemoteExecution {
                            device: execution.device,
                            provider: execution.provider,
                            notes: execution.notes,
                        },
                    },
                    tensors,
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::inference::{Dim, TensorSpec};
    use crate::tensor::HostData;

    /// Doubles `x` into `y`; its devices: a CPU and an unavailable GPU.
    struct Doubler;

    struct DoublerSession(ModelSchema, String);

    fn schema() -> ModelSchema {
        ModelSchema {
            inputs: vec![TensorSpec::new(
                "x",
                ElementType::F32,
                vec![Dim::Symbolic("n".into())],
            )],
            outputs: vec![TensorSpec::new(
                "y",
                ElementType::F32,
                vec![Dim::Symbolic("n".into())],
            )],
            ..ModelSchema::default()
        }
    }

    impl InferenceSession for DoublerSession {
        fn schema(&self) -> &ModelSchema {
            &self.0
        }
        fn execution(&self) -> ExecutionInfo {
            ExecutionInfo {
                device: self.1.clone(),
                provider: Some("test".into()),
                notes: vec![],
            }
        }
        fn cancellation(&self) -> Cancellation {
            Cancellation::BetweenRuns
        }
        fn run(
            &mut self,
            inputs: &BTreeMap<String, Tensor>,
            _: &CancellationToken,
        ) -> Result<BTreeMap<String, Tensor>, InferenceError> {
            let x = &inputs["x"];
            let v: Vec<f32> = x
                .head(x.len())
                .unwrap()
                .into_iter()
                .map(|e| 2.0 * e.as_f64() as f32)
                .collect();
            Ok(BTreeMap::from([(
                "y".into(),
                Tensor::from_host(x.shape(), HostData::from(v)).unwrap(),
            )]))
        }
    }

    impl InferenceBackend for Doubler {
        fn describe(&self) -> BackendDescription {
            BackendDescription {
                id: "test.doubler".into(),
                name: "Doubler".into(),
                version: "1".into(),
                description: String::new(),
                formats: vec![ModelFormatSupport {
                    format: "test".into(),
                    suffixes: vec![],
                }],
                element_types: vec![ElementType::F32],
                dynamic_shapes: true,
                dynamic_batch: true,
                quantized_models: false,
                remote: false,
                limitations: vec![],
            }
        }
        fn availability(&self) -> Availability {
            Availability::Available {
                detail: String::new(),
            }
        }
        fn devices(&self) -> Vec<DeviceDescription> {
            vec![DeviceDescription {
                id: "cpu".into(),
                kind: DeviceKind::Cpu,
                name: "CPU".into(),
                provider: None,
                memory_bytes: None,
                available: true,
                detail: String::new(),
            }]
        }
        fn inspect(&self, _: &ModelArtifact) -> Result<ModelSchema, InferenceError> {
            Ok(schema())
        }
        fn prepare(
            &self,
            _: &ModelArtifact,
            o: &SessionOptions,
        ) -> Result<Box<dyn InferenceSession>, InferenceError> {
            Ok(Box::new(DoublerSession(schema(), o.device.clone())))
        }
    }

    fn model(checksum: &str) -> ModelArtifact {
        ModelArtifact::new("test", "double.test", vec![1, 2, 3], checksum)
    }

    /// A loopback: the request bytes go to a server in this process, or
    /// the transport fails as told.
    struct Loopback {
        server: RemoteServer,
        fail: Option<TransportError>,
        calls: Mutex<Vec<usize>>,
    }

    impl RemoteTransport for Loopback {
        fn call(
            &self,
            request: Vec<u8>,
            _: Duration,
            cancel: &CancellationToken,
        ) -> Result<Vec<u8>, TransportError> {
            self.calls.lock().unwrap().push(request.len());
            if let Some(e) = &self.fail {
                return Err(e.clone());
            }
            Ok(self.server.handle(&request, cancel))
        }
    }

    fn config() -> RemoteConfig {
        RemoteConfig {
            id: "test.remote".into(),
            endpoint: "loopback".into(),
            formats: vec!["test".into()],
            credential: Some("TEST_TOKEN".into()),
            timeout: Duration::from_secs(5),
            max_request_bytes: 1 << 20,
            max_response_bytes: 1 << 20,
            data_sharing_acknowledged: true,
        }
    }

    fn remote(
        fail: Option<TransportError>,
        config: RemoteConfig,
    ) -> (RemoteBackend, Arc<Loopback>) {
        let loopback = Arc::new(Loopback {
            server: RemoteServer::new(Arc::new(Doubler), vec![model("sha256:aa")]),
            fail,
            calls: Mutex::new(vec![]),
        });
        (
            RemoteBackend::new(config, loopback.clone()).unwrap(),
            loopback,
        )
    }

    fn x() -> BTreeMap<String, Tensor> {
        BTreeMap::from([(
            "x".into(),
            Tensor::from_host(&[3], HostData::from(vec![1.0f32, 2.5, -4.0])).unwrap(),
        )])
    }

    #[test]
    fn named_tensors_round_trip_through_a_loopback_server() {
        let (backend, _) = remote(None, config());
        assert!(backend.describe().remote);
        assert!(backend.availability().is_available());
        let devices = backend.devices();
        assert_eq!(devices[0].kind, DeviceKind::Remote);
        assert_eq!(backend.inspect(&model("sha256:aa")).unwrap(), schema());
        let mut session = backend
            .prepare(
                &model("sha256:aa"),
                &SessionOptions {
                    device: "cpu".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        let out = session.run(&x(), &CancellationToken::new()).unwrap();
        let y: Vec<f64> = out["y"]
            .head(3)
            .unwrap()
            .into_iter()
            .map(|e| e.as_f64())
            .collect();
        assert_eq!(y, [2.0, 5.0, -8.0]);
        let execution = session.execution();
        assert_eq!(execution.provider.as_deref(), Some("test"));
        assert!(execution.notes[0].contains("remotely at `loopback`"));
    }

    #[test]
    fn models_are_referenced_never_uploaded() {
        let (backend, loopback) = remote(None, config());
        let big = ModelArtifact::new("test", "other.test", vec![7; 100_000], "sha256:bb");
        let err = backend
            .prepare(
                &big,
                &SessionOptions {
                    device: "cpu".into(),
                    ..Default::default()
                },
            )
            .err()
            .unwrap();
        assert_eq!(err.code, "remote-model-unknown");
        // Only status requests went out: none carried the model's bytes.
        assert!(loopback.calls.lock().unwrap().iter().all(|n| *n < 1000));
    }

    #[test]
    fn failures_are_errors_of_this_backend_with_stable_codes() {
        for (fail, code) in [
            (
                TransportError::Unreachable("no route".into()),
                "remote-unavailable",
            ),
            (TransportError::Timeout, "remote-timeout"),
            (
                TransportError::Refused("bad token".into()),
                "remote-refused",
            ),
            (TransportError::Cancelled, "cancelled"),
        ] {
            let (backend, _) = remote(Some(fail), config());
            assert!(!backend.availability().is_available());
            let err = backend.inspect(&model("sha256:aa")).unwrap_err();
            assert_eq!(err.code, code);
        }
    }

    #[test]
    fn nothing_leaves_without_permission_or_beyond_the_limits() {
        let mut c = config();
        c.data_sharing_acknowledged = false;
        let loopback: Arc<dyn RemoteTransport> = Arc::new(Loopback {
            server: RemoteServer::new(Arc::new(Doubler), vec![]),
            fail: None,
            calls: Mutex::new(vec![]),
        });
        assert_eq!(
            RemoteBackend::new(c, loopback.clone()).err().unwrap().code,
            "remote-not-permitted"
        );
        // The credential is a name; Debug shows the name and no secret.
        assert!(format!("{:?}", config()).contains("TEST_TOKEN"));
        let mut c = config();
        c.max_request_bytes = 300;
        let (backend, loopback) = remote(None, c);
        let mut session = backend
            .prepare(
                &model("sha256:aa"),
                &SessionOptions {
                    device: "cpu".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        let sent = loopback.calls.lock().unwrap().len();
        let big = BTreeMap::from([(
            "x".into(),
            Tensor::from_host(&[100], HostData::from(vec![0.0f32; 100])).unwrap(),
        )]);
        assert_eq!(
            session
                .run(&big, &CancellationToken::new())
                .unwrap_err()
                .code,
            "remote-request-too-large"
        );
        assert_eq!(
            loopback.calls.lock().unwrap().len(),
            sent,
            "refused before sending"
        );
    }

    #[test]
    fn malformed_and_foreign_messages_are_refused() {
        assert_eq!(
            decode::<Request>(b"HTTP/1.1 200").unwrap_err().code,
            "remote-malformed"
        );
        let mut m = encode(&Request::Status, &[]).unwrap();
        m[4] = 9;
        assert_eq!(decode::<Request>(&m).unwrap_err().code, "remote-version");
        let server = RemoteServer::new(Arc::new(Doubler), vec![]);
        let (answer, _) =
            decode::<Response>(&server.handle(b"junk", &CancellationToken::new())).unwrap();
        assert!(matches!(answer, Response::Error { code, .. } if code == "remote-malformed"));
    }
}
