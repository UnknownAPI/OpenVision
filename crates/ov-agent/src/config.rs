//! What the server may do: the permission profile and the directories it
//! may read and write.

use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use crate::error::ToolError;

/// What a tool needs. Profiles are cumulative: each allows what the one
/// before it allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Read the catalog, workflow files under the roots and the documents
    /// the server has open; compute without running (validation, dry runs,
    /// overlays, extension agent tools).
    Read,
    /// Change open documents in memory (edits, undo, redo). Nothing is
    /// written to disk.
    Edit,
    /// Execute workflows, test suites and benchmarks. Nodes that run may
    /// read the files the workflow names (see `docs/agent-permissions.md`).
    Run,
    /// Write workflow files under the roots.
    Write,
    /// Use the computer for a training. No profile contains it: it is given
    /// for itself, to a server that may write.
    Train,
}

impl Permission {
    pub fn name(self) -> &'static str {
        match self {
            Permission::Read => "read",
            Permission::Edit => "edit",
            Permission::Run => "run",
            Permission::Write => "write",
            Permission::Train => "train",
        }
    }

    /// The profile of that name: everything up to and including it.
    pub fn parse_profile(name: &str) -> Option<Self> {
        match name {
            "read" => Some(Permission::Read),
            "edit" => Some(Permission::Edit),
            "run" => Some(Permission::Run),
            "write" | "full" => Some(Permission::Write),
            _ => None,
        }
    }
}

/// Limits and policy of one server.
#[derive(Clone, Debug, Serialize)]
pub struct Config {
    /// Canonical directories; every path a tool names must lie inside one.
    pub roots: Vec<PathBuf>,
    /// The highest permission granted.
    pub profile: Permission,
    /// Whether an agent may train models.
    pub allow_training: bool,
    pub max_documents: usize,
    /// The longest side of an image preview.
    pub max_preview_dimension: u32,
    /// Applied to every run that does not ask for less.
    pub max_run_duration_ms: u64,
    pub max_run_operations: u64,
    pub max_benchmark_iterations: u32,
    /// The most items one page of a listing holds.
    pub max_page: usize,
    /// Whether the tool listing starts with the core group only and grows
    /// as `use_tools` asks (ADR 0092); every permitted tool stays callable.
    pub progressive_tools: bool,
}

impl Config {
    /// A configuration with default limits for `roots`, which must exist.
    pub fn new(roots: &[PathBuf], profile: Permission) -> Result<Self, String> {
        if roots.is_empty() {
            return Err("at least one root directory is needed".into());
        }
        let mut canonical = Vec::new();
        for root in roots {
            let path = root
                .canonicalize()
                .map_err(|e| format!("root {}: {e}", root.display()))?;
            if !path.is_dir() {
                return Err(format!("root {} is not a directory", path.display()));
            }
            canonical.push(path);
        }
        Ok(Self {
            roots: canonical,
            profile,
            allow_training: false,
            max_documents: 8,
            max_preview_dimension: 1024,
            max_run_duration_ms: 60_000,
            max_run_operations: 10_000_000,
            max_benchmark_iterations: 1000,
            max_page: 100,
            progressive_tools: false,
        })
    }

    /// The limits of every run, as the engine takes them.
    pub fn run_budget(&self) -> ov_engine::Budget {
        ov_engine::Budget {
            max_duration: Some(std::time::Duration::from_millis(self.max_run_duration_ms)),
            max_operations: Some(self.max_run_operations),
            ..ov_engine::Budget::default()
        }
    }

    pub fn allows(&self, permission: Permission) -> bool {
        match permission {
            Permission::Train => self.allow_training && self.profile >= Permission::Write,
            asked => asked <= self.profile,
        }
    }

    pub fn require(&self, permission: Permission, tool: &str) -> Result<(), ToolError> {
        if self.allows(permission) {
            return Ok(());
        }
        if permission == Permission::Train {
            return Err(ToolError::new(
                "training-not-allowed",
                format!(
                    "`{tool}` uses the computer for long: this server must be started with \
                     `--profile write --allow-training` by a person who wants that"
                ),
            ));
        }
        Err(ToolError::new(
            "permission-denied",
            format!(
                "`{tool}` needs the `{}` permission; this server runs with the `{}` profile",
                permission.name(),
                self.profile.name()
            ),
        ))
    }

    /// An existing file or directory under a root. Relative paths are
    /// taken from the first root; links are followed before the check.
    pub fn existing(&self, path: &str) -> Result<PathBuf, ToolError> {
        let candidate = self.join(path)?;
        let resolved = candidate
            .canonicalize()
            .map_err(|e| ToolError::new("not-found", format!("{}: {e}", self.shown(&candidate))))?;
        self.inside(&resolved, path)?;
        Ok(resolved)
    }

    /// A file that may not exist yet, in an existing directory under a root.
    pub fn writable(&self, path: &str) -> Result<PathBuf, ToolError> {
        // On the path as given, first: on a file system that tells case
        // apart a missing `.OpenVision` would otherwise be only `not-found`.
        if path.split(['/', '\\']).any(is_reserved) {
            return Err(reserved(path));
        }
        let candidate = self.join(path)?;
        let (Some(parent), Some(name)) = (candidate.parent(), candidate.file_name()) else {
            return Err(ToolError::invalid_arguments(format!(
                "`{path}` names no file"
            )));
        };
        let parent = parent
            .canonicalize()
            .map_err(|e| ToolError::new("not-found", format!("the directory of `{path}`: {e}")))?;
        let resolved = parent.join(name);
        self.inside(&resolved, path)?;
        self.not_reserved(&resolved, path)?;
        if resolved.is_dir() {
            return Err(ToolError::invalid_arguments(format!(
                "`{path}` is a directory"
            )));
        }
        Ok(resolved)
    }

    /// Creates the missing folders of a file's directory (showcase G12), then
    /// checks the file as [`Self::writable`] does. Folders are created
    /// only below an existing folder inside a root, and only for plain names:
    /// `..`, `.` or a prefix among the missing part is refused, so nothing
    /// is created outside the roots.
    pub fn writable_creating(&self, path: &str) -> Result<PathBuf, ToolError> {
        // Before any folder is made: none in the person's own folder.
        if path.split(['/', '\\']).any(is_reserved) {
            return Err(reserved(path));
        }
        // Checked on the path as given: Windows resolves `x/..` without
        // `x`, so a missing folder followed by `..` would otherwise pass;
        // `components()` drops a `.` inside a path: look at the segments.
        if path
            .split(['/', '\\'])
            .any(|segment| segment == "." || segment == "..")
        {
            return Err(ToolError::invalid_arguments(format!(
                "`{path}`: with `create_folders`, a path may not contain `..` or `.`"
            )));
        }
        let candidate = self.join(path)?;
        let Some(parent) = candidate.parent() else {
            return Err(ToolError::invalid_arguments(format!(
                "`{path}` names no file"
            )));
        };
        let mut existing = parent;
        let mut missing = Vec::new();
        while !existing.exists() {
            let (Some(up), Some(name)) = (existing.parent(), existing.file_name()) else {
                return Err(ToolError::invalid_arguments(format!(
                    "`{path}` has no existing folder"
                )));
            };
            missing.push(name.to_owned());
            existing = up;
        }
        if !missing.is_empty() {
            let base = existing.canonicalize().map_err(|e| {
                ToolError::new("not-found", format!("the directory of `{path}`: {e}"))
            })?;
            self.inside(&base, path)?;
            // A missing name of `..` would have been taken by `parent()`;
            // the components are checked as well so the rule holds on its own.
            if parent.strip_prefix(existing).map_or(true, |rest| {
                rest.components()
                    .any(|c| !matches!(c, Component::Normal(_)))
            }) {
                return Err(ToolError::invalid_arguments(format!(
                    "`{path}`: folders to create must be plain names"
                )));
            }
            let mut folder = base;
            for name in missing.iter().rev() {
                folder.push(name);
                std::fs::create_dir(&folder)
                    .or_else(|e| if folder.is_dir() { Ok(()) } else { Err(e) })
                    .map_err(|e| {
                        ToolError::new(
                            "unwritable-file",
                            format!("cannot create `{}`: {e}", folder.display()),
                        )
                    })?;
            }
        }
        self.writable(path)
    }

    fn join(&self, path: &str) -> Result<PathBuf, ToolError> {
        if path.is_empty() || path.contains('\0') {
            return Err(ToolError::invalid_arguments("an empty or invalid path"));
        }
        let given = Path::new(path);
        let joined = if given.is_absolute() {
            given.to_path_buf()
        } else {
            self.roots[0].join(given)
        };
        // `..` is resolved by canonicalisation; a parent of a file that does
        // not exist yet is canonicalised too, so it cannot escape a root.
        // A relative path with a drive (`C:file` on Windows) is not taken
        // from the root. Only the given path is checked: canonical roots
        // themselves carry a prefix on Windows (`\\?\D:\…`).
        if !given.is_absolute()
            && given
                .components()
                .any(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
        {
            return Err(ToolError::invalid_arguments(format!(
                "`{path}` is not a plain path"
            )));
        }
        Ok(joined)
    }

    /// Whether a file a dataset names lies under a root: the file itself
    /// when it exists, else its directory. Nothing outside the roots is
    /// read, nor said to exist.
    pub fn holds(&self, path: &Path) -> bool {
        let resolved = path.canonicalize().ok().or_else(|| {
            let parent = path.parent()?.canonicalize().ok()?;
            Some(parent.join(path.file_name()?))
        });
        resolved.is_some_and(|resolved| self.roots.iter().any(|root| resolved.starts_with(root)))
    }

    /// `.openvision` in a project holds what belongs to the person and the
    /// application (conversations, the assistant's project policy, task
    /// records): written by the services that own it, never by a tool.
    fn not_reserved(&self, resolved: &Path, given: &str) -> Result<(), ToolError> {
        let within = self
            .roots
            .iter()
            .find_map(|root| resolved.strip_prefix(root).ok());
        match within {
            Some(rest)
                if rest
                    .components()
                    .any(|c| c.as_os_str().to_str().is_some_and(is_reserved)) =>
            {
                Err(reserved(given))
            }
            _ => Ok(()),
        }
    }

    fn inside(&self, resolved: &Path, given: &str) -> Result<(), ToolError> {
        if self.roots.iter().any(|root| resolved.starts_with(root)) {
            Ok(())
        } else {
            Err(ToolError::new(
                "path-outside-roots",
                format!("`{given}` is outside the directories this server may use"),
            ))
        }
    }

    /// A path as tools report it: relative to the root that holds it.
    /// A path that is not yet resolved (one a person's window opened, say)
    /// is resolved first, so that it is shown relative to its root too and
    /// the folders above the project are not told.
    pub fn shown(&self, path: &Path) -> String {
        let resolved = path.canonicalize().ok();
        for candidate in [Some(path), resolved.as_deref()].into_iter().flatten() {
            for root in &self.roots {
                if let Ok(relative) = candidate.strip_prefix(root) {
                    let text = relative.to_string_lossy().replace('\\', "/");
                    return if self.roots.len() == 1 {
                        text
                    } else {
                        format!("{}/{text}", root.display())
                    };
                }
            }
        }
        path.display().to_string()
    }
}

/// The folder of a project that tools never write in.
pub const RESERVED_FOLDER: &str = ".openvision";

fn is_reserved(name: &str) -> bool {
    name.eq_ignore_ascii_case(RESERVED_FOLDER)
}

fn reserved(given: &str) -> ToolError {
    ToolError::new(
        "path-reserved",
        format!(
            "`{given}` is in `{RESERVED_FOLDER}`, which holds the person's conversations and settings: no tool writes there"
        ),
    )
}
