//! Every message the launcher shows, with its arguments. The words are in
//! `locales/<language>/launcher.ftl`; tests hold each file to this list.

use crate::i18n::{Arg, Text};

macro_rules! messages {
    ($( $(#[$doc:meta])* $name:ident $( ( $($arg:ident),+ ) )? = $id:literal; )*) => {
        $(
            $(#[$doc])*
            pub fn $name($($( $arg: impl Into<Arg> ),+)?) -> Text {
                Text::new($id) $($( .arg(stringify!($arg), $arg) )+)?
            }
        )*

        /// Each message's id and the names of its arguments.
        pub const ALL: &[(&str, &[&str])] = &[ $( ($id, &[ $($( stringify!($arg) ),+)? ]) ),* ];
    };
}

messages! {
    /// A name or other text shown as it is (a server's name, a Proton's folder).
    plain(text) = "plain";

    // Settings file and kit.
    settings_no_place = "settings-no-place";
    settings_moved_aside(path) = "settings-moved-aside";
    settings_not_loaded(detail) = "settings-not-loaded";
    settings_not_saved(detail) = "settings-not-saved";
    server_list_unreadable(detail) = "server-list-unreadable";

    // The title bar and the server list.
    no_server = "no-server";
    no_server_hint = "no-server-hint";
    custom_region = "custom-region";
    custom_region_offline = "custom-region-offline";
    /// A server's region, when it does not answer.
    region_offline(region) = "region-offline";
    /// A server where the game logs in itself, not through the launcher.
    custom_region_game_login = "custom-region-game-login";
    region_game_login(region) = "region-game-login";
    add_server_title = "add-server-title";
    add_server = "add-server";
    add_server_use_bugfield_login = "add-server-use-bugfield-login";
    add_server_checking = "add-server-checking";
    add_server_no_bugfield_login = "add-server-no-bugfield-login";
    /// A server the player added, before it goes with its logins.
    remove_server_question(server) = "remove-server-question";
    remove_server = "remove-server";
    address_empty = "address-empty";
    address_bad_host(host) = "address-bad-host";
    address_bad_port(port) = "address-bad-port";
    address_too_long(longest) = "address-too-long";

    // Home: notices.
    notices = "notices";
    notices_no_server = "notices-no-server";
    notices_loading = "notices-loading";
    notices_failed = "notices-failed";
    notices_none = "notices-none";
    close = "close";

    // Home: the start button and the line above it.
    start_game = "start-game";
    start_set_folder = "start-set-folder";
    start_choose_server = "start-choose-server";
    start_server_offline = "start-server-offline";
    start_log_in = "start-log-in";
    start_preparing = "start-preparing";
    start_starting = "start-starting";
    start_update = "start-update";
    start_install = "start-install";
    start_resume = "start-resume";
    start_patch = "start-patch";
    patch_done(server) = "patch-done";
    start_pause = "start-pause";
    start_stop = "start-stop";
    status_preparing(server) = "status-preparing";
    status_starting(server) = "status-starting";
    status_update_planning = "status-update-planning";
    status_downloading(done, total, percent) = "status-downloading";
    /// The same, with how much comes a second.
    status_downloading_at(done, total, percent, speed) = "status-downloading-at";
    /// The same, while nothing comes.
    status_no_data(done, total, percent) = "status-no-data";
    status_checking(done, total, percent) = "status-checking";
    update_done = "update-done";
    update_paused = "update-paused";
    update_unreachable(detail) = "update-unreachable";
    update_no_room(need, free) = "update-no-room";
    install_folder_prompt = "install-folder-prompt";
    install_done = "install-done";
    install_paused = "install-paused";
    /// As `install_paused`, with another game in use.
    install_paused_apart = "install-paused-apart";
    install_not_offered = "install-not-offered";
    install_no_room(need, free) = "install-no-room";
    install_folder_in_use(folder) = "install-folder-in-use";
    install_unreachable(detail) = "install-unreachable";
    repair_done(files) = "repair-done";
    repair_nothing = "repair-nothing";
    repair_stopped = "repair-stopped";
    repair_not_offered = "repair-not-offered";
    repair_no_room(need, free) = "repair-no-room";
    update_bad_reply = "update-bad-reply";
    update_bad_list = "update-bad-list";
    update_bad_file(name) = "update-bad-file";
    update_busy = "update-busy";
    update_close_game_first = "update-close-game-first";

    // Home: the game options under the gear.
    options_open_folder = "options-open-folder";
    options_check_files = "options-check-files";
    options_repair = "options-repair";
    options_restore = "options-restore";
    no_game_folder = "no-game-folder";
    check_ok = "check-ok";
    check_ok_ours(server) = "check-ok-ours";
    restore_done = "restore-done";
    restore_nothing = "restore-nothing";
    checking_files = "checking-files";
    restoring = "restoring";

    // Settings.
    settings_title = "settings-title";
    settings_subtitle = "settings-subtitle";
    game_folder = "game-folder";
    game_folder_none = "game-folder-none";
    choose = "choose";
    change = "change";
    choose_folder_prompt = "choose-folder-prompt";
    folder_picker_failed(detail) = "folder-picker-failed";
    checking_game = "checking-game";
    game_found(version) = "game-found";
    game_found_in_steam(version) = "game-found-in-steam";
    game_folder_free(folder) = "game-folder-free";
    /// An install put off, which the button beside it goes on with.
    install_paused_in(folder) = "install-paused-in";
    after_start = "after-start";
    after_start_close = "after-start-close";
    after_start_minimise = "after-start-minimise";
    after_start_keep_open = "after-start-keep-open";
    theme = "theme";
    theme_system = "theme-system";
    theme_light = "theme-light";
    theme_dark = "theme-dark";
    run_with = "run-with";
    runner_automatic(runner) = "runner-automatic";
    runner_wine = "runner-wine";
    runner_command = "runner-command";
    /// A Proton the player chose that is no longer installed.
    runner_missing(runner) = "runner-missing";
    command = "command";
    command_hint = "command-hint";
    command_placeholder = "command-placeholder";
    launch_options = "launch-options";
    launch_options_hint = "launch-options-hint";
    launch_options_placeholder = "launch-options-placeholder";
    download_speed = "download-speed";
    download_speed_no_limit = "download-speed-no-limit";
    download_speed_custom = "download-speed-custom";
    download_limit = "download-limit";
    download_limit_hint = "download-limit-hint";
    download_limit_wrong(least, most) = "download-limit-wrong";
    restore_files = "restore-files";
    restore_files_hint = "restore-files-hint";
    restore = "restore";
    game_settings = "game-settings";
    game_settings_hint = "game-settings-hint";
    import = "import";
    importing = "importing";
    import_done(files, values) = "import-done";
    import_no_steam_game = "import-no-steam-game";
    import_start_first = "import-start-first";
    import_close_game_first = "import-close-game-first";
    version(version) = "version";
    new_launcher(version) = "new-launcher";
    new_launcher_about(version) = "new-launcher-about";
    new_launcher_update = "new-launcher-update";
    new_launcher_coming(percent) = "new-launcher-coming";
    new_launcher_wait = "new-launcher-wait";
    new_launcher_failed(reason) = "new-launcher-failed";
    check_updates = "check-updates";
    updates_none = "updates-none";
    updates_none_launcher = "updates-none-launcher";
    updates_game = "updates-game";
    updates_unreachable = "updates-unreachable";

    // Why the game did not start, or a game folder was refused.
    error_no_game_folder = "error-no-game-folder";
    error_not_a_game(folder, file) = "error-not-a-game";
    error_version_differs(game, server) = "error-version-differs";
    error_no_runner = "error-no-runner";
    error_runner_missing(runner) = "error-runner-missing";
    error_no_data_folder = "error-no-data-folder";
    error_spawn(program, detail) = "error-spawn";
    error_file(path, detail) = "error-file";
    /// The system does not let the player write there.
    error_protected(path) = "error-protected";
    error_game_files(detail) = "error-game-files";
    error_address_too_long = "error-address-too-long";
    error_written_wrong(detail) = "error-written-wrong";
    error_launch_options(detail) = "error-launch-options";
    error_no_sdk_login = "error-no-sdk-login";
    error_no_update_address = "error-no-update-address";

    // Logging in.
    login_title(server) = "login-title";
    register_title(server) = "register-title";
    account_name = "account-name";
    account_name_hint = "account-name-hint";
    password = "password";
    password_hint = "password-hint";
    repeat_password = "repeat-password";
    log_in = "log-in";
    create_account = "create-account";
    to_register = "to-register";
    to_login = "to-login";
    old_uid = "old-uid";
    login_fill_in = "login-fill-in";
    register_fill_in = "register-fill-in";
    passwords_differ = "passwords-differ";
    logging_in = "logging-in";
    add_account = "add-account";
    log_out_of(name) = "log-out-of";
    status_logging_in(server) = "status-logging-in";

    // Changing the password.
    change_password = "change-password";
    /// Under the page's title: whose password, on which server.
    change_password_for(name, server) = "change-password-for";
    current_password = "current-password";
    new_password = "new-password";
    repeat_new_password = "repeat-new-password";
    password_fill_in = "password-fill-in";
    changing_password = "changing-password";
    change_password_note = "change-password-note";
    password_changed = "password-changed";
    cancel = "cancel";

    // What the account service answered.
    account_wrong_login = "account-wrong-login";
    account_wrong_password = "account-wrong-password";
    account_no_password = "account-no-password";
    account_name_taken = "account-name-taken";
    account_bad_name = "account-bad-name";
    account_bad_password = "account-bad-password";
    account_too_many = "account-too-many";
    account_busy = "account-busy";
    account_server_error = "account-server-error";
    account_logged_out = "account-logged-out";
    account_unreachable(detail) = "account-unreachable";
    account_no_service = "account-no-service";
    account_bad_reply = "account-bad-reply";
    account_certificate(detail) = "account-certificate";
    account_not_saved(detail) = "account-not-saved";

    // Dev Mode.
    dev_mode = "dev-mode";
    dev_mode_hint = "dev-mode-hint";
    off = "off";
    on = "on";
    local_ca = "local-ca";
    local_ca_hint = "local-ca-hint";
    local_ca_none = "local-ca-none";
    choose_ca_prompt = "choose-ca-prompt";
    clear = "clear";
}
