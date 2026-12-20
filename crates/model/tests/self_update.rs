//! The launcher updating itself: how it was installed, the download checked whole, and the new
//! one put in place of the old.

mod common;

use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use common::{english, scratch};
use launcher_model::launcher_update::NewLauncher;
use launcher_model::msg;
use launcher_model::paths::Platform;
use launcher_model::self_update::{Installed, Next, download, put, tidy};
use launcher_model::update::{Progress, UpdateError};
use sha2::{Digest, Sha256};

const TIMEOUT: Duration = Duration::from_secs(5);

/// One answer of the update host: its status, its headers, the size it names and what it sends
/// before it hangs up.
struct Answer {
    status: &'static str,
    headers: String,
    size: usize,
    sends: Vec<u8>,
}

fn whole(body: &[u8]) -> Answer {
    Answer {
        status: "200 OK",
        headers: String::new(),
        size: body.len(),
        sends: body.to_vec(),
    }
}

/// A host that gives these answers one after another; in the end, the `Range` each request
/// asked for.
fn host(answers: Vec<Answer>) -> (String, JoinHandle<Vec<Option<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/l.exe", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let asked = |answer: Answer| {
            let (mut stream, _) = listener.accept().unwrap();
            let lines: Vec<String> = BufReader::new(&stream)
                .lines()
                .map(Result::unwrap)
                .take_while(|l| !l.is_empty())
                .collect();
            write!(
                stream,
                "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n",
                answer.status, answer.size, answer.headers
            )
            .unwrap();
            // A launcher that has read enough may have hung up.
            let _ = stream.write_all(&answer.sends);
            lines.iter().find_map(|l| {
                let (name, value) = l.split_once(": ")?;
                (name.eq_ignore_ascii_case("range")).then(|| value.to_owned())
            })
        };
        answers.into_iter().map(asked).collect()
    });
    (url, handle)
}

/// The launcher `bytes`, to be had at `url`.
fn new_launcher(url: String, bytes: &[u8]) -> NewLauncher {
    NewLauncher {
        version: "2.0.0".into(),
        file: "l.exe".into(),
        url,
        size: bytes.len() as u64,
        sha256: (Sha256::digest(bytes).iter())
            .map(|b| format!("{b:02x}"))
            .collect(),
    }
}

/// More than one read of the socket.
fn program() -> Vec<u8> {
    (0..300_000u32).flat_map(u32::to_le_bytes).collect()
}

#[test]
fn a_whole_launcher_is_downloaded_and_counted() {
    let bytes = program();
    let (url, asked) = host(vec![whole(&bytes)]);
    let progress = Progress::default();
    let got = download(&new_launcher(url, &bytes), &progress, TIMEOUT).unwrap();
    assert_eq!(got, bytes);
    let size = bytes.len() as u64;
    assert_eq!(progress.bytes(), (size, size));
    assert_eq!(asked.join().unwrap(), [None]);
}

#[test]
fn one_cut_off_goes_on_from_where_it_stopped() {
    let bytes = program();
    let half = bytes.len() / 2;
    let (url, asked) = host(vec![
        Answer {
            sends: bytes[..half].to_vec(),
            ..whole(&bytes)
        },
        Answer {
            status: "206 Partial Content",
            headers: format!(
                "Content-Range: bytes {half}-{}/{}\r\n",
                bytes.len() - 1,
                bytes.len()
            ),
            ..whole(&bytes[half..])
        },
    ]);
    let got = download(&new_launcher(url, &bytes), &Progress::default(), TIMEOUT).unwrap();
    assert_eq!(got, bytes);
    assert_eq!(
        asked.join().unwrap(),
        [None, Some(format!("bytes={half}-"))]
    );
}

/// Bytes the signature does not speak for, a file too short or too long, a host's refusal: each
/// is tried twice and gives nothing.
#[test]
fn a_launcher_that_is_not_the_signed_one_is_refused() {
    let bytes = program();
    let mut changed = bytes.clone();
    changed[1000] ^= 1;
    let longer = [&bytes[..], b"more"].concat();
    let refusal = || Answer {
        status: "404 Not Found",
        ..whole(b"")
    };
    let cases: [(&str, [Answer; 2]); 4] = [
        ("changed", [whole(&changed), whole(&changed)]),
        ("longer", [whole(&longer), whole(&longer)]),
        ("empty", [whole(b""), whole(b"")]),
        ("not there", [refusal(), refusal()]),
    ];
    for (what, answers) in cases {
        let (url, asked) = host(answers.into());
        let got = download(&new_launcher(url, &bytes), &Progress::default(), TIMEOUT);
        assert!(
            matches!(&got, Err(UpdateError::Bundle { name, .. }) if name == "l.exe"),
            "{what}: {:?}",
            got.map(|b| b.len())
        );
        assert_eq!(asked.join().unwrap().len(), 2, "{what}");
    }
}

#[test]
fn a_launcher_changed_once_on_its_way_is_fetched_again() {
    let bytes = program();
    let mut changed = bytes.clone();
    changed[0] ^= 1;
    let (url, asked) = host(vec![whole(&changed), whole(&bytes)]);
    let got = download(&new_launcher(url, &bytes), &Progress::default(), TIMEOUT).unwrap();
    assert_eq!(got, bytes);
    assert_eq!(asked.join().unwrap(), [None, None], "from its start");
}

#[test]
fn a_download_told_to_stop_gives_nothing() {
    let bytes = program();
    let (url, asked) = host(vec![whole(&bytes)]);
    let progress = Progress::default();
    progress.stop();
    assert!(matches!(
        download(&new_launcher(url, &bytes), &progress, TIMEOUT),
        Err(UpdateError::Stopped)
    ));
    asked.join().unwrap();
}

/// The variables an AppImage's runtime sets, `None` for one not set.
fn vars(
    appdir: Option<&Path>,
    appimage: Option<&Path>,
) -> impl Fn(&str) -> Option<OsString> + use<> {
    let (dir, image) = (
        appdir.map(|p| p.as_os_str().to_owned()),
        appimage.map(|p| p.as_os_str().to_owned()),
    );
    move |name| match name {
        "APPDIR" => dir.clone(),
        "APPIMAGE" => image.clone(),
        _ => None,
    }
}

#[test]
fn an_appimage_is_known_by_its_own_variables() {
    let folder = scratch("self-appimage");
    let image = folder.join("Bugfield.AppImage");
    fs::write(&image, "x").unwrap();
    let mount = folder.join("mount");
    let exe = mount.join("bugfield-launcher");
    let of = |dir: Option<&Path>, image: Option<&Path>| {
        Installed::of(Platform::Unix, &exe, vars(dir, image))
    };
    assert_eq!(
        of(Some(&mount), Some(&image)),
        Some(Installed::AppImage(image.clone()))
    );
    // Started by another program that is an AppImage, whose variables it inherits.
    assert_eq!(of(Some(&folder.join("other")), Some(&image)), None);
    assert_eq!(of(None, Some(&image)), None);
    assert_eq!(of(Some(Path::new("")), Some(&image)), None);
    assert_eq!(of(Some(&mount), None), None);
    assert_eq!(of(Some(&mount), Some(&folder.join("gone.AppImage"))), None);
    assert_eq!(of(Some(&mount), Some(&folder)), None, "a folder");
    assert_eq!(
        of(Some(&mount), Some(Path::new("Bugfield.AppImage"))),
        None,
        "a name from nowhere"
    );
}

#[test]
fn an_installed_launcher_is_known_by_its_uninstaller() {
    let folder = scratch("self-installed");
    let exe = folder.join("bugfield-launcher.exe");
    let of = || Installed::of(Platform::Windows, &exe, |_| None);
    assert_eq!(of(), None, "copied or built there");
    fs::write(folder.join("uninstall.exe"), "x").unwrap();
    assert_eq!(of(), Some(Installed::Folder(folder.clone())));
    assert_eq!(
        Installed::of(Platform::Windows, Path::new("/"), |_| None),
        None
    );
}

/// What is in `folder`, by name.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[cfg(unix)]
#[test]
fn an_appimage_is_replaced_whole_and_stays_a_program() {
    use std::os::unix::fs::PermissionsExt;

    let folder = scratch("self-replace");
    let image = folder.join("My launcher.AppImage");
    fs::write(&image, "old").unwrap();
    fs::set_permissions(&image, fs::Permissions::from_mode(0o750)).unwrap();
    let next = put(
        &Installed::AppImage(image.clone()),
        b"new",
        Path::new("/nowhere"),
    )
    .unwrap();
    assert_eq!(
        next,
        Next {
            program: image.clone(),
            args: OsString::new()
        }
    );
    assert_eq!(fs::read(&image).unwrap(), b"new");
    let mode = fs::metadata(&image).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o750);
    assert_eq!(
        names(&folder),
        ["My launcher.AppImage"],
        "nothing beside it"
    );
}

#[cfg(unix)]
#[test]
fn an_appimage_in_a_protected_folder_stays_as_it_is() {
    use std::os::unix::fs::PermissionsExt;

    let folder = scratch("self-protected");
    let image = folder.join("l.AppImage");
    fs::write(&image, "old").unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    let result = put(&Installed::AppImage(image.clone()), b"new", &folder);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        matches!(&result, Err(UpdateError::Protected(p)) if *p == image.display().to_string()),
        "{result:?}"
    );
    assert_eq!(fs::read(&image).unwrap(), b"old");
    assert_eq!(names(&folder), ["l.AppImage"]);
}

/// Opened through a link, the file it leads to is replaced, and the link stays one.
#[cfg(unix)]
#[test]
fn a_link_to_an_appimage_still_leads_to_it() {
    let folder = scratch("self-link");
    let (apps, desktop) = (folder.join("apps"), folder.join("desktop"));
    fs::create_dir(&apps).unwrap();
    fs::create_dir(&desktop).unwrap();
    let (image, link) = (apps.join("l.AppImage"), desktop.join("launcher"));
    fs::write(&image, "old").unwrap();
    std::os::unix::fs::symlink(&image, &link).unwrap();
    let next = put(&Installed::AppImage(link.clone()), b"new", &folder).unwrap();
    assert_eq!(next.program, link);
    assert_eq!(fs::read_link(&link).unwrap(), image);
    assert_eq!(fs::read(&image).unwrap(), b"new");
    assert_eq!(
        (names(&apps), names(&desktop)),
        (vec!["l.AppImage".into()], vec!["launcher".into()])
    );
}

/// A file of the player's with the name the update would use beside the AppImage is left alone,
/// and so is everything else there.
#[test]
fn the_players_files_beside_an_appimage_stay() {
    let folder = scratch("self-beside");
    let image = folder.join("l.AppImage");
    let mine = [
        (image.clone(), "old"),
        (folder.join("l.AppImage.new"), "mine"),
        (folder.join("saves.zip"), "mine too"),
    ];
    for (path, text) in &mine {
        fs::write(path, text).unwrap();
    }
    let result = put(&Installed::AppImage(image.clone()), b"new", &folder);
    assert!(matches!(result, Err(UpdateError::Game(_))), "{result:?}");
    for (path, text) in &mine {
        assert_eq!(fs::read_to_string(path).unwrap(), *text, "{path:?}");
    }
    fs::remove_file(folder.join("l.AppImage.new")).unwrap();
    put(&Installed::AppImage(image.clone()), b"new", &folder).unwrap();
    assert_eq!(names(&folder), ["l.AppImage", "saves.zip"]);
    assert_eq!(
        fs::read_to_string(folder.join("saves.zip")).unwrap(),
        "mine too"
    );
}

#[test]
fn an_appimage_that_is_gone_is_an_error() {
    let folder = scratch("self-gone");
    let result = put(
        &Installed::AppImage(folder.join("l.AppImage")),
        b"new",
        &folder,
    );
    assert!(matches!(result, Err(UpdateError::Game(_))), "{result:?}");
    assert_eq!(names(&folder), [""; 0]);
}

#[test]
fn the_installer_goes_over_the_launchers_own_folder() {
    let data = scratch("self-setup").join("Bugfield");
    let folder = PathBuf::from(r"C:\Games\Bugfield Launcher");
    let next = put(&Installed::Folder(folder), b"setup", &data).unwrap();
    assert_eq!(next.program, data.join("Bugfield-Launcher-setup.exe"));
    // The folder last and without quotes, as NSIS reads it.
    assert_eq!(next.args, r"/UPDATE /D=C:\Games\Bugfield Launcher");
    assert_eq!(fs::read(&next.program).unwrap(), b"setup");
    assert_eq!(names(&data), ["Bugfield-Launcher-setup.exe"]);

    // The next start clears it away, and nothing else.
    fs::write(data.join("logins.toml"), "mine").unwrap();
    tidy(&data);
    tidy(&data);
    assert_eq!(names(&data), ["logins.toml"]);
}

#[test]
fn the_texts_of_an_update() {
    assert_eq!(
        english(&msg::new_launcher_coming("40")),
        "Updating launcher: 40%"
    );
    assert_eq!(
        english(&msg::new_launcher_wait()),
        "Close the game and let downloads finish, then update the launcher."
    );
    assert_eq!(
        english(&msg::new_launcher_failed("It is full.")),
        "The launcher was not updated. It is full."
    );
}
