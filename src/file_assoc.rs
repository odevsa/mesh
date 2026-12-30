//! Default-application handling for 3D files on Linux, through `xdg-mime`.
//!
//! This module knows nothing about the interface: the UI reads the state from
//! [`FileAssociations`] and asks for changes, and every command runs on a
//! background thread. On Windows the installer owns the associations and on
//! macOS the bundle does, so callers must check [`SUPPORTED`] first.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};

pub const SUPPORTED: bool = cfg!(target_os = "linux");

const DESKTOP_ID: &str = "mesh.desktop";

pub struct Format {
    pub label: &'static str,
    mime_types: &'static [&'static str],
}

pub const FORMATS: &[Format] = &[
    Format { label: "STL", mime_types: &["model/stl", "application/x-stl"] },
    Format { label: "3MF", mime_types: &["model/3mf"] },
    Format { label: "OBJ", mime_types: &["model/obj"] },
    Format { label: "glTF / GLB", mime_types: &["model/gltf+json", "model/gltf-binary"] },
    Format { label: "FBX", mime_types: &["model/fbx", "application/x-fbx", "model/vnd.fbx"] },
    Format { label: "DAE", mime_types: &["model/vnd.collada+xml"] },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssocError {
    /// `xdg-mime` is not installed.
    ToolMissing,
    /// `xdg-mime` could not run or reported a failure.
    CommandFailed(String),
}

/// Result of a request to become the default, based on the state read back
/// from the system and not on the exit code alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Applied,
    /// Labels of the requested formats that still open with another program.
    NotApplied(Vec<&'static str>),
    Failed(AssocError),
}

struct Reply {
    /// One entry per item of [`FORMATS`].
    states: Result<Vec<bool>, AssocError>,
    outcome: Option<Outcome>,
}

#[derive(Default)]
pub struct FileAssociations {
    states: Option<Result<Vec<bool>, AssocError>>,
    outcome: Option<Outcome>,
    pending: Option<Receiver<Reply>>,
}

impl FileAssociations {
    /// Last state read from the system; `None` until the first read finishes.
    pub fn states(&self) -> Option<&Result<Vec<bool>, AssocError>> {
        self.states.as_ref()
    }

    pub fn outcome(&self) -> Option<&Outcome> {
        self.outcome.as_ref()
    }

    pub fn is_busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Reads the current defaults in the background. `wake` is called when the
    /// answer is ready to be collected by [`Self::poll`].
    pub fn refresh(&mut self, wake: impl FnOnce() + Send + 'static) {
        if !self.is_busy() {
            self.outcome = None;
            self.states = None;
            self.start(|| Reply { states: query_states(&run_xdg_mime), outcome: None }, wake);
        }
    }

    /// Makes Mesh the default for the given [`FORMATS`] indices, in the background.
    pub fn make_default(&mut self, formats: Vec<usize>, wake: impl FnOnce() + Send + 'static) {
        if !self.is_busy() {
            self.outcome = None;
            self.start(move || apply(&formats, &run_xdg_mime), wake);
        }
    }

    fn start(
        &mut self,
        job: impl FnOnce() -> Reply + Send + 'static,
        wake: impl FnOnce() + Send + 'static,
    ) {
        let (tx, rx) = channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(job());
            wake();
        });
    }

    /// Collects a finished background job. Returns true when the state was updated.
    pub fn poll(&mut self) -> bool {
        let Some(ref rx) = self.pending else { return false };
        match rx.try_recv() {
            Ok(reply) => {
                self.states = Some(reply.states);
                self.outcome = reply.outcome;
            }
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                self.states = Some(Err(AssocError::CommandFailed("worker stopped".into())));
            }
        }
        self.pending = None;
        true
    }
}

/// Whether `mesh.desktop` is installed where the desktop environment looks for it.
pub fn is_desktop_entry_installed() -> bool {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());

    let data_home = var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|home| Path::new(&home).join(".local/share")));
    let data_dirs = var("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());

    has_desktop_entry(data_home.into_iter().chain(std::env::split_paths(&data_dirs)))
}

fn has_desktop_entry(mut data_dirs: impl Iterator<Item = PathBuf>) -> bool {
    data_dirs.any(|dir| dir.join("applications").join(DESKTOP_ID).is_file())
}

struct ToolOutput {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl ToolOutput {
    fn into_error(self) -> AssocError {
        let detail = self.stderr.trim();
        AssocError::CommandFailed(if detail.is_empty() {
            format!("xdg-mime exit code {:?}", self.code)
        } else {
            detail.to_string()
        })
    }
}

fn run_xdg_mime(args: &[&str]) -> Result<ToolOutput, AssocError> {
    let output = Command::new("xdg-mime")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => AssocError::ToolMissing,
            _ => AssocError::CommandFailed(e.to_string()),
        })?;
    Ok(ToolOutput {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

type Runner<'a> = &'a dyn Fn(&[&str]) -> Result<ToolOutput, AssocError>;

fn is_default_for(mime_type: &str, run: Runner) -> Result<bool, AssocError> {
    // On KDE, xdg-mime exits with 4 when a type simply has no default program.
    const NO_RESULT: i32 = 4;

    let output = run(&["query", "default", mime_type])?;
    match output.code {
        Some(0) => Ok(output.stdout.trim() == DESKTOP_ID),
        Some(NO_RESULT) if output.stdout.trim().is_empty() => Ok(false),
        _ => Err(output.into_error()),
    }
}

/// A format only counts as default when all of its MIME types point to Mesh.
fn query_states(run: Runner) -> Result<Vec<bool>, AssocError> {
    FORMATS
        .iter()
        .map(|format| {
            for mime_type in format.mime_types {
                if !is_default_for(mime_type, run)? {
                    return Ok(false);
                }
            }
            Ok(true)
        })
        .collect()
}

fn apply(formats: &[usize], run: Runner) -> Reply {
    let mut args = vec!["default", DESKTOP_ID];
    args.extend(formats.iter().flat_map(|&i| FORMATS[i].mime_types));

    let set_error = match run(&args) {
        Ok(output) if output.code == Some(0) => None,
        Ok(output) => Some(output.into_error()),
        Err(e) => Some(e),
    };

    let states = query_states(run);
    let outcome = match &states {
        Err(e) => Outcome::Failed(set_error.unwrap_or_else(|| e.clone())),
        Ok(states) => {
            let missing: Vec<_> =
                formats.iter().filter(|&&i| !states[i]).map(|&i| FORMATS[i].label).collect();
            match set_error {
                _ if missing.is_empty() => Outcome::Applied,
                Some(e) => Outcome::Failed(e),
                None => Outcome::NotApplied(missing),
            }
        }
    };
    Reply { states, outcome: Some(outcome) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    fn output(code: i32, stdout: &str) -> Result<ToolOutput, AssocError> {
        Ok(ToolOutput { code: Some(code), stdout: stdout.into(), stderr: String::new() })
    }

    /// Fake system where `default` works, except for the types in `stuck`.
    fn fake_system(
        stuck: &'static [&'static str],
        set_code: i32,
    ) -> impl Fn(&[&str]) -> Result<ToolOutput, AssocError> {
        let defaults = RefCell::new(HashMap::<String, String>::new());
        move |args| match args {
            ["query", "default", mime] => {
                output(0, defaults.borrow().get(*mime).map_or("", |v| v.as_str()))
            }
            ["default", app, mimes @ ..] => {
                for mime in mimes.iter().filter(|m| !stuck.contains(m)) {
                    defaults.borrow_mut().insert(mime.to_string(), format!("{app}\n"));
                }
                output(set_code, "")
            }
            _ => panic!("unexpected arguments: {args:?}"),
        }
    }

    #[test]
    fn applies_only_the_requested_format() {
        let reply = apply(&[0], &fake_system(&[], 0));
        assert_eq!(reply.outcome, Some(Outcome::Applied));
        assert_eq!(reply.states, Ok(vec![true, false, false, false, false, false]));
    }

    #[test]
    fn applies_all_formats() {
        let all: Vec<usize> = (0..FORMATS.len()).collect();
        let reply = apply(&all, &fake_system(&[], 0));
        assert_eq!(reply.outcome, Some(Outcome::Applied));
        assert_eq!(reply.states, Ok(vec![true; FORMATS.len()]));
    }

    #[test]
    fn exit_code_zero_is_not_enough() {
        // One of the two STL types keeps its old program.
        let reply = apply(&[0, 1], &fake_system(&["application/x-stl"], 0));
        assert_eq!(reply.outcome, Some(Outcome::NotApplied(vec!["STL"])));
        assert_eq!(reply.states.unwrap()[..2], [false, true]);
    }

    #[test]
    fn failed_command_is_reported_unless_the_default_changed() {
        let failed = apply(&[1], &fake_system(&["model/3mf"], 4));
        assert!(matches!(failed.outcome, Some(Outcome::Failed(AssocError::CommandFailed(_)))));

        let changed = apply(&[1], &fake_system(&[], 4));
        assert_eq!(changed.outcome, Some(Outcome::Applied));
    }

    #[test]
    fn missing_tool_is_reported() {
        let reply = apply(&[0], &|_| Err(AssocError::ToolMissing));
        assert_eq!(reply.states, Err(AssocError::ToolMissing));
        assert_eq!(reply.outcome, Some(Outcome::Failed(AssocError::ToolMissing)));
    }

    #[test]
    fn query_distinguishes_no_default_from_failure() {
        assert_eq!(is_default_for("model/stl", &|_| output(0, "")), Ok(false));
        assert_eq!(is_default_for("model/stl", &|_| output(4, "")), Ok(false));
        assert_eq!(is_default_for("model/stl", &|_| output(0, "other.desktop\n")), Ok(false));
        assert!(is_default_for("model/stl", &|_| output(3, "")).is_err());
    }

    #[test]
    fn finds_desktop_entry_in_data_dirs() {
        let dir = std::env::temp_dir().join(format!("mesh-assoc-test-{}", std::process::id()));
        let apps = dir.join("applications");
        std::fs::create_dir_all(&apps).unwrap();
        let before = has_desktop_entry(std::iter::once(dir.clone()));
        std::fs::write(apps.join(DESKTOP_ID), "").unwrap();
        let after = has_desktop_entry(std::iter::once(dir.clone()));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!before);
        assert!(after);
    }

    #[test]
    fn desktop_entry_declares_every_mime_type() {
        let entry = include_str!("../packaging/linux/mesh.desktop");
        let line = entry.lines().find_map(|l| l.strip_prefix("MimeType=")).unwrap();
        let declared: Vec<_> = line.split(';').collect();
        for mime_type in FORMATS.iter().flat_map(|f| f.mime_types) {
            assert!(declared.contains(mime_type), "{mime_type} missing in mesh.desktop");
        }
    }
}
