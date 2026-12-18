mod common;

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use common::{SDK_LOGIN, UPDATES, dispatch, english, game, launcher_info, scratch};
use launcher_core::testing::PROGRAM_VERSION;
use launcher_core::{
    Address, Client, GameFolder, LOG_PORT, LOGIN_EXE, METADATA, Pointed, SdkLogin,
};
use launcher_model::launch::{
    FolderStatus, FoundGame, GAME_EXE, GameCommand, LaunchError, NotReady, PROTON_PREFIX, Play,
    Resolved, WINE_PREFIX, check_folder, examine_folder, game_command, game_error, get_ready,
    is_set_up_for, prepare, resolve, runner_choices, runner_label, set_up, spawn,
};
use launcher_model::launch_options::{LaunchOptions, OptionsError};
use launcher_model::msg;
use launcher_model::paths::Platform;
use launcher_model::proton::Proton;
use launcher_model::settings::Runner;
use sdk_login::{ENV_NAME, ENV_TOKEN, ENV_UID, Session};

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// No launch options.
fn plain() -> LaunchOptions {
    LaunchOptions::default()
}

#[test]
fn no_folder_asks_for_one() {
    assert!(matches!(check_folder(None), Err(LaunchError::NoGameFolder)));
    assert_eq!(
        LaunchError::NoGameFolder.text(),
        msg::error_no_game_folder()
    );
    assert_eq!(
        english(&LaunchError::NoGameFolder.text()),
        "Choose the OverField folder in Settings first."
    );
}

#[test]
fn a_folder_without_the_game_is_refused() {
    let empty = scratch("launch-empty");
    match check_folder(Some(&empty)) {
        Err(e @ LaunchError::NotAGame { .. }) => {
            assert_eq!(
                e.text(),
                msg::error_not_a_game(empty.display().to_string(), GAME_EXE)
            );
        }
        other => panic!("{:?}", other.err()),
    }
    // The executable alone is not enough: the client's files must be there too.
    fs::write(empty.join(GAME_EXE), b"MZ").unwrap();
    match check_folder(Some(&empty)) {
        Err(LaunchError::NotAGame { missing, .. }) => {
            assert_eq!(missing, "launcher_Data/data.unity3d")
        }
        other => panic!("{:?}", other.err()),
    }
    for file in [METADATA, LOGIN_EXE] {
        let root = game(&format!("launch-without-{}", file.len()));
        fs::remove_file(root.join(file)).unwrap();
        match check_folder(Some(&root)) {
            Err(LaunchError::NotAGame { missing, .. }) => assert_eq!(missing, file),
            other => panic!("{file}: {:?}", other.err()),
        }
    }
    let missing = empty.join("nowhere");
    assert!(matches!(
        check_folder(Some(&missing)),
        Err(LaunchError::NotAGame { .. })
    ));
}

#[test]
fn a_game_folder_passes_the_check() {
    let root = game("launch-good");
    assert!(check_folder(Some(&root)).is_ok());
}

#[test]
fn prepare_points_the_game_its_updates_and_its_logs_at_the_server() {
    let root = game("launch-prepare");
    let address = Address::new("play.example.net", 9000).unwrap();
    assert_eq!(
        prepare(
            Some(&root),
            &address,
            UPDATES,
            SdkLogin::Launcher(SDK_LOGIN)
        )
        .unwrap(),
        Pointed::Changed
    );
    let state = Client::open(&root).unwrap().state().unwrap();
    assert_eq!(state.login_server, "http://play.example.net:9000");
    assert_eq!(state.fallback_login_server, state.login_server);
    assert_eq!(state.cdn_address, UPDATES);
    assert_eq!(state.fallback_cdn_address, "");
    assert_eq!(state.log_server.host, "play.example.net");
    assert_eq!(state.log_server.port, LOG_PORT);
    assert!(state.patched);
    // The SDK reports to the same server, and logs in through the launcher's SDK login.
    let game = GameFolder::open(&root).unwrap().state().unwrap();
    assert_eq!(game.sdk_url, "http://play.example.net:9000");
    assert!(game.login_replaced);
    assert_eq!(fs::read(root.join(LOGIN_EXE)).unwrap(), SDK_LOGIN);
    // Starting again on the same server writes nothing.
    assert_eq!(
        prepare(
            Some(&root),
            &address,
            UPDATES,
            SdkLogin::Launcher(SDK_LOGIN)
        )
        .unwrap(),
        Pointed::Unchanged
    );
    // The server moving its update files is a change.
    assert_eq!(
        prepare(
            Some(&root),
            &address,
            "https://elsewhere.example/R",
            SdkLogin::Launcher(SDK_LOGIN),
        )
        .unwrap(),
        Pointed::Changed
    );
}

#[test]
fn prepare_moves_between_servers() {
    let root = game("launch-switch");
    prepare(
        Some(&root),
        &"a.example".parse().unwrap(),
        UPDATES,
        SdkLogin::Launcher(SDK_LOGIN),
    )
    .unwrap();
    assert_eq!(
        prepare(
            Some(&root),
            &"b.example:7000".parse().unwrap(),
            UPDATES,
            SdkLogin::Launcher(SDK_LOGIN),
        )
        .unwrap(),
        Pointed::Changed
    );
    let state = Client::open(&root).unwrap().state().unwrap();
    assert_eq!(state.login_server, "http://b.example:7000");
}

#[test]
fn prepare_writes_nothing_when_the_folder_is_wrong() {
    let empty = scratch("launch-prepare-empty");
    assert!(
        prepare(
            Some(&empty),
            &"a.example".parse().unwrap(),
            UPDATES,
            SdkLogin::Launcher(SDK_LOGIN),
        )
        .is_err()
    );
    assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);
    assert!(matches!(
        prepare(
            None,
            &"a.example".parse().unwrap(),
            UPDATES,
            SdkLogin::Launcher(SDK_LOGIN)
        ),
        Err(LaunchError::NoGameFolder)
    ));
}

#[test]
fn prepare_refuses_an_update_address_that_is_not_a_web_address() {
    let root = game("launch-bad-updates");
    let before = fs::read(root.join("launcher_Data/data.unity3d")).unwrap();
    for updates in ["", "ftp://u.example/R", "https://bad host/R"] {
        assert!(matches!(
            prepare(
                Some(&root),
                &"a.example".parse().unwrap(),
                updates,
                SdkLogin::Launcher(SDK_LOGIN),
            ),
            Err(LaunchError::Game(launcher_core::Error::BadUrl(_)))
        ));
    }
    assert_eq!(
        fs::read(root.join("launcher_Data/data.unity3d")).unwrap(),
        before
    );
}

#[test]
fn prepare_reports_a_broken_client() {
    let root = game("launch-broken");
    fs::write(root.join("launcher_Data/data.unity3d"), b"not a bundle").unwrap();
    assert!(matches!(
        prepare(
            Some(&root),
            &"a.example".parse().unwrap(),
            UPDATES,
            SdkLogin::Launcher(SDK_LOGIN),
        ),
        Err(LaunchError::Game(_))
    ));
    assert_eq!(
        fs::read(root.join("launcher_Data/data.unity3d")).unwrap(),
        b"not a bundle"
    );
}

fn proton(name: &str) -> Proton {
    Proton {
        name: name.into(),
        dir: PathBuf::from("/steam/compatibilitytools.d").join(name),
        steam: PathBuf::from("/steam"),
    }
}

fn installed() -> Vec<Proton> {
    vec![
        proton("Proton-GE Latest"),
        proton("GE-Proton9-27"),
        proton("Proton 9.0"),
    ]
}

fn session() -> Session {
    Session {
        uid: "1000002".into(),
        name: "kai".into(),
        token: "ab".repeat(32),
    }
}

/// The command's environment without the login session's.
fn own_env(command: &GameCommand) -> Vec<(OsString, OsString)> {
    let session: Vec<OsString> = [ENV_UID, ENV_NAME, ENV_TOKEN]
        .iter()
        .map(OsString::from)
        .collect();
    command
        .env
        .iter()
        .filter(|(k, _)| !session.contains(k))
        .cloned()
        .collect()
}

#[test]
fn every_runner_hands_the_game_its_login() {
    let root = game("launch-session");
    let data = scratch("launch-session-data");
    for runner in [
        Resolved::Direct,
        Resolved::Proton(proton("Proton-GE Latest")),
        Resolved::Wine,
        Resolved::Command(strings(&["wine64"])),
    ] {
        let command =
            game_command(&root, &runner, Some(&data), &plain(), Some(&session())).unwrap();
        let read =
            Session::from_env(|name| env(&command, name).map(|v| v.to_string_lossy().into_owned()));
        assert_eq!(read, Some(session()), "{runner:?}");
    }
    // Launch options add to the environment; the login stays.
    let options = LaunchOptions::parse("A=1 %command%").unwrap();
    let command = game_command(&root, &Resolved::Direct, None, &options, Some(&session())).unwrap();
    assert_eq!(env(&command, "A"), Some(OsString::from("1")));
    assert_eq!(
        env(&command, ENV_TOKEN),
        Some(OsString::from("ab".repeat(32)))
    );
}

fn env(command: &GameCommand, name: &str) -> Option<OsString> {
    command
        .env
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.clone())
}

#[test]
fn windows_runs_the_game_itself_whatever_the_setting() {
    for runner in [
        Runner::Automatic,
        Runner::Proton {
            name: "not installed".into(),
        },
        Runner::Wine,
        Runner::Command {
            command: Vec::new(),
        },
    ] {
        assert_eq!(
            resolve(Platform::Windows, &runner, &[]).unwrap(),
            Resolved::Direct,
            "{runner:?}"
        );
    }
    let root = game("launch-windows");
    assert_eq!(
        game_command(&root, &Resolved::Direct, None, &plain(), Some(&session())).unwrap(),
        GameCommand {
            program: root.join(GAME_EXE).into_os_string(),
            args: Vec::new(),
            dir: root.clone(),
            env: session()
                .env()
                .iter()
                .map(|(k, v)| (OsString::from(k), OsString::from(v)))
                .collect(),
            prefix: None,
        }
    );
}

#[test]
fn proton_runs_the_game_as_steam_does() {
    let root = game("launch-proton");
    let data = scratch("launch-proton-data");
    let ge = proton("Proton-GE Latest");
    let command = game_command(
        &root,
        &Resolved::Proton(ge.clone()),
        Some(&data),
        &plain(),
        Some(&session()),
    )
    .unwrap();
    assert_eq!(command.program, ge.dir.join("proton").into_os_string());
    assert_eq!(
        command.args,
        [OsString::from("run"), root.join(GAME_EXE).into_os_string()]
    );
    assert_eq!(command.dir, root);
    let prefix = data.join(PROTON_PREFIX);
    assert_eq!(command.prefix.as_deref(), Some(prefix.as_path()));
    assert_eq!(
        env(&command, "STEAM_COMPAT_DATA_PATH"),
        Some(prefix.into_os_string())
    );
    assert_eq!(
        env(&command, "STEAM_COMPAT_CLIENT_INSTALL_PATH"),
        Some(OsString::from("/steam"))
    );
    assert_eq!(own_env(&command).len(), 2);
}

#[test]
fn wine_runs_the_game_in_its_own_windows_folder() {
    let root = game("launch-wine");
    let data = scratch("launch-wine-data");
    let command = game_command(
        &root,
        &Resolved::Wine,
        Some(&data),
        &plain(),
        Some(&session()),
    )
    .unwrap();
    assert_eq!(command.program, OsString::from("wine"));
    assert_eq!(command.args, [root.join(GAME_EXE).into_os_string()]);
    let prefix = data.join(WINE_PREFIX);
    assert_eq!(command.prefix.as_deref(), Some(prefix.as_path()));
    assert_eq!(
        own_env(&command),
        [(OsString::from("WINEPREFIX"), prefix.into_os_string())]
    );
    assert_ne!(PROTON_PREFIX, WINE_PREFIX);
}

#[test]
fn a_command_gets_the_game_at_the_end() {
    let root = game("launch-command");
    let exe = root.join(GAME_EXE).into_os_string();
    let command = game_command(
        &root,
        &Resolved::Command(strings(&["wine64", "--a", "b"])),
        None,
        &plain(),
        Some(&session()),
    )
    .unwrap();
    assert_eq!(command.program, OsString::from("wine64"));
    assert_eq!(
        command.args,
        [OsString::from("--a"), OsString::from("b"), exe]
    );
    assert!(own_env(&command).is_empty() && command.prefix.is_none());
}

fn os(items: &[&str]) -> Vec<OsString> {
    items.iter().map(OsString::from).collect()
}

#[test]
fn launch_options_wrap_proton_as_steam_does() {
    let root = game("launch-options-wrap");
    let data = scratch("launch-options-wrap-data");
    let ge = proton("Proton-GE Latest");
    let options =
        LaunchOptions::parse("DXVK_HUD=1 '/my mods/launch.sh' --quiet %command% -nolog").unwrap();
    let command = game_command(
        &root,
        &Resolved::Proton(ge.clone()),
        Some(&data),
        &options,
        Some(&session()),
    )
    .unwrap();
    let exe = root.join(GAME_EXE).into_os_string();
    assert_eq!(command.program, OsString::from("/my mods/launch.sh"));
    let mut want = os(&["--quiet"]);
    want.push(ge.script().into_os_string());
    want.push("run".into());
    want.push(exe);
    want.push("-nolog".into());
    assert_eq!(command.args, want);
    assert_eq!(env(&command, "DXVK_HUD"), Some(OsString::from("1")));
    assert!(
        env(&command, "STEAM_COMPAT_DATA_PATH").is_some(),
        "Proton's own stay"
    );
    assert_eq!(command.prefix, Some(data.join(PROTON_PREFIX)));
}

#[test]
fn launch_options_without_the_command_are_game_arguments() {
    let root = game("launch-options-args");
    let options = LaunchOptions::parse("-screen-width 1600 \"two words\"").unwrap();
    let command = game_command(&root, &Resolved::Direct, None, &options, Some(&session())).unwrap();
    assert_eq!(command.program, root.join(GAME_EXE).into_os_string());
    assert_eq!(command.args, os(&["-screen-width", "1600", "two words"]));
    assert!(own_env(&command).is_empty());
    // A NAME=value word is only the environment before %command%.
    let options = LaunchOptions::parse("A=1").unwrap();
    assert_eq!(
        game_command(&root, &Resolved::Direct, None, &options, Some(&session()))
            .unwrap()
            .args,
        os(&["A=1"])
    );
}

#[test]
fn launch_options_with_only_the_environment_run_the_game_itself() {
    let root = game("launch-options-env");
    let options = LaunchOptions::parse("A=1 _B2= %command%").unwrap();
    let command = game_command(
        &root,
        &Resolved::Wine,
        Some(&root),
        &options,
        Some(&session()),
    )
    .unwrap();
    assert_eq!(command.program, OsString::from("wine"));
    assert_eq!(env(&command, "A"), Some(OsString::from("1")));
    assert_eq!(env(&command, "_B2"), Some(OsString::new()));
    // Not a name: the word is the wrapper.
    let options = LaunchOptions::parse("1A=x %command%").unwrap();
    assert_eq!(options.wrapper, strings(&["1A=x"]));
    assert!(options.env.is_empty());
    // Assignments after the wrapper's program are its arguments.
    let options = LaunchOptions::parse("run.sh A=1 %command%").unwrap();
    assert_eq!(options.wrapper, strings(&["run.sh", "A=1"]));
}

#[test]
fn empty_launch_options_change_nothing() {
    let root = game("launch-options-empty");
    for text in ["", "   ", "%command%"] {
        let options = LaunchOptions::parse(text).unwrap();
        assert!(options.is_empty(), "{text:?}");
        assert_eq!(
            game_command(&root, &Resolved::Direct, None, &options, Some(&session())).unwrap(),
            game_command(&root, &Resolved::Direct, None, &plain(), Some(&session())).unwrap()
        );
    }
}

#[test]
fn launch_options_that_do_not_read_are_refused() {
    for (text, error) in [
        ("'open", OptionsError::Unclosed),
        ("\"open", OptionsError::Unclosed),
        ("x%command%", OptionsError::CommandInsideWord),
        ("run.sh --game=%command%", OptionsError::CommandInsideWord),
        ("%command% %command%", OptionsError::CommandTwice),
        ("a %command% b %command%", OptionsError::CommandTwice),
    ] {
        assert_eq!(LaunchOptions::parse(text), Err(error.clone()), "{text:?}");
        let e = LaunchError::from(error);
        assert_eq!(e.text().id(), msg::error_launch_options("").id());
    }
    // Quoted, %command% is still the command.
    assert!(LaunchOptions::parse("'%command%'").unwrap().is_empty());
}

#[test]
fn game_file_problems_read_as_sentences() {
    use launcher_core::Error as E;
    let io = E::Io {
        path: "/games/x".into(),
        source: std::io::Error::other("denied"),
    };
    assert_eq!(english(&game_error(&io)), "/games/x: denied");
    assert_eq!(
        game_error(&E::BadUrl("x".into())),
        msg::error_address_too_long()
    );
    assert_eq!(
        game_error(&E::AddressesTooLong { over: 3 }),
        msg::error_address_too_long()
    );
    assert_eq!(
        game_error(&E::Verify("v".into())),
        msg::error_written_wrong("v")
    );
    for e in [E::ConfigNotFound, E::SdkUrlNotFound(0), E::BadLoginExe] {
        assert_eq!(game_error(&e), msg::error_game_files(e.to_string()));
    }
}

#[test]
fn proton_and_wine_need_a_data_folder() {
    let root = game("launch-no-data");
    for runner in [Resolved::Proton(proton("Proton 9.0")), Resolved::Wine] {
        assert!(matches!(
            game_command(&root, &runner, None, &plain(), Some(&session())),
            Err(LaunchError::NoDataFolder)
        ));
    }
    assert!(matches!(
        game_command(
            &root,
            &Resolved::Command(Vec::new()),
            None,
            &plain(),
            Some(&session())
        ),
        Err(LaunchError::NoRunner)
    ));
}

#[test]
fn automatic_picks_proton_ge_else_wine() {
    assert_eq!(
        resolve(Platform::Unix, &Runner::Automatic, &installed()).unwrap(),
        Resolved::Proton(proton("Proton-GE Latest"))
    );
    assert_eq!(
        resolve(Platform::Unix, &Runner::Automatic, &[proton("Proton 9.0")]).unwrap(),
        Resolved::Proton(proton("Proton 9.0"))
    );
    assert_eq!(
        resolve(Platform::Unix, &Runner::Automatic, &[]).unwrap(),
        Resolved::Wine
    );
}

#[test]
fn a_chosen_proton_must_still_be_installed() {
    let chosen = Runner::Proton {
        name: "GE-Proton9-27".into(),
    };
    assert_eq!(
        resolve(Platform::Unix, &chosen, &installed()).unwrap(),
        Resolved::Proton(proton("GE-Proton9-27"))
    );
    let gone = Runner::Proton {
        name: "GE-Proton8-1".into(),
    };
    match resolve(Platform::Unix, &gone, &installed()) {
        Err(e @ LaunchError::ProtonMissing(_)) => assert_eq!(
            english(&e.text()),
            "GE-Proton8-1 is not installed any more: choose another in Settings."
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn wine_and_commands_resolve_as_chosen() {
    assert_eq!(
        resolve(Platform::Unix, &Runner::Wine, &installed()).unwrap(),
        Resolved::Wine
    );
    let command = Runner::Command {
        command: strings(&["wine64", "-x"]),
    };
    assert_eq!(
        resolve(Platform::Unix, &command, &[]).unwrap(),
        Resolved::Command(strings(&["wine64", "-x"]))
    );
    for empty in [strings(&[]), strings(&[""]), strings(&["  ", "x"])] {
        assert!(
            matches!(
                resolve(
                    Platform::Unix,
                    &Runner::Command {
                        command: empty.clone()
                    },
                    &[]
                ),
                Err(LaunchError::NoRunner)
            ),
            "{empty:?}"
        );
    }
}

#[test]
fn labels_say_what_runs_the_game() {
    let label = |runner: &Runner, installed: &[Proton]| english(&runner_label(runner, installed));
    assert_eq!(
        label(&Runner::Automatic, &installed()),
        "Automatic (Proton-GE Latest)"
    );
    assert_eq!(label(&Runner::Automatic, &[]), "Automatic (Wine)");
    let chosen = Runner::Proton {
        name: "Proton 9.0".into(),
    };
    assert_eq!(label(&chosen, &installed()), "Proton 9.0");
    assert_eq!(label(&chosen, &[]), "Proton 9.0 (not found)");
    assert_eq!(label(&Runner::Wine, &[]), "Wine");
    let command = Runner::Command {
        command: strings(&["x"]),
    };
    assert_eq!(label(&command, &[]), "Custom command");
}

#[test]
fn choices_list_every_proton_between_automatic_and_wine() {
    let choices = runner_choices(&Runner::Automatic, &installed());
    assert_eq!(
        choices,
        [
            Runner::Automatic,
            Runner::Proton {
                name: "Proton-GE Latest".into()
            },
            Runner::Proton {
                name: "GE-Proton9-27".into()
            },
            Runner::Proton {
                name: "Proton 9.0".into()
            },
            Runner::Wine,
            Runner::Command {
                command: Vec::new()
            },
        ]
    );
    assert_eq!(
        runner_choices(&Runner::Wine, &[]),
        [
            Runner::Automatic,
            Runner::Wine,
            Runner::Command {
                command: Vec::new()
            }
        ]
    );
}

#[test]
fn choices_keep_the_current_command_and_a_missing_proton() {
    let command = Runner::Command {
        command: strings(&["wine64"]),
    };
    assert_eq!(runner_choices(&command, &[]).last(), Some(&command));
    let gone = Runner::Proton {
        name: "GE-Proton8-1".into(),
    };
    let choices = runner_choices(&gone, &installed());
    assert!(choices.contains(&gone), "{choices:?}");
    assert_eq!(choices.len(), 7);
}

#[cfg(unix)]
#[test]
fn spawn_makes_the_windows_folder_and_passes_the_environment() {
    let dir = scratch("launch-spawn");
    let prefix = dir.join("data/proton-prefix");
    let command = GameCommand {
        program: "sh".into(),
        args: vec![
            "-c".into(),
            "printf %s \"$BUGFIELD_TEST\" > env.txt; pwd > where.txt; exit 3".into(),
        ],
        dir: dir.clone(),
        env: vec![("BUGFIELD_TEST".into(), "passed".into())],
        prefix: Some(prefix.clone()),
    };
    let status = spawn(&command).unwrap().wait().unwrap();
    assert_eq!(status.code(), Some(3));
    assert!(prefix.is_dir());
    assert_eq!(fs::read_to_string(dir.join("env.txt")).unwrap(), "passed");
    let written = fs::read_to_string(dir.join("where.txt")).unwrap();
    assert_eq!(
        fs::canonicalize(written.trim()).unwrap(),
        fs::canonicalize(&dir).unwrap()
    );
}

#[test]
fn spawn_names_a_program_that_cannot_start() {
    let command = GameCommand {
        program: "bugfield-no-such-program".into(),
        args: Vec::new(),
        dir: scratch("launch-spawn-missing"),
        env: Vec::new(),
        prefix: None,
    };
    match spawn(&command) {
        Err(LaunchError::Spawn { program, .. }) => {
            assert_eq!(program, OsString::from("bugfield-no-such-program"));
        }
        other => panic!("{:?}", other.err()),
    }
}

#[test]
fn spawn_stops_when_the_windows_folder_cannot_be_made() {
    let dir = scratch("launch-spawn-blocked");
    fs::write(dir.join("taken"), b"a file").unwrap();
    let command = GameCommand {
        program: "sh".into(),
        args: Vec::new(),
        dir: dir.clone(),
        env: Vec::new(),
        prefix: Some(dir.join("taken/prefix")),
    };
    assert!(matches!(spawn(&command), Err(LaunchError::Spawn { .. })));
}

fn saved_login() -> launcher_model::account::Login {
    launcher_model::account::Login {
        uid: "1000002".into(),
        name: "kai".into(),
        device: "the device".into(),
    }
}

/// The content version the test dispatches name after the build.
const CONTENT: &str = "2026-11-25-12-00-00";

/// A dispatch's answer to the game's update request when it serves `build`.
fn serving(build: &str) -> (u16, Vec<u8>) {
    (200, common::hot_update(&format!("{build}_{CONTENT}")))
}

/// A dispatch answering the game's update request with `update`, pointing at an account
/// service answering `answer` to the game's login, with the service's certificate saved in
/// `dir`. The server's address, the certificate's path, and what the dispatch received once
/// it got both requests.
fn account_server_with(
    dir: &std::path::Path,
    answer: (u16, String),
    update: (u16, Vec<u8>),
) -> (
    Address,
    PathBuf,
    std::thread::JoinHandle<Vec<common::Request>>,
) {
    let (cert, port, _) = common::service(vec![answer]);
    let ca = dir.join("ca.pem");
    fs::write(&ca, cert).unwrap();
    let (dispatch, received) = common::dispatch(
        vec![
            ("/bugfield/launcher", 200, launcher_info(port)),
            ("/dispatch/client_hot_update", update.0, update.1),
        ],
        2,
    );
    let address = format!("127.0.0.1:{dispatch}").parse().unwrap();
    (address, ca, received)
}

/// [`account_server_with`] serving the test game's own build.
fn account_server(dir: &std::path::Path, answer: (u16, String)) -> (Address, PathBuf) {
    let (address, ca, _) = account_server_with(dir, answer, serving(PROGRAM_VERSION));
    (address, ca)
}

fn play_reply() -> (u16, String) {
    let reply = serde_json::json!({"uid": "1000002", "name": "kai", "token": "t".repeat(64)});
    (200, reply.to_string())
}

fn ready(
    root: &std::path::Path,
    address: &Address,
    ca: &std::path::Path,
) -> Result<Option<Session>, NotReady> {
    get_ready(
        Some(root),
        Some(PROGRAM_VERSION),
        address,
        Play::Bugfield {
            login: &saved_login(),
            sdk_login: SDK_LOGIN,
        },
        Some(ca),
        WAIT,
    )
}

#[test]
fn getting_ready_asks_the_dispatch_for_its_build_as_the_game_does() {
    let root = game("ready-asks-build");
    let (address, ca, received) =
        account_server_with(&root, play_reply(), serving(PROGRAM_VERSION));
    assert!(ready(&root, &address, &ca).is_ok());
    let received = received.join().unwrap();
    assert!(received[0].line.starts_with("GET /bugfield/launcher "));
    assert!(
        received[1]
            .line
            .starts_with("POST /dispatch/client_hot_update ")
    );
    let form: Vec<_> = received[1].body.split('&').collect();
    assert!(
        form.contains(&format!("version={PROGRAM_VERSION}").as_str()),
        "{form:?}"
    );
}

#[test]
fn another_build_on_the_server_changes_no_game_file() {
    let root = game("ready-other-build");
    let before = game_files(&root);
    let (address, ca, _) = account_server_with(&root, play_reply(), serving("2026-12-01-00-00-00"));
    let want = msg::error_version_differs(PROGRAM_VERSION, "2026-12-01-00-00-00");
    assert_eq!(
        ready(&root, &address, &ca).err(),
        Some(NotReady::Failed(want.clone()))
    );
    assert_eq!(
        english(&want),
        "This server runs game version 2026-12-01-00-00-00, but the game folder has version \
         2026-10-24-12-00-58."
    );
    assert_eq!(game_files(&root), before);
}

#[test]
fn the_build_is_compared_as_the_dispatch_names_it() {
    let found = |body: serde_json::Value| (200, body.to_string().into_bytes());
    let cases = [
        // No build named: the server is not held to one.
        (found(serde_json::json!({"status": true})), true),
        (found(serde_json::json!({"currentVersion": ""})), true),
        (found(serde_json::json!({"currentVersion": 7})), true),
        // A version without a content part is the build itself.
        (
            found(serde_json::json!({"currentVersion": PROGRAM_VERSION})),
            true,
        ),
        (
            found(serde_json::json!({"currentVersion": "2026-12-01-00-00-00"})),
            false,
        ),
        // Only the part before the first `_` is the build.
        (
            found(serde_json::json!({"currentVersion": format!("{PROGRAM_VERSION}_a_b")})),
            true,
        ),
    ];
    for (i, (update, starts)) in cases.into_iter().enumerate() {
        let root = game(&format!("ready-build-{i}"));
        let (address, ca, _) = account_server_with(&root, play_reply(), update);
        assert_eq!(ready(&root, &address, &ca).is_ok(), starts, "case {i}");
    }
}

#[test]
fn an_update_question_that_fails_changes_no_game_file() {
    for (i, update) in [
        (500, b"oops".to_vec()),
        (200, b"<html>".to_vec()),
        (404, Vec::new()),
    ]
    .into_iter()
    .enumerate()
    {
        let root = game(&format!("ready-update-fails-{i}"));
        let before = game_files(&root);
        let (address, ca, _) = account_server_with(&root, play_reply(), update);
        assert_eq!(
            ready(&root, &address, &ca).err(),
            Some(NotReady::Failed(msg::account_bad_reply())),
            "case {i}"
        );
        assert_eq!(game_files(&root), before);
    }
}

#[test]
fn the_build_read_when_the_folder_was_chosen_is_compared_not_the_folder() {
    // The folder no longer reads as a game, yet only the saved build is asked about: the
    // other build is refused before the folder is touched.
    let root = game("ready-saved-build");
    fs::write(
        root.join("launcher_Data/data.unity3d"),
        b"not the game's file",
    )
    .unwrap();
    let before = game_files(&root);
    let (address, ca, _) = account_server_with(&root, play_reply(), serving(PROGRAM_VERSION));
    assert_eq!(
        get_ready(
            Some(&root),
            Some("2026-10-01-00-00-00"),
            &address,
            Play::Bugfield {
                login: &saved_login(),
                sdk_login: SDK_LOGIN
            },
            Some(&ca),
            WAIT
        )
        .err(),
        Some(NotReady::Failed(msg::error_version_differs(
            "2026-10-01-00-00-00",
            PROGRAM_VERSION
        )))
    );
    assert_eq!(game_files(&root), before);
}

#[test]
fn without_a_build_read_the_dispatch_is_not_asked_for_one() {
    let root = game("ready-no-build");
    let (cert, port, _) = common::service(vec![play_reply()]);
    let ca = root.join("ca.pem");
    fs::write(&ca, cert).unwrap();
    // A dispatch answering one request: the launcher's own.
    let (dispatch, received) =
        common::dispatch(vec![("/bugfield/launcher", 200, launcher_info(port))], 1);
    let address: Address = format!("127.0.0.1:{dispatch}").parse().unwrap();
    let session = get_ready(
        Some(&root),
        None,
        &address,
        Play::Bugfield {
            login: &saved_login(),
            sdk_login: SDK_LOGIN,
        },
        Some(&ca),
        WAIT,
    );
    assert!(session.is_ok(), "{session:?}");
    let received = received.join().unwrap();
    assert_eq!(received.len(), 1);
    assert!(received[0].line.starts_with("GET /bugfield/launcher "));
}

// The game folder, read.

#[test]
fn examining_a_game_folder_reads_its_build() {
    let root = game("examine-ok");
    let found = examine_folder(Some(&root)).unwrap();
    assert_eq!(
        found,
        FoundGame {
            version: PROGRAM_VERSION.into()
        }
    );
    // Set up for a server, the game reports the same build.
    let address = Address::new("play.example.net", 9000).unwrap();
    prepare(
        Some(&root),
        &address,
        UPDATES,
        SdkLogin::Launcher(SDK_LOGIN),
    )
    .unwrap();
    assert_eq!(examine_folder(Some(&root)).unwrap(), found);
}

#[test]
fn examining_refuses_files_the_launcher_could_not_change() {
    assert!(matches!(
        examine_folder(None),
        Err(LaunchError::NoGameFolder)
    ));
    let empty = scratch("examine-empty");
    assert!(matches!(
        examine_folder(Some(&empty)),
        Err(LaunchError::NotAGame { .. })
    ));
    // Every file is there, so the quick check passes, but one does not read as the game's.
    for (i, file) in ["launcher_Data/data.unity3d", METADATA]
        .into_iter()
        .enumerate()
    {
        let root = game(&format!("examine-unreadable-{i}"));
        fs::write(root.join(file), b"not the game's file").unwrap();
        assert!(check_folder(Some(&root)).is_ok(), "{file}");
        match examine_folder(Some(&root)) {
            Err(e @ LaunchError::Game(_)) => {
                assert_eq!(e.text().id(), msg::error_game_files("").id(), "{file}")
            }
            other => panic!("{file}: {other:?}"),
        }
    }
}

#[test]
fn the_folder_status_says_what_was_found() {
    assert_eq!(FolderStatus::Unchecked.text(), None);
    // At start, as the settings left it.
    assert_eq!(FolderStatus::saved(None), FolderStatus::Unchecked);
    assert_eq!(
        FolderStatus::saved(Some(PROGRAM_VERSION.into())),
        FolderStatus::Found(FoundGame {
            version: PROGRAM_VERSION.into()
        })
    );
    assert_eq!(FolderStatus::Checking.text(), Some(msg::checking_game()));
    assert_eq!(english(&msg::checking_game()), "Checking the game…");
    let found = FolderStatus::from_check(examine_folder(Some(&game("status-found"))));
    assert_eq!(
        found,
        FolderStatus::Found(FoundGame {
            version: PROGRAM_VERSION.into()
        })
    );
    assert_eq!(
        english(&found.text().unwrap()),
        "OverField found: game version 2026-10-24-12-00-58"
    );
    let empty = scratch("status-empty");
    let problem = FolderStatus::from_check(examine_folder(Some(&empty)));
    assert_eq!(
        problem,
        FolderStatus::Problem(msg::error_not_a_game(empty.display().to_string(), GAME_EXE))
    );
    assert_eq!(
        problem.text(),
        Some(msg::error_not_a_game(empty.display().to_string(), GAME_EXE))
    );
    assert_eq!(
        FolderStatus::from_check(examine_folder(None)),
        FolderStatus::Problem(msg::error_no_game_folder())
    );
}

fn game_files(root: &std::path::Path) -> Vec<Vec<u8>> {
    ["launcher_Data/data.unity3d", METADATA, LOGIN_EXE]
        .iter()
        .map(|f| fs::read(root.join(f)).unwrap())
        .collect()
}

const WAIT: std::time::Duration = std::time::Duration::from_secs(5);

#[test]
fn getting_ready_logs_in_then_sets_the_game_up() {
    let root = game("ready-ok");
    let reply = serde_json::json!({"uid": "1000002", "name": "kai", "token": "t".repeat(64)});
    let (address, ca) = account_server(&root, (200, reply.to_string()));
    let session = get_ready(
        Some(&root),
        Some(PROGRAM_VERSION),
        &address,
        Play::Bugfield {
            login: &saved_login(),
            sdk_login: SDK_LOGIN,
        },
        Some(&ca),
        WAIT,
    )
    .unwrap()
    .expect("a session");
    assert_eq!(
        (session.uid.as_str(), session.name.as_str()),
        ("1000002", "kai")
    );
    assert_eq!(session.token, "t".repeat(64));
    let state = GameFolder::open(&root).unwrap().state().unwrap();
    assert_eq!(state.client.login_server, format!("http://{address}"));
    assert_eq!(
        state.client.cdn_address, UPDATES,
        "as the dispatch named it"
    );
    assert!(state.login_replaced);
}

#[test]
fn a_refused_login_changes_no_game_file() {
    for (answer, want) in [
        (
            (401, r#"{"error":"bad-device"}"#.to_owned()),
            NotReady::LoggedOut,
        ),
        (
            (503, r#"{"error":"busy"}"#.to_owned()),
            NotReady::Failed(msg::account_busy()),
        ),
    ] {
        let root = game("ready-refused");
        let before = game_files(&root);
        let (address, ca) = account_server(&root, answer);
        assert_eq!(
            get_ready(
                Some(&root),
                Some(PROGRAM_VERSION),
                &address,
                Play::Bugfield {
                    login: &saved_login(),
                    sdk_login: SDK_LOGIN
                },
                Some(&ca),
                WAIT
            ),
            Err(want)
        );
        assert_eq!(game_files(&root), before);
    }
}

#[test]
fn a_missing_certificate_changes_nothing() {
    let root = game("ready-no-certificate");
    let before = game_files(&root);
    let (address, _) = account_server(&root, play_reply());
    match get_ready(
        Some(&root),
        Some(PROGRAM_VERSION),
        &address,
        Play::Bugfield {
            login: &saved_login(),
            sdk_login: SDK_LOGIN,
        },
        Some(&root.join("no-such.pem")),
        WAIT,
    ) {
        Err(NotReady::Failed(text)) => assert_eq!(text.id(), msg::account_certificate("").id()),
        other => panic!("{other:?}"),
    }
    assert_eq!(game_files(&root), before);
}

/// A dispatch without the account service: `launcher` answers `/bugfield/launcher` (`None`:
/// 404, as a dispatch without it does), then the game's update request is answered `update`.
fn game_login_server(
    launcher: Option<serde_json::Value>,
    update: (u16, Vec<u8>),
) -> (Address, std::thread::JoinHandle<Vec<common::Request>>) {
    let mut routes = vec![("/dispatch/client_hot_update", update.0, update.1)];
    if let Some(info) = launcher {
        routes.push(("/bugfield/launcher", 200, info.to_string().into_bytes()));
    }
    let (dispatch, received) = common::dispatch(routes, 2);
    (format!("127.0.0.1:{dispatch}").parse().unwrap(), received)
}

/// The game's update answer naming its build and update files.
fn serving_from(build: &str, updates: &str) -> (u16, Vec<u8>) {
    let answer = serde_json::json!({
        "status": true,
        "currentVersion": format!("{build}_{CONTENT}"),
        "hotOssUrl": format!("{updates}/;{updates}-backup/"),
    });
    (200, answer.to_string().into_bytes())
}

/// The game set up for a server where it logs in itself: its dispatch and update files, its
/// own login window and SDK address.
fn assert_game_login(root: &std::path::Path, address: &Address, updates: &str) {
    let state = GameFolder::open(root).unwrap().state().unwrap();
    assert_eq!(state.client.login_server, format!("http://{address}"));
    assert_eq!(state.client.cdn_address, updates);
    assert!(!state.login_replaced, "the game's own login window");
    assert_eq!(state.sdk_url, launcher_core::OFFICIAL_SDK_URL);
    assert!(!root.join(format!("{LOGIN_EXE}.bugfield-original")).exists());
}

#[test]
fn a_server_without_the_bugfield_login_starts_with_the_games_own() {
    const ELSEWHERE: &str = "https://files.other.example/Resources";
    // No /bugfield/launcher at all: the update files as the game's update answer names them.
    let root = game("ready-game-login");
    let (address, received) = game_login_server(None, serving_from(PROGRAM_VERSION, ELSEWHERE));
    assert_eq!(
        get_ready(
            Some(&root),
            Some(PROGRAM_VERSION),
            &address,
            Play::Game,
            None,
            WAIT
        ),
        Ok(None),
        "no launcher login, no SDK login program, no session"
    );
    assert_game_login(&root, &address, ELSEWHERE);
    let lines: Vec<String> = received
        .join()
        .unwrap()
        .into_iter()
        .map(|r| r.line)
        .collect();
    assert!(lines[0].starts_with("GET /bugfield/launcher "), "{lines:?}");
    assert!(lines[1].starts_with("POST /dispatch/client_hot_update "));

    // /bugfield/launcher without an account service: the update files it names.
    let root = game("ready-game-login-info");
    let info = serde_json::json!({"account_port": null, "updates": UPDATES});
    let (address, _) = game_login_server(Some(info), serving_from(PROGRAM_VERSION, ELSEWHERE));
    assert_eq!(
        get_ready(
            Some(&root),
            Some(PROGRAM_VERSION),
            &address,
            Play::Game,
            None,
            WAIT
        ),
        Ok(None)
    );
    assert_game_login(&root, &address, UPDATES);
}

#[test]
fn a_game_login_server_is_held_to_the_build_and_must_name_its_update_files() {
    let root = game("ready-game-login-refused");
    let before = game_files(&root);
    let other = "2026-12-01-00-00-00";
    let (address, _) = game_login_server(None, serving_from(other, UPDATES));
    assert_eq!(
        get_ready(
            Some(&root),
            Some(PROGRAM_VERSION),
            &address,
            Play::Game,
            None,
            WAIT
        ),
        Err(NotReady::Failed(msg::error_version_differs(
            PROGRAM_VERSION,
            other
        )))
    );
    // No update files named, neither by /bugfield/launcher nor by the update answer.
    let (address, _) = game_login_server(None, serving(PROGRAM_VERSION));
    assert_eq!(
        get_ready(
            Some(&root),
            Some(PROGRAM_VERSION),
            &address,
            Play::Game,
            None,
            WAIT
        ),
        Err(NotReady::Failed(msg::error_no_update_address()))
    );
    assert_eq!(
        english(&msg::error_no_update_address()),
        "The server does not say where its update files are."
    );
    // No build read: nothing to ask the update request, so nothing names the files either.
    let (dispatch, _) = common::dispatch(Vec::<(&str, u16, Vec<u8>)>::new(), 1);
    let address: Address = format!("127.0.0.1:{dispatch}").parse().unwrap();
    assert_eq!(
        get_ready(Some(&root), None, &address, Play::Game, None, WAIT),
        Err(NotReady::Failed(msg::error_no_update_address()))
    );
    assert_eq!(game_files(&root), before);
}

/// A server added with the Bugfield login that no longer has the account service: the start
/// fails as a refused login does; it never goes on with the game's own login.
#[test]
fn a_bugfield_login_server_without_the_service_fails_and_changes_nothing() {
    let root = game("ready-no-service");
    let before = game_files(&root);
    let play = Play::Bugfield {
        login: &saved_login(),
        sdk_login: SDK_LOGIN,
    };
    // No /bugfield/launcher at all.
    let (dispatch, _) = common::serve_once(404, Vec::new(), None);
    let address: Address = format!("127.0.0.1:{dispatch}").parse().unwrap();
    assert_eq!(
        get_ready(
            Some(&root),
            Some(PROGRAM_VERSION),
            &address,
            play,
            None,
            WAIT
        ),
        Err(NotReady::Failed(msg::account_no_service()))
    );
    // /bugfield/launcher without an account service.
    let info = serde_json::json!({"account_port": null, "updates": UPDATES});
    let (address, _) = game_login_server(Some(info), serving(PROGRAM_VERSION));
    assert_eq!(
        get_ready(
            Some(&root),
            Some(PROGRAM_VERSION),
            &address,
            play,
            None,
            WAIT
        ),
        Err(NotReady::Failed(msg::account_no_service()))
    );
    assert_eq!(game_files(&root), before);
    assert!(!GameFolder::open(&root).unwrap().state().unwrap().changed());
}

/// The game's own login against a Bugfield server: no account is asked for, the launcher's
/// SDK login stays out.
#[test]
fn the_games_own_login_on_a_bugfield_server_uses_no_account() {
    let root = game("ready-own-on-bugfield");
    let (address, ca, received) =
        account_server_with(&root, play_reply(), serving(PROGRAM_VERSION));
    assert_eq!(
        get_ready(
            Some(&root),
            Some(PROGRAM_VERSION),
            &address,
            Play::Game,
            Some(&ca),
            WAIT
        ),
        Ok(None)
    );
    assert_game_login(&root, &address, UPDATES);
    assert_eq!(received.join().unwrap().len(), 2, "the dispatch only");
}

#[test]
fn without_a_session_the_game_gets_no_login_in_its_environment() {
    let root = game("launch-no-session");
    let command = game_command(&root, &Resolved::Direct, None, &plain(), None).unwrap();
    for name in [ENV_UID, ENV_NAME, ENV_TOKEN] {
        assert_eq!(env(&command, name), None, "{name}");
    }
    assert!(command.env.is_empty());
}

#[test]
fn a_wrong_folder_is_reported_after_the_login() {
    let empty = scratch("ready-empty");
    let reply = serde_json::json!({"uid": "1", "name": "kai", "token": "t"});
    let (address, ca) = account_server(&empty, (200, reply.to_string()));
    assert_eq!(
        get_ready(
            Some(&empty),
            Some(PROGRAM_VERSION),
            &address,
            Play::Bugfield {
                login: &saved_login(),
                sdk_login: SDK_LOGIN
            },
            Some(&ca),
            WAIT
        ),
        Err(NotReady::Failed(msg::error_not_a_game(
            empty.display().to_string(),
            GAME_EXE
        )))
    );
}

// Setting the game up ahead of a start.

const SET_UP_WAIT: Duration = Duration::from_secs(5);

fn here(port: u16) -> Address {
    format!("127.0.0.1:{port}").parse().unwrap()
}

#[test]
fn the_game_is_set_up_for_the_server_it_asks_for() {
    let root = game("set-up");
    let (port, asked) = dispatch(vec![("/bugfield/launcher", 200, launcher_info(1))], 1);
    let address = here(port);
    assert!(!is_set_up_for(Some(&root), &address).unwrap());
    set_up(Some(&root), None, &address, None, SET_UP_WAIT).unwrap();
    asked.join().unwrap();
    assert!(is_set_up_for(Some(&root), &address).unwrap());
    assert!(!is_set_up_for(Some(&root), &here(1)).unwrap());
    let state = GameFolder::open(&root).unwrap().state().unwrap();
    assert_eq!(state.client.cdn_address, UPDATES);
    assert!(!state.login_replaced, "the game's own login");
    assert!(is_set_up_for(None, &address).is_err());
}

#[test]
fn a_server_with_the_bugfield_login_gets_the_launchers_login_program() {
    let root = game("set-up-login");
    let (port, asked) = dispatch(vec![("/bugfield/launcher", 200, launcher_info(1))], 1);
    set_up(Some(&root), None, &here(port), Some(SDK_LOGIN), SET_UP_WAIT).unwrap();
    asked.join().unwrap();
    let state = GameFolder::open(&root).unwrap().state().unwrap();
    assert!(state.login_replaced);
}

#[test]
fn a_server_without_the_account_service_names_its_updates_itself() {
    let root = game("set-up-plain");
    let answer = serde_json::json!({"currentVersion": "1_2", "hotOssUrl": UPDATES});
    let routes = vec![(
        "/dispatch/client_hot_update",
        200,
        answer.to_string().into_bytes(),
    )];
    let (port, asked) = dispatch(routes, 2);
    set_up(Some(&root), Some("1"), &here(port), None, SET_UP_WAIT).unwrap();
    asked.join().unwrap();
    assert!(is_set_up_for(Some(&root), &here(port)).unwrap());
}

#[test]
fn a_server_that_cannot_be_asked_changes_nothing() {
    let root = game("set-up-refused");
    let untouched = |port| {
        let state = GameFolder::open(&root).unwrap().state().unwrap();
        assert!(!state.changed());
        assert!(!is_set_up_for(Some(&root), &here(port)).unwrap());
    };
    // It names no update address.
    let (port, asked) = dispatch(
        vec![("/dispatch/client_hot_update", 200, b"{}".to_vec())],
        2,
    );
    let refused = set_up(Some(&root), None, &here(port), None, SET_UP_WAIT);
    asked.join().unwrap();
    assert_eq!(refused, Err(msg::error_no_update_address()));
    untouched(port);
    // It does not answer.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    assert!(set_up(Some(&root), None, &here(port), None, SET_UP_WAIT).is_err());
    untouched(port);
}
