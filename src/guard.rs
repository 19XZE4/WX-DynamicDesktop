//! Keeps one bad moment from leaving the desktop without its sky: after a crash, or when the
//! loop hangs for good (graphics drivers do both), the app starts itself again. Not without
//! end: a few times an hour at most, and from the second time on without the graphics card.
//! When that does not help either, one last copy puts the ordinary wallpaper back and ends.
//! Owner: the skeleton.

use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::OnceLock;
use std::thread::Thread;
use std::time::{Duration, Instant};

use crate::log;

/// How this copy was started, if by itself: `--again 2` is the second time in a row.
pub const AGAIN: &str = "--again";
const MOST: u32 = 3;
/// Trouble after running this long has nothing to do with the last time.
const SETTLED: Duration = Duration::from_secs(3600);
/// The loop comes round every second.
const LOOK: Duration = Duration::from_secs(5);
/// This many looks without a turn mean that it hangs. Not much longer, because windows of
/// ours that hang can hold up Explorer, which they are inside of.
const LOOKS: u32 = 8;
/// The same while there is a good reason to wait: the first picture, for which a slow PC has
/// to compile the shaders, and an Explorer that hangs by itself and holds us up.
const PATIENT: u32 = 24;
/// How long a thread that failed waits to be ended.
const LAST_WAIT: Duration = Duration::from_secs(10);
/// Enough for the lock screen to finish, which has 5 seconds.
const LEAVE: Duration = Duration::from_secs(12);

static STARTED: OnceLock<Instant> = OnceLock::new();
/// How many times in a row the app has had to start itself again.
static TIMES: AtomicU32 = AtomicU32::new(0);
static BEAT: AtomicU32 = AtomicU32::new(0);
static LEAVING: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);
static WATCHER: OnceLock<Thread> = OnceLock::new();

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

/// This copy is only there to put the ordinary wallpaper back.
pub fn given_up() -> bool {
    TIMES.load(SeqCst) > MOST
}

/// Time for whatever it was to pass, such as a graphics driver being replaced. The last time,
/// also forgets what was saved, in case that is the reason. It is all made again.
pub fn before_trying_again() {
    let times = TIMES.load(SeqCst);
    if times == MOST {
        for name in ["shaders.bin", "weather.json"] {
            let _ = std::fs::remove_file(log::path().with_file_name(name));
        }
    }
    std::thread::sleep(Duration::from_secs(match times {
        0 | 1 => 0,
        2 => 5,
        _ => 15,
    }));
}

/// The next number in a row.
fn next(times: u32, lived: Duration) -> u32 {
    if lived > SETTLED { 1 } else { times.saturating_add(1) }
}

/// Call after the log is there.
pub fn start() {
    STARTED.get_or_init(Instant::now);
    match std::thread::Builder::new().name("guard".into()).spawn(watch) {
        Ok(watcher) => drop(WATCHER.set(watcher.thread().clone())),
        Err(error) => log::write(&format!("no thread to watch for hangs: {error}")),
    }
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        hook(info);
        failed();
    }));
    system::catch_crashes(TIMES.load(SeqCst));
}

fn watch() {
    let (mut last, mut still) = (BEAT.load(SeqCst), 0);
    // Counts looks, not time, because the PC may sleep in between.
    loop {
        std::thread::park_timeout(LOOK);
        if FAILED.load(SeqCst) {
            system::describe_crash();
            start_again();
        }
        let now = BEAT.load(SeqCst);
        still = if now == last { still + 1 } else { 0 };
        last = now;
        // Leaving has a time limit of its own.
        if still < LOOKS || LEAVING.load(SeqCst) {
            continue;
        }
        if still >= PATIENT || now > 1 && !system::explorer_hangs() {
            log::write(&format!("the app hangs, after turn {now}"));
            start_again();
        }
    }
}

/// For a thread that is beyond help. It may be out of stack, or hold a lock that starting a
/// process needs, so it leaves the work to the watching thread. Returns if that is stuck too.
fn failed() {
    FAILED.store(true, SeqCst);
    if let Some(watcher) = WATCHER.get() {
        watcher.unpark();
        std::thread::sleep(LAST_WAIT);
    }
}

/// The loop is alive.
pub fn beat() {
    let _turn = BEAT.fetch_add(1, SeqCst) + 1;
    #[cfg(feature = "force-failures")]
    force::at_turn(_turn);
}

/// Ends this copy, after starting another that waits until this one is gone.
fn start_again() -> ! {
    if !LEAVING.load(SeqCst) && !system::shutting_down() {
        let lived = STARTED.get().map_or(Duration::ZERO, Instant::elapsed);
        let times = next(TIMES.load(SeqCst), lived);
        log::write(&format!("starting again, time {times}"));
        let started = std::env::current_exe().and_then(|exe| {
            let quiet = Stdio::null;
            Command::new(exe).args([AGAIN, &times.to_string()]).stdin(quiet()).stdout(quiet()).stderr(quiet()).spawn()
        });
        if let Err(error) = started {
            log::write(&format!("could not start again: {error}"));
        }
    }
    system::end(1);
    std::process::exit(1)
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
    system::left();
    #[cfg(feature = "force-failures")]
    force::at_close();
}

/// Ends the app at once, without the farewells of drivers and other libraries.
pub fn end() -> ! {
    system::end(0);
    std::process::exit(0)
}

#[cfg(windows)]
mod system {
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::SeqCst};

    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
    use windows::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
        GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    };
    use windows::Win32::System::Recovery::{
        RegisterApplicationRestart, UnregisterApplicationRestart, RESTART_NO_HANG, RESTART_NO_PATCH, RESTART_NO_REBOOT,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetSystemMetrics, IsHungAppWindow, SM_SHUTTINGDOWN};

    static CODE: AtomicU32 = AtomicU32::new(0);
    static PLACE: AtomicIsize = AtomicIsize::new(0);

    pub fn catch_crashes(times: u32) {
        unsafe extern "system" fn crashed(info: *const EXCEPTION_POINTERS) -> i32 {
            if let Some(record) = info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) {
                PLACE.store(record.ExceptionAddress as isize, SeqCst);
                CODE.store(record.ExceptionCode.0 as u32, SeqCst);
            }
            super::failed();
            1 // EXCEPTION_EXECUTE_HANDLER: ends the app without a word.
        }
        // Some crashes, such as a damaged heap, end the app before it can do anything. Then
        // Windows may start it again, if it had been running for a minute.
        let line = HSTRING::from(format!("{} {}", super::AGAIN, times.saturating_add(1)));
        unsafe {
            SetUnhandledExceptionFilter(Some(crashed));
            let _ = RegisterApplicationRestart(&line, RESTART_NO_HANG | RESTART_NO_PATCH | RESTART_NO_REBOOT);
        }
    }

    pub fn left() {
        unsafe {
            let _ = UnregisterApplicationRestart();
        }
    }

    /// Which exe or dll it happened in, and where: that names a faulty graphics driver.
    pub fn describe_crash() {
        let (code, place) = (CODE.load(SeqCst), PLACE.load(SeqCst));
        if code == 0 {
            return; // It was a panic, which is in the log already.
        }
        // First without the name, because looking that up can get stuck after a crash.
        crate::log::write(&format!("CRASH: {code:#x} at {place:#x}"));
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        let (mut module, mut name) = (HMODULE::default(), [0u16; 260]);
        unsafe {
            if GetModuleHandleExW(flags, PCWSTR(place as *const u16), &mut module).is_ok() {
                let len = GetModuleFileNameW(Some(module), &mut name) as usize;
                let offset = place - module.0 as isize;
                crate::log::write(&format!("which is {}+{offset:#x}", String::from_utf16_lossy(&name[..len])));
            }
        }
    }

    pub fn explorer_hangs() -> bool {
        unsafe { FindWindowW(w!("Progman"), None).is_ok_and(|p| IsHungAppWindow(p).as_bool()) }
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
    pub fn catch_crashes(_: u32) {}
    pub fn left() {}
    pub fn describe_crash() {}
    pub fn explorer_hangs() -> bool {
        false
    }
    pub fn shutting_down() -> bool {
        false
    }
    pub fn end(_: u32) {}
}

/// Failures on demand for `ci/guard-test.sh`: WXDD_FAIL="<kind> <turn> [once]".
#[cfg(feature = "force-failures")]
mod force {
    use super::*;

    fn asked() -> Option<(String, u32)> {
        let text = std::env::var("WXDD_FAIL").ok()?;
        let words: Vec<&str> = text.split(' ').collect();
        let again = words.len() > 2 && TIMES.load(SeqCst) > 0;
        (!again).then(|| (words[0].into(), words[1].parse().unwrap()))
    }

    pub fn at_turn(turn: u32) {
        match asked() {
            Some((kind, at)) if at == turn => match kind.as_str() {
                "hang" => std::thread::sleep(Duration::MAX),
                "panic" => panic!("on purpose"),
                "thread" => drop(std::thread::spawn(|| panic!("on purpose, elsewhere"))),
                "crash" => unsafe { std::ptr::null_mut::<u32>().write_volatile(1) },
                "stack" => drop(deeper(1)),
                #[cfg(windows)]
                "close" => unsafe { windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0) },
                _ => {}
            },
            _ => {}
        }
    }

    pub fn at_close() {
        if asked().is_some_and(|(kind, _)| kind == "close") {
            std::thread::sleep(Duration::MAX);
        }
    }

    #[allow(unconditional_recursion)]
    fn deeper(n: u64) -> u64 {
        let room = std::hint::black_box([n; 512]);
        deeper(n + 1) + room[5]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_up_when_it_does_not_help() {
        let soon = Duration::from_secs(90);
        assert_eq!(next(0, soon), 1);
        assert_eq!(next(MOST, SETTLED * 2), 1);
        assert!(next(u32::MAX, soon) > MOST);
        assert!(takes_over(&[AGAIN.into(), next(MOST - 1, soon).to_string()]) && !given_up());
        assert!(takes_over(&[AGAIN.into(), next(MOST, soon).to_string()]) && given_up());
        assert!(!takes_over(&[]) && !given_up());
    }
}
