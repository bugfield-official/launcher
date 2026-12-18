//! Starting the game: check the folder, set it up for the chosen server, and run
//! `launcher.exe`: itself on Windows; elsewhere through Proton (as Steam runs it), Wine, or the
//! player's own command. The player's launch options wrap or extend that command.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use launcher_core::install::place_for;
use launcher_core::{Address, GameFolder, Pointed, SdkLogin, Setup};
use sdk_login::Session;

use crate::account::{AccountError, Login, Served, ServerInfo, Service};
use crate::i18n::Text;
use crate::launch_options::{LaunchOptions, OptionsError};
use crate::msg;
use crate::paths::Platform;
use crate::proton::{self, Proton};
use crate::settings::Runner;

/// The game's executable, in its folder.
pub const GAME_EXE: &str = "launcher.exe";
/// The launcher's own Windows folders, in its data folder: one for Proton, one for Wine
/// (their layouts differ).
pub const PROTON_PREFIX: &str = "proton-prefix";
pub const WINE_PREFIX: &str = "wine-prefix";

#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error("no game folder is chosen")]
    NoGameFolder,
    #[error("{} is not an OverField folder: {missing} is missing", folder.display())]
    NotAGame { folder: PathBuf, missing: String },
    #[error("no program to run the game with")]
    NoRunner,
    #[error("{0} is not installed")]
    ProtonMissing(String),
    #[error("no data folder")]
    NoDataFolder,
    #[error("launch options: {0}")]
    Options(#[from] OptionsError),
    #[error(transparent)]
    Game(launcher_core::Error),
    #[error("could not start {}: {source}", program.to_string_lossy())]
    Spawn {
        program: OsString,
        #[source]
        source: std::io::Error,
    },
}

impl LaunchError {
    /// What the player reads.
    pub fn text(&self) -> Text {
        match self {
            LaunchError::NoGameFolder => msg::error_no_game_folder(),
            LaunchError::NotAGame { folder, missing } => {
                msg::error_not_a_game(folder.display().to_string(), missing)
            }
            LaunchError::NoRunner => msg::error_no_runner(),
            LaunchError::ProtonMissing(name) => msg::error_runner_missing(name),
            LaunchError::NoDataFolder => msg::error_no_data_folder(),
            LaunchError::Options(e) => msg::error_launch_options(e.to_string()),
            LaunchError::Game(e) => game_error(e),
            LaunchError::Spawn { program, source } => {
                msg::error_spawn(program.to_string_lossy().into_owned(), source.to_string())
            }
        }
    }
}

impl From<launcher_core::Error> for LaunchError {
    fn from(e: launcher_core::Error) -> Self {
        match e {
            launcher_core::Error::NotAClient { path, missing } => LaunchError::NotAGame {
                folder: path,
                missing,
            },
            other => LaunchError::Game(other),
        }
    }
}

/// What the player reads for a problem with the game's files. Technical details are passed
/// on as they are.
pub fn game_error(e: &launcher_core::Error) -> Text {
    use launcher_core::Error as E;
    match e {
        E::Io { path, .. } if e.protected().is_some() => {
            msg::error_protected(path.display().to_string())
        }
        E::Io { path, source } => msg::error_file(path.display().to_string(), source.to_string()),
        E::NotAClient { path, missing } => {
            msg::error_not_a_game(path.display().to_string(), missing)
        }
        E::AddressesTooLong { .. } | E::BadUrl(_) => msg::error_address_too_long(),
        E::Verify(detail) => msg::error_written_wrong(detail),
        E::Unity(_)
        | E::ConfigNotFound
        | E::ConfigAmbiguous(_)
        | E::Config(_)
        | E::Metadata(_)
        | E::SdkUrlNotFound(_)
        | E::BadLoginExe
        | E::ProductName(_)
        | E::ProductNameTooLong { .. }
        | E::Manifest(_)
        | E::BundleMismatch { .. }
        | E::FileList(_)
        | E::FileMismatch(_)
        | E::FolderInUse(_) => msg::error_game_files(e.to_string()),
    }
}

/// What runs the game, with which arguments and environment, from which folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameCommand {
    pub program: OsString,
    pub args: Vec<OsString>,
    pub dir: PathBuf,
    pub env: Vec<(OsString, OsString)>,
    /// The runner's Windows folder, made before starting when it is missing.
    pub prefix: Option<PathBuf>,
}

/// What runs the game, once "Automatic" is decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// The game's executable itself (on Windows).
    Direct,
    Proton(Proton),
    Wine,
    Command(Vec<String>),
}

/// Decides what runs the game: on Windows the game itself, whatever the setting; elsewhere
/// the player's choice among the Protons installed.
pub fn resolve(
    platform: Platform,
    runner: &Runner,
    installed: &[Proton],
) -> Result<Resolved, LaunchError> {
    if platform == Platform::Windows {
        return Ok(Resolved::Direct);
    }
    match runner {
        Runner::Automatic => Ok(
            proton::preferred(installed).map_or(Resolved::Wine, |p| Resolved::Proton(p.clone()))
        ),
        Runner::Proton { name } => installed
            .iter()
            .find(|p| &p.name == name)
            .map(|p| Resolved::Proton(p.clone()))
            .ok_or_else(|| LaunchError::ProtonMissing(name.clone())),
        Runner::Wine => Ok(Resolved::Wine),
        Runner::Command { command } => {
            if command.first().is_some_and(|p| !p.trim().is_empty()) {
                Ok(Resolved::Command(command.clone()))
            } else {
                Err(LaunchError::NoRunner)
            }
        }
    }
}

/// How the player's choice reads in Settings: "Automatic" names what it picked.
pub fn runner_label(runner: &Runner, installed: &[Proton]) -> Text {
    match runner {
        Runner::Automatic => match proton::preferred(installed) {
            Some(p) => msg::runner_automatic(&p.name),
            // Wine is a name, the same in every language.
            None => msg::runner_automatic("Wine"),
        },
        Runner::Proton { name } if installed.iter().any(|p| &p.name == name) => msg::plain(name),
        Runner::Proton { name } => msg::runner_missing(name),
        Runner::Wine => msg::runner_wine(),
        Runner::Command { .. } => msg::runner_command(),
    }
}

/// The choices Settings offers: Automatic, each installed Proton, Wine, and a command (the
/// player's current one, if any).
pub fn runner_choices(current: &Runner, installed: &[Proton]) -> Vec<Runner> {
    let command = match current {
        Runner::Command { command } => command.clone(),
        _ => Vec::new(),
    };
    let mut choices = vec![Runner::Automatic];
    choices.extend(installed.iter().map(|p| Runner::Proton {
        name: p.name.clone(),
    }));
    // A chosen Proton that is gone stays listed, so the choice shows as it is.
    if let Runner::Proton { name } = current
        && !installed.iter().any(|p| &p.name == name)
    {
        choices.push(current.clone());
    }
    choices.push(Runner::Wine);
    choices.push(Runner::Command { command });
    choices
}

/// The folder holds the game: its executable and the files the launcher sets up.
pub fn check_folder(folder: Option<&Path>) -> Result<GameFolder, LaunchError> {
    let folder = folder.ok_or(LaunchError::NoGameFolder)?;
    if !folder.join(GAME_EXE).is_file() {
        return Err(LaunchError::NotAGame {
            folder: folder.to_owned(),
            missing: GAME_EXE.into(),
        });
    }
    Ok(GameFolder::open(folder)?)
}

/// The game a folder holds, as the launcher read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundGame {
    /// The game build (its ProgramVersion), which the server must serve.
    pub version: String,
}

/// Reads the game in `folder` as the launcher will change it: its client config, the
/// SDK address in its metadata and its login program, then its build.
pub fn examine_folder(folder: Option<&Path>) -> Result<FoundGame, LaunchError> {
    let state = check_folder(folder)?.state()?;
    Ok(FoundGame {
        version: state.client.program_version,
    })
}

/// What the Settings row says about the chosen game folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderStatus {
    /// No build known (no folder, or one chosen before builds were kept).
    Unchecked,
    Checking,
    Found(FoundGame),
    /// No folder was chosen; the game Steam installed was found and read, and is used.
    FoundInSteam(FoundGame),
    /// The folder last chosen is empty, or has an install under way: the game can be installed
    /// there. The one chosen before stays in use.
    Free(PathBuf),
    /// The folder last chosen is not a game the launcher can set up, and why.
    Problem(Text),
}

impl FolderStatus {
    /// As the settings left it: the build read when the folder was chosen, if any. The folder
    /// is not read again.
    pub fn saved(game_version: Option<String>) -> Self {
        match game_version {
            Some(version) => FolderStatus::Found(FoundGame { version }),
            None => FolderStatus::Unchecked,
        }
    }

    pub fn from_check(result: Result<FoundGame, LaunchError>) -> Self {
        match result {
            Ok(found) => FolderStatus::Found(found),
            Err(e) => FolderStatus::Problem(e.text()),
        }
    }

    /// What the folder the player picked holds: the game, room for it, or something else.
    pub fn picked(folder: &Path) -> Self {
        match examine_folder(Some(folder)) {
            Err(LaunchError::NotAGame { .. })
                if place_for(folder).is_ok_and(|place| place == folder) =>
            {
                FolderStatus::Free(folder.to_owned())
            }
            examined => Self::from_check(examined),
        }
    }

    /// The line under the folder's path, if any.
    pub fn text(&self) -> Option<Text> {
        match self {
            FolderStatus::Unchecked => None,
            FolderStatus::Checking => Some(msg::checking_game()),
            FolderStatus::Found(game) => Some(msg::game_found(&game.version)),
            FolderStatus::FoundInSteam(game) => Some(msg::game_found_in_steam(&game.version)),
            FolderStatus::Free(folder) => Some(msg::game_folder_free(folder.display().to_string())),
            FolderStatus::Problem(text) => Some(text.clone()),
        }
    }
}

/// Sets the game in `folder` up for `address`: its dispatch and logs, its update files at
/// `updates` (as its dispatch names them), and `login`: the launcher's SDK login in place of
/// the SDK's window, its reports to the server too; or the game's own login.
pub fn prepare(
    folder: Option<&Path>,
    address: &Address,
    updates: &str,
    login: SdkLogin,
) -> Result<Pointed, LaunchError> {
    Ok(check_folder(folder)?.point_at(&Setup::for_address(address, updates, login))?)
}

/// Whether the game in `folder` asks for the server at `address`.
pub fn is_set_up_for(folder: Option<&Path>, address: &Address) -> Result<bool, LaunchError> {
    let state = check_folder(folder)?.state()?;
    Ok(state.client.login_server == address.login_server())
}

/// Sets the game up for `address` ahead of a start: its update files are where the dispatch
/// names them. `sdk_login`: the launcher's SDK login, for a server with the Bugfield login.
pub fn set_up(
    folder: Option<&Path>,
    game_version: Option<&str>,
    address: &Address,
    sdk_login: Option<&[u8]>,
    timeout: std::time::Duration,
) -> Result<(), Text> {
    let updates = match ServerInfo::fetch(address, timeout) {
        Ok(info) => Some(info.updates),
        Err(AccountError::NoService) => {
            Served::ask(address, game_version.unwrap_or_default(), timeout)
                .map_err(|e| e.text())?
                .updates
        }
        Err(e) => return Err(e.text()),
    };
    let updates = updates.ok_or_else(msg::error_no_update_address)?;
    let login = sdk_login.map_or(SdkLogin::Game, SdkLogin::Launcher);
    prepare(folder, address, &updates, login)
        .map(drop)
        .map_err(|e| e.text())
}

/// How to run the game through `runner`, with Proton's and Wine's Windows folders kept in the
/// launcher's `data` folder, the player's launch options applied, and the launcher's login
/// `session`, if any, in the environment, where the SDK login finds it.
pub fn game_command(
    folder: &Path,
    runner: &Resolved,
    data: Option<&Path>,
    options: &LaunchOptions,
    session: Option<&Session>,
) -> Result<GameCommand, LaunchError> {
    let exe = folder.join(GAME_EXE).into_os_string();
    let mut command = GameCommand {
        program: exe.clone(),
        args: Vec::new(),
        dir: folder.to_owned(),
        env: Vec::new(),
        prefix: None,
    };
    let prefix = |name: &str| data.map(|d| d.join(name)).ok_or(LaunchError::NoDataFolder);
    match runner {
        Resolved::Direct => {}
        Resolved::Proton(proton) => {
            // As Steam runs a game: `proton run`, told its Windows folder and Steam's.
            let prefix = prefix(PROTON_PREFIX)?;
            command.program = proton.script().into_os_string();
            command.args = vec!["run".into(), exe];
            command.env = vec![
                (
                    "STEAM_COMPAT_DATA_PATH".into(),
                    prefix.clone().into_os_string(),
                ),
                (
                    "STEAM_COMPAT_CLIENT_INSTALL_PATH".into(),
                    proton.steam.clone().into_os_string(),
                ),
            ];
            command.prefix = Some(prefix);
        }
        Resolved::Wine => {
            let prefix = prefix(WINE_PREFIX)?;
            command.program = "wine".into();
            command.args = vec![exe];
            command.env = vec![("WINEPREFIX".into(), prefix.clone().into_os_string())];
            command.prefix = Some(prefix);
        }
        Resolved::Command(line) => {
            let (program, rest) = line.split_first().ok_or(LaunchError::NoRunner)?;
            command.program = program.into();
            command.args = rest.iter().map(OsString::from).collect();
            command.args.push(exe);
        }
    }
    command.env.extend(
        session
            .into_iter()
            .flat_map(Session::env)
            .map(|(name, value)| (OsString::from(name), OsString::from(value))),
    );
    Ok(options.apply(command))
}

/// Starts the game, detached from the launcher's input and output, making the runner's
/// Windows folder first.
pub fn spawn(command: &GameCommand) -> Result<Child, LaunchError> {
    let failed = |source| LaunchError::Spawn {
        program: command.program.clone(),
        source,
    };
    if let Some(prefix) = &command.prefix {
        fs::create_dir_all(prefix).map_err(failed)?;
    }
    Command::new(&command.program)
        .args(&command.args)
        .envs(command.env.iter().map(|(k, v)| (k, v)))
        .current_dir(&command.dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failed)
}

/// Why the game could not be got ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotReady {
    /// The server no longer knows the launcher's login: log in again.
    LoggedOut,
    Failed(Text),
}

/// How the game logs in for one start, as the server was added (see
/// [`crate::servers::ServerLogin`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Play<'a> {
    /// The Bugfield login: the launcher's login on the server, and its SDK login program put
    /// in the game.
    Bugfield {
        login: &'a Login,
        sdk_login: &'a [u8],
    },
    /// The game's own login.
    Game,
}

/// Everything before the game runs, off the window's thread: what the server's dispatch tells
/// the launcher, whether the server serves `game_version` (the build read when the folder was
/// chosen; with none read, this is not asked), then the game folder set up for the server and
/// `play`.
///
/// With the Bugfield login the server's account service gives the game's login for this
/// start (`Ok(Some)`); a server without the service fails, as any refused login does: the
/// login is never switched here. With the game's own login there is no session (`Ok(None)`),
/// and the update files are where the dispatch names them (`/bugfield/launcher`, else the
/// game's update answer). Another build or a refused login changes no game file.
/// `local_ca`: Dev Mode's local certificate authority, trusted only for a server on this PC
/// or a private network (see [`Service::find`]).
pub fn get_ready(
    folder: Option<&Path>,
    game_version: Option<&str>,
    address: &Address,
    play: Play,
    local_ca: Option<&Path>,
    timeout: std::time::Duration,
) -> Result<Option<Session>, NotReady> {
    let refused = |e: AccountError| {
        if e.logged_out() {
            NotReady::LoggedOut
        } else {
            NotReady::Failed(e.text())
        }
    };
    let failed = |e: LaunchError| NotReady::Failed(e.text());
    // The build the server serves, which must be the game's.
    let served = || -> Result<Served, NotReady> {
        let served = match game_version {
            Some(version) => Served::ask(address, version, timeout).map_err(refused)?,
            None => Served::default(),
        };
        if let (Some(version), Some(build)) = (game_version, &served.build)
            && build != version
        {
            return Err(NotReady::Failed(msg::error_version_differs(version, build)));
        }
        Ok(served)
    };
    match play {
        Play::Bugfield { login, sdk_login } => {
            let ca = local_ca
                .map(std::fs::read)
                .transpose()
                .map_err(|e| NotReady::Failed(msg::account_certificate(e.to_string())))?;
            let info = ServerInfo::fetch(address, timeout).map_err(refused)?;
            served()?;
            let session = Service::of(address, &info, ca.as_deref(), timeout)
                .and_then(|service| service.play(login))
                .map_err(refused)?;
            prepare(
                folder,
                address,
                &info.updates,
                SdkLogin::Launcher(sdk_login),
            )
            .map_err(failed)?;
            Ok(Some(session))
        }
        Play::Game => {
            let info = match ServerInfo::fetch(address, timeout) {
                Ok(info) => Some(info),
                Err(AccountError::NoService) => None,
                Err(e) => return Err(refused(e)),
            };
            let served = served()?;
            let updates = info
                .map(|i| i.updates)
                .or(served.updates)
                .ok_or(NotReady::Failed(msg::error_no_update_address()))?;
            prepare(folder, address, &updates, SdkLogin::Game).map_err(failed)?;
            Ok(None)
        }
    }
}
