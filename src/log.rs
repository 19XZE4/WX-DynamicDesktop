//! A small log for working out what went wrong on a PC nobody can attach a debugger to.
//! It starts again on every launch and when it gets long. The one before stays beside it as
//! log.old.txt, so that starting the app again after a crash does not wipe out the reason.

use std::fs::{create_dir_all, rename, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

struct Log {
    path: PathBuf,
    file: Option<File>,
    /// Bytes in the file.
    length: usize,
    start: Instant,
}

pub const MAIN: &str = "log.txt";
/// The app runs for weeks; at this many bytes the log starts again.
const LONGEST: usize = 1 << 20;

static LOG: Mutex<Option<Log>> = Mutex::new(None);

impl Log {
    fn new(path: PathBuf) -> Log {
        let mut log = Log { path, file: None, length: 0, start: Instant::now() };
        log.start_file();
        log
    }

    fn start_file(&mut self) {
        // Closed first, because Windows does not always rename an open file.
        self.file = None;
        self.length = 0;
        let _ = rename(&self.path, self.path.with_extension("old.txt"));
        self.file = File::create(&self.path).ok();
    }

    fn write(&mut self, line: &str) {
        if self.length >= LONGEST {
            self.start_file();
        }
        let line = format!("[{:9.3}] {line}\n", self.start.elapsed().as_secs_f32());
        self.length += line.len();
        if let Some(file) = self.file.as_mut() {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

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
    *LOG.lock().unwrap() = Some(Log::new(path));
    std::panic::set_hook(Box::new(|info| write(&format!("PANIC: {info}"))));
}

pub fn write(line: &str) {
    // try_lock: the panic hook must never deadlock on a lock its own thread holds.
    if let Ok(mut guard) = LOG.try_lock() {
        if let Some(log) = guard.as_mut() {
            log.write(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{read_to_string, remove_dir_all};

    #[test]
    fn keeps_the_last_run_and_never_grows_without_end() {
        let folder = std::env::temp_dir().join(format!("wx-log-{}", std::process::id()));
        create_dir_all(&folder).unwrap();
        let (new, old) = (folder.join("log.txt"), folder.join("log.old.txt"));

        Log::new(new.clone()).write("PANIC: the reason");
        let mut log = Log::new(new.clone());
        log.write("started again");
        assert!(read_to_string(&old).unwrap().contains("PANIC: the reason"));
        assert!(!read_to_string(&new).unwrap().contains("PANIC"));

        let line = "x".repeat(1000);
        for _ in 0..3 * LONGEST / 1000 {
            log.write(&line);
        }
        for file in [&new, &old] {
            assert!(std::fs::metadata(file).unwrap().len() < LONGEST as u64 + 2000);
        }
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2);
        remove_dir_all(folder).unwrap();
    }
}
