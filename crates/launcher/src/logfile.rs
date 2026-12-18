//! A log file in the launcher's data folder (launcher_model::paths::log_file): errors and
//! warnings, and any panic, so a problem on a player's PC leaves its reason behind. The last
//! run's log is kept beside it.

use std::fs::{self, File};
use std::io::Write;
use std::sync::Mutex;

use launcher_model::paths::{PREVIOUS_LOG_FILE, default_log_file};

struct FileLog(Mutex<File>);

impl log::Log for FileLog {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata())
            && let Ok(mut file) = self.0.lock()
        {
            let _ = writeln!(
                file,
                "{} {}: {}",
                record.level(),
                record.target(),
                record.args()
            );
        }
    }

    fn flush(&self) {
        if let Ok(mut file) = self.0.lock() {
            let _ = file.flush();
        }
    }
}

/// Starts the log, keeping the last run's as the previous one, and writes any panic to it
/// before the default report. With no data folder, or one that cannot be written, there is
/// no log.
pub fn start() {
    let Some(path) = default_log_file() else {
        return;
    };
    if let Some(folder) = path.parent() {
        let _ = fs::create_dir_all(folder);
        let _ = fs::rename(&path, folder.join(PREVIOUS_LOG_FILE));
    }
    let Ok(file) = File::create(&path) else {
        return;
    };
    if log::set_boxed_logger(Box::new(FileLog(Mutex::new(file)))).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!(
            "panic: {info}\n{}",
            std::backtrace::Backtrace::force_capture()
        );
        log::logger().flush();
        default(info);
    }));
}
