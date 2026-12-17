//! What the installed `git` says of a folder, and the few things OpenVision
//! asks it to do: stage, unstage, commit (ADR 0083, docs/version-control.md).
//!
//! The program is asked instead of a library being linked: hooks, ignored
//! files, signing and configuration are then those a person has on the command
//! line. Nothing here touches a network, a branch or a file of the working
//! tree, and nothing is committed that was not staged and looked at.

mod run;

use std::path::{Path, PathBuf};

use ov_core::checksum::sha256_text;
use run::{Asked, run};
use serde::{Deserialize, Serialize};

/// A file larger than this is not taken out of the history to be compared.
pub const MAX_FILE: usize = 64 * 1024 * 1024;
/// As much of a textual difference as is shown.
pub const MAX_TEXT: usize = 200 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("git is not installed, or not found; version control needs it")]
    Missing,
    #[error("the folder is in no git repository")]
    NoRepository,
    #[error("git did not answer in time")]
    Slow,
    /// What git says, as it says it.
    #[error("{0}")]
    Refused(String),
    #[error("`{0}` is no version: a commit, `head`, `index` or `working`")]
    Version(String),
    #[error("`{path}` is not in {version}")]
    NotThere { path: String, version: String },
    #[error("`{0}` is larger than what is compared")]
    TooLarge(String),
    #[error("`{0}` is kept by Git LFS; only its pointer is in the history")]
    Pointer(String),
    #[error("what is staged is no longer what was looked at")]
    Changed,
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

impl GitError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Missing => "git-missing",
            Self::NoRepository => "no-repository",
            Self::Slow => "git-slow",
            Self::Refused(_) => "git-refused",
            Self::Version(_) => "invalid-version",
            Self::NotThere { .. } => "not-in-version",
            Self::TooLarge(_) => "file-too-large",
            Self::Pointer(_) => "lfs-pointer",
            Self::Changed => "git-index-changed",
            Self::Io(_) => "io",
        }
    }
}

pub type Result<T> = std::result::Result<T, GitError>;

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileState {
    Added,
    Modified,
    Deleted,
    Renamed,
    /// It became a link, or the other way round.
    Retyped,
}

impl FileState {
    fn of(letter: char) -> Option<Self> {
        Some(match letter {
            'A' | 'C' => Self::Added,
            'M' => Self::Modified,
            'D' => Self::Deleted,
            'R' => Self::Renamed,
            'T' => Self::Retyped,
            _ => return None,
        })
    }
}

/// A file that is not as in the last commit. Paths are below the folder asked
/// about, with `/`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChangedFile {
    pub path: String,
    /// What the next commit would have of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub staged: Option<FileState>,
    /// What the file has beyond that.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unstaged: Option<FileState>,
    /// Git has never seen it.
    pub untracked: bool,
    /// Both sides of a merge changed it, and nobody has decided yet.
    pub conflicted: bool,
    /// What it was called before.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub from: Option<String>,
}

/// Something that was begun with git and is not over.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Underway {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GitStatus {
    /// The folder of the repository; everything else here is of the folder
    /// asked about.
    pub root: String,
    /// Absent: no branch, a commit by itself is checked out.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub branch: Option<String>,
    /// Absent before the first commit.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub head: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub upstream: Option<String>,
    /// Commits that only the branch has, and that only the upstream had when
    /// git last fetched. OpenVision never fetches.
    pub ahead: u32,
    pub behind: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub underway: Option<Underway>,
    pub files: Vec<ChangedFile>,
    /// Staged files outside the folder: a commit has them as well.
    pub staged_elsewhere: Vec<String>,
    /// Says which staged contents were looked at (`commit`).
    pub index: String,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Commit {
    pub id: String,
    pub parents: Vec<String>,
    pub author: String,
    pub date: String,
    pub subject: String,
    pub body: String,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct History {
    pub commits: Vec<Commit>,
    /// There are older ones.
    pub more: bool,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CommitFile {
    pub path: String,
    pub state: FileState,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub from: Option<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Branch {
    pub name: String,
    pub current: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub upstream: Option<String>,
    pub date: String,
    pub subject: String,
}

/// One state of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Version {
    /// A commit by its id, or a part of it.
    Commit(String),
    Head,
    /// What the next commit would have.
    Index,
    /// The file as it is.
    Working,
    /// One side of a conflict: 1 what both began from, 2 this branch, 3 what
    /// is merged into it.
    Stage(u8),
}

impl Version {
    pub fn parse(text: &str) -> Result<Self> {
        Ok(match text {
            "head" => Self::Head,
            "index" => Self::Index,
            "working" => Self::Working,
            id if (7..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit()) => {
                Self::Commit(id.to_owned())
            }
            _ => return Err(GitError::Version(text.to_owned())),
        })
    }
}

/// A folder in a repository.
#[derive(Clone, Debug)]
pub struct Folder {
    at: PathBuf,
    root: String,
    /// Of the folder in the repository: empty, or ending with `/`.
    prefix: String,
    git_dir: PathBuf,
}

impl Folder {
    /// The repository a folder is in.
    pub fn find(at: &Path) -> Result<Self> {
        let args = [
            "rev-parse",
            "--show-toplevel",
            "--show-prefix",
            "--absolute-git-dir",
        ];
        let said = match run(at, &Asked::new(&args)) {
            Err(GitError::Refused(why)) if why.contains("not a git repository") => {
                return Err(GitError::NoRepository);
            }
            // Inside `.git`, or a repository without files.
            Err(GitError::Refused(why)) if why.contains("must be run in a work tree") => {
                return Err(GitError::NoRepository);
            }
            other => text(other?),
        };
        let mut lines = said.lines();
        let mut next = || lines.next().unwrap_or_default().to_owned();
        let (root, prefix) = (next(), next());
        Ok(Self {
            at: at.to_owned(),
            root,
            prefix,
            git_dir: PathBuf::from(next()),
        })
    }

    fn git(&self, args: &[&str]) -> Result<String> {
        run(&self.at, &Asked::new(args)).map(text)
    }

    /// The path in the repository of one below the folder, if it stays there.
    fn inside(&self, path: &str) -> Result<String> {
        let plain = path
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..");
        if !plain || path.contains(['\\', '\0']) {
            return Err(GitError::NotThere {
                path: path.to_owned(),
                version: "the folder".into(),
            });
        }
        Ok(format!("{}{path}", self.prefix))
    }

    pub fn status(&self) -> Result<GitStatus> {
        let args = [
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=all",
            "-z",
        ];
        let mut status = read_status(&self.git(&args)?, &self.prefix);
        status.root.clone_from(&self.root);
        status.underway = self.underway();
        status.index = self.index()?;
        Ok(status)
    }

    fn underway(&self) -> Option<Underway> {
        [
            ("rebase-merge", Underway::Rebase),
            ("rebase-apply", Underway::Rebase),
            ("MERGE_HEAD", Underway::Merge),
            ("CHERRY_PICK_HEAD", Underway::CherryPick),
            ("REVERT_HEAD", Underway::Revert),
            ("BISECT_LOG", Underway::Bisect),
        ]
        .into_iter()
        .find(|(file, _)| self.git_dir.join(file).exists())
        .map(|(_, what)| what)
    }

    /// Says which contents are staged, for all of the repository.
    fn index(&self) -> Result<String> {
        let base = self.base()?;
        let args = ["diff-index", "--cached", "--no-renames", "-z", &base, "--"];
        let staged = run(&self.at, &Asked::new(&args))?;
        Ok(sha256_text(&staged))
    }

    /// The last commit, or an empty tree before there is one.
    fn base(&self) -> Result<String> {
        if let Some(head) = self.head()? {
            return Ok(head);
        }
        let mut asked = Asked::new(&["hash-object", "-t", "tree", "--stdin"]);
        asked.input = Some(Vec::new());
        Ok(text(run(&self.at, &asked)?).trim().to_owned())
    }

    fn head(&self) -> Result<Option<String>> {
        match self.git(&["rev-parse", "--verify", "--quiet", "HEAD"]) {
            Ok(id) => Ok(Some(id.trim().to_owned())),
            Err(GitError::Refused(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Commits from the last one on; of one file when `path` is given,
    /// followed through its renames.
    pub fn history(&self, path: Option<&str>, offset: u32, limit: u32) -> Result<History> {
        if self.head()?.is_none() {
            return Ok(History {
                commits: Vec::new(),
                more: false,
            });
        }
        let limit = limit.clamp(1, 200);
        let (skip, count) = (format!("--skip={offset}"), format!("-{}", limit + 1));
        let mut args = vec![
            "log",
            "-z",
            "--format=%H%x1f%P%x1f%an%x1f%aI%x1f%s%x1f%b",
            &skip,
            &count,
        ];
        let name;
        if let Some(path) = path {
            self.inside(path)?;
            name = path.to_owned();
            args.extend(["--follow", "--", &name]);
        } else {
            args.extend(["--", "."]);
        }
        let mut commits: Vec<Commit> = self
            .git(&args)?
            .split('\0')
            .filter_map(read_commit)
            .collect();
        let more = commits.len() > limit as usize;
        commits.truncate(limit as usize);
        Ok(History { commits, more })
    }

    /// What a commit changed below the folder, against its first parent.
    pub fn files_of(&self, commit: &str) -> Result<Vec<CommitFile>> {
        let id = self.commit_id(commit)?;
        let parent = self.git(&["rev-parse", "--verify", "--quiet", &format!("{id}^1")]);
        let parent = parent.map(|p| p.trim().to_owned()).unwrap_or_default();
        let mut args = vec!["diff-tree", "-r", "-z", "-M", "--name-status"];
        if parent.is_empty() {
            args.extend(["--root", "--no-commit-id", &id]);
        } else {
            args.extend([parent.as_str(), &id]);
        }
        Ok(read_names(&self.git(&args)?, &self.prefix))
    }

    fn commit_id(&self, commit: &str) -> Result<String> {
        let Version::Commit(id) = Version::parse(commit)? else {
            return Err(GitError::Version(commit.to_owned()));
        };
        let name = format!("{id}^{{commit}}");
        match self.git(&["rev-parse", "--verify", "--quiet", &name]) {
            Ok(id) => Ok(id.trim().to_owned()),
            Err(GitError::Refused(_)) => Err(GitError::Version(commit.to_owned())),
            Err(e) => Err(e),
        }
    }

    pub fn branches(&self) -> Result<Vec<Branch>> {
        const FORMAT: &str = "--format=%(refname:short)%1f%(HEAD)%1f%(upstream:short)%1f\
                              %(committerdate:iso-strict)%1f%(contents:subject)";
        let said = self.git(&[
            "for-each-ref",
            "--sort=-committerdate",
            FORMAT,
            "refs/heads",
        ])?;
        Ok(said.lines().filter_map(read_branch).collect())
    }

    /// Takes a file as `version` has it, with the files that belong to it
    /// (`part.ovflow.json` and `part.ovflow.layout.json`, a pattern and its
    /// picture), into a folder of its own and says where it is. The same
    /// state is taken out once.
    pub fn take(&self, path: &str, version: &Version) -> Result<PathBuf> {
        let whole = self.inside(path)?;
        let not_there = || GitError::NotThere {
            path: path.to_owned(),
            version: said_of(version),
        };
        if *version == Version::Working {
            let file = self.at.join(path);
            return if file.is_file() {
                Ok(file)
            } else {
                Err(not_there())
            };
        }
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let stem = format!("{}.", name.split('.').next().unwrap_or(name));
        let listed = self.listed(folder, version)?;
        let belongs = |p: &str| {
            let rest = p.strip_prefix(&whole[..whole.len() - name.len()]);
            rest.is_some_and(|r| !r.contains('/') && (r == name || r.starts_with(&stem)))
        };
        let mine: Vec<(String, String)> = listed.into_iter().filter(|(_, p)| belongs(p)).collect();
        if !mine.iter().any(|(_, p)| *p == whole) {
            return Err(not_there());
        }
        let mut key = String::new();
        for (blob, path) in &mine {
            key.push_str(&format!("{blob} {path}\n"));
        }
        let digest = sha256_text(key.as_bytes());
        let digest: String = digest.chars().filter(char::is_ascii_hexdigit).collect();
        let to = std::env::temp_dir().join("openvision-versions");
        let to = to.join(
            digest
                .get(digest.len().saturating_sub(24)..)
                .unwrap_or(&digest),
        );
        std::fs::create_dir_all(&to)?;
        for (blob, p) in &mine {
            let own = p.rsplit('/').next().unwrap_or(p);
            let file = to.join(own);
            if file.is_file() {
                continue;
            }
            let size = self.git(&["cat-file", "-s", blob])?;
            if size.trim().parse::<usize>().unwrap_or(usize::MAX) > MAX_FILE {
                if *p == whole {
                    return Err(GitError::TooLarge(path.to_owned()));
                }
                continue;
            }
            let args = ["cat-file", "blob", blob.as_str()];
            let mut asked = Asked::new(&args);
            asked.most = MAX_FILE + 1;
            let bytes = run(&self.at, &asked)?;
            if bytes.starts_with(b"version https://git-lfs.github.com/spec/") {
                if *p == whole {
                    return Err(GitError::Pointer(path.to_owned()));
                }
                continue;
            }
            // Another process may take the same out: whole, or not there.
            let part = to.join(format!("{own}.{}.part", std::process::id()));
            std::fs::write(&part, &bytes)?;
            std::fs::rename(&part, &file)?;
        }
        Ok(to.join(name))
    }

    /// The contents of the files of one folder: their id and their path in the
    /// repository.
    fn listed(&self, folder: &str, version: &Version) -> Result<Vec<(String, String)>> {
        let below = format!("{}{folder}", self.prefix);
        let below = below.trim_end_matches('/');
        let tree = |commit: &str| -> Result<Vec<(String, String)>> {
            let name = format!("{commit}:{below}");
            let said = match self.git(&["ls-tree", "-z", "--full-tree", &name]) {
                Err(GitError::Refused(_)) => return Ok(Vec::new()),
                other => other?,
            };
            let read = |entry: &str| {
                let (about, path) = entry.split_once('\t')?;
                let mut about = about.split(' ').skip(1);
                let (kind, id) = (about.next()?, about.next()?);
                let whole = match below {
                    "" => path.to_owned(),
                    _ => format!("{below}/{path}"),
                };
                (kind == "blob").then(|| (id.to_owned(), whole))
            };
            Ok(said.split('\0').filter_map(read).collect())
        };
        let staged = |stage: &str| -> Result<Vec<(String, String)>> {
            let place = match below {
                "" => ":/".to_owned(),
                _ => format!(":/{below}"),
            };
            let args = ["ls-files", "--full-name", "-s", "-z", "--", &place];
            let mut asked = Asked::new(&args);
            asked.patterns = true;
            let said = text(run(&self.at, &asked)?);
            let read = |entry: &str| {
                let (about, path) = entry.split_once('\t')?;
                let mut about = about.split(' ').skip(1);
                let (id, at) = (about.next()?, about.next()?);
                (at == stage).then(|| (id.to_owned(), path.to_owned()))
            };
            Ok(said.split('\0').filter_map(read).collect())
        };
        match version {
            Version::Commit(id) => tree(&self.commit_id(id)?),
            Version::Head => match self.head()? {
                Some(head) => tree(&head),
                None => Ok(Vec::new()),
            },
            Version::Index => staged("0"),
            Version::Stage(n) => staged(&n.to_string()),
            Version::Working => Ok(Vec::new()),
        }
    }

    /// The lines that differ, as git writes them, and whether that is all.
    pub fn text(&self, path: &str, from: &Version, to: &Version) -> Result<(String, bool)> {
        self.inside(path)?;
        let id = |v: &Version| match v {
            Version::Commit(id) => self.commit_id(id),
            _ => self.base(),
        };
        let mut args: Vec<String> = ["diff", "--no-ext-diff", "--no-textconv", "--no-color", "-M"]
            .map(str::to_owned)
            .into();
        match (from, to) {
            (Version::Index, Version::Working) => {}
            (Version::Index, _) => args.extend(["--cached".into(), "-R".into(), id(to)?]),
            (_, Version::Working) => args.push(id(from)?),
            (_, Version::Index) => args.extend(["--cached".into(), id(from)?]),
            _ => args.extend([id(from)?, id(to)?]),
        }
        args.extend(["--".into(), path.to_owned()]);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut asked = Asked::new(&args);
        asked.most = MAX_TEXT;
        asked.cut = true;
        let said = run(&self.at, &asked)?;
        let whole = said.len() < MAX_TEXT;
        Ok((text(said), whole))
    }

    /// Takes files as they are into the next commit; a file that is gone as
    /// gone. Git refuses what it ignores.
    pub fn stage(&self, paths: &[String]) -> Result<()> {
        self.about(&["add"], paths)
    }

    /// The next commit has them as the last one. The files stay as they are.
    pub fn unstage(&self, paths: &[String]) -> Result<()> {
        // Also before the first commit.
        self.about(&["reset", "--quiet"], paths)
    }

    fn about(&self, command: &[&str], paths: &[String]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut names = Vec::new();
        for path in paths {
            self.inside(path)?;
            names.extend_from_slice(path.as_bytes());
            names.push(0);
        }
        let mut args = command.to_vec();
        args.extend(["--pathspec-from-file=-", "--pathspec-file-nul"]);
        let mut asked = Asked::new(&args);
        asked.input = Some(names);
        asked.writes = true;
        run(&self.at, &asked).map(|_| ())
    }

    /// Commits what is staged, if it is still what `index` says was looked at
    /// ([`GitStatus::index`]). Hooks run and may refuse; nothing is added or
    /// left out. Returns the id of the commit.
    pub fn commit(&self, message: &str, index: &str) -> Result<String> {
        if self.index()? != index {
            return Err(GitError::Changed);
        }
        let mut asked = Asked::new(&["commit", "--quiet", "--file=-"]);
        asked.input = Some(message.as_bytes().to_vec());
        asked.writes = true;
        // Hooks take as long as they take.
        asked.patient = true;
        run(&self.at, &asked)?;
        self.head()?
            .ok_or_else(|| GitError::Refused("git made no commit".into()))
    }
}

fn said_of(version: &Version) -> String {
    match version {
        Version::Commit(id) => format!("commit {}", id.get(..7).unwrap_or(id)),
        Version::Head => "the last commit".into(),
        Version::Index => "what is staged".into(),
        Version::Working => "the folder".into(),
        Version::Stage(1) => "what both began from".into(),
        Version::Stage(2) => "this branch".into(),
        Version::Stage(_) => "the branch that is merged".into(),
    }
}

fn text(bytes: Vec<u8>) -> String {
    match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    }
}

/// `git status --porcelain=v2 --branch -z`.
fn read_status(said: &str, prefix: &str) -> GitStatus {
    let mut status = GitStatus {
        root: String::new(),
        branch: None,
        head: None,
        upstream: None,
        ahead: 0,
        behind: 0,
        underway: None,
        files: Vec::new(),
        staged_elsewhere: Vec::new(),
        index: String::new(),
    };
    let mut entries = said.split('\0');
    while let Some(entry) = entries.next() {
        if let Some(head) = entry.strip_prefix("# branch.") {
            let (what, value) = head.split_once(' ').unwrap_or((head, ""));
            match what {
                "oid" if value != "(initial)" => status.head = Some(value.to_owned()),
                "head" if value != "(detached)" => status.branch = Some(value.to_owned()),
                "upstream" => status.upstream = Some(value.to_owned()),
                "ab" => {
                    let count = |sign: char| {
                        let mut words = value.split(' ');
                        let word = words.find_map(|w| w.strip_prefix(sign));
                        word.and_then(|n| n.parse().ok()).unwrap_or(0)
                    };
                    (status.ahead, status.behind) = (count('+'), count('-'));
                }
                _ => {}
            }
            continue;
        }
        let (kind, rest) = entry.split_once(' ').unwrap_or((entry, ""));
        let state = |at: usize| rest.chars().nth(at).and_then(FileState::of);
        // The path is what comes after a fixed number of fields.
        let after = |fields: usize| rest.splitn(fields + 1, ' ').nth(fields);
        let (path, mut file) = match kind {
            "1" => (after(7), changed(state(0), state(1))),
            "2" => (after(8), changed(state(0), state(1))),
            "u" => {
                let mut file = changed(None, None);
                file.conflicted = true;
                (after(9), file)
            }
            "?" => {
                let mut file = changed(None, None);
                file.untracked = true;
                (Some(rest), file)
            }
            _ => continue,
        };
        let before = if kind == "2" { entries.next() } else { None };
        let Some(path) = path else { continue };
        let Some(own) = path.strip_prefix(prefix) else {
            if file.staged.is_some() {
                status.staged_elsewhere.push(path.to_owned());
            }
            continue;
        };
        file.path = own.to_owned();
        file.from = before.map(|b| b.strip_prefix(prefix).unwrap_or(b).to_owned());
        status.files.push(file);
    }
    status.files.sort_by(|a, b| a.path.cmp(&b.path));
    status
}

fn changed(staged: Option<FileState>, unstaged: Option<FileState>) -> ChangedFile {
    ChangedFile {
        path: String::new(),
        staged,
        unstaged,
        untracked: false,
        conflicted: false,
        from: None,
    }
}

fn read_commit(entry: &str) -> Option<Commit> {
    let mut fields = entry.splitn(6, '\u{1f}');
    let mut next = || fields.next().map(str::to_owned);
    let id = next().filter(|id| !id.trim().is_empty())?;
    Some(Commit {
        id: id.trim().to_owned(),
        parents: next()?
            .split(' ')
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect(),
        author: next()?,
        date: next()?,
        subject: next()?,
        body: next()?.trim().to_owned(),
    })
}

/// `--name-status -z`: a letter, a path, and for a rename the new path.
fn read_names(said: &str, prefix: &str) -> Vec<CommitFile> {
    let mut fields = said.split('\0').filter(|f| !f.is_empty());
    let mut files = Vec::new();
    while let Some(letter) = fields.next() {
        let Some(state) = letter.chars().next().and_then(FileState::of) else {
            break;
        };
        let Some(first) = fields.next() else { break };
        let moved = letter.starts_with(['R', 'C']);
        let (from, path) = if moved {
            (Some(first), fields.next().unwrap_or(first))
        } else {
            (None, first)
        };
        if let Some(own) = path.strip_prefix(prefix) {
            files.push(CommitFile {
                path: own.to_owned(),
                state,
                from: from.map(|f| f.strip_prefix(prefix).unwrap_or(f).to_owned()),
            });
        }
    }
    files
}

fn read_branch(line: &str) -> Option<Branch> {
    let mut fields = line.splitn(5, '\u{1f}');
    let mut next = || fields.next().map(str::to_owned);
    Some(Branch {
        name: next()?,
        current: next()? == "*",
        upstream: next().filter(|u| !u.is_empty()),
        date: next()?,
        subject: next()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_is_read_with_its_branch_its_renames_and_what_lies_elsewhere() {
        let said = [
            "# branch.oid abc",
            "# branch.head main",
            "# branch.upstream origin/main",
            "# branch.ab +2 -1",
            "1 MM N... 100644 100644 100644 a b line/a file.ovflow.json",
            "2 R. N... 100644 100644 100644 a b R100 line/new.png",
            "line/old.png",
            "1 A. N... 000000 100644 100644 a b other/x",
            "1 .M N... 100644 100644 100644 a b other/y",
            "u UU N... 100644 100644 100644 100644 a b c line/both.ovflow.json",
            "? line/not yet",
            "",
        ]
        .join("\0");
        let status = read_status(&said, "line/");
        assert_eq!(status.branch.as_deref(), Some("main"));
        assert_eq!((status.ahead, status.behind), (2, 1));
        assert_eq!(status.staged_elsewhere, ["other/x"]);
        let names: Vec<_> = status.files.iter().map(|f| f.path.as_str()).collect();
        let expected = [
            "a file.ovflow.json",
            "both.ovflow.json",
            "new.png",
            "not yet",
        ];
        assert_eq!(names, expected);
        let [both, conflict, moved, new] = &status.files[..] else {
            panic!("{names:?}")
        };
        assert_eq!(both.staged, Some(FileState::Modified));
        assert_eq!(both.unstaged, Some(FileState::Modified));
        assert!(conflict.conflicted);
        assert_eq!(moved.from.as_deref(), Some("old.png"));
        assert_eq!(
            (moved.staged, moved.unstaged),
            (Some(FileState::Renamed), None)
        );
        assert!(new.untracked && new.staged.is_none());
    }

    #[test]
    fn a_version_is_an_id_or_one_of_three_words() {
        assert_eq!(Version::parse("index").unwrap(), Version::Index);
        assert!(Version::parse("0123abc").is_ok());
        for not in ["", "main", "--output=x", "HEAD~1", "abc", "0123abc:../x"] {
            assert!(Version::parse(not).is_err(), "{not}");
        }
    }
}
