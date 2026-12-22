//! The launcher window: the player's settings, the Home state, which page shows, and the work
//! that runs in the background (server checks, notices and their pictures, starting the game).
//! Decisions live in `launcher_model`; this file wires them to the window.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::base::input::InputEvent;
use gpui_kit::component::TitleBar;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    App, AppContext, Bounds, Context, Entity, PathPromptOptions, RenderImage, SharedString,
    Subscription, Task, TaskExt, TitlebarOptions, Window, WindowBounds, WindowDecorations,
    WindowOptions, px, size,
};
use launcher_core::Address;
use launcher_core::install::place_for;
use launcher_model::account::{AccountError, Login, Logins, Served, Service, check_ca};
use launcher_model::events;
use launcher_model::game_settings;
use launcher_model::home::{AddServer, Home, Menu, StartAction};
use launcher_model::i18n::{Catalog, Text};
use launcher_model::install::{self, InstallError, Source, free_space};
use launcher_model::launch::{self, FolderStatus, LaunchError, NotReady, Play};
use launcher_model::launch_options::LaunchOptions;
use launcher_model::launcher_update::{self, NewLauncher, RELEASE_KEY};
use launcher_model::login::{Answered, LoginForm, Mode};
use launcher_model::msg;
use launcher_model::news;
use launcher_model::options::{self, Job};
use launcher_model::password::{PasswordForm, Whose};
use launcher_model::paths::{self, Platform};
use launcher_model::pictures::{self, Pictures};
use launcher_model::proton::Proton;
use launcher_model::self_update::{self, Installed};
use launcher_model::servers::{ServerList, ServerLogin};
use launcher_model::settings::{AfterStart, Runner, Settings, Theme};
use launcher_model::slideshow::Slideshow;
use launcher_model::speed::{DownloadLimit, Meter, SpeedLimit};
use launcher_model::status;
use launcher_model::update::{self, Progress, Readiness, UpdateError};
use launcher_model::updates::{self, GameCheck};

use crate::frost;
use crate::kit::Kit;
use crate::palette::{self, Palette};

/// How long each news banner shows before the next, as in Collapse.
const SLIDE_INTERVAL: Duration = Duration::from_secs(10);
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const NEWS_TIMEOUT: Duration = Duration::from_secs(8);
const PICTURE_TIMEOUT: Duration = Duration::from_secs(15);
const ACCOUNT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a result or a failed start stays above the start button.
const STATUS_SHOWN: Duration = Duration::from_secs(10);
/// How often the start button follows an update's bytes.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
/// An example address: the same in every language.
pub const ADDRESS_PLACEHOLDER: &str = "play.example.net:18881";
/// Each server's login, in the launcher's data folder.
const LOGINS_FILE: &str = "logins.toml";
/// The window's size, as Collapse's.
pub const WIDTH: f32 = 1280.;
pub const HEIGHT: f32 = 720.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Settings,
    Login,
    /// Change password, for the chosen server's current account.
    Password,
}

pub struct Launcher {
    pub(crate) settings: Settings,
    settings_path: Option<PathBuf>,
    /// A problem with the settings file or the kit, shown on the Settings page.
    pub(crate) note: Option<Text>,
    pub(crate) kit: Arc<Kit>,
    /// The words for everything shown.
    catalog: Arc<Catalog>,
    pub(crate) home: Home,
    pub(crate) page: Page,
    pub(crate) address: Entity<InputState>,
    /// The player's own command, when "Custom command" runs the game.
    pub(crate) command: Entity<InputState>,
    /// The player's launch options, as Steam's.
    pub(crate) launch_options: Entity<InputState>,
    /// The download limit in MB a second, when "Custom" is the download speed.
    pub(crate) download_limit: Entity<InputState>,
    /// The login page: its state, and its fields (the password only ever in its fields).
    pub(crate) login_form: LoginForm,
    pub(crate) login_name: Entity<InputState>,
    pub(crate) login_password: Entity<InputState>,
    /// The password again, when creating an account.
    pub(crate) login_repeat: Entity<InputState>,
    /// The Change password page: its state, and its fields.
    pub(crate) password_form: PasswordForm,
    pub(crate) password_current: Entity<InputState>,
    pub(crate) password_new: Entity<InputState>,
    pub(crate) password_repeat: Entity<InputState>,
    logins_path: Option<PathBuf>,
    /// The Proton builds installed, found when the launcher starts.
    pub(crate) protons: Vec<Proton>,
    /// Where Proton and Wine keep the game's Windows files.
    data: Option<PathBuf>,
    /// What the launcher read in the chosen folder, or why the folder last picked was refused.
    pub(crate) folder_status: FolderStatus,
    /// The game option at work (check, restore, import), one at a time.
    pub(crate) working: Option<Job>,
    /// The install, repair or content update under way, if any: its progress, which can also
    /// stop it.
    downloading: Option<Arc<Progress>>,
    /// The pace downloads keep, as the settings say.
    speed: Arc<SpeedLimit>,
    /// The line above the start button whose closing timer runs, by its key.
    status_timer: Option<u64>,
    /// Why the chosen local certificate was refused (Dev Mode).
    pub(crate) dev_note: Option<Text>,
    /// The result of Restore on the Settings page.
    pub(crate) restore_note: Option<Text>,
    /// The result of importing the Steam game's settings (Settings, Linux).
    pub(crate) import_note: Option<Text>,
    /// A game this launcher started is still running.
    game_running: Arc<AtomicBool>,
    /// A newer launcher the chosen server's update host lists, once one is found.
    pub(crate) new_launcher: Option<NewLauncher>,
    /// How far the newer launcher is, while it comes to take this one's place.
    pub(crate) launcher_coming: Option<Arc<Progress>>,
    /// "Check for updates" is at work, then what it found (Settings).
    pub(crate) checking_updates: bool,
    pub(crate) updates_note: Option<Text>,
    /// The banners' own pictures by URL (a banner whose picture did not come keeps the kit's
    /// art).
    pub(crate) pictures: Pictures<Arc<RenderImage>>,
    /// The blurred Home art behind the panels, once made.
    pub(crate) blur: Option<Arc<RenderImage>>,
    slideshow: Slideshow,
    /// The pointer is on the banner, which shows its arrows.
    pub(crate) banner_hovered: bool,
    /// The Settings dropdown that is open.
    pub(crate) dropdown: Option<Dropdown>,
    /// The system is set to dark, for the "Use system setting" theme.
    system_dark: bool,
    _subscriptions: Vec<Subscription>,
    _slides: Task<()>,
}

/// The dropdowns on the Settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dropdown {
    AfterStart,
    Theme,
    Runner,
    DownloadSpeed,
    DevMode,
}

impl Launcher {
    pub fn new(
        settings: Settings,
        settings_path: Option<PathBuf>,
        note: Option<Text>,
        kit: Arc<Kit>,
        catalog: Arc<Catalog>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let servers = ServerList::new(kit.servers.clone(), &settings.custom_servers);
        let data = paths::default_data_folder();
        let logins_path = data.as_ref().map(|d| d.join(LOGINS_FILE));
        let logins = logins_path.as_deref().map(Logins::load).unwrap_or_default();
        let home = Home::new(
            servers,
            settings.server.as_deref(),
            settings.game_folder.is_some(),
            logins,
        );
        let address = cx.new(|cx| InputState::new(window, cx).placeholder(ADDRESS_PLACEHOLDER));
        let command_text = match &settings.runner {
            Runner::Command { command } => shlex::try_join(command.iter().map(String::as_str))
                .unwrap_or_else(|_| command.join(" ")),
            _ => String::new(),
        };
        let field = |placeholder: Text, value: String, window: &mut Window, cx: &mut App| {
            let placeholder = catalog.format(&placeholder);
            cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder(placeholder);
                state.set_value(value, window, cx);
                state
            })
        };
        let command = field(msg::command_placeholder(), command_text, window, cx);
        let launch_options = field(
            msg::launch_options_placeholder(),
            settings.launch_options.clone(),
            window,
            cx,
        );
        let limit = settings.download_limit;
        let download_limit = field(
            msg::plain(DownloadLimit::default().text()),
            limit.unwrap_or_default().text(),
            window,
            cx,
        );
        let speed = Arc::new(SpeedLimit::default());
        speed.set(limit.map(DownloadLimit::bytes));
        let login_name = field(msg::account_name(), String::new(), window, cx);
        let secret = |placeholder: Text, window: &mut Window, cx: &mut App| {
            let placeholder = catalog.format(&placeholder);
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .masked(true)
            })
        };
        let login_password = secret(msg::password(), window, cx);
        let login_repeat = secret(msg::repeat_password(), window, cx);
        let password_current = secret(msg::current_password(), window, cx);
        let password_new = secret(msg::new_password(), window, cx);
        let password_repeat = secret(msg::repeat_new_password(), window, cx);
        let subscriptions = vec![
            cx.subscribe_in(&address, window, Self::on_address),
            cx.subscribe_in(&command, window, Self::on_command),
            cx.subscribe_in(&launch_options, window, Self::on_launch_options),
            cx.subscribe_in(&download_limit, window, Self::on_download_limit),
            cx.subscribe_in(&login_name, window, Self::on_login_field),
            cx.subscribe_in(&login_password, window, Self::on_login_field),
            cx.subscribe_in(&login_repeat, window, Self::on_login_field),
            cx.subscribe_in(&password_current, window, Self::on_password_field),
            cx.subscribe_in(&password_new, window, Self::on_password_field),
            cx.subscribe_in(&password_repeat, window, Self::on_password_field),
            cx.observe_window_appearance(window, |this, window, cx| {
                this.system_dark = palette::is_dark(window.appearance());
                this.palette().apply(cx);
                cx.notify();
            }),
        ];
        let note = note.or_else(|| kit.servers_error.as_ref().map(msg::server_list_unreadable));
        let settings_version = settings.game_version.clone();
        let mut launcher = Launcher {
            settings,
            settings_path,
            note,
            kit,
            catalog,
            home,
            page: Page::Home,
            address,
            command,
            launch_options,
            download_limit,
            login_form: LoginForm::default(),
            login_name,
            login_password,
            login_repeat,
            password_form: PasswordForm::default(),
            password_current,
            password_new,
            password_repeat,
            logins_path,
            protons: paths::installed_protons(),
            data,
            folder_status: FolderStatus::saved(settings_version),
            working: None,
            downloading: None,
            speed,
            status_timer: None,
            restore_note: None,
            import_note: None,
            game_running: Arc::default(),
            dev_note: None,
            pictures: Pictures::default(),
            new_launcher: None,
            launcher_coming: None,
            checking_updates: false,
            updates_note: None,
            blur: None,
            slideshow: Slideshow::new(SLIDE_INTERVAL, Instant::now()),
            banner_hovered: false,
            dropdown: None,
            system_dark: palette::is_dark(window.appearance()),
            _subscriptions: subscriptions,
            _slides: Self::run_slides(cx),
        };
        launcher.check_all(cx);
        launcher.fetch_news(cx);
        launcher.fetch_events(cx);
        launcher.check_launcher(cx);
        launcher.settle_game(cx);
        launcher.check_login(cx);
        launcher.make_blur(cx);
        launcher
    }

    /// Blurs the Home art for the frosted panels, off the window's thread.
    fn make_blur(&self, cx: &mut Context<Self>) {
        let Some(art) = self.kit.home_art.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let blur = cx
                .background_executor()
                .spawn(async move { frost::blurred(art.bytes(), (WIDTH as u32, HEIGHT as u32)) })
                .await;
            this.update(cx, |this, cx| {
                this.blur = blur;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Moves the news banner on when the slideshow says so, for as long as the window lives.
    fn run_slides(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(wait) = this.update(cx, |this, _| this.slideshow.wait(Instant::now()))
                else {
                    return;
                };
                cx.background_executor()
                    .timer(wait.max(Duration::from_millis(50)))
                    .await;
                let moved = this.update(cx, |this, cx| {
                    let now = Instant::now();
                    let quiet = this.page == Page::Home
                        && this.home.menu().is_none()
                        && !this.home.is_reading();
                    if this.slideshow.is_due(now) {
                        if quiet && this.home.banners().len() > 1 {
                            this.home.next_banner();
                            cx.notify();
                        }
                        this.slideshow.changed(now);
                    }
                });
                if moved.is_err() {
                    return;
                }
            }
        })
    }

    /// The words for `text` in the player's language.
    pub(crate) fn t(&self, text: &Text) -> SharedString {
        self.catalog.format(text).into()
    }

    pub(crate) fn palette(&self) -> Palette {
        Palette::of(self.settings.theme, self.system_dark)
    }

    /// The dark palette is in use.
    pub(crate) fn is_dark(&self) -> bool {
        self.settings.theme.is_dark(self.system_dark)
    }

    fn save(&mut self) {
        self.settings.server = self.home.selected().map(|s| s.address.to_string());
        self.settings.custom_servers = self.home.custom_servers();
        let Some(path) = &self.settings_path else {
            return;
        };
        if let Err(e) = self.settings.save(path) {
            log::error!("{e}");
            self.note = Some(msg::settings_not_saved(e.to_string()));
        }
    }

    // Servers.

    fn check_all(&mut self, cx: &mut Context<Self>) {
        let addresses = self
            .home
            .servers()
            .servers()
            .iter()
            .map(|s| s.address.clone())
            .collect();
        self.check(addresses, cx);
    }

    fn check(&mut self, addresses: Vec<Address>, cx: &mut Context<Self>) {
        for address in addresses {
            cx.spawn(async move |this, cx| {
                let probed = address.clone();
                let status = cx
                    .background_executor()
                    .spawn(async move { status::probe(&probed, PROBE_TIMEOUT) })
                    .await;
                this.update(cx, |this, cx| {
                    if this.home.status(&address) != status {
                        this.home.set_status(&address, status);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    pub(crate) fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.home.toggle_menu(menu);
        if self.home.menu() == Some(Menu::Servers) {
            self.check_all(cx);
        }
        cx.notify();
    }

    pub(crate) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.home.menu().is_some() {
            self.home.close_menu();
            cx.notify();
        }
    }

    /// Chooses another server; a password typed for the last one is emptied.
    pub(crate) fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.home.pick(index).is_some() {
            self.forget_password(window, cx);
            self.chose(cx);
        }
        cx.notify();
    }

    /// Asks on the row of the player's server at `index` whether to remove it.
    pub(crate) fn ask_remove(&mut self, index: usize, cx: &mut Context<Self>) {
        self.home.ask_remove(index);
        cx.notify();
    }

    pub(crate) fn cancel_remove(&mut self, cx: &mut Context<Self>) {
        self.home.cancel_remove();
        cx.notify();
    }

    /// Removes the server asked about. The list is saved without it, and its logins are
    /// forgotten here and logged out on the server. If another server becomes the chosen one,
    /// it is taken up as a pick would be.
    pub(crate) fn remove_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(removed) = self.home.remove_asked() else {
            return;
        };
        self.save_logins();
        for login in removed.logins {
            self.end_on_server(removed.address.clone(), login, cx);
        }
        if removed.chosen.is_some() {
            self.forget_password(window, cx);
            self.chose(cx);
        } else {
            self.save();
        }
        cx.notify();
    }

    /// Adds the typed address: at once with the game's own login, or once the server shows it
    /// supports the Bugfield login ("Use Bugfield Login System" ticked; Home::add_checked).
    pub(crate) fn add_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.home.servers().servers().len();
        match self.home.add_server() {
            AddServer::Done(chosen) => self.added(before, chosen, window, cx),
            AddServer::Check(address) => {
                cx.spawn_in(window, async move |this, cx| {
                    let asked = address.clone();
                    let found = cx
                        .background_executor()
                        .spawn(async move {
                            ServerLogin::find(&asked, ACCOUNT_TIMEOUT).map_err(|e| e.text())
                        })
                        .await;
                    this.update_in(cx, |this, window, cx| {
                        let before = this.home.servers().servers().len();
                        let chosen = this.home.add_checked(&address, found);
                        this.added(before, chosen, window, cx);
                    })
                    .ok();
                })
                .detach();
            }
        }
        cx.notify();
    }

    /// Follows up an address added (or refused): the field is emptied once the address went
    /// in, a new server is checked, and a new choice is taken up.
    fn added(
        &mut self,
        before: usize,
        chosen: Option<Address>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.home.address_text().is_empty() {
            self.address
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
        if let Some(address) = chosen {
            if self.home.servers().servers().len() > before {
                self.check(vec![address], cx);
            }
            self.chose(cx);
        }
        cx.notify();
    }

    pub(crate) fn toggle_bugfield_login(&mut self, cx: &mut Context<Self>) {
        let on = !self.home.use_bugfield_login();
        self.home.set_use_bugfield_login(on);
        cx.notify();
    }

    /// A new server was chosen: save it, fetch its notices and event banners, and ask about its
    /// content and whether its login still holds.
    fn chose(&mut self, cx: &mut Context<Self>) {
        self.updates_note = None;
        self.save();
        self.fetch_news(cx);
        self.fetch_events(cx);
        self.check_launcher(cx);
        self.check_content(cx);
        self.check_login(cx);
    }

    // The game's content.

    /// Settles the game folder at start. With no folder chosen, the game Steam installed is
    /// looked for ([`Self::find_steam_game`]), unless an install waits to go on. Settings saved before builds were kept name a
    /// folder but no build, so that folder is read once and its build kept (as choosing it
    /// does); then the content is compared. At any other time, the folder is read only when
    /// another one is chosen.
    fn settle_game(&mut self, cx: &mut Context<Self>) {
        let put_off = self.settings.paused_install().is_some();
        if put_off {
            self.home.set_install_paused();
        }
        if self.settings.game_folder.is_none() {
            if !put_off {
                self.find_steam_game(cx);
            }
            return;
        }
        let (Some(folder), None) = (
            self.settings.game_folder.clone(),
            &self.settings.game_version,
        ) else {
            self.check_content(cx);
            return;
        };
        self.folder_status = FolderStatus::Checking;
        cx.spawn(async move |this, cx| {
            let examined = folder.clone();
            let status =
                cx.background_executor()
                    .spawn(async move {
                        FolderStatus::from_check(launch::examine_folder(Some(&examined)))
                    })
                    .await;
            this.update(cx, |this, cx| {
                // A folder chosen meanwhile has its own check.
                if this.settings.game_folder.as_ref() != Some(&folder) {
                    return;
                }
                if let FolderStatus::Found(found) = &status {
                    this.settings.set_game(folder, found.clone());
                    this.save();
                    this.check_content(cx);
                }
                this.folder_status = status;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// At start, with no game folder chosen: the game Steam installed, when there is one and it
    /// reads as a game the launcher can set up, becomes the game folder (as choosing it would).
    /// Nothing changes when there is none; a folder chosen meanwhile wins.
    fn find_steam_game(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    let folder = paths::installed_steam_game()?;
                    let game = launch::examine_folder(Some(&folder))
                        .map_err(|e| log::info!("Steam's game at {}: {e}", folder.display()))
                        .ok()?;
                    Some((folder, game))
                })
                .await;
            let Some((folder, game)) = found else {
                return;
            };
            this.update(cx, |this, cx| {
                if this.settings.game_folder.is_some() {
                    return;
                }
                log::info!("game folder from Steam: {}", folder.display());
                this.settings.set_game(folder, game.clone());
                this.home.set_has_game_folder(true);
                this.save();
                this.folder_status = FolderStatus::FoundInSteam(game);
                this.check_content(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks the chosen server what content it serves, as the game asks, and compares it with
    /// the game's. Nothing to compare without a game folder and the build read in it.
    fn check_content(&mut self, cx: &mut Context<Self>) {
        self.check_patched(cx);
        self.check_readiness(cx);
    }

    fn check_readiness(&mut self, cx: &mut Context<Self>) {
        let (Some(address), Some(folder), Some(build)) = (
            self.home.selected().map(|s| s.address.clone()),
            self.settings.game_folder.clone(),
            self.settings.game_version.clone(),
        ) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let asked = address.clone();
            let readiness = cx
                .background_executor()
                .spawn(async move {
                    match Served::ask(&asked, &build, PROBE_TIMEOUT) {
                        Ok(served) => update::readiness(&folder, &served),
                        Err(_) => Readiness::Unknown,
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                this.home.set_readiness(&address, readiness);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Downloads the content the chosen server serves and the game files that are missing, off
    /// the window's thread; the button and the line above it follow its progress. Not while a
    /// game this launcher started runs: it reads those files.
    fn update_content(&mut self, cx: &mut Context<Self>) {
        if self.game_running.load(Ordering::SeqCst) {
            self.home.set_message(Some(msg::update_close_game_first()));
            cx.notify();
            return;
        }
        let (Some(folder), Some(build)) = (
            self.settings.game_folder.clone(),
            self.settings.game_version.clone(),
        ) else {
            return;
        };
        let Some(address) = self.home.begin_update() else {
            return;
        };
        let progress = Arc::new(Progress::limited(self.speed.clone()));
        self.follow(progress.clone(), cx);
        let job = cx.background_executor().spawn(async move {
            let served = Served::ask(&address, &build, ACCOUNT_TIMEOUT)
                .map_err(|e| UpdateError::Unreachable(e.to_string()))?;
            let free = free_space(&folder).map_err(|e| UpdateError::Game(e.to_string()))?;
            let version = Some(build.as_str());
            install::update(&folder, version, &served, free, &progress, ACCOUNT_TIMEOUT)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            this.update(cx, |this, cx| {
                this.downloading = None;
                this.home
                    .update_finished(result.map_err(|e: InstallError| e.update_text()));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Keeps `progress` as the download under way; the button and the line above it follow its
    /// bytes until it ends.
    fn follow(&mut self, progress: Arc<Progress>, cx: &mut Context<Self>) {
        self.downloading = Some(progress);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut meter = Meter::default();
            loop {
                cx.background_executor().timer(PROGRESS_EVERY).await;
                let going = this.update(cx, |this, cx| {
                    let Some(progress) = &this.downloading else {
                        return false;
                    };
                    let (done, total) = progress.bytes();
                    let pulse = meter.read(progress.arrived(), Instant::now());
                    this.home.set_pulse(pulse);
                    this.home.install_progress(done, total);
                    this.home.update_progress(done, total);
                    this.home.repair_progress(progress.checking(), done, total);
                    cx.notify();
                    true
                });
                if !going.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    // Installing the game, and setting it up.

    /// Installs the game from the chosen server: goes on in the folder of a paused install, else
    /// asks for one.
    fn install_game(&mut self, cx: &mut Context<Self>) {
        if let Some(folder) = self.settings.paused_install().map(Path::to_owned) {
            self.install_into(folder, cx);
            return;
        }
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.t(&msg::install_folder_prompt())),
        });
        cx.spawn(async move |this, cx| {
            let place = match chosen.await {
                Ok(Ok(Some(paths))) => match paths.first() {
                    Some(folder) => place_for(folder).map_err(|e| InstallError::from(e).text()),
                    None => return,
                },
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(e)) => Err(msg::folder_picker_failed(e.to_string())),
            };
            this.update(cx, |this, cx| match place {
                Ok(place) => this.install_into(place, cx),
                Err(why) => {
                    this.home.set_message(Some(why));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Installs the game into the empty folder chosen in Settings, or goes on with the install
    /// put off; Home shows how far it is. A game in use stays so until the new one is whole.
    pub(crate) fn install_apart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = match (&self.folder_status, &self.settings.install_folder) {
            (FolderStatus::Free(folder), _) | (_, Some(folder)) => folder.clone(),
            _ => return,
        };
        self.show(Page::Home, window, cx);
        match place_for(&folder) {
            Ok(place) => self.install_into(place, cx),
            Err(e) => self.home.set_message(Some(InstallError::from(e).text())),
        }
    }

    /// Installs the game into `folder`, off the window's thread. Whole, it becomes the game
    /// folder and is set up for the chosen server at once; stopped part way, the folder is kept to
    /// go on with.
    fn install_into(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let Some(address) = self.home.begin_install() else {
            cx.notify();
            return;
        };
        if matches!(self.folder_status, FolderStatus::Free(_)) {
            self.folder_status = FolderStatus::saved(self.settings.game_version.clone());
        }
        self.settings.install_folder = Some(folder.clone());
        self.save();
        let progress = Arc::new(Progress::limited(self.speed.clone()));
        self.follow(progress.clone(), cx);
        let (asked, into) = (address.clone(), folder.clone());
        let job = cx.background_executor().spawn(async move {
            let served = Served::ask(&asked, "", ACCOUNT_TIMEOUT)
                .map_err(|e| UpdateError::Unreachable(e.to_string()))?;
            let source = Source::fetch(&served, ACCOUNT_TIMEOUT)?;
            let free = free_space(&into).map_err(|e| UpdateError::Game(e.to_string()))?;
            install::install(&into, &source, free, &progress, ACCOUNT_TIMEOUT)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let examined = folder.clone();
            let found = match &result {
                Ok(()) => Some(
                    cx.background_executor()
                        .spawn(async move { launch::examine_folder(Some(&examined)) })
                        .await,
                ),
                Err(_) => None,
            };
            this.update(cx, |this, cx| {
                this.downloading = None;
                if let Err(InstallError::NotOffered(why)) = &result {
                    log::info!("{address} does not offer the game: {why}");
                    this.home.set_not_offered(&address);
                }
                let ended = match (result, found) {
                    (Ok(()), Some(Ok(game))) => {
                        this.settings.set_game(folder, game.clone());
                        this.folder_status = FolderStatus::Found(game);
                        Ok(())
                    }
                    (Ok(()), Some(Err(e))) => Err(e.text()),
                    (Ok(()), None) => Ok(()),
                    (Err(e), _) => Err(e.text()),
                };
                let left = this.settings.paused_install().is_some();
                if !left {
                    this.settings.install_folder = None;
                }
                let installed = ended.is_ok();
                this.home.install_finished(ended, left);
                this.save();
                if installed {
                    // A new game asks for the official server.
                    if let Some(chosen) = this.home.selected().map(|s| s.address.clone()) {
                        this.home.set_patched(&chosen, false);
                    }
                    this.patch_game(cx);
                    this.check_readiness(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Mends the game from the chosen server and sets it up for that server again, off the
    /// window's thread. Not while a game this launcher started runs, nor another game option.
    pub(crate) fn repair_game(&mut self, cx: &mut Context<Self>) {
        self.home.close_menu();
        cx.notify();
        if self.working.is_some() {
            return;
        }
        if self.game_running.load(Ordering::SeqCst) {
            self.home.set_message(Some(msg::update_close_game_first()));
            return;
        }
        let Some(address) = self.home.begin_repair() else {
            return;
        };
        let Some(folder) = self.settings.game_folder.clone() else {
            return;
        };
        let version = self.settings.game_version.clone();
        let login = self.login_program();
        let progress = Arc::new(Progress::limited(self.speed.clone()));
        self.follow(progress.clone(), cx);
        let job = cx.background_executor().spawn(async move {
            let mend = || {
                let build = version.as_deref().unwrap_or_default();
                let served = Served::ask(&address, build, ACCOUNT_TIMEOUT)
                    .map_err(|e| UpdateError::Unreachable(e.to_string()))?;
                let source = Source::fetch(&served, ACCOUNT_TIMEOUT)?;
                let free = free_space(&folder).map_err(|e| UpdateError::Game(e.to_string()))?;
                let version = version.as_deref();
                install::repair(&folder, version, &source, free, &progress, ACCOUNT_TIMEOUT)
            };
            let replaced = mend().map_err(|e: InstallError| e.repair_text())?;
            launch::set_up(
                Some(&folder),
                version.as_deref(),
                &address,
                login?.as_deref(),
                ACCOUNT_TIMEOUT,
            )?;
            Ok(replaced)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            this.update(cx, |this, cx| {
                this.downloading = None;
                this.home.repair_finished(result);
                this.check_content(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The SDK login program to put in the game for the chosen server: the kit's for the Bugfield
    /// login, none where the game logs in itself.
    fn login_program(&self) -> Result<Option<Arc<[u8]>>, Text> {
        match (self.home.takes_accounts(), &self.kit.sdk_login) {
            (false, _) => Ok(None),
            (true, Some(program)) => Ok(Some(program.clone())),
            (true, None) => Err(msg::error_no_sdk_login()),
        }
    }

    /// Reads whether the game asks for the chosen server, off the window's thread. A folder that
    /// does not read is left to Start, which says why.
    fn check_patched(&mut self, cx: &mut Context<Self>) {
        let (Some(address), Some(folder)) = (
            self.home.selected().map(|s| s.address.clone()),
            self.settings.game_folder.clone(),
        ) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let asked = address.clone();
            let patched = cx
                .background_executor()
                .spawn(async move { launch::is_set_up_for(Some(&folder), &asked) })
                .await;
            this.update(cx, |this, cx| match patched {
                Ok(patched) => {
                    this.home.set_patched(&address, patched);
                    cx.notify();
                }
                Err(e) => log::info!("reading which server the game asks for: {e}"),
            })
            .ok();
        })
        .detach();
    }

    /// Sets the game up for the chosen server. Not while a game this launcher started runs: it
    /// reads those files.
    fn patch_game(&mut self, cx: &mut Context<Self>) {
        if self.game_running.load(Ordering::SeqCst) {
            self.home.set_message(Some(msg::update_close_game_first()));
            cx.notify();
            return;
        }
        let Some(address) = self.home.begin_patch() else {
            return;
        };
        let folder = self.settings.game_folder.clone();
        let version = self.settings.game_version.clone();
        let login = self.login_program();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    launch::set_up(
                        folder.as_deref(),
                        version.as_deref(),
                        &address,
                        login?.as_deref(),
                        ACCOUNT_TIMEOUT,
                    )
                })
                .await;
            this.update(cx, |this, cx| {
                this.home.patch_finished(result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks the install, repair or update under way to stop; what came is kept.
    fn pause_download(&mut self) {
        if let Some(progress) = &self.downloading {
            progress.stop();
        }
    }

    fn on_address(
        &mut self,
        state: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let text = state.read(cx).value();
                self.home.set_address_text(&text);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => self.add_server(window, cx),
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    // Notices.

    fn fetch_news(&mut self, cx: &mut Context<Self>) {
        let Some(address) = self.home.selected().map(|s| s.address.clone()) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let asked = address.clone();
            let notices = cx
                .background_executor()
                .spawn(async move {
                    news::fetch_shown(&asked, unix_now(), NEWS_TIMEOUT).map_err(|e| e.to_string())
                })
                .await;
            this.update(cx, |this, cx| {
                this.home.set_news(&address, notices);
                this.slideshow.changed(Instant::now());
                this.fetch_pictures(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The game's event banners for the chosen server: its logged-in player's, else the ones
    /// anyone sees (events::fetch_events).
    fn fetch_events(&mut self, cx: &mut Context<Self>) {
        let Some(address) = self.home.selected().map(|s| s.address.clone()) else {
            return;
        };
        let (login, ca) = (self.home.login().cloned(), self.server_ca());
        cx.spawn(async move |this, cx| {
            let asked = address.clone();
            let events = cx
                .background_executor()
                .spawn(async move {
                    let ca = ca.and_then(|path| std::fs::read(path).ok());
                    events::fetch_events(&asked, login.as_ref(), ca.as_deref(), NEWS_TIMEOUT)
                })
                .await;
            this.update(cx, |this, cx| match events {
                Ok(events) => {
                    this.home.set_events(&address, events);
                    this.fetch_pictures(cx);
                    cx.notify();
                }
                Err(e) => log::info!("event banners of {address}: {e}"),
            })
            .ok();
        })
        .detach();
    }

    /// Asks the chosen server's update host for a newer launcher, until one is found. A host
    /// that cannot say is passed over: nothing shows.
    fn check_launcher(&mut self, cx: &mut Context<Self>) {
        if self.new_launcher.is_some() {
            return;
        }
        let Some(address) = self.home.selected().map(|s| s.address.clone()) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let asked = address.clone();
            let found = cx
                .background_executor()
                .spawn(async move {
                    launcher_update::check(
                        &asked,
                        env!("CARGO_PKG_VERSION"),
                        Platform::current(),
                        RELEASE_KEY,
                        NEWS_TIMEOUT,
                    )
                })
                .await;
            this.update(cx, |this, cx| match found {
                Ok(Some(new)) if this.new_launcher.is_none() => {
                    log::info!("launcher {} is out: {}", new.version, new.url);
                    this.new_launcher = Some(new);
                    cx.notify();
                }
                Ok(_) => {}
                Err(e) => log::info!("launcher update on {address}: {e}"),
            })
            .ok();
        })
        .detach();
    }

    /// "Check for updates": asks the chosen server for a newer launcher and for the content it
    /// serves, and says what came of it. The game is left out while work is under way in its
    /// files.
    pub(crate) fn check_updates(&mut self, cx: &mut Context<Self>) {
        if self.checking_updates {
            return;
        }
        let Some(address) = self.home.selected().map(|s| s.address.clone()) else {
            self.updates_note = Some(msg::start_choose_server());
            cx.notify();
            return;
        };
        let game = (self.settings.game_folder.clone())
            .zip(self.settings.game_version.clone())
            .filter(|_| !self.home.is_busy());
        self.checking_updates = true;
        self.updates_note = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let asked = address.clone();
            let (launcher, game) = cx
                .background_executor()
                .spawn(async move {
                    let launcher = launcher_update::check(
                        &asked,
                        env!("CARGO_PKG_VERSION"),
                        Platform::current(),
                        RELEASE_KEY,
                        NEWS_TIMEOUT,
                    );
                    let game = match game {
                        None => GameCheck::NotAsked,
                        Some((folder, build)) => {
                            match Served::ask(&asked, &build, ACCOUNT_TIMEOUT) {
                                Ok(served) => {
                                    GameCheck::Answered(update::readiness(&folder, &served))
                                }
                                Err(_) => GameCheck::NoAnswer,
                            }
                        }
                    };
                    (launcher, game)
                })
                .await;
            this.update(cx, |this, cx| {
                this.checking_updates = false;
                // Another server chosen meanwhile was asked for itself.
                if this.home.selected().is_some_and(|s| s.address == address) {
                    this.updates_note = updates::result(&launcher, &game);
                    if let Ok(Some(new)) = launcher {
                        this.new_launcher = Some(new);
                    }
                    if let GameCheck::Answered(readiness) = game {
                        this.home.set_readiness(&address, readiness);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Replaces this launcher with the newer one and opens that. One that was not installed from a
    /// release (self_update::Installed) opens the download in the browser instead.
    pub(crate) fn update_launcher(&mut self, cx: &mut Context<Self>) {
        let Some(new) = self.new_launcher.clone() else {
            return;
        };
        if self.launcher_coming.is_some() {
            return;
        }
        let Some((installed, data)) = Installed::here().zip(self.data.clone()) else {
            cx.open_url(&new.url);
            return;
        };
        // The game's login program is one of the launcher's files.
        if self.game_running.load(Ordering::SeqCst) || self.home.is_busy() || self.working.is_some()
        {
            self.say_of_launcher(msg::new_launcher_wait(), cx);
            return;
        }
        let progress = Arc::new(Progress::limited(self.speed.clone()));
        self.launcher_coming = Some(progress.clone());
        self.follow_launcher(cx);
        let job = cx.background_executor().spawn(async move {
            let bytes = self_update::download(&new, &progress, ACCOUNT_TIMEOUT)?;
            self_update::put(&installed, &bytes, &data)
        });
        cx.spawn(async move |this, cx| {
            let next = job.await.map_err(|e| e.text()).and_then(|next| {
                (next.start()).map_err(|e| {
                    msg::error_spawn(next.program.display().to_string(), e.to_string())
                })
            });
            this.update(cx, |this, cx| {
                this.launcher_coming = None;
                match next {
                    Ok(()) => cx.quit(),
                    Err(why) => {
                        let why = this.t(&why).to_string();
                        this.say_of_launcher(msg::new_launcher_failed(why), cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// A line about the launcher's own update, where its two buttons are: Home and the About card.
    fn say_of_launcher(&mut self, text: Text, cx: &mut Context<Self>) {
        self.updates_note = Some(text.clone());
        self.home.set_message(Some(text));
        cx.notify();
    }

    /// Draws the newer launcher's progress while it comes.
    fn follow_launcher(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PROGRESS_EVERY).await;
                let coming = this.update(cx, |this, cx| {
                    cx.notify();
                    this.launcher_coming.is_some()
                });
                if !coming.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// "Updating launcher: 40%", while the newer one comes.
    pub(crate) fn launcher_coming_text(&self) -> Option<Text> {
        let (done, total) = self.launcher_coming.as_ref()?.bytes();
        Some(msg::new_launcher_coming(
            (done * 100 / total.max(1)).to_string(),
        ))
    }

    /// The banners' pictures: the ones shown now are wanted, then downloaded.
    fn fetch_pictures(&mut self, cx: &mut Context<Self>) {
        let urls: Vec<String> = self
            .home
            .banners()
            .iter()
            .filter_map(|s| s.picture().map(str::to_owned))
            .collect();
        self.pictures
            .want(urls.iter().map(String::as_str), Instant::now());
        self.download_pictures(cx);
    }

    /// Starts the downloads that are due, as many as may run at once.
    fn download_pictures(&mut self, cx: &mut Context<Self>) {
        while let Some(url) = self.pictures.next_download(Instant::now()) {
            cx.spawn(async move |this, cx| {
                let wanted = url.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move { load_picture(&wanted) })
                    .await;
                if let Err(e) = &result {
                    log::info!("{url}: {e}");
                }
                this.update(cx, |this, cx| {
                    let done = this.pictures.finished(&url, result, Instant::now());
                    for picture in done.dropped {
                        cx.drop_image(picture, None);
                    }
                    if let Some(wait) = done.retry_in {
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(wait).await;
                            this.update(cx, |this, cx| this.download_pictures(cx)).ok();
                        })
                        .detach();
                    }
                    this.download_pictures(cx);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    /// A banner picture on its first try: the banner shimmers meanwhile.
    pub(crate) fn picture_pending(&self, url: &str) -> bool {
        self.pictures.first_try(url)
    }

    pub(crate) fn show_banner(&mut self, index: usize, cx: &mut Context<Self>) {
        self.home.show_banner(index);
        self.slideshow.changed(Instant::now());
        cx.notify();
    }

    /// The banner's arrows: steps one banner forward or back.
    pub(crate) fn step_banner(&mut self, forward: bool, cx: &mut Context<Self>) {
        if forward {
            self.home.next_banner();
        } else {
            self.home.previous_banner();
        }
        self.slideshow.changed(Instant::now());
        cx.notify();
    }

    /// The banner holds still while the pointer is on it, and shows its arrows.
    pub(crate) fn hover_banner(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.slideshow.set_paused(hovered, Instant::now());
        if self.banner_hovered != hovered {
            self.banner_hovered = hovered;
            cx.notify();
        }
    }

    pub(crate) fn open_notice(&mut self, index: usize, cx: &mut Context<Self>) {
        self.home.open_notice(index);
        cx.notify();
    }

    /// Opens the carousel's shown banner: its notice or its event.
    pub(crate) fn open_banner(&mut self, cx: &mut Context<Self>) {
        self.home.open_banner();
        cx.notify();
    }

    pub(crate) fn close_notice(&mut self, cx: &mut Context<Self>) {
        self.home.close_notice();
        cx.notify();
    }

    // Starting the game.

    pub(crate) fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.home.start_action() {
            StartAction::ChooseGameFolder => self.show(Page::Settings, window, cx),
            StartAction::LogIn => self.show(Page::Login, window, cx),
            StartAction::Install(_) => self.install_game(cx),
            StartAction::Patch(_) => self.patch_game(cx),
            StartAction::Update(_) => self.update_content(cx),
            StartAction::PauseInstall | StartAction::StopRepair | StartAction::PauseUpdate => {
                self.pause_download();
            }
            StartAction::Nothing => {}
            StartAction::Start(_) => {
                let Some((address, login)) = self.home.begin_start() else {
                    return;
                };
                let folder = self.settings.game_folder.clone();
                let version = self.settings.game_version.clone();
                // What runs the game and how. If it is found wanting, nothing in the game changes.
                let how =
                    launch::resolve(Platform::current(), &self.settings.runner, &self.protons)
                        .and_then(|runner| {
                            let options = LaunchOptions::parse(&self.settings.launch_options)
                                .map_err(LaunchError::from)?;
                            Ok((runner, options))
                        })
                        .map_err(|e| e.text())
                        .and_then(|how| match (&login, &self.kit.sdk_login) {
                            // The Bugfield login needs the kit's SDK login program.
                            (Some(_), None) => Err(msg::error_no_sdk_login()),
                            _ => Ok(how),
                        });
                // With a launcher login: the Bugfield login (Home::begin_start gives one only
                // for a server added with it).
                let sdk_login = self.kit.sdk_login.clone();
                let ca = self.server_ca();
                let data = self.data.clone();
                let after = self.settings.after_start;
                let running = self.game_running.clone();
                cx.notify();
                cx.spawn_in(window, async move |this, cx| {
                    let target = folder.clone();
                    let ready = match &how {
                        Err(text) => Err(NotReady::Failed(text.clone())),
                        Ok(_) => {
                            let address = address.clone();
                            cx.background_executor()
                                .spawn(async move {
                                    let play = match (&login, sdk_login.as_deref()) {
                                        (Some(login), Some(sdk_login)) => {
                                            Play::Bugfield { login, sdk_login }
                                        }
                                        _ => Play::Game,
                                    };
                                    launch::get_ready(
                                        target.as_deref(),
                                        version.as_deref(),
                                        &address,
                                        play,
                                        ca.as_deref(),
                                        ACCOUNT_TIMEOUT,
                                    )
                                })
                                .await
                        }
                    };
                    // The launcher's login session (none where the game logs in itself), once
                    // the game is ready.
                    let session = this
                        .update(cx, |this, cx| {
                            cx.notify();
                            match ready {
                                Ok(session) => {
                                    this.home.prepared(Ok(()));
                                    Some(session)
                                }
                                Err(NotReady::LoggedOut) => {
                                    this.home.login_refused(&address);
                                    this.save_logins();
                                    None
                                }
                                Err(NotReady::Failed(text)) => {
                                    this.home.prepared(Err(text));
                                    None
                                }
                            }
                        })
                        .ok()
                        .flatten();
                    let (Some(session), Some(folder), Ok((runner, options))) =
                        (session, folder, how)
                    else {
                        return;
                    };
                    let started = launch::game_command(
                        &folder,
                        &runner,
                        data.as_deref(),
                        &options,
                        session.as_ref(),
                    )
                    .and_then(|command| launch::spawn(&command))
                    .map(|mut child| {
                        // Reap the game when it ends, if the launcher is still open.
                        running.store(true, Ordering::SeqCst);
                        std::thread::spawn(move || {
                            let _ = child.wait();
                            running.store(false, Ordering::SeqCst);
                        });
                    })
                    .map_err(|e| e.text());
                    let ok = started.is_ok();
                    this.update_in(cx, |this, window, cx| {
                        this.home.started(started);
                        cx.notify();
                        if ok {
                            match after {
                                AfterStart::Close => cx.quit(),
                                AfterStart::Minimise => window.minimize_window(),
                                AfterStart::KeepOpen => {}
                            }
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }
    }

    // Logging in.

    /// Dev Mode's local certificate, if one is trusted now (the account model uses it only for
    /// a server on this PC or a private network).
    fn server_ca(&self) -> Option<PathBuf> {
        self.settings.trusted_ca().map(Path::to_owned)
    }

    fn save_logins(&mut self) {
        let Some(path) = &self.logins_path else {
            return;
        };
        if let Err(e) = self.home.logins().save(path) {
            log::error!("{}: {e}", path.display());
            self.home
                .set_message(Some(msg::account_not_saved(e.to_string())));
        }
    }

    /// Asks the chosen server whether its current account's login still holds. One it no
    /// longer knows is forgotten, and the account that becomes current is asked about in
    /// turn; a server that does not answer changes nothing.
    fn check_login(&mut self, cx: &mut Context<Self>) {
        let (Some(server), Some(login)) = (
            self.home.selected().map(|s| s.address.clone()),
            self.home.login().cloned(),
        ) else {
            return;
        };
        let ca = self.server_ca();
        cx.spawn(async move |this, cx| {
            let (asked, holder) = (server.clone(), login.clone());
            let checked = cx
                .background_executor()
                .spawn(async move {
                    let ca = ca.and_then(|path| std::fs::read(path).ok());
                    Service::find(&asked, ca.as_deref(), ACCOUNT_TIMEOUT)
                        .and_then(|service| service.check(&holder))
                })
                .await;
            this.update(cx, |this, cx| match checked {
                Err(e) if e.logged_out() => {
                    if this.home.login_gone(&server, &login.device) {
                        this.save_logins();
                        this.check_login(cx);
                        this.fetch_events(cx);
                        cx.notify();
                    }
                }
                Err(e) => log::info!("checking the login on {server}: {e}"),
                Ok(()) => {}
            })
            .ok();
        })
        .detach();
    }

    /// Logs in (or creates the account) on the chosen server with the fields as typed. A login
    /// that works is kept for the server it was for, and the password field emptied; Home shows
    /// again only if the player is still on that server's login page.
    pub(crate) fn submit_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = self.home.selected().map(|s| s.address.clone()) else {
            return;
        };
        let name = self.login_name.read(cx).value().to_string();
        let password = self.login_password.read(cx).value().to_string();
        let repeat = self.login_repeat.read(cx).value().to_string();
        if !self.login_form.submit(&server, &name, &password, &repeat) {
            cx.notify();
            return;
        }
        let (mode, ca) = (self.login_form.mode(), self.server_ca());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let asked = server.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let ca = ca
                        .map(std::fs::read)
                        .transpose()
                        .map_err(|e| AccountError::Certificate(e.to_string()))?;
                    let service = Service::find(&asked, ca.as_deref(), ACCOUNT_TIMEOUT)?;
                    match mode {
                        Mode::LogIn => service.login(&name, &password),
                        Mode::Register => service.register(&name, &password),
                    }
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                let showing = (this.page == Page::Login)
                    .then(|| this.home.selected().map(|s| s.address.clone()))
                    .flatten();
                let next = this.login_form.answered(showing.as_ref(), &result);
                if let Ok(login) = result {
                    if let Some(replaced) = this.home.logged_in(&server, login) {
                        this.end_on_server(server.clone(), replaced, cx);
                    }
                    this.save_logins();
                    this.fetch_events(cx);
                }
                // Only the form that asked is left, and leaving it empties its password; a
                // form shown since (another server's) keeps what is typed in it.
                if next == Answered::GoHome {
                    this.show(Page::Home, window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Changes the password of the chosen server's current account with the page's fields.
    ///
    /// The new login takes the old one's place for that account wherever the player is when
    /// the answer comes. If the account was logged out meanwhile, the new login is logged out
    /// on the server too. Home shows again only if the page still shows that account. A login
    /// the server no longer knows is forgotten, and the page gives way to Home, which says so.
    pub(crate) fn submit_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(server), Some(login)) = (
            self.home.selected().map(|s| s.address.clone()),
            self.home.login().cloned(),
        ) else {
            return;
        };
        let whose = Whose {
            server: server.clone(),
            uid: login.uid.clone(),
        };
        let value = |field: &Entity<InputState>| field.read(cx).value().to_string();
        let current = value(&self.password_current);
        let new = value(&self.password_new);
        let repeat = value(&self.password_repeat);
        if !self.password_form.submit(whose, &current, &new, &repeat) {
            cx.notify();
            return;
        }
        let ca = self.server_ca();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let (asked, holder) = (server.clone(), login.clone());
            let result = cx
                .background_executor()
                .spawn(async move {
                    let ca = ca
                        .map(std::fs::read)
                        .transpose()
                        .map_err(|e| AccountError::Certificate(e.to_string()))?;
                    Service::find(&asked, ca.as_deref(), ACCOUNT_TIMEOUT)?
                        .change_password(&holder, &current, &new)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                let showing = this.password_page_for();
                let next = this.password_form.answered(showing.as_ref(), &result);
                match result {
                    Ok(renewed) => {
                        let dropped = this.home.password_changed(&server, &login.device, renewed);
                        if let Some(dropped) = dropped {
                            this.end_on_server(server.clone(), dropped, cx);
                        }
                        this.save_logins();
                    }
                    Err(e) if e.logged_out() => {
                        if this.home.login_gone(&server, &login.device) {
                            this.save_logins();
                            this.check_login(cx);
                            this.fetch_events(cx);
                        }
                        if showing.is_some() {
                            this.show(Page::Home, window, cx);
                        }
                    }
                    Err(_) => {}
                }
                if next == Answered::GoHome {
                    this.show(Page::Home, window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The account the Change password page shows, while it shows.
    fn password_page_for(&self) -> Option<Whose> {
        if self.page != Page::Password {
            return None;
        }
        Some(Whose {
            server: self.home.selected()?.address.clone(),
            uid: self.home.login()?.uid.clone(),
        })
    }

    fn on_password_field(
        &mut self,
        _state: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let InputEvent::PressEnter { .. } = event {
            self.submit_password(window, cx);
        }
    }

    pub(crate) fn switch_login_mode(&mut self, cx: &mut Context<Self>) {
        self.login_form.switch_mode();
        cx.notify();
    }

    /// Logs the current account on the chosen server out: forgotten here at once, and revoked
    /// on the server when it answers. Another account logged in there becomes the current one.
    pub(crate) fn log_out(&mut self, cx: &mut Context<Self>) {
        let Some(server) = self.home.selected().map(|s| s.address.clone()) else {
            return;
        };
        let Some(login) = self.home.log_out() else {
            return;
        };
        self.save_logins();
        self.end_on_server(server, login, cx);
        self.fetch_events(cx);
        cx.notify();
    }

    /// Makes another account logged in on the chosen server the current one.
    pub(crate) fn switch_account(&mut self, uid: &str, cx: &mut Context<Self>) {
        if self.home.switch_account(uid) {
            self.save_logins();
            self.check_login(cx);
            self.fetch_events(cx);
        }
        cx.notify();
    }

    /// Ends a login this launcher no longer keeps on the server, in the background; a server
    /// that does not answer lets it expire on its own.
    fn end_on_server(&self, server: Address, login: Login, cx: &mut Context<Self>) {
        let ca = self.server_ca();
        cx.background_executor()
            .spawn(async move {
                let ca = ca.and_then(|path| std::fs::read(path).ok());
                let revoked = Service::find(&server, ca.as_deref(), ACCOUNT_TIMEOUT)
                    .and_then(|service| service.logout(&login));
                if let Err(e) = revoked {
                    log::info!("logging out on {server}: {e}");
                }
            })
            .detach();
    }

    fn on_login_field(
        &mut self,
        _state: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let InputEvent::PressEnter { .. } = event {
            self.submit_login(window, cx);
        }
    }

    // Game options.

    pub(crate) fn open_game_folder(&mut self, cx: &mut Context<Self>) {
        self.home.close_menu();
        match &self.settings.game_folder {
            Some(folder) => cx.open_with_system(folder),
            None => self.home.set_message(Some(msg::error_no_game_folder())),
        }
        cx.notify();
    }

    /// Checks the game's files and which server they are set up for, above the start button.
    pub(crate) fn check_game(&mut self, cx: &mut Context<Self>) {
        self.home.close_menu();
        let folder = self.settings.game_folder.clone();
        let servers = self.home.servers().clone();
        self.run_job(
            Job::Check,
            |this, text| this.home.set_message(Some(text)),
            move || options::check(folder.as_deref(), &servers),
            cx,
        );
    }

    /// Copies the Steam game's settings into the launcher's Proton prefix (Linux). Not while a
    /// game it started runs: Wine writes the registry back when the game ends. The result
    /// shows under the row.
    pub(crate) fn import_game_settings(&mut self, cx: &mut Context<Self>) {
        if self.game_running.load(Ordering::SeqCst) {
            self.import_note = Some(msg::import_close_game_first());
            cx.notify();
            return;
        }
        let data = self.data.clone();
        self.run_job(
            Job::Import,
            |this, text| this.import_note = Some(text),
            move || {
                game_settings::import_from_steam(data.as_deref(), &paths::default_steam_roots())
            },
            cx,
        );
    }

    /// Puts the original game files back; the result shows on the page that asked.
    pub(crate) fn restore_game(&mut self, cx: &mut Context<Self>) {
        self.home.close_menu();
        let folder = self.settings.game_folder.clone();
        let put: fn(&mut Launcher, Text) = match self.page {
            Page::Home | Page::Login | Page::Password => {
                |this, text| this.home.set_message(Some(text))
            }
            Page::Settings => |this, text| this.restore_note = Some(text),
        };
        self.run_job(
            Job::Restore,
            put,
            move || options::restore(folder.as_deref()),
            cx,
        );
    }

    /// Runs a game option off the window's thread, one at a time: `put` shows what it is
    /// doing where its result will show, then the result.
    fn run_job(
        &mut self,
        job: Job,
        put: fn(&mut Launcher, Text),
        work: impl FnOnce() -> Text + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.working.is_some() {
            return;
        }
        self.working = Some(job);
        put(self, job.text());
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { work() }).await;
            this.update(cx, |this, cx| {
                this.working = None;
                put(this, result);
                if job == Job::Restore {
                    this.check_patched(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Starts the closing timer of a new line above the start button: a result or why a start
    /// failed. A start under way and a game option at work keep their lines.
    pub(crate) fn time_status(&mut self, cx: &mut Context<Self>) {
        let key = self.home.status_key();
        if self.home.status_line().is_none()
            || self.home.is_busy()
            || self.working.is_some()
            || self.status_timer == Some(key)
        {
            return;
        }
        self.status_timer = Some(key);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STATUS_SHOWN).await;
            this.update(cx, |this, cx| {
                this.home.expire_status(key);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The × on the line above the start button.
    pub(crate) fn dismiss_status(&mut self, cx: &mut Context<Self>) {
        self.home.dismiss_status();
        cx.notify();
    }

    // Pages and settings.

    /// Goes to `page`. Leaving the login page or the Change password page empties its
    /// password fields.
    pub(crate) fn show(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.home.close_menu();
        self.home.close_notice();
        self.restore_note = None;
        self.import_note = None;
        self.updates_note = None;
        self.dropdown = None;
        self.login_form.leave();
        self.password_form.leave();
        if page != self.page {
            match self.page {
                Page::Login => self.forget_password(window, cx),
                Page::Password => self.forget_password_change(window, cx),
                Page::Home | Page::Settings => {}
            }
        }
        self.page = page;
        cx.notify();
    }

    /// Empties the login page's password fields.
    fn forget_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for field in [&self.login_password, &self.login_repeat] {
            field.update(cx, |field, cx| field.set_value("", window, cx));
        }
    }

    /// Empties the Change password page's fields.
    fn forget_password_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for field in [
            &self.password_current,
            &self.password_new,
            &self.password_repeat,
        ] {
            field.update(cx, |field, cx| field.set_value("", window, cx));
        }
    }

    pub(crate) fn choose_folder(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.t(&msg::choose_folder_prompt())),
        });
        cx.spawn(async move |this, cx| {
            let folder = match chosen.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(e)) => {
                    this.update(cx, |this, cx| {
                        this.folder_status =
                            FolderStatus::Problem(msg::folder_picker_failed(e.to_string()));
                        cx.notify();
                    })
                    .ok();
                    None
                }
            };
            let Some(folder) = folder else {
                return;
            };
            this.update(cx, |this, cx| {
                this.folder_status = FolderStatus::Checking;
                cx.notify();
            })
            .ok();
            let examined = folder.clone();
            let status = cx
                .background_executor()
                .spawn(async move { FolderStatus::picked(&examined) })
                .await;
            this.update(cx, |this, cx| {
                // A folder that is not a game the launcher can set up leaves the chosen one.
                if let FolderStatus::Found(found) = &status {
                    this.settings.set_game(folder, found.clone());
                    if this.home.forget_install() {
                        this.settings.install_folder = None;
                    }
                    this.home.set_has_game_folder(true);
                    this.save();
                    this.check_content(cx);
                }
                this.folder_status = status;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens a Settings dropdown, or closes it when it is the open one.
    pub(crate) fn toggle_dropdown(&mut self, dropdown: Dropdown, cx: &mut Context<Self>) {
        self.dropdown = (self.dropdown != Some(dropdown)).then_some(dropdown);
        cx.notify();
    }

    pub(crate) fn close_dropdown(&mut self, cx: &mut Context<Self>) {
        if self.dropdown.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn set_after_start(&mut self, after: AfterStart, cx: &mut Context<Self>) {
        self.settings.after_start = after;
        self.dropdown = None;
        self.save();
        cx.notify();
    }

    pub(crate) fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.settings.theme = theme;
        self.dropdown = None;
        self.palette().apply(cx);
        self.save();
        cx.notify();
    }

    /// "Custom" (the number in the field) or "No limit"; a download under way keeps to it at
    /// once.
    pub(crate) fn set_download_limited(&mut self, limited: bool, cx: &mut Context<Self>) {
        self.settings.download_limit =
            limited.then(|| self.typed_download_limit(cx).unwrap_or_default());
        self.dropdown = None;
        self.keep_to_limit();
        self.save();
        cx.notify();
    }

    /// The limit in the field; `None` when it is not one the launcher takes.
    pub(crate) fn typed_download_limit(&self, cx: &App) -> Option<DownloadLimit> {
        DownloadLimit::parse(&self.download_limit.read(cx).value())
    }

    fn keep_to_limit(&self) {
        let limit = self.settings.download_limit;
        self.speed.set(limit.map(DownloadLimit::bytes));
    }

    /// A limit typed counts at once; while what stands there is no limit, the last one does.
    fn on_download_limit(
        &mut self,
        _state: &Entity<InputState>,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.download_limit.is_none() {
            return;
        }
        match event {
            InputEvent::Change => {
                if let Some(limit) = self.typed_download_limit(cx) {
                    self.settings.download_limit = Some(limit);
                    self.keep_to_limit();
                }
                cx.notify();
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => self.save(),
            InputEvent::Focus => {}
        }
    }

    /// Dev Mode on or off; off forgets the local certificate.
    pub(crate) fn set_dev_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.set_dev_mode(on);
        self.dev_note = None;
        self.dropdown = None;
        self.save();
        cx.notify();
    }

    /// Picks Dev Mode's local certificate; a file that is not one is refused with a note.
    pub(crate) fn choose_dev_ca(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.t(&msg::choose_ca_prompt())),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = path.clone();
            let checked = cx
                .background_executor()
                .spawn(async move {
                    std::fs::read(&read)
                        .map_err(|e| AccountError::Certificate(e.to_string()))
                        .and_then(|pem| check_ca(&pem))
                })
                .await;
            this.update(cx, |this, cx| {
                match checked {
                    Ok(()) if this.settings.dev_mode => {
                        this.settings.dev_ca = Some(path);
                        this.dev_note = None;
                        this.save();
                    }
                    Ok(()) => {}
                    Err(e) => this.dev_note = Some(e.text()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn clear_dev_ca(&mut self, cx: &mut Context<Self>) {
        self.settings.dev_ca = None;
        self.dev_note = None;
        self.save();
        cx.notify();
    }

    /// What runs the game. Choosing "Custom command" keeps the command already typed.
    pub(crate) fn set_runner(&mut self, runner: Runner, cx: &mut Context<Self>) {
        self.settings.runner = match runner {
            Runner::Command { command } => Runner::Command {
                command: self.typed_command(cx).unwrap_or(command),
            },
            other => other,
        };
        self.dropdown = None;
        self.save();
        cx.notify();
    }

    /// The command as typed, split into words as a shell would; `None` while a quote is open.
    fn typed_command(&self, cx: &App) -> Option<Vec<String>> {
        shlex::split(&self.command.read(cx).value())
    }

    fn on_command(
        &mut self,
        _state: &Entity<InputState>,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.settings.runner, Runner::Command { .. }) {
            return;
        }
        match event {
            InputEvent::Change => {
                if let Some(command) = self.typed_command(cx) {
                    self.settings.runner = Runner::Command { command };
                }
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => self.save(),
            InputEvent::Focus => {}
        }
    }

    /// Launch options are kept as typed; they are read when the game starts, and a problem
    /// shows then.
    fn on_launch_options(
        &mut self,
        state: &Entity<InputState>,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.settings.launch_options = state.read(cx).value().to_string();
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => self.save(),
            InputEvent::Focus => {}
        }
    }
}

/// A banner picture downloaded and decoded (as GPUI keeps pictures: BGRA), with its size in
/// bytes.
fn load_picture(url: &str) -> Result<(Arc<RenderImage>, usize), news::PictureError> {
    let bytes = news::fetch_image(url, PICTURE_TIMEOUT)?;
    let mut picture = pictures::decode(&bytes)?;
    for pixel in picture.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let size = picture.as_raw().len();
    let frame = image::Frame::new(picture);
    Ok((Arc::new(RenderImage::new(vec![frame])), size))
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The launcher's one window: fixed size, drawing its own title bar.
pub fn open(
    settings: Settings,
    settings_path: Option<PathBuf>,
    note: Option<Text>,
    kit: Arc<Kit>,
    catalog: Arc<Catalog>,
    cx: &mut App,
) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(WIDTH), px(HEIGHT)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            // The name, the same in every language.
            title: Some("Bugfield".into()),
            ..TitleBar::title_bar_options()
        }),
        window_decorations: Some(WindowDecorations::Client),
        is_resizable: false,
        app_id: Some("bugfield-launcher".into()),
        ..TitleBar::window_options()
    };
    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| Launcher::new(settings, settings_path, note, kit, catalog, window, cx))
    })
    .detach_and_log_err(cx);
}
