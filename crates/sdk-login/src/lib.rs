//! What the SDK login says to the game, apart from how it says it (a Windows named pipe,
//! in `main.rs`).
//!
//! The game starts the SDK's window, `PCSDKUI.exe`, with one argument like
//! `gameName||qgpc&action||callLogin&url||...`, and listens on the pipe
//! `\\.\pipe\quickpc<the game's process id>`. Each message is one connection carrying one
//! JSON object: `{"action":"init"}` first, then the result. For a login that is
//! `loginSuccess` with the account's id, name and token, or `loginCancel`; payments are always
//! cancelled. The game starts the window again for each login of a run (a return to the title
//! screen hours later included), and each time the SDK login answers at once, with the session
//! the launcher put in the game's environment ([`Session`]); there is no window.

use serde_json::json;

/// The environment variables the launcher starts the game with, which the game passes on to
/// the SDK's window when it starts it.
pub const ENV_UID: &str = "BUGFIELD_LOGIN_UID";
pub const ENV_NAME: &str = "BUGFIELD_LOGIN_NAME";
pub const ENV_TOKEN: &str = "BUGFIELD_LOGIN_TOKEN";

const MAX_UID: usize = 20;
const MAX_NAME: usize = 64;
const MAX_TOKEN: usize = 256;

/// The player's session for this run of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// The account's number, as the gate wants it.
    pub uid: String,
    pub name: String,
    /// The game's login token.
    pub token: String,
}

impl Session {
    /// The environment that carries this session to the SDK login.
    pub fn env(&self) -> [(&'static str, &str); 3] {
        [
            (ENV_UID, &self.uid),
            (ENV_NAME, &self.name),
            (ENV_TOKEN, &self.token),
        ]
    }

    /// The session in the environment `var` reads, if it is all there and well formed: digits
    /// for the id, printable ASCII for the token, a name without control characters.
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let uid = var(ENV_UID)?;
        let name = var(ENV_NAME)?;
        let token = var(ENV_TOKEN)?;
        let fine = (1..=MAX_UID).contains(&uid.len())
            && uid.bytes().all(|b| b.is_ascii_digit())
            && (1..=MAX_NAME).contains(&name.chars().count())
            && !name.chars().any(char::is_control)
            && (1..=MAX_TOKEN).contains(&token.len())
            && token.bytes().all(|b| b.is_ascii_graphic());
        fine.then_some(Session { uid, name, token })
    }
}

/// What the game asked the SDK's window for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Login,
    Pay,
    /// Anything else (the user centre): declined.
    Other(String),
}

impl Action {
    /// The `action||...` part of the game's argument; a login when there is none.
    pub fn from_args(args: &str) -> Self {
        let value = args
            .split('&')
            .find_map(|part| part.trim_matches('"').strip_prefix("action||"))
            .unwrap_or("callLogin");
        match value {
            "callLogin" => Action::Login,
            "callPay" => Action::Pay,
            other => Action::Other(other.to_owned()),
        }
    }
}

/// The messages to send, in order: `init`, then the answer.
pub fn messages(action: &Action, session: Option<&Session>) -> Vec<String> {
    let init = json!({"action": "init", "params": {}});
    let answer = match (action, session) {
        (Action::Login, Some(s)) => json!({
            "action": "loginSuccess",
            "params": {
                "authToken": s.token,
                "timeleft": "-1",
                "uid": s.uid,
                "userToken": s.token,
                "username": s.name,
            }
        }),
        (Action::Pay, _) => json!({"action": "payCancel", "params": {}}),
        (Action::Login, None) | (Action::Other(_), _) => {
            json!({"action": "loginCancel", "params": {}})
        }
    };
    vec![init.to_string(), answer.to_string()]
}

/// The game's pipe, named after its process id.
pub fn pipe_name(game_pid: u32) -> String {
    format!(r"\\.\pipe\quickpc{game_pid}")
}

/// Deletes the log once it is past `longest` bytes, so the next line starts a new one. A missing
/// log counts as a short one.
pub fn start_over_past(log: &std::path::Path, longest: u64) -> std::io::Result<()> {
    match std::fs::metadata(log) {
        Ok(m) if m.len() > longest => std::fs::remove_file(log),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}
