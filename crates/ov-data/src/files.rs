//! Files of a dataset: its objects, whole-file writes, the time.

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ov_core::data::{DataError, ObjectStore};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub type Result<T> = std::result::Result<T, DataError>;

pub(crate) fn error<T>(code: &str, message: impl Into<String>) -> Result<T> {
    Err(DataError::new(code, message))
}

pub(crate) fn io(path: &Path, what: &str) -> impl FnOnce(std::io::Error) -> DataError {
    let place = path.display().to_string();
    let what = what.to_owned();
    move |e| {
        let code = if e.kind() == std::io::ErrorKind::NotFound {
            "file-missing"
        } else {
            "io"
        };
        DataError::new(code, format!("cannot {what} `{place}`: {e}"))
    }
}

/// A digest in lower-case hexadecimal.
pub fn digest(bytes: &[u8]) -> String {
    let text = ov_core::checksum::sha256_text(bytes);
    text.trim_start_matches("sha256:").to_owned()
}

/// The time now in UTC, RFC 3339, to the millisecond.
pub fn now() -> String {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    timestamp(since.as_secs(), since.subsec_millis())
}

/// Seconds since 1970 as a date (the civil calendar, Hinnant's algorithm).
fn timestamp(seconds: u64, millis: u32) -> String {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// Writes a whole file so that a reader sees the old one or the new one.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(io(folder, "create"))?;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.{}.tmp", std::process::id(), unique()));
    let temporary = path.with_file_name(name);
    std::fs::write(&temporary, bytes).map_err(io(&temporary, "write"))?;
    std::fs::rename(&temporary, path).map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        io(path, "write")(e)
    })
}

/// A number no other call of this process gets.
pub(crate) fn unique() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(io(path, "read"))
}

pub(crate) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    parse(&read(path)?, &path.display().to_string())
}

pub(crate) fn parse<T: DeserializeOwned>(bytes: &[u8], place: &str) -> Result<T> {
    serde_json::from_slice(bytes)
        .map_err(|e| DataError::new("invalid-file", format!("`{place}` is not readable: {e}")))
}

pub(crate) fn json<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|e| DataError::new("internal", e.to_string()))
}

pub(crate) fn pretty<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let mut bytes =
        serde_json::to_vec_pretty(value).map_err(|e| DataError::new("internal", e.to_string()))?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Whether `path` names a file below a folder: no root, no `..`.
pub(crate) fn inside(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        && !path.contains(':')
}

/// Objects as files `ab/<sha256>.<extension>` of a folder.
#[derive(Debug)]
pub struct FolderStore {
    root: PathBuf,
}

impl FolderStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub(crate) fn place(&self, sha256: &str, extension: &str) -> Result<PathBuf> {
        let hex = sha256.len() == 64 && sha256.bytes().all(|c| c.is_ascii_hexdigit());
        let plain = extension.len() <= 16 && extension.bytes().all(|c| c.is_ascii_alphanumeric());
        if !hex || !plain {
            return error(
                "invalid-checksum",
                format!("`{sha256}.{extension}` does not name an object"),
            );
        }
        let name = if extension.is_empty() {
            sha256.to_owned()
        } else {
            format!("{sha256}.{extension}")
        };
        Ok(self.root.join(&sha256[..2]).join(name))
    }
}

impl ObjectStore for FolderStore {
    fn contains(&self, sha256: &str, extension: &str) -> bool {
        self.place(sha256, extension).is_ok_and(|p| p.is_file())
    }

    fn read(&self, sha256: &str, extension: &str) -> Result<Vec<u8>> {
        let path = self.place(sha256, extension)?;
        let bytes = read(&path)?;
        if digest(&bytes) != sha256 {
            return error(
                "resource-corrupted",
                format!(
                    "`{}` is not what it was: its checksum differs",
                    path.display()
                ),
            );
        }
        Ok(bytes)
    }

    fn write(&self, sha256: &str, extension: &str, bytes: &[u8]) -> Result<()> {
        let path = self.place(sha256, extension)?;
        if path.is_file() {
            return Ok(());
        }
        replace(&path, bytes)
    }

    fn file(&self, sha256: &str, extension: &str) -> Result<PathBuf> {
        let path = self.place(sha256, extension)?;
        if path.is_file() {
            Ok(path)
        } else {
            error(
                "resource-missing",
                format!("the object `{}` is missing", path.display()),
            )
        }
    }
}

/// Held while a dataset's draft is written, against another program doing
/// the same. A lock whose owner is gone is taken over.
pub(crate) struct WriteLock(PathBuf);

impl WriteLock {
    const STALE: Duration = Duration::from_secs(60);

    pub(crate) fn take(path: PathBuf, patience: Duration) -> Result<Self> {
        let start = Instant::now();
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(io(folder, "create"))?;
        }
        loop {
            let taken = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path);
            let e = match taken {
                Ok(_) => return Ok(Self(path)),
                Err(e) => e,
            };
            let busy = matches!(
                e.kind(),
                std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::PermissionDenied
            );
            if !busy {
                return Err(io(&path, "lock")(e));
            }
            let old = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > Self::STALE);
            if old {
                let _ = std::fs::remove_file(&path);
            } else if start.elapsed() > patience {
                return error(
                    "dataset-busy",
                    "another program is writing this dataset; try again",
                );
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for WriteLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn dates_are_those_of_the_calendar() {
        assert_eq!(timestamp(0, 0), "1970-01-01T00:00:00.000Z");
        assert_eq!(timestamp(951_782_400, 5), "2000-02-29T00:00:00.005Z");
        assert_eq!(timestamp(1_798_761_599, 999), "2026-12-31T23:59:59.999Z");
        assert!(ov_core::data::valid_timestamp(&now()));
    }

    #[test]
    fn paths_out_of_a_folder_are_recognised() {
        assert!(inside("a/b.png") && inside("./a.png"));
        for out in ["../a.png", "a/../../b", "/etc/x", "C:/x", "c:x", ""] {
            assert!(!inside(out), "{out}");
        }
    }

    #[test]
    fn a_changed_object_is_not_returned() {
        let folder = crate::testing::folder("objects");
        let store = FolderStore::new(folder.join("objects"));
        let sum = digest(b"pixels");
        store.write(&sum, "png", b"pixels").unwrap();
        assert_eq!(store.read(&sum, "png").unwrap(), b"pixels");
        std::fs::write(store.file(&sum, "png").unwrap(), b"others").unwrap();
        assert_eq!(
            store.read(&sum, "png").unwrap_err().code,
            "resource-corrupted"
        );
        assert_eq!(
            store.read("../../x", "png").unwrap_err().code,
            "invalid-checksum"
        );
    }
}
