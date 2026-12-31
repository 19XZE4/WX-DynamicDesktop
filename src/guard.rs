//! Keeps one bad moment from leaving the desktop without its sky: after a crash, or when the
//! loop hangs for good (graphics drivers do both), the app starts itself again. Not without
//! end: a few times an hour at most, and from the second time on without the graphics card.
//! Owner: the skeleton.

use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::log;

/// How this copy was started, if by itself: `--again 2` is the second time in a row.
pub const AGAIN: &str = "--again";
const MOST: u32 = 3;
/// Trouble after running this long has nothing to do with the last time.
const SETTLED: Duration = Duration::from_secs(3600);
/// The loop comes round every second. Longer than compiling the shaders takes on a slow PC.
const LOOK: Duration = Duration::from_secs(5);
const LOOKS: u32 = 24;
/// Enough for the lock screen to finish, which has 5 seconds.
const LEAVE: Duration = Duration::from_secs(12);

static STARTED: OnceLock<Instant> = OnceLock::new();
/// How many times in a row the app has had to start itself again.
static TIMES: AtomicU32 = AtomicU32::new(0);
static BEAT: AtomicU32 = AtomicU32::new(0);
static LEAVING: AtomicBool = AtomicBool::new(false);
static DONE: AtomicBool = AtomicBool::new(false);

/// Reads the command line. True if this copy takes over from one that failed.
pub fn takes_over(args: &[String]) -> bool {
    let times = match args {
        [key, times, ..] if key == AGAIN => times.parse().unwrap_or(MOST),
        _ => 0,
    };
    TIMES.store(times, SeqCst);
    times > 0
}

/// Whether the graphics card is best left alone, because starting again has not helped.
pub fn avoid_graphics_card() -> bool {
    TIMES.load(SeqCst) >= 2
}

/// The next number in a row, or None when it is time to give up.
fn next(times: u32, lived: Duration) -> Option<u32> {
    let next = if lived > SETTLED { 1 } else { times + 1 };
    (next <= MOST).then_some(next)
}

/// Call after the log is there.
pub fn start() {
    STARTED.get_or_init(Instant::now);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        hook(info);
        start_again();
    }));
    system::catch_crashes();
    let watch = || {
        let (mut last, mut still) = (BEAT.load(SeqCst), 0);
        // Counts looks, not time, because the PC may sleep in between.
        loop {
            std::thread::sleep(LOOK);
            let now = BEAT.load(SeqCst);
            still = if now == last { still + 1 } else { 0 };
            last = now;
            if still == LOOKS && !LEAVING.load(SeqCst) {
                log::write("the app hangs");
                if start_again() {
                    system::end(1);
                }
            }
        }
    };
    if let Err(error) = std::thread::Builder::new().name("guard".into()).spawn(watch) {
        log::write(&format!("no thread to watch for hangs: {error}"));
    }
}

/// The loop is alive.
pub fn beat() {
    BEAT.fetch_add(1, SeqCst);
}

/// Starts another copy, which waits until this one is gone.
fn start_again() -> bool {
    if LEAVING.load(SeqCst) || system::shutting_down() || DONE.swap(true, SeqCst) {
        return false;
    }
    let lived = STARTED.get().map_or(Duration::ZERO, Instant::elapsed);
    let Some(times) = next(TIMES.load(SeqCst), lived) else {
        log::write("not starting again, it has not helped");
        return false;
    };
    let started = std::env::current_exe().and_then(|exe| {
        let quiet = Stdio::null;
        Command::new(exe).args([AGAIN, &times.to_string()]).stdin(quiet()).stdout(quiet()).stderr(quiet()).spawn()
    });
    match started {
        Ok(_) => log::write(&format!("starting again, time {times}")),
        Err(ref error) => log::write(&format!("could not start again: {error}")),
    }
    started.is_ok()
}

/// The person quits. A driver that hangs while it is let go of must not keep the app around,
/// because then it could not be started again.
pub fn leaving() {
    LEAVING.store(true, SeqCst);
    let _ = std::thread::Builder::new().spawn(|| {
        std::thread::sleep(LEAVE);
        log::write("closing took too long");
        system::end(0);
    });
}

/// Ends the app at once, without the farewells of drivers and other libraries.
pub fn end() -> ! {
    system::end(0);
    std::process::exit(0)
}

#[cfg(windows)]
mod system {
    use windows::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
    use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};

    pub fn catch_crashes() {
        unsafe extern "system" fn crashed(info: *const EXCEPTION_POINTERS) -> i32 {
            if let Some(record) = info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) {
                crate::log::write(&format!(
                    "CRASH: {:#x} at {:?}", record.ExceptionCode.0, record.ExceptionAddress
                ));
            }
            super::start_again();
            1 // EXCEPTION_EXECUTE_HANDLER: ends the app without a word.
        }
        unsafe { SetUnhandledExceptionFilter(Some(crashed)) };
    }

    pub fn shutting_down() -> bool {
        unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
    }

    pub fn end(code: u32) {
        unsafe {
            let _ = TerminateProcess(GetCurrentProcess(), code);
        }
    }
}

#[cfg(not(windows))]
mod system {
    pub fn catch_crashes() {}
    pub fn shutting_down() -> bool {
        false
    }
    pub fn end(_: u32) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_up_when_it_does_not_help() {
        let soon = Duration::from_secs(90);
        assert_eq!(next(0, soon), Some(1));
        assert_eq!(next(2, soon), Some(3));
        assert_eq!(next(3, soon), None);
        assert_eq!(next(3, SETTLED * 2), Some(1));
        assert_eq!(next(u32::MAX - 1, soon), None);
    }
}
