//! Pretrained models that can be fetched on purpose (fixtures/pretrained).
//!
//! Nothing is fetched by itself: a person asks for one model, after being shown
//! its licence, size, source and SHA-256, and the request repeats the licence
//! it was shown. Every file is checked against its pinned size and SHA-256
//! before it takes its place; a file that differs is deleted and the download
//! refused. A model packed in an archive is checked again once unpacked. Files
//! from the network come through the installed `curl` (as version control
//! asks the installed git); `file://` sources are read directly.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ov_data::{Result, Watch, digest, error};
use serde::{Deserialize, Serialize};

use crate::io;

/// The manifest of the repository, as it was built.
const MANIFEST: &str = include_str!("../../../fixtures/pretrained/manifest.json");
const MANIFEST_FORMAT: &str = "openvision.model-fixtures";

/// One file of an offer.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferedFile {
    pub name: String,
    /// Where it comes from.
    pub url: String,
    #[serde(alias = "size")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// Lower-case hexadecimal.
    pub sha256: String,
    /// An archive, unpacked into this folder of the download.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unpack: Option<String>,
}

/// A model that can be fetched, with what one agrees to by fetching it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadOffer {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub task: String,
    /// Where the model comes from and who made it.
    #[serde(default)]
    pub origin: String,
    pub licence: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub licence_notes: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub redistribution: String,
    /// The model file once fetched, from the folder of the download.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub model_sha256: Option<String>,
    pub files: Vec<OfferedFile>,
}

impl DownloadOffer {
    /// What is transferred.
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }
}

/// What a download did.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Downloaded {
    pub id: String,
    pub folder: String,
    /// Fetched and checked now.
    pub fetched: Vec<String>,
    /// There already, with the pinned size and SHA-256.
    pub kept: Vec<String>,
    /// The model file, its whole path, checked.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub model: Option<String>,
}

#[derive(Deserialize)]
struct Manifest {
    format: String,
    #[serde(default)]
    artifacts: Vec<Artifact>,
}

#[derive(Deserialize)]
struct Artifact {
    #[serde(default)]
    role: String,
    #[serde(flatten)]
    offer: DownloadOffer,
}

/// The models there are to fetch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Downloads {
    offers: Vec<DownloadOffer>,
}

impl Default for Downloads {
    fn default() -> Self {
        // The manifest is checked by a test; a broken one offers nothing.
        Self::from_json(MANIFEST).unwrap_or(Self { offers: Vec::new() })
    }
}

fn hex(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// A name of one part of a path, and nothing more.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

impl Downloads {
    /// Reads a manifest of the format of `fixtures/pretrained/manifest.json`;
    /// only pretrained models are offered.
    pub fn from_json(text: &str) -> Result<Self> {
        let manifest: Manifest = serde_json::from_str(text).map_err(|e| {
            ov_core::data::DataError::new("invalid-file", format!("the manifest: {e}"))
        })?;
        if manifest.format != MANIFEST_FORMAT {
            return error(
                "invalid-file",
                format!("not a `{MANIFEST_FORMAT}` manifest"),
            );
        }
        let offers: Vec<DownloadOffer> = (manifest.artifacts.into_iter())
            .filter(|a| a.role == "pretrained-verification")
            .map(|a| a.offer)
            .collect();
        for offer in &offers {
            let names = offer
                .files
                .iter()
                .flat_map(|f| [Some(&f.name), f.unpack.as_ref()]);
            let sound = plain(&offer.id)
                && !offer.licence.trim().is_empty()
                && !offer.files.is_empty()
                && names.flatten().all(|n| plain(n))
                && offer.files.iter().all(|f| hex(&f.sha256))
                && offer.model_sha256.as_deref().is_none_or(hex)
                && (offer.model.as_deref()).is_none_or(|m| m.split('/').all(plain));
            if !sound {
                let text = format!("the manifest's entry `{}` is incomplete", offer.id);
                return error("invalid-file", text);
            }
        }
        Ok(Self { offers })
    }

    pub fn offers(&self) -> &[DownloadOffer] {
        &self.offers
    }

    /// Fetches one model into `folder`, after the person agreed to `licence`.
    pub fn fetch(
        &self,
        id: &str,
        folder: &Path,
        licence: &str,
        watch: &Watch<'_>,
    ) -> Result<Downloaded> {
        let Some(offer) = self.offers.iter().find(|o| o.id == id) else {
            return error(
                "unknown-download",
                format!("nothing to fetch is called `{id}`"),
            );
        };
        if licence != offer.licence {
            let text =
                "the licence was not confirmed: show it to the person and send it with the request";
            return error("licence-not-confirmed", text);
        }
        std::fs::create_dir_all(folder).map_err(io(folder))?;
        let total = offer.bytes();
        let mut done = 0;
        let mut answer = Downloaded {
            id: offer.id.clone(),
            folder: folder.display().to_string(),
            fetched: Vec::new(),
            kept: Vec::new(),
            model: None,
        };
        for file in &offer.files {
            watch.step(done, total)?;
            let path = folder.join(&file.name);
            if checked(&path, file.bytes, &file.sha256)? {
                answer.kept.push(file.name.clone());
            } else {
                let partial = folder.join(format!("{}.part", file.name));
                let fetched = fetch(&file.url, &partial, watch)
                    .and_then(|()| verify(&partial, file.bytes, &file.sha256));
                if let Err(e) = fetched {
                    let _ = std::fs::remove_file(&partial);
                    return Err(e);
                }
                std::fs::rename(&partial, &path).map_err(io(&path))?;
                answer.fetched.push(file.name.clone());
            }
            done += file.bytes;
            if let Some(into) = &file.unpack {
                let into = folder.join(into);
                if !into.exists() {
                    unpack(&path, &into).inspect_err(|_| {
                        let _ = std::fs::remove_dir_all(&into);
                    })?;
                }
            }
        }
        watch.step(total, total)?;
        if let Some(model) = &offer.model {
            let path = model
                .split('/')
                .fold(folder.to_path_buf(), |p, part| p.join(part));
            if let Some(sha256) = &offer.model_sha256 {
                let bytes = std::fs::read(&path).map_err(io(&path))?;
                if digest(&bytes) != *sha256 {
                    // What was unpacked is not what was promised: none of it is used.
                    for file in offer.files.iter().filter_map(|f| f.unpack.as_ref()) {
                        let _ = std::fs::remove_dir_all(folder.join(file));
                    }
                    let text =
                        format!("`{model}` is not the model that was pinned; it was deleted");
                    return error("integrity-mismatch", text);
                }
            }
            answer.model = Some(path.display().to_string());
        }
        Ok(answer)
    }
}

/// Whether the file is there, of the size and SHA-256 it must have.
fn checked(path: &Path, bytes: u64, sha256: &str) -> Result<bool> {
    match std::fs::metadata(path) {
        Ok(m) if m.len() == bytes => {
            let content = std::fs::read(path).map_err(io(path))?;
            Ok(digest(&content) == sha256)
        }
        _ => Ok(false),
    }
}

fn verify(path: &Path, bytes: u64, sha256: &str) -> Result<()> {
    let content = std::fs::read(path).map_err(io(path))?;
    let actual = digest(&content);
    if content.len() as u64 != bytes || actual != sha256 {
        let text = format!(
            "the file fetched has {} bytes and SHA-256 {actual}, not {bytes} and {sha256}; it was deleted",
            content.len()
        );
        return error("integrity-mismatch", text);
    }
    Ok(())
}

/// The path of a `file://` URL.
fn local(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    // `file:///C:/x` on Windows, `file:///x` elsewhere.
    let rest = match rest.strip_prefix('/') {
        Some(r) if r.as_bytes().get(1) == Some(&b':') => r,
        _ => rest,
    };
    Some(PathBuf::from(rest.replace("%20", " ")))
}

fn fetch(url: &str, to: &Path, watch: &Watch<'_>) -> Result<()> {
    if let Some(from) = local(url) {
        std::fs::copy(&from, to).map_err(io(&from))?;
        return Ok(());
    }
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return error(
            "unsupported-source",
            format!("`{url}` is neither https, http nor a file"),
        );
    }
    let mut child = Command::new("curl")
        .args(["--fail", "--location", "--silent", "--show-error"])
        .args(["--proto", "=https,http", "--output"])
        .arg(to)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            ov_core::data::DataError::new(
                "no-downloader",
                format!("`curl` could not be started: {e}"),
            )
        })?;
    loop {
        if watch.cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return error("cancelled", "the download was cancelled; nothing was kept");
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => {
                let mut said = String::new();
                if let Some(mut err) = child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut err, &mut said);
                }
                return error("download-failed", format!("{url}: {}", said.trim()));
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(e) => return error("download-failed", e.to_string()),
        }
    }
}

/// Unpacks a `.tar.gz` with the installed `tar`, as `fetch.mjs` does.
fn unpack(archive: &Path, into: &Path) -> Result<()> {
    std::fs::create_dir_all(into).map_err(io(into))?;
    let out = Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(into)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| {
            ov_core::data::DataError::new(
                "unpack-failed",
                format!("`tar` could not be started: {e}"),
            )
        })?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        let text = format!("{}: {}", archive.display(), said.trim());
        return error("unpack-failed", text);
    }
    Ok(())
}
