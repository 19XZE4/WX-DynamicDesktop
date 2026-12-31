//! A small log, restarted on every launch, for working out what went wrong on a PC
//! nobody can attach a debugger to.

use std::fs::{create_dir_all, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

struct Log {
    file: Option<File>,
    start: Instant,
}

pub const MAIN: &str = "log.txt";

static LOG: Mutex<Option<Log>> = Mutex::new(None);

pub fn path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("WX-DynamicDesktop").join(MAIN)
}

/// The preview logs to its own file, because the wallpaper may be running beside it.
pub fn init(name: &str) {
    let path = path().with_file_name(name);
    if let Some(dir) = path.parent() {
        let _ = create_dir_all(dir);
    }
    *LOG.lock().unwrap() = Some(Log { file: File::create(path).ok(), start: Instant::now() });
    std::panic::set_hook(Box::new(|info| write(&format!("PANIC: {info}"))));
}

pub fn write(line: &str) {
    // try_lock: the panic hook must never deadlock on a lock its own thread holds.
    if let Ok(mut guard) = LOG.try_lock() {
        if let Some(log) = guard.as_mut() {
            let at = log.start.elapsed().as_secs_f32();
            if let Some(file) = log.file.as_mut() {
                let _ = writeln!(file, "[{at:9.3}] {line}");
            }
        }
    }
}
