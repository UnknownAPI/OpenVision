//! One call of `git`: never a shell, never a question at a terminal, bounded
//! in time and in what is read.

use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::{GitError, Result};

/// A question is answered in this time, or given up.
const PATIENCE: Duration = Duration::from_secs(30);

pub(crate) struct Asked<'a> {
    args: &'a [&'a str],
    pub input: Option<Vec<u8>>,
    /// It changes the repository, so it may take locks.
    pub writes: bool,
    /// It is waited for however long it takes.
    pub patient: bool,
    /// Paths may be written as `:/path`.
    pub patterns: bool,
    /// As many bytes as are read.
    pub most: usize,
    /// More than that is left out instead of refused.
    pub cut: bool,
}

impl<'a> Asked<'a> {
    pub fn new(args: &'a [&'a str]) -> Self {
        Self {
            args,
            input: None,
            writes: false,
            patient: false,
            patterns: false,
            most: 32 * 1024 * 1024,
            cut: false,
        }
    }
}

fn command(at: &Path, asked: &Asked) -> Command {
    let mut command = Command::new("git");
    command
        // A repository may name programs in its configuration. The one that
        // watches files is not needed to answer, and a folder that was only
        // opened starts nothing. Hooks of a commit are the person's own.
        .args(["-c", "core.fsmonitor=false", "-c", "core.quotePath=false"])
        .args(asked.args)
        .current_dir(at)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "")
        .env("GIT_OPTIONAL_LOCKS", if asked.writes { "1" } else { "0" })
        // Not those of a program this one was started by.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_PREFIX")
        .env_remove("GIT_EXTERNAL_DIFF")
        .stdin(if asked.input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if !asked.patterns {
        command.env("GIT_LITERAL_PATHSPECS", "1");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
    command
}

/// All of a stream, so that the program is never held up; only the first
/// `most` bytes are kept.
fn read(mut from: impl Read, most: usize) -> (Vec<u8>, bool) {
    let mut kept = Vec::new();
    let mut buffer = [0; 16 * 1024];
    let mut more = false;
    while let Ok(n) = from.read(&mut buffer) {
        if n == 0 {
            break;
        }
        let room = most - kept.len();
        more |= n > room;
        kept.extend_from_slice(&buffer[..n.min(room)]);
    }
    (kept, more)
}

pub(crate) fn run(at: &Path, asked: &Asked) -> Result<Vec<u8>> {
    if !at.is_dir() {
        return Err(std::io::Error::new(ErrorKind::NotFound, "the folder is not there").into());
    }
    let mut child = command(at, asked).spawn().map_err(|e| match e.kind() {
        ErrorKind::NotFound => GitError::Missing,
        _ => GitError::Io(e),
    })?;
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    thread::scope(|scope| {
        if let (Some(mut stdin), Some(input)) = (stdin, asked.input.as_deref()) {
            // It may end without reading everything; what it says counts.
            scope.spawn(move || {
                let _ = stdin.write_all(input);
            });
        }
        let out = scope.spawn(move || stdout.map(|o| read(o, asked.most)).unwrap_or_default());
        let err = scope.spawn(move || stderr.map(|e| read(e, 64 * 1024)).unwrap_or_default());
        let begun = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if !asked.patient && begun.elapsed() > PATIENCE {
                child.kill()?;
                child.wait()?;
                return Err(GitError::Slow);
            }
            let waited = begun.elapsed().as_millis() as u64;
            thread::sleep(Duration::from_millis((waited / 8).clamp(1, 50)));
        };
        let (said, more) = out.join().unwrap_or_default();
        let (why, _) = err.join().unwrap_or_default();
        if !status.success() {
            let mut why = String::from_utf8_lossy(&why).trim().to_owned();
            // A hook may say why on either stream.
            if why.is_empty() {
                why = String::from_utf8_lossy(&said).trim().to_owned();
            }
            if why.is_empty() {
                why = format!("git {} failed ({status})", asked.args.join(" "));
            }
            return Err(GitError::Refused(why));
        }
        if more && !asked.cut {
            return Err(GitError::TooLarge("the answer of git".into()));
        }
        Ok(said)
    })
}
