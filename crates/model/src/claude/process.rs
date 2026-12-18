//! The real Claude Code: where it is on this computer, who it is signed in as, and the running
//! program.

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use super::{LOCKED, SYSTEM, Wire};

/// What Claude Code is called. On Windows npm puts a `.cmd` file in place of a program.
const NAMES: &[&str] = if cfg!(windows) {
    &["claude.exe", "claude.cmd"]
} else {
    &["claude"]
};

/// What is said once Claude Code has ended by itself.
const ENDED: &str = "it closed unexpectedly. Run claude in a terminal to see why, or update it.";

/// The longest Claude Code may take to say who is signed in.
const STATUS_TIMEOUT: Duration = Duration::from_secs(20);

/// How often, and how many times, a Claude Code that was let go is looked at before it is made to end.
const LEAVING: (Duration, u32) = (Duration::from_millis(100), 30);

/// The Claude Code on this computer, if there is one.
pub fn find() -> Option<PathBuf> {
    find_in(folders())
}

/// The first Claude Code in these folders. A folder named from wherever the app was started is
/// passed over: anyone could have put a program there.
pub fn find_in(folders: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    folders
        .into_iter()
        .filter(|folder| folder.is_absolute())
        .flat_map(|folder| NAMES.iter().map(move |name| folder.join(name)))
        .find(|file| file.is_file())
}

/// Where programs are looked for, and then where Claude Code is usually put: an app opened from
/// the Dock or Finder is not told of the folders a terminal knows.
fn folders() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = env::var_os("PATH").iter().flat_map(env::split_paths).collect();
    let home = env::home_dir();
    // Where Claude Code's own installer puts it, on every system.
    folders.extend(home.iter().map(|home| home.join(".local/bin")));
    if cfg!(windows) {
        folders.extend(env::var_os("APPDATA").map(|data| Path::new(&data).join("npm")));
        return folders;
    }
    folders.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    if let Some(home) = home {
        folders.extend([".claude/local", ".npm-global/bin", ".bun/bin", ".volta/bin"].map(|folder| home.join(folder)));
        // One folder for each version of Node.js.
        let versions = fs::read_dir(home.join(".nvm/versions/node")).into_iter().flatten().flatten();
        folders.extend(versions.map(|version| version.path().join("bin")));
    }
    folders
}

/// Claude Code at `file`, to be started the same way whatever it is asked: in the person's own
/// folder, with no key of opendive's to be paid with, and with no window of its own.
fn command(file: &Path) -> Command {
    let mut command = Command::new(file);
    // A key in the environment, which a `.env` file fills, must never be what Claude Code is paid
    // with, and no other server may stand in for Anthropic's.
    for (name, _) in env::vars_os() {
        let name_upper = name.to_string_lossy().to_ascii_uppercase();
        if name_upper.ends_with("_API_KEY") || name_upper == "ANTHROPIC_AUTH_TOKEN" || name_upper == "ANTHROPIC_BASE_URL" {
            command.env_remove(name);
        }
    }
    // Claude Code from npm is a script that needs Node.js, which is beside it or in one of the others.
    let beside = file.parent().map(Path::to_owned);
    if let Ok(path) = env::join_paths(beside.into_iter().chain(folders())) {
        command.env("PATH", path);
    }
    // Claude Code reads instructions from the folder it is started in. This one is the person's own.
    if let Some(home) = env::home_dir() {
        command.current_dir(home);
    }
    #[cfg(windows)]
    {
        // No console window, which would come up over the screen being looked at.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    command
}

/// What `claude auth status --json` says: whether it is signed in, and with what. `Err` is why it
/// could not be asked, in words for a person.
pub fn status(file: &Path) -> Result<Value, String> {
    let mut child = command(file)
        .args(["auth", "status", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("it could not be started: {error}"))?;
    let mut stdout = child.stdout.take().ok_or(ENDED)?;
    let (tell, told) = channel();
    thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        let _ = tell.send(text);
    });
    let Ok(text) = told.recv_timeout(STATUS_TIMEOUT) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("it took too long to say who is signed in.".into());
    };
    let _ = child.wait();
    // Signed out, it says so in JSON too, and ends with a failure.
    serde_json::from_str(text.trim()).map_err(|_| "it did not say who is signed in. Update it, then try again.".into())
}

/// A running `claude -p`, for one turn. It ends when this is dropped.
pub struct Process {
    /// Both are there until this is dropped.
    child: Option<Child>,
    input: Option<ChildStdin>,
    output: Receiver<Value>,
}

impl Process {
    /// Starts the Claude Code at `file`, asking for `model` or, with nothing, its own choice. `Err`
    /// is why it could not, in words for a person.
    pub fn start(file: &Path, model: Option<&str>) -> Result<Self, String> {
        let mut command = command(file);
        command.args(LOCKED).args(["--system-prompt", SYSTEM]);
        if let Some(model) = model {
            command.args(["--model", model]);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("it could not be started: {error}"))?;

        let (tell, output) = channel();
        if let Some(stdout) = child.stdout.take() {
            // Reading waits for as long as Claude Code is quiet, so it has a thread of its own. It
            // ends with Claude Code.
            thread::spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    // A line that is no message is something Claude Code printed.
                    let Ok(message) = serde_json::from_str(&line) else { continue };
                    if tell.send(message).is_err() {
                        break;
                    }
                }
            });
        }
        Ok(Self {
            input: child.stdin.take(),
            child: Some(child),
            output,
        })
    }
}

impl Wire for Process {
    fn send(&mut self, message: &Value) -> Result<(), String> {
        let input = self.input.as_mut().ok_or(ENDED)?;
        // Claude Code reads a message once its line has ended.
        let line = format!("{message}\n");
        input.write_all(line.as_bytes()).map_err(|_| ENDED.to_owned())?;
        input.flush().map_err(|_| ENDED.to_owned())
    }

    fn receive(&mut self, wait: Duration) -> Result<Option<Value>, String> {
        match self.output.recv_timeout(wait) {
            Ok(message) => Ok(Some(message)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(ENDED.to_owned()),
        }
    }
}

impl Drop for Process {
    /// Claude Code ends by itself once nothing more can be said to it. It is let go that way first,
    /// because what was started may be a script with Claude Code under it, which would be left behind.
    fn drop(&mut self) {
        self.input = None;
        let Some(mut child) = self.child.take() else { return };
        // Nobody waits for it here: the turn it answered is over.
        thread::spawn(move || {
            let (pause, times) = LEAVING;
            for _ in 0..times {
                if !matches!(child.try_wait(), Ok(None)) {
                    return;
                }
                thread::sleep(pause);
            }
            let _ = child.kill();
            let _ = child.wait();
        });
    }
}
