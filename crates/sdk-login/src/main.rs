//! The SDK login program, which the game starts in place of the SDK's window. It shows no
//! window and sends its answer at once (see the library). It logs a line per step to
//! `%TEMP%\bugfield_login.log`: the action and how each message went, never the session.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    windows::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("the SDK login runs on Windows, started by the game");
    std::process::exit(2);
}

#[cfg(windows)]
mod windows {
    use std::ffi::OsStr;
    use std::io::Write;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::time::Duration;

    use sdk_login::{Action, Session, messages, pipe_name, start_over_past};
    use windows_sys::Win32::Foundation::{
        CloseHandle, GENERIC_READ, GENERIC_WRITE, GetLastError, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, OPEN_EXISTING, WriteFile};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;

    /// The game reopens its pipe for each message; it may take a moment.
    const ATTEMPTS: u32 = 50;
    const RETRY: Duration = Duration::from_millis(200);
    const BETWEEN: Duration = Duration::from_millis(300);
    /// The log starts over past this many bytes (hundreds of runs).
    const LONGEST_LOG: u64 = 64 * 1024;

    pub fn run() {
        let _ = start_over_past(&log_path(), LONGEST_LOG);
        let args: Vec<String> = std::env::args().skip(1).collect();
        let action = Action::from_args(&args.join(" "));
        let session = Session::from_env(|name| std::env::var(name).ok());
        let Some(game) = parent_pid() else {
            log("no game process found");
            return;
        };
        log(&format!(
            "action {action:?}, session {}, game pid {game}",
            if session.is_some() {
                "given"
            } else {
                "missing"
            }
        ));
        let pipe = pipe_name(game);
        for message in messages(&action, session.as_ref()) {
            match send(&pipe, message.as_bytes()) {
                Ok(attempts) => log(&format!("sent a message (attempt {attempts})")),
                Err(code) => {
                    log(&format!("could not send to {pipe}: error {code}"));
                    return;
                }
            }
            std::thread::sleep(BETWEEN);
        }
    }

    /// Writes one message as one connection. Returns the attempt it took, or the last error.
    fn send(pipe: &str, bytes: &[u8]) -> Result<u32, u32> {
        let name: Vec<u16> = OsStr::new(pipe).encode_wide().chain([0]).collect();
        let mut error = 0;
        for attempt in 1..=ATTEMPTS {
            // SAFETY: `name` is a NUL-terminated wide string that outlives the call.
            let handle = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            };
            if handle == INVALID_HANDLE_VALUE {
                // SAFETY: reads this thread's last error.
                error = unsafe { GetLastError() };
                std::thread::sleep(RETRY);
                continue;
            }
            let mut written = 0;
            // SAFETY: `handle` is open; `bytes` and `written` are valid for the call.
            let ok = unsafe {
                WriteFile(
                    handle,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                    &mut written,
                    std::ptr::null_mut(),
                )
            };
            // SAFETY: reads this thread's last error, then closes the handle opened above.
            let result = if ok != 0 && written as usize == bytes.len() {
                Ok(attempt)
            } else {
                Err(unsafe { GetLastError() })
            };
            unsafe { CloseHandle(handle) };
            return result;
        }
        Err(error)
    }

    /// The process that started this one: the game.
    fn parent_pid() -> Option<u32> {
        // SAFETY: plain calls; the snapshot handle is closed before returning.
        unsafe {
            let me = GetCurrentProcessId();
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return None;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut parent = None;
            let mut more = Process32FirstW(snapshot, &mut entry) != 0;
            while more {
                if entry.th32ProcessID == me {
                    parent = Some(entry.th32ParentProcessID);
                    break;
                }
                more = Process32NextW(snapshot, &mut entry) != 0;
            }
            CloseHandle(snapshot);
            parent
        }
    }

    fn log_path() -> PathBuf {
        std::env::temp_dir().join("bugfield_login.log")
    }

    fn log(line: &str) {
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path())
        {
            let _ = writeln!(file, "{line}");
        }
    }
}
