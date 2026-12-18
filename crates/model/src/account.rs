//! The player's account on each server: logging in or registering through the server's
//! account service, staying logged in (a device token the server can revoke, never the
//! password), and the game's login for each start.
//!
//! The service is found through the server's dispatch (`/bugfield/launcher` names its port,
//! see [`ServerInfo`]) and is always reached over HTTPS on the server's own host, so a changed
//! answer from the plain HTTP dispatch cannot send the password anywhere else. The key
//! exchange prefers the post-quantum hybrid X25519MLKEM768.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use launcher_core::Address;
use sdk_login::Session;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ureq::tls::{Certificate, RootCerts, TlsConfig, TlsProvider};

use crate::atomic;
use crate::events::{EventBanner, parse_events};
use crate::i18n::Text;
use crate::msg;
use crate::servers::ServerLogin;

const MAX_REPLY: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AccountError {
    #[error("{0}")]
    Unreachable(String),
    /// The server has no account service.
    #[error("the server has no account service")]
    NoService,
    /// The service refused, with its code.
    #[error("refused: {0}")]
    Refused(String),
    #[error("the reply does not read: {0}")]
    Reply(String),
    #[error("the server's certificate file does not read: {0}")]
    Certificate(String),
}

impl AccountError {
    /// The launcher's login is no longer valid: the player must log in again.
    pub fn logged_out(&self) -> bool {
        matches!(self, AccountError::Refused(code) if code == "bad-device")
    }

    pub fn text(&self) -> Text {
        match self {
            AccountError::Unreachable(detail) => msg::account_unreachable(detail),
            AccountError::NoService => msg::account_no_service(),
            AccountError::Reply(_) => msg::account_bad_reply(),
            AccountError::Certificate(detail) => msg::account_certificate(detail),
            AccountError::Refused(code) => match code.as_str() {
                "wrong-login" => msg::account_wrong_login(),
                "wrong-password" => msg::account_wrong_password(),
                "no-password" => msg::account_no_password(),
                "name-taken" => msg::account_name_taken(),
                "bad-name" => msg::account_bad_name(),
                "bad-password" => msg::account_bad_password(),
                "too-many-attempts" => msg::account_too_many(),
                "busy" => msg::account_busy(),
                "bad-device" => msg::account_logged_out(),
                _ => msg::account_server_error(),
            },
        }
    }
}

/// A launcher logged in to an account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Login {
    pub uid: String,
    pub name: String,
    /// Keeps this launcher logged in; the password is not kept.
    pub device: String,
}

impl ServerLogin {
    /// Asks the server's dispatch which logins it supports (when the player adds a server
    /// with the Bugfield login chosen): the Bugfield login when it names an account service;
    /// without `/bugfield/launcher` or without the service, only the game's own. For a server
    /// that does not answer, the error is returned: its logins are not known.
    pub fn find(address: &Address, timeout: Duration) -> Result<Self, AccountError> {
        match ServerInfo::fetch(address, timeout) {
            Ok(info) => Ok(Self::of(&info)),
            Err(AccountError::NoService) => Ok(ServerLogin::Game),
            Err(e) => Err(e),
        }
    }

    pub fn of(info: &ServerInfo) -> Self {
        match info.account_port {
            Some(_) => ServerLogin::Bugfield,
            None => ServerLogin::Game,
        }
    }
}

/// What a server's dispatch tells the launcher before the game starts (`/bugfield/launcher`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerInfo {
    /// The account service's port on the server's host; `None`: the server has none.
    pub account_port: Option<u16>,
    /// Where the server's update files are, as its dispatch tells the game.
    pub updates: String,
    /// The game's event banners anyone sees (crate::events); a logged-in player's come from
    /// [`Service::events`].
    pub events: Vec<EventBanner>,
}

impl ServerInfo {
    pub fn fetch(address: &Address, timeout: Duration) -> Result<Self, AccountError> {
        let reply = plain_agent(timeout)
            .get(format!("{}/bugfield/launcher", address.login_server()))
            .call()
            .map_err(|e| AccountError::Unreachable(e.to_string()))?;
        match reply.status().as_u16() {
            200 => {}
            404 => return Err(AccountError::NoService),
            other => return Err(AccountError::Reply(format!("status {other}"))),
        }
        let info = read_json(reply)?;
        let account_port = match info.get("account_port") {
            None | Some(Value::Null) => None,
            Some(port) => Some(
                port.as_u64()
                    .and_then(|p| u16::try_from(p).ok())
                    .filter(|p| *p != 0)
                    .ok_or_else(|| AccountError::Reply(format!("account port {port}")))?,
            ),
        };
        let updates = info
            .get("updates")
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
            .ok_or_else(|| AccountError::Reply("no update address".into()))?
            .to_owned();
        Ok(ServerInfo {
            account_port,
            updates,
            events: parse_events(info.get("events")),
        })
    }
}

/// What a server serves, as its dispatch answers the game asking for updates
/// (`/dispatch/client_hot_update` with the game's own build). Each part is `None` when the
/// answer does not name it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Served {
    /// The game build: `currentVersion` before its first `_` (all of it without one).
    pub build: Option<String>,
    /// The content version: `currentVersion` after its first `_`.
    pub content: Option<String>,
    /// Where the update files are: the first http(s) address of `hotOssUrl` (the game's
    /// list is `;`-separated), without a closing `/`.
    pub updates: Option<String>,
}

impl Served {
    pub fn ask(address: &Address, build: &str, timeout: Duration) -> Result<Served, AccountError> {
        let reply = plain_agent(timeout)
            .post(format!(
                "{}/dispatch/client_hot_update",
                address.login_server()
            ))
            .send_form([("version", build), ("os", "0")])
            .map_err(|e| AccountError::Unreachable(e.to_string()))?;
        if reply.status().as_u16() != 200 {
            return Err(AccountError::Reply(format!("status {}", reply.status())));
        }
        let answer = read_json(reply)?;
        let text = |key: &str| {
            answer
                .get(key)
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty())
        };
        let (build, content) = match text("currentVersion") {
            None => (None, None),
            Some(v) => match v.split_once('_') {
                Some((build, content)) => (Some(build), Some(content).filter(|c| !c.is_empty())),
                None => (Some(v), None),
            },
        };
        let updates = text("hotOssUrl").and_then(|list| {
            list.split(';')
                .map(str::trim)
                .find(|u| u.starts_with("http://") || u.starts_with("https://"))
                .map(|u| u.trim_end_matches('/').to_owned())
        });
        Ok(Served {
            build: build.map(str::to_owned),
            content: content.map(str::to_owned),
            updates,
        })
    }
}

/// A server's account service.
pub struct Service {
    base: String,
    agent: ureq::Agent,
}

impl Service {
    /// Finds the service of the server at `address` through its dispatch. `local_ca`: Dev
    /// Mode's local certificate authority (PEM), trusted only when the server is on this PC
    /// or a private network ([`is_local`]); every other server is checked against the public
    /// authorities, whatever is passed.
    pub fn find(
        address: &Address,
        local_ca: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<Self, AccountError> {
        Self::of(
            address,
            &ServerInfo::fetch(address, timeout)?,
            local_ca,
            timeout,
        )
    }

    /// The service `info` names on the server at `address` (`local_ca` as for [`Self::find`]).
    pub fn of(
        address: &Address,
        info: &ServerInfo,
        local_ca: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<Self, AccountError> {
        let port = info.account_port.ok_or(AccountError::NoService)?;
        let ca = local_ca.filter(|_| is_local(address.host()));
        Self::at(&format!("https://{}:{port}", address.host()), ca, timeout)
    }

    /// The service at `base` (`https://host:port`), checked against `ca` alone when given, else
    /// the public authorities. A redirect is not followed: it would send the password on to
    /// wherever the answer points.
    pub fn at(base: &str, ca: Option<&[u8]>, timeout: Duration) -> Result<Self, AccountError> {
        let roots = match ca {
            None => RootCerts::WebPki,
            Some(pem) => RootCerts::Specific(Arc::new(vec![
                Certificate::from_pem(pem).map_err(|e| AccountError::Certificate(e.to_string()))?,
            ])),
        };
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(roots)
            .build();
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            .https_only(true)
            .max_redirects(0)
            .tls_config(tls)
            .build()
            .into();
        Ok(Service {
            base: base.to_owned(),
            agent,
        })
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn register(&self, name: &str, password: &str) -> Result<Login, AccountError> {
        self.login_like("register", name, password)
    }

    pub fn login(&self, name: &str, password: &str) -> Result<Login, AccountError> {
        self.login_like("login", name, password)
    }

    /// The game's login for one start.
    pub fn play(&self, login: &Login) -> Result<Session, AccountError> {
        let reply = self.post("play", &json!({"device": login.device}))?;
        let field = |key: &str| {
            reply
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| AccountError::Reply(format!("no {key}")))
        };
        Ok(Session {
            uid: field("uid")?,
            name: field("name")?,
            token: field("token")?,
        })
    }

    /// Whether this launcher is still logged in; a refusal that is
    /// [`AccountError::logged_out`] means the player must log in again. It starts no game.
    pub fn check(&self, login: &Login) -> Result<(), AccountError> {
        self.post("check", &json!({"device": login.device}))
            .map(drop)
    }

    /// The game's event banners this login's player sees (crate::events).
    pub fn events(&self, login: &Login) -> Result<Vec<EventBanner>, AccountError> {
        let reply = self.post("events", &json!({"device": login.device}))?;
        Ok(parse_events(reply.get("events")))
    }

    /// Logs this launcher out on the server: its device token stops working.
    pub fn logout(&self, login: &Login) -> Result<(), AccountError> {
        self.post("logout", &json!({"device": login.device}))
            .map(drop)
    }

    /// Changes the account's password, `password` being the current one. The answer is this
    /// launcher's new login, to keep in place of `login`: the old device no longer works, nor
    /// does any other launcher's login to the account.
    pub fn change_password(
        &self,
        login: &Login,
        password: &str,
        new_password: &str,
    ) -> Result<Login, AccountError> {
        let form = json!({
            "device": login.device,
            "password": password,
            "new_password": new_password
        });
        read_login(self.post("password", &form)?)
    }

    fn login_like(&self, action: &str, name: &str, password: &str) -> Result<Login, AccountError> {
        read_login(self.post(action, &json!({"name": name.trim(), "password": password}))?)
    }

    fn post(&self, action: &str, body: &Value) -> Result<Value, AccountError> {
        let reply = self
            .agent
            .post(format!("{}/account/{action}", self.base))
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(|e| AccountError::Unreachable(e.to_string()))?;
        let ok = reply.status() == 200;
        let json = read_json(reply)?;
        if ok {
            return Ok(json);
        }
        let code = json
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("server-error");
        Err(AccountError::Refused(code.to_owned()))
    }
}

/// A server on this PC (`localhost`, 127.x) or a private network (10.x, 172.16-31.x,
/// 192.168.x, 169.254.x): the only servers Dev Mode's local certificate is trusted for.
pub fn is_local(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<std::net::Ipv4Addr>()
        .is_ok_and(|ip| ip.is_loopback() || ip.is_private() || ip.is_link_local())
}

/// For the dispatch's plain HTTP answers. A redirect is not followed: the answer must come
/// from the address the player chose.
fn plain_agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into()
}

fn read_login(reply: Value) -> Result<Login, AccountError> {
    serde_json::from_value(reply).map_err(|e| AccountError::Reply(e.to_string()))
}

fn read_json(reply: ureq::http::Response<ureq::Body>) -> Result<Value, AccountError> {
    let text = reply
        .into_body()
        .with_config()
        .limit(MAX_REPLY)
        .read_to_string()
        .map_err(|e| AccountError::Reply(e.to_string()))?;
    serde_json::from_str(&text).map_err(|e| AccountError::Reply(e.to_string()))
}

/// The accounts logged in on each server, kept in the launcher's data folder (only this user
/// may read it). A server's accounts stay logged in side by side; the one used last comes
/// first and is the current one, which the game starts with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Logins {
    #[serde(default, rename = "login")]
    entries: Vec<Saved>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    server: String,
    #[serde(flatten)]
    login: Login,
}

impl Logins {
    /// The saved logins; none when the file is missing or does not read (the player logs in
    /// again).
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string(self).expect("logins always serialise");
        atomic::write_private(path, text.as_bytes())
    }

    /// The current account on `server`.
    pub fn get(&self, server: &Address) -> Option<&Login> {
        self.accounts(server).next()
    }

    /// The accounts logged in on `server`, the current one first, then by last use.
    pub fn accounts(&self, server: &Address) -> impl Iterator<Item = &Login> {
        let key = server.to_string();
        self.entries
            .iter()
            .filter(move |s| s.server == key)
            .map(|s| &s.login)
    }

    /// Logged in on `server`: the account becomes the current one, beside the others. The
    /// same account's earlier login, which it replaces, is handed back to log out on the
    /// server.
    pub fn set(&mut self, server: &Address, login: Login) -> Option<Login> {
        let replaced = self
            .position(server, &login.uid)
            .map(|at| self.entries.remove(at).login);
        self.entries.insert(
            0,
            Saved {
                server: server.to_string(),
                login,
            },
        );
        replaced
    }

    /// The login `device` on `server` gives way to `login` (the same account's new device,
    /// after its password changed) in the same place among the server's accounts. When that
    /// login is no longer kept (logged out or forgotten meanwhile), nothing changes and `login`
    /// is handed back.
    pub fn replace(&mut self, server: &Address, device: &str, login: Login) -> Result<(), Login> {
        let key = server.to_string();
        match self
            .entries
            .iter_mut()
            .find(|s| s.server == key && s.login.device == device)
        {
            Some(saved) => {
                saved.login = login;
                Ok(())
            }
            None => Err(login),
        }
    }

    /// Makes the account `uid` the current one on `server`; false when it is not logged in.
    pub fn switch(&mut self, server: &Address, uid: &str) -> bool {
        let Some(at) = self.position(server, uid) else {
            return false;
        };
        let saved = self.entries.remove(at);
        self.entries.insert(0, saved);
        true
    }

    /// Logs the current account on `server` out of this launcher; the one used before it
    /// becomes current.
    pub fn remove(&mut self, server: &Address) -> Option<Login> {
        let key = server.to_string();
        let at = self.entries.iter().position(|s| s.server == key)?;
        Some(self.entries.remove(at).login)
    }

    /// Forgets the login `device` on `server`, the current one or another (the server no
    /// longer knows it). If it was the current one, the one used before it becomes current.
    pub fn forget(&mut self, server: &Address, device: &str) -> Option<Login> {
        let key = server.to_string();
        let at = self
            .entries
            .iter()
            .position(|s| s.server == key && s.login.device == device)?;
        Some(self.entries.remove(at).login)
    }

    /// Forgets every login on `server` (the server was removed); they are returned, current
    /// first, to log out on the server.
    pub fn forget_server(&mut self, server: &Address) -> Vec<Login> {
        let key = server.to_string();
        let (gone, kept) = std::mem::take(&mut self.entries)
            .into_iter()
            .partition(|s| s.server == key);
        self.entries = kept;
        gone.into_iter().map(|s: Saved| s.login).collect()
    }

    fn position(&self, server: &Address, uid: &str) -> Option<usize> {
        let key = server.to_string();
        self.entries
            .iter()
            .position(|s| s.server == key && s.login.uid == uid)
    }
}

/// The file holds a certificate (PEM), as Dev Mode's local certificate must.
pub fn check_ca(pem: &[u8]) -> Result<(), AccountError> {
    Certificate::from_pem(pem)
        .map(drop)
        .map_err(|e| AccountError::Certificate(e.to_string()))
}
