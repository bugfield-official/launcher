//! The Home screen's state: the chosen server and its status, the open menu, the add-by-address
//! field, the chosen server's notices and event banners, and the start button's progress.
//!
//! Work that takes time (checking a server, fetching notices, updating the game's content,
//! preparing and starting the game) runs outside; its results come back through the `set_*`,
//! `update_*`, `prepared` and `started` methods.

use std::collections::HashMap;

use launcher_core::{Address, AddressError, LONGEST_ADDRESS};

use crate::account::{Login, Logins};
use crate::events::EventBanner;
use crate::i18n::Text;
use crate::msg;
use crate::news::Notice;
use crate::servers::{CustomServer, Server, ServerList, ServerLogin};
use crate::speed::Pulse;
use crate::status::Status;
use crate::update::{Readiness, size_text};

/// One picture of the carousel: one of the game's events, or a notice that has a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slide<'a> {
    Event(&'a EventBanner),
    Notice(&'a Notice),
}

impl<'a> Slide<'a> {
    pub fn picture(&self) -> Option<&'a str> {
        match *self {
            Slide::Event(e) => Some(&e.picture),
            Slide::Notice(n) => n.image_url.as_deref(),
        }
    }

    pub fn title(&self) -> &'a str {
        match *self {
            Slide::Event(e) => &e.name,
            Slide::Notice(n) => &n.title,
        }
    }
}

/// What the reader shows: a notice or an event, by its place in its list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    Notice(usize),
    Event(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    Servers,
    /// The game options under the gear button.
    Options,
    /// Who is logged in on the chosen server, Change password and Log out; only while logged
    /// in.
    Account,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Idle,
    /// Pointing the game at the server.
    Preparing,
    Starting,
    /// The last start failed, with the reason; the button tries again.
    Failed(Text),
}

/// The chosen server's notices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Loading,
    Ready(Vec<Notice>),
    Failed(String),
}

/// The game's content against the chosen server's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentState {
    /// Not known: not asked yet, no game build kept, or the server names none.
    Unknown,
    Current,
    /// The server serves this other content version; the game needs an update first.
    Behind(String),
    /// Updating to `version`: bytes done and in all (0 in all while the list is read).
    Updating {
        version: String,
        done: u64,
        total: u64,
    },
}

/// Getting the game, while no game folder is set; or mending the one there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InstallState {
    #[default]
    None,
    /// Stopped part way: the button goes on with it.
    Paused,
    /// Bytes in their place and in all (0 in all while the list is read).
    Installing { done: u64, total: u64 },
    /// Mending the game: reading its files through (`checking`), then downloading the damaged.
    Repairing {
        checking: bool,
        done: u64,
        total: u64,
    },
}

/// What adding the typed address asks for next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddServer {
    /// Done: the chosen server's address when the choice changed (as [`Home::pick`]), else
    /// nothing (refused, with the reason in the field, or the same server).
    Done(Option<Address>),
    /// Ask this server whether it supports the Bugfield login, then hand the answer to
    /// [`Home::add_checked`].
    Check(Address),
}

/// A server taken out of the list ([`Home::remove_asked`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    pub address: Address,
    /// The logins kept for it, current first: to log out on the server.
    pub logins: Vec<Login>,
    /// The server chosen instead, when the removed one was the chosen one (as [`Home::pick`]).
    pub chosen: Option<Address>,
}

/// What a click on the start button asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartAction {
    Start(Address),
    /// No game yet: install it from the server's update host, or go on with a paused install.
    Install(Address),
    /// An install is under way: pause it (what came is kept).
    PauseInstall,
    /// A repair is under way: stop it (what came is kept).
    StopRepair,
    /// The game is set up for another server: set it up for this one.
    Patch(Address),
    /// The game's content is behind the server's: download it first.
    Update(Address),
    /// An update is under way: pause it (what came is kept).
    PauseUpdate,
    /// No game folder is set yet and the server does not offer the game: open Settings.
    ChooseGameFolder,
    /// The server takes the Bugfield login and no account is logged in on it yet: open the
    /// login page.
    LogIn,
    /// The button does nothing now.
    Nothing,
}

#[derive(Debug, Clone)]
pub struct Home {
    servers: ServerList,
    statuses: HashMap<Address, Status>,
    /// "Use Bugfield Login System" in the add-by-address field.
    use_bugfield_login: bool,
    /// The typed address being asked for the Bugfield login.
    checking: Option<Address>,
    selected: Option<usize>,
    /// The player's server whose row asks "Remove?".
    removing: Option<usize>,
    menu: Option<Menu>,
    address_text: String,
    address_error: Option<Text>,
    phase: Phase,
    has_game_folder: bool,
    logins: Logins,
    news: News,
    /// The game's event banners for the chosen server (and its login).
    events: Vec<EventBanner>,
    banner: usize,
    reading: Option<Reading>,
    message: Option<Text>,
    /// Counts the lines shown above the start button: see [`Home::status_key`].
    shown: u64,
    content: ContentState,
    install: InstallState,
    /// The chosen server's update host does not have the game.
    not_offered: bool,
    /// How the download under way goes.
    pulse: Pulse,
    /// The game asks for the chosen server; `None` while that is not known.
    patched: Option<bool>,
}

impl Home {
    /// Selects the server at `chosen` (an address, as saved), or else the first server.
    pub fn new(
        servers: ServerList,
        chosen: Option<&str>,
        has_game_folder: bool,
        logins: Logins,
    ) -> Self {
        let selected = chosen
            .and_then(|text| text.parse::<Address>().ok())
            .and_then(|address| servers.find(&address))
            .or((!servers.servers().is_empty()).then_some(0));
        Home {
            servers,
            statuses: HashMap::new(),
            use_bugfield_login: true,
            checking: None,
            selected,
            removing: None,
            menu: None,
            address_text: String::new(),
            address_error: None,
            phase: Phase::Idle,
            has_game_folder,
            logins,
            news: News::Loading,
            events: Vec::new(),
            banner: 0,
            reading: None,
            message: None,
            shown: 0,
            content: ContentState::Unknown,
            install: InstallState::None,
            not_offered: false,
            pulse: Pulse::Unknown,
            patched: None,
        }
    }

    // Logins.

    /// Every server's login, to save.
    pub fn logins(&self) -> &Logins {
        &self.logins
    }

    /// The current account on the chosen server.
    pub fn login(&self) -> Option<&Login> {
        self.logins.get(&self.selected()?.address)
    }

    /// Every account logged in on the chosen server, the current one first.
    pub fn accounts(&self) -> Vec<&Login> {
        self.selected()
            .map(|s| self.logins.accounts(&s.address).collect())
            .unwrap_or_default()
    }

    /// Logged in on `server` (the server chosen when the login began): that account becomes
    /// the current one there, beside the others. Returns the same account's earlier login,
    /// which it replaces, to log out on the server.
    pub fn logged_in(&mut self, server: &Address, login: Login) -> Option<Login> {
        let replaced = self.logins.set(server, login);
        if self.selected().is_some_and(|s| &s.address == server) {
            self.message = None;
        }
        replaced
    }

    /// The password of the login `device` on `server` was changed from this launcher.
    ///
    /// `login` (the account's new device) takes its place among the server's accounts; the old
    /// device needs no logging out, as the server already ended it. When `server` is the chosen
    /// one, the line above the start button says so. If that login was logged out or forgotten
    /// while the change was out, nothing is kept and `login` is handed back, to log out on the
    /// server too.
    pub fn password_changed(
        &mut self,
        server: &Address,
        device: &str,
        login: Login,
    ) -> Option<Login> {
        if let Err(dropped) = self.logins.replace(server, device, login) {
            return Some(dropped);
        }
        if self.selected().is_some_and(|s| &s.address == server) {
            self.set_message(Some(msg::password_changed()));
        }
        None
    }

    /// Makes another account logged in on the chosen server the current one; the menu
    /// closes. Not while the game is being started.
    pub fn switch_account(&mut self, uid: &str) -> bool {
        let Some(server) = self.selected().map(|s| s.address.clone()) else {
            return false;
        };
        if self.is_busy() || !self.logins.switch(&server, uid) {
            return false;
        }
        self.menu = None;
        self.message = None;
        true
    }

    /// Logs the current account on the chosen server out, and returns the login that was
    /// dropped, to log out on the server. The account used before it, if any, becomes the
    /// current one.
    pub fn log_out(&mut self) -> Option<Login> {
        let server = self.selected()?.address.clone();
        self.menu = None;
        self.logins.remove(&server)
    }

    // Servers.

    pub fn servers(&self) -> &ServerList {
        &self.servers
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected(&self) -> Option<&Server> {
        self.selected.and_then(|i| self.servers.get(i))
    }

    pub fn status(&self, address: &Address) -> Status {
        self.statuses.get(address).copied().unwrap_or_default()
    }

    pub fn set_status(&mut self, address: &Address, status: Status) {
        self.statuses.insert(address.clone(), status);
    }

    /// The chosen server takes launcher accounts (the Bugfield login). False without a server.
    pub fn takes_accounts(&self) -> bool {
        self.selected()
            .is_some_and(|s| s.login == ServerLogin::Bugfield)
    }

    /// The text beside a server's name: its region ("Custom" for one added by address), and
    /// that it is offline when it does not answer, or else that the game logs in itself there.
    pub fn detail(&self, server: &Server) -> Text {
        let down = self.status(&server.address) == Status::Down;
        let game_login = server.login == ServerLogin::Game;
        match (server.custom, down, game_login) {
            (true, true, _) => msg::custom_region_offline(),
            (true, false, true) => msg::custom_region_game_login(),
            (true, false, false) => msg::custom_region(),
            (false, true, _) => msg::region_offline(&server.region),
            (false, false, true) => msg::region_game_login(&server.region),
            (false, false, false) => msg::plain(&server.region),
        }
    }

    /// Chooses a server. Returns its address when the choice changed, so its notices can be
    /// fetched and the choice saved. Refused while the game is being started.
    pub fn pick(&mut self, index: usize) -> Option<Address> {
        if self.is_busy() || index >= self.servers.servers().len() {
            return None;
        }
        self.menu = None;
        self.removing = None;
        if self.selected == Some(index) {
            return None;
        }
        self.selected = Some(index);
        self.news = News::Loading;
        self.events.clear();
        self.content = ContentState::Unknown;
        self.not_offered = false;
        self.patched = None;
        self.banner = 0;
        self.reading = None;
        self.message = None;
        if matches!(self.phase, Phase::Failed(_)) {
            self.phase = Phase::Idle;
        }
        self.selected().map(|s| s.address.clone())
    }

    pub fn address_text(&self) -> &str {
        &self.address_text
    }

    pub fn address_error(&self) -> Option<&Text> {
        self.address_error.as_ref()
    }

    /// The typed address; one already too long for the game's settings says so at once.
    pub fn set_address_text(&mut self, text: &str) {
        text.clone_into(&mut self.address_text);
        self.address_error = (text.trim().len() > LONGEST_ADDRESS)
            .then(|| address_error(&AddressError::TooLong(LONGEST_ADDRESS)));
    }

    /// "Use Bugfield Login System" in the add-by-address field: ticked, a server is added with the
    /// Bugfield login once it shows it supports it; unticked, with the game's own login.
    pub fn use_bugfield_login(&self) -> bool {
        self.use_bugfield_login
    }

    pub fn set_use_bugfield_login(&mut self, on: bool) {
        self.use_bugfield_login = on;
        self.address_error = None;
    }

    /// The typed address is being checked for the Bugfield login.
    pub fn checking_address(&self) -> Option<&Address> {
        self.checking.as_ref()
    }

    /// Adds the typed address (see [`AddServer`]). A server already listed is chosen as it
    /// is. With "Use Bugfield Login System" unticked, the server is added with the game's own
    /// login at once. Ticked, it must first be asked whether it supports the Bugfield login,
    /// and [`Home::add_checked`] takes the answer.
    pub fn add_server(&mut self) -> AddServer {
        if self.is_busy() || self.checking.is_some() {
            return AddServer::Done(None);
        }
        let address = match ServerList::read_address(&self.address_text) {
            Ok(address) => address,
            Err(e) => {
                self.address_error = Some(address_error(&e));
                return AddServer::Done(None);
            }
        };
        self.address_error = None;
        if self.servers.find(&address).is_none() && self.use_bugfield_login {
            self.checking = Some(address.clone());
            return AddServer::Check(address);
        }
        let login = if self.use_bugfield_login {
            ServerLogin::Bugfield
        } else {
            ServerLogin::Game
        };
        let added = self.servers.add_address(address, login);
        self.address_text.clear();
        AddServer::Done(self.pick(added.index()))
    }

    /// What the server at `address` answered when asked for the Bugfield login: one that
    /// supports it is added with it and chosen (its address returned, as [`Home::pick`]
    /// does); one that does not, or does not answer, is not added, and the field says why.
    /// An answer for an address no longer being checked changes nothing.
    pub fn add_checked(
        &mut self,
        address: &Address,
        found: Result<ServerLogin, Text>,
    ) -> Option<Address> {
        if self.checking.as_ref() != Some(address) {
            return None;
        }
        self.checking = None;
        match found {
            Ok(ServerLogin::Bugfield) => {
                let added = self
                    .servers
                    .add_address(address.clone(), ServerLogin::Bugfield);
                self.address_text.clear();
                self.address_error = None;
                self.pick(added.index())
            }
            Ok(ServerLogin::Game) => {
                self.address_error = Some(msg::add_server_no_bugfield_login());
                None
            }
            Err(why) => {
                self.address_error = Some(why);
                None
            }
        }
    }

    /// The servers the player added, to save.
    pub fn custom_servers(&self) -> Vec<CustomServer> {
        self.servers.custom_servers()
    }

    /// Asks whether to remove the player's server at `index` (its row shows the question).
    /// The kit's servers have nothing to ask; nothing is asked while the game is started.
    pub fn ask_remove(&mut self, index: usize) -> bool {
        let added = self.servers.servers().get(index).is_some_and(|s| s.custom);
        if !added || self.is_busy() {
            return false;
        }
        self.removing = Some(index);
        true
    }

    /// The player's server whose row asks "Remove?", if one does.
    pub fn removing(&self) -> Option<usize> {
        self.removing
    }

    pub fn cancel_remove(&mut self) {
        self.removing = None;
    }

    /// Removes the server asked about ([`Home::ask_remove`]) and forgets every login kept for
    /// it. When it was the chosen server, the first one left is chosen instead.
    pub fn remove_asked(&mut self) -> Option<Removed> {
        let index = self.removing.take()?;
        if self.is_busy() {
            return None;
        }
        let server = self.servers.remove(index)?;
        self.statuses.remove(&server.address);
        let logins = self.logins.forget_server(&server.address);
        let chosen = match self.selected {
            Some(s) if s == index => {
                self.selected = None;
                self.pick(0)
            }
            Some(s) if s > index => {
                self.selected = Some(s - 1);
                None
            }
            _ => None,
        };
        Some(Removed {
            address: server.address,
            logins,
            chosen,
        })
    }

    // Menus and messages.

    pub fn menu(&self) -> Option<Menu> {
        self.menu
    }

    /// Opens a menu, or closes it when it is the open one. Nothing opens while the game is
    /// being started, and the account menu not without a login on the chosen server.
    pub fn toggle_menu(&mut self, menu: Menu) {
        self.address_error = None;
        self.removing = None;
        let unavailable = menu == Menu::Account && self.login().is_none();
        self.menu = if self.menu == Some(menu) || self.is_busy() || unavailable {
            None
        } else {
            Some(menu)
        };
    }

    pub fn close_menu(&mut self) {
        self.menu = None;
        self.address_error = None;
        self.removing = None;
    }

    /// The result of a game option (restore, check), shown above the start button.
    pub fn set_message(&mut self, message: Option<Text>) {
        self.message = message;
        self.shown += 1;
    }

    /// Which line above the start button is showing: it changes with every new one, so the
    /// timer of an earlier line ([`Self::expire_status`]) leaves a later one alone.
    pub fn status_key(&self) -> u64 {
        self.shown
    }

    /// Closes the line above the start button (its ×): a result or why a start failed,
    /// never the progress of a start under way.
    pub fn dismiss_status(&mut self) {
        if self.is_busy() {
            return;
        }
        self.message = None;
        if matches!(self.phase, Phase::Failed(_)) {
            self.phase = Phase::Idle;
        }
    }

    /// The line shown as `key` has been up long enough: closed, if it is still the one shown.
    pub fn expire_status(&mut self, key: u64) {
        if key == self.shown {
            self.dismiss_status();
        }
    }

    // Starting the game.

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// The game is being installed, mended, set up, updated or started: no menu opens, no other
    /// server or account is chosen.
    pub fn is_busy(&self) -> bool {
        matches!(self.phase, Phase::Preparing | Phase::Starting)
            || self.is_updating()
            || self.is_installing()
            || self.is_repairing()
    }

    pub fn set_has_game_folder(&mut self, has: bool) {
        self.has_game_folder = has;
    }

    // Installing the game.

    pub fn install(&self) -> InstallState {
        self.install
    }

    fn is_installing(&self) -> bool {
        matches!(self.install, InstallState::Installing { .. })
    }

    /// An install was left part way (found at start, or in a folder just chosen).
    pub fn set_install_paused(&mut self) {
        if self.install == InstallState::None {
            self.install = InstallState::Paused;
        }
    }

    /// `server`'s update host does not have the game, if it is still the chosen one.
    pub fn set_not_offered(&mut self, server: &Address) {
        if self.selected().is_some_and(|s| &s.address == server) {
            self.not_offered = true;
        }
    }

    /// The player chose a game that is there already over the install put off, if one was.
    pub fn forget_install(&mut self) -> bool {
        let put_off = self.install == InstallState::Paused;
        if put_off {
            self.install = InstallState::None;
        }
        put_off
    }

    /// Begins installing the game from the chosen server, also beside a game in use; returns its
    /// address, or `None`: something else is under way, or no server can be asked, which the
    /// line above the start button says.
    pub fn begin_install(&mut self) -> Option<Address> {
        if self.is_busy() {
            return None;
        }
        self.begin_work();
        match self.server_to_ask() {
            Ok(address) => {
                self.install = InstallState::Installing { done: 0, total: 0 };
                Some(address)
            }
            Err(refused) => {
                self.set_message(Some(refused));
                None
            }
        }
    }

    /// The chosen server's address, or why it cannot be asked for the game.
    fn server_to_ask(&self) -> Result<Address, Text> {
        match self.selected() {
            None => Err(msg::start_choose_server()),
            Some(s) if self.status(&s.address) == Status::Down => Err(msg::start_server_offline()),
            Some(s) => Ok(s.address.clone()),
        }
    }

    /// How the download under way goes.
    pub fn set_pulse(&mut self, pulse: Pulse) {
        self.pulse = pulse;
    }

    /// How far the install is.
    pub fn install_progress(&mut self, done: u64, total: u64) {
        if let InstallState::Installing { done: d, total: t } = &mut self.install {
            (*d, *t) = (done.min(total), total);
        }
    }

    /// The install ended: the game is there, or `left` part way (or not begun) with why above
    /// the start button.
    pub fn install_finished(&mut self, result: Result<(), Text>, left: bool) {
        if !self.is_installing() {
            return;
        }
        let message = match result {
            Ok(()) => {
                self.has_game_folder = true;
                self.install = InstallState::None;
                msg::install_done()
            }
            Err(why) => {
                self.install = match left {
                    true => InstallState::Paused,
                    false => InstallState::None,
                };
                // With a game in use the start button starts it: the install goes on in Settings.
                if left && self.has_game_folder && why == msg::install_paused() {
                    msg::install_paused_apart()
                } else {
                    why
                }
            }
        };
        self.set_message(Some(message));
    }

    // Mending the game.

    fn is_repairing(&self) -> bool {
        matches!(self.install, InstallState::Repairing { .. })
    }

    /// Begins mending the game from the chosen server; returns its address, or `None`, with why
    /// above the start button, when there is no game or no server to ask.
    pub fn begin_repair(&mut self) -> Option<Address> {
        if self.is_busy() {
            return None;
        }
        self.begin_work();
        let asked = match self.has_game_folder {
            true => self.server_to_ask(),
            false => Err(msg::error_no_game_folder()),
        };
        match asked {
            Ok(address) => {
                self.install = InstallState::Repairing {
                    checking: true,
                    done: 0,
                    total: 0,
                };
                Some(address)
            }
            Err(refused) => {
                self.set_message(Some(refused));
                None
            }
        }
    }

    /// How far the repair is: bytes read through while `checking`, then downloaded.
    pub fn repair_progress(&mut self, checking: bool, done: u64, total: u64) {
        if self.is_repairing() {
            self.install = InstallState::Repairing {
                checking,
                done: done.min(total),
                total,
            };
        }
    }

    /// The repair ended: how many files were replaced, or why it stopped.
    pub fn repair_finished(&mut self, result: Result<usize, Text>) {
        if !self.is_repairing() {
            return;
        }
        self.install = InstallState::None;
        self.set_message(Some(match result {
            Ok(0) => msg::repair_nothing(),
            Ok(files) => msg::repair_done(files),
            Err(why) => why,
        }));
    }

    // Setting the game up for the server.

    /// Whether the game asks for `server`, if it is still the chosen one and nothing is under
    /// way.
    pub fn set_patched(&mut self, server: &Address, patched: bool) {
        if !self.is_busy() && self.selected().is_some_and(|s| &s.address == server) {
            self.patched = Some(patched);
        }
    }

    /// Begins setting the game up for the chosen server; returns its address, or `None` when
    /// the button does not ask for it now.
    pub fn begin_patch(&mut self) -> Option<Address> {
        let StartAction::Patch(address) = self.start_action() else {
            return None;
        };
        self.begin_work();
        self.phase = Phase::Preparing;
        Some(address)
    }

    /// The game was set up for the chosen server, or not.
    pub fn patch_finished(&mut self, result: Result<(), Text>) {
        if self.phase != Phase::Preparing {
            return;
        }
        match result {
            Ok(()) => {
                self.phase = Phase::Idle;
                self.patched = Some(true);
                let name = self.selected().map(|s| s.name.clone()).unwrap_or_default();
                self.set_message(Some(msg::patch_done(name)));
            }
            Err(why) => {
                self.phase = Phase::Failed(why);
                self.shown += 1;
            }
        }
    }

    /// Work begins: the menu closes and the line above the start button is its own.
    fn begin_work(&mut self) {
        self.pulse = Pulse::Unknown;
        self.menu = None;
        self.message = None;
        if matches!(self.phase, Phase::Failed(_)) {
            self.phase = Phase::Idle;
        }
        self.shown += 1;
    }

    // The game's content.

    pub fn content(&self) -> &ContentState {
        &self.content
    }

    fn is_updating(&self) -> bool {
        matches!(self.content, ContentState::Updating { .. })
    }

    /// How the game's content compares with `server`'s, if it is still the chosen one and no
    /// update is under way.
    pub fn set_readiness(&mut self, server: &Address, readiness: Readiness) {
        if self.is_updating() || self.selected().is_none_or(|s| &s.address != server) {
            return;
        }
        self.content = match readiness {
            Readiness::Current => ContentState::Current,
            Readiness::Behind(version) => ContentState::Behind(version),
            Readiness::Unknown => ContentState::Unknown,
        };
    }

    /// Begins updating the game's content for the chosen server; returns its address, or
    /// `None` when the button does not ask for an update now.
    pub fn begin_update(&mut self) -> Option<Address> {
        let StartAction::Update(address) = self.start_action() else {
            return None;
        };
        let ContentState::Behind(version) = &self.content else {
            return None;
        };
        self.content = ContentState::Updating {
            version: version.clone(),
            done: 0,
            total: 0,
        };
        self.begin_work();
        Some(address)
    }

    /// How far the update is.
    pub fn update_progress(&mut self, done: u64, total: u64) {
        if let ContentState::Updating {
            done: d, total: t, ..
        } = &mut self.content
        {
            (*d, *t) = (done.min(total), total);
        }
    }

    /// The update ended: the game is current, or still behind with why it stopped above
    /// the start button.
    pub fn update_finished(&mut self, result: Result<(), Text>) {
        let ContentState::Updating { version, .. } = &self.content else {
            return;
        };
        let (content, message) = match result {
            Ok(()) => (ContentState::Current, msg::update_done()),
            Err(why) => (ContentState::Behind(version.clone()), why),
        };
        self.content = content;
        self.set_message(Some(message));
    }

    /// Bytes done and in all of the install, repair or update under way (0 in all until it is
    /// known how much there is).
    fn downloading(&self) -> Option<(u64, u64)> {
        match (self.install, &self.content) {
            (InstallState::Installing { done, total }, _)
            | (InstallState::Repairing { done, total, .. }, _) => Some((done, total)),
            (_, ContentState::Updating { done, total, .. }) => Some((*done, *total)),
            _ => None,
        }
    }

    /// The share of the install, repair or update done, for the start button's fill (none before
    /// it is known how much there is).
    pub fn download_fraction(&self) -> Option<f32> {
        self.downloading()
            .filter(|(_, total)| *total > 0)
            .map(|(done, total)| (done as f64 / total as f64) as f32)
    }

    pub fn start_action(&self) -> StartAction {
        let Some(server) = self.selected() else {
            return StartAction::Nothing;
        };
        if self.is_installing() {
            StartAction::PauseInstall
        } else if self.is_repairing() {
            StartAction::StopRepair
        } else if self.is_updating() {
            StartAction::PauseUpdate
        } else if self.is_busy() || self.status(&server.address) == Status::Down {
            StartAction::Nothing
        } else if !self.has_game_folder && self.not_offered {
            StartAction::ChooseGameFolder
        } else if !self.has_game_folder {
            StartAction::Install(server.address.clone())
        } else if self.patched == Some(false) {
            StartAction::Patch(server.address.clone())
        } else if matches!(self.content, ContentState::Behind(_)) {
            StartAction::Update(server.address.clone())
        } else if self.takes_accounts() && self.login().is_none() {
            StartAction::LogIn
        } else {
            StartAction::Start(server.address.clone())
        }
    }

    /// Begins starting the game on the chosen server; returns its address and the launcher's
    /// login to play with (none where the game logs in itself), or `None` when the button does
    /// nothing now.
    pub fn begin_start(&mut self) -> Option<(Address, Option<Login>)> {
        let StartAction::Start(address) = self.start_action() else {
            return None;
        };
        let login = self.login().filter(|_| self.takes_accounts()).cloned();
        self.phase = Phase::Preparing;
        self.menu = None;
        self.message = None;
        self.shown += 1;
        Some((address, login))
    }

    /// The game's login was got and the game pointed at the server (or not).
    pub fn prepared(&mut self, result: Result<(), Text>) {
        if self.phase == Phase::Preparing {
            self.phase = match result {
                Ok(()) => Phase::Starting,
                Err(reason) => Phase::Failed(reason),
            };
            self.shown += 1;
        }
    }

    /// The server no longer knows the login `device` on `server` (asked when the launcher
    /// opens, a server is chosen or an account switched to): it is forgotten, and if it was
    /// the chosen server's current account, the player is told to log in again. False when
    /// it was not kept (logged out meanwhile).
    pub fn login_gone(&mut self, server: &Address, device: &str) -> bool {
        let chosen = self.selected().is_some_and(|s| &s.address == server);
        let current = chosen && self.login().is_some_and(|l| l.device == device);
        if self.logins.forget(server, device).is_none() {
            return false;
        }
        if self.menu == Some(Menu::Account) && self.login().is_none() {
            self.menu = None;
        }
        if current {
            self.message = Some(msg::account_logged_out());
        }
        true
    }

    /// The server no longer knows `server`'s login (it was revoked or expired): it is dropped,
    /// and the start fails asking for a new login.
    pub fn login_refused(&mut self, server: &Address) {
        self.logins.remove(server);
        if self.menu == Some(Menu::Account) && self.login().is_none() {
            self.menu = None;
        }
        self.prepared(Err(msg::account_logged_out()));
    }

    /// The game was started (or could not be).
    pub fn started(&mut self, result: Result<(), Text>) {
        if self.phase == Phase::Starting {
            self.phase = match result {
                Ok(()) => Phase::Idle,
                Err(reason) => Phase::Failed(reason),
            };
            self.shown += 1;
        }
    }

    pub fn start_label(&self) -> Text {
        match self.phase {
            Phase::Preparing => return msg::start_preparing(),
            Phase::Starting => return msg::start_starting(),
            Phase::Idle | Phase::Failed(_) => {}
        }
        match self.start_action() {
            StartAction::Start(_) => msg::start_game(),
            StartAction::Install(_) if self.install == InstallState::Paused => msg::start_resume(),
            StartAction::Install(_) => msg::start_install(),
            StartAction::PauseInstall => msg::start_pause(),
            StartAction::StopRepair => msg::start_stop(),
            StartAction::Patch(_) => msg::start_patch(),
            StartAction::Update(_) => msg::start_update(),
            StartAction::PauseUpdate => msg::start_pause(),
            StartAction::ChooseGameFolder => msg::start_set_folder(),
            StartAction::LogIn => msg::start_log_in(),
            StartAction::Nothing if self.selected.is_none() => msg::start_choose_server(),
            StartAction::Nothing => msg::start_server_offline(),
        }
    }

    /// The line above the start button, if any.
    pub fn status_line(&self) -> Option<Text> {
        if let Some((done, total)) = self.downloading() {
            if total == 0 {
                return Some(msg::status_update_planning());
            }
            let (percent, done, total) = (
                (done * 100 / total).to_string(),
                size_text(done),
                size_text(total),
            );
            return Some(match self.install {
                InstallState::Repairing { checking: true, .. } => {
                    msg::status_checking(done, total, percent)
                }
                _ => match self.pulse {
                    Pulse::Unknown => msg::status_downloading(done, total, percent),
                    Pulse::Speed(bytes) => {
                        let speed = size_text(bytes);
                        msg::status_downloading_at(done, total, percent, speed)
                    }
                    Pulse::Silent => msg::status_no_data(done, total, percent),
                },
            });
        }
        let name = self.selected().map(|s| s.name.as_str()).unwrap_or_default();
        match &self.phase {
            Phase::Preparing => Some(msg::status_preparing(name)),
            Phase::Starting => Some(msg::status_starting(name)),
            Phase::Failed(reason) => Some(reason.clone()),
            Phase::Idle => self.message.clone(),
        }
    }

    // Notices.

    pub fn news(&self) -> &News {
        &self.news
    }

    /// Notices fetched for `address`; dropped when another server has been chosen since.
    pub fn set_news(&mut self, address: &Address, news: Result<Vec<Notice>, String>) {
        if self.selected().is_some_and(|s| &s.address == address) {
            self.news = match news {
                Ok(notices) => News::Ready(notices),
                Err(reason) => News::Failed(reason),
            };
            self.banner = 0;
            self.reading = None;
        }
    }

    pub fn notices(&self) -> &[Notice] {
        match &self.news {
            News::Ready(notices) => notices,
            News::Loading | News::Failed(_) => &[],
        }
    }

    /// The game's event banners fetched for `address`; dropped when another server has been
    /// chosen since. The banner shown stays while it still exists.
    pub fn set_events(&mut self, address: &Address, events: Vec<EventBanner>) {
        if self.selected().is_some_and(|s| &s.address == address) {
            self.events = events;
            if self.banner >= self.banners().len() {
                self.banner = 0;
            }
            if matches!(self.reading, Some(Reading::Event(_))) {
                self.reading = None;
            }
        }
    }

    pub fn events(&self) -> &[EventBanner] {
        &self.events
    }

    /// What takes turns in the carousel: the game's events, in the game's order, then the
    /// notices that have a picture.
    pub fn banners(&self) -> Vec<Slide<'_>> {
        let events = self.events.iter().map(Slide::Event);
        let notices = (self.notices().iter())
            .filter(|n| n.image_url.is_some())
            .map(Slide::Notice);
        events.chain(notices).collect()
    }

    pub fn banner_index(&self) -> usize {
        self.banner
    }

    pub fn banner(&self) -> Option<Slide<'_>> {
        self.banners().get(self.banner).copied()
    }

    /// Opens the shown banner in the reader: its event or its notice.
    pub fn open_banner(&mut self) {
        let reading = match self.banner() {
            Some(Slide::Event(e)) => self.events.iter().position(|x| x == e).map(Reading::Event),
            Some(Slide::Notice(n)) => (self.notices().iter())
                .position(|x| x == n)
                .map(Reading::Notice),
            None => None,
        };
        if let Some(reading) = reading {
            self.reading = Some(reading);
            self.menu = None;
        }
    }

    pub fn show_banner(&mut self, index: usize) {
        if index < self.banners().len() {
            self.banner = index;
        }
    }

    /// The next banner, back to the first after the last.
    pub fn next_banner(&mut self) {
        let count = self.banners().len();
        if count > 0 {
            self.banner = (self.banner + 1) % count;
        }
    }

    /// The previous banner, round to the last from the first.
    pub fn previous_banner(&mut self) {
        let count = self.banners().len();
        if count > 0 {
            self.banner = (self.banner + count - 1) % count;
        }
    }

    /// The notice open in the reader.
    pub fn reading(&self) -> Option<&Notice> {
        match self.reading {
            Some(Reading::Notice(i)) => self.notices().get(i),
            _ => None,
        }
    }

    /// Whether the reader is open (a notice or an event).
    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    /// The event open in the reader.
    pub fn reading_event(&self) -> Option<&EventBanner> {
        match self.reading {
            Some(Reading::Event(i)) => self.events.get(i),
            _ => None,
        }
    }

    pub fn open_notice(&mut self, index: usize) {
        if index < self.notices().len() {
            self.reading = Some(Reading::Notice(index));
            self.menu = None;
        }
    }

    pub fn close_notice(&mut self) {
        self.reading = None;
    }
}

/// What the player reads when a typed address is refused.
pub fn address_error(e: &AddressError) -> Text {
    match e {
        AddressError::Empty => msg::address_empty(),
        AddressError::BadHost(host) => msg::address_bad_host(host),
        AddressError::BadPort(port) => msg::address_bad_port(port),
        AddressError::TooLong(longest) => msg::address_too_long(*longest),
    }
}
