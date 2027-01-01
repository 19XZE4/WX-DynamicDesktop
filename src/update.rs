//! Keeps the app up to date: looks for a newer version twice a day, downloads its installer,
//! and runs it without windows at a moment when nobody is looking at the desktop.
//!
//! Each release holds the installer and `update.txt`, which installer/build.sh writes:
//!
//!     version = 0.1.250
//!     size = 4400000
//!     sha256 = 64 hexadecimal digits
//!
//! Both come from the address in WXDD_UPDATES when the app was built; without one it never
//! looks. The encrypted connection is what vouches for them. The sum is there for downloads
//! that arrive damaged, or while a release is being replaced.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::live::http::Url;
use crate::log;

/// The folder on the web, ending in a slash.
const FEED: Option<&str> = option_env!("WXDD_UPDATES");
const MINE: &str = env!("WXDD_VERSION");
const NOTE: &str = "update.txt";
const SETUP: &str = "WX-DynamicDesktop-setup.exe";

/// After starting, when the PC has other things to do.
const FIRST: Duration = Duration::from_secs(if cfg!(feature = "faults") { 3 } else { 120 });
const EVERY: Duration = Duration::from_secs(12 * 3600);
/// After no answer, or an install that did not happen.
const AGAIN: Duration = Duration::from_secs(3600);
/// The app should have been closed by then, even if it took the installer a few tries.
const INSTALLING: Duration = Duration::from_secs(120);
/// How often to try to install one version without being asked.
const TRIES: u32 = 3;
/// An installer is about 5 MB.
const LARGEST: usize = 64 << 20;

/// What the menu shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Busy,
    Ready(String),
}

/// What is going on in the app, for the choice of when to install.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    /// The person lets it install by itself.
    pub on: bool,
    /// No picture was drawn yet.
    pub starting: bool,
    /// Nobody can see the desktop.
    pub unseen: bool,
    /// Something would be lost by closing the app.
    pub engaged: bool,
}

/// What `update.txt` says.
#[derive(Clone, Debug, PartialEq)]
struct Release {
    version: [u32; 3],
    size: usize,
    sha256: [u8; 32],
}

impl Release {
    fn parse(text: &str) -> Option<Release> {
        let value = |name: &str| {
            text.lines().filter_map(|l| l.split_once('=')).find(|(key, _)| key.trim() == name).map(|(_, v)| v.trim())
        };
        let hex = value("sha256").filter(|h| h.len() == 64 && h.is_ascii())?;
        let mut sha256 = [0; 32];
        for (i, byte) in sha256.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
        }
        let size = value("size")?.parse().ok().filter(|s| (1..=LARGEST).contains(s))?;
        Some(Release { version: version(value("version")?)?, size, sha256 })
    }

    fn format(&self) -> String {
        let hex: String = self.sha256.iter().map(|b| format!("{b:02x}")).collect();
        format!("version = {}\nsize = {}\nsha256 = {hex}\n", self.name(), self.size)
    }

    fn name(&self) -> String {
        let [a, b, c] = self.version;
        format!("{a}.{b}.{c}")
    }

    fn is_newer(&self) -> bool {
        version(MINE).is_some_and(|mine| self.version > mine)
    }

    fn fits(&self, setup: &[u8]) -> bool {
        setup.len() == self.size && sha256(setup) == Some(self.sha256)
    }
}

fn version(text: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = text.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// A file of the release.
fn address(feed: &str, file: &str) -> Option<Url> {
    let (kind, rest) = feed.split_once("://")?;
    let secure = match kind {
        "https" => true,
        // Only for installer/update-test.sh.
        "http" if rest.starts_with("127.0.0.1:") => false,
        _ => return None,
    };
    let (host, folder) = rest.split_once('/')?;
    let (host, port) = match host.split_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (host, if secure { 443 } else { 80 }),
    };
    Some(Url { secure, host: host.into(), port, path: format!("/{folder}{file}"), named: true })
}

#[derive(Default)]
struct State {
    /// Updates are possible in this copy.
    able: bool,
    /// Looking or downloading, on a thread of its own.
    busy: bool,
    /// The person asked, so install at once and say how it went.
    asked: bool,
    next_look: Option<Instant>,
    /// Downloaded and waiting.
    ready: Option<Release>,
    /// How often installing that was tried.
    tries: u32,
    /// When the installer was started.
    started: Option<Instant>,
    /// No installing by itself before this.
    rest: Option<Instant>,
    news: Option<String>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, PartialEq)]
enum Step {
    Nothing,
    Look,
    Install,
}

impl State {
    /// What to do now.
    fn step(&mut self, now: Instant, moment: Moment) -> Step {
        if !self.able || self.busy {
            return Step::Nothing;
        }
        if let Some(started) = self.started {
            if now < started + INSTALLING {
                return Step::Nothing;
            }
            self.gave_up(now);
        }
        let rested = self.rest.is_none_or(|until| now >= until);
        if self.ready.is_some() {
            // At the start only once, or a version that won't install would hold up every start.
            let chance = moment.unseen || moment.starting && self.tries == 0;
            let may = moment.on && chance && !moment.engaged && rested && self.tries < TRIES;
            if self.asked || may {
                return Step::Install;
            }
        }
        let due = self.next_look.is_some_and(|next| now >= next);
        if self.asked || due && moment.on { Step::Look } else { Step::Nothing }
    }

    /// The installer ran, and this version is still here.
    fn gave_up(&mut self, now: Instant) {
        self.started = None;
        self.rest = Some(now + AGAIN);
        self.say("The new version could not be installed. See the log.");
    }

    /// Only the person who asked wants to hear about it.
    fn say(&mut self, text: &str) {
        if std::mem::take(&mut self.asked) {
            self.news = Some(text.into());
        }
    }
}

/// From the menu: look now, and install what there is.
pub fn ask() {
    if let Some(state) = state().as_mut() {
        state.asked = true;
    }
}

/// None if this copy can't be updated.
pub fn status() -> Option<Status> {
    let state = state();
    let state = state.as_ref().filter(|s| s.able)?;
    Some(match &state.ready {
        _ if state.busy || state.started.is_some() => Status::Busy,
        Some(release) => Status::Ready(release.name()),
        None => Status::Idle,
    })
}

fn folder() -> PathBuf {
    log::path().with_file_name("update")
}

/// The note beside the installer, with one line more.
fn write_note(folder: &Path, release: &Release, tries: u32) -> std::io::Result<()> {
    std::fs::write(folder.join(NOTE), format!("{}tries = {tries}\n", release.format()))
}

fn read_note(folder: &Path) -> Option<(Release, u32)> {
    let text = std::fs::read_to_string(folder.join(NOTE)).ok()?;
    let tries = text.lines().find_map(|l| l.strip_prefix("tries = ")?.parse().ok());
    // Without that line the note was cut short.
    Some((Release::parse(&text)?, tries?))
}

/// Keeps a download for later. The note comes last: without one the installer does not count.
fn keep(folder: &Path, release: &Release, setup: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let _ = std::fs::remove_file(folder.join(NOTE));
    std::fs::write(folder.join(SETUP), setup)?;
    write_note(folder, release, 0)
}

#[cfg(windows)]
pub use system::{installing, start, turn, window_open};

#[cfg(windows)]
mod system {
    use std::os::windows::fs::OpenOptionsExt;
    use std::cell::RefCell;
    use std::process::{Child, Command};

    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

    use super::*;
    use crate::live::http;

    thread_local! {
        /// The installer, while it runs.
        static SETUP_RUNS: RefCell<Option<Child>> = const { RefCell::new(None) };
    }

    /// The new version is about to take over.
    pub fn installing() -> bool {
        state().as_ref().is_some_and(|s| s.started.is_some())
    }

    /// Whether the installer put this copy here. Any other is left alone.
    fn installed() -> bool {
        std::env::current_exe().is_ok_and(|exe| exe.with_file_name("uninstall.exe").exists())
    }

    /// Call once, before the loop.
    pub fn start() {
        if FEED.is_none() || !installed() {
            return;
        }
        let mut new = State { able: true, next_look: Some(Instant::now() + FIRST), ..State::default() };
        if let Some((release, tries)) = read_note(&folder()) {
            if release.is_newer() {
                log::write(&format!("version {} is waiting to be installed", release.name()));
                (new.ready, new.tries) = (Some(release), tries);
            }
        }
        *state() = Some(new);
    }

    /// The preview or the measurement, which the installer would close.
    pub fn window_open() -> bool {
        unsafe { FindWindowW(w!("WXPreview"), None).is_ok() || FindWindowW(w!("WXMeasure"), None).is_ok() }
    }

    /// Does what is due. Returns what to tell the person, if anything.
    pub fn turn(now: Instant, moment: Moment) -> Option<String> {
        let mut state = state();
        let state = state.as_mut()?;
        // It closes this app first, so one that has ended already did not get that far.
        let code = SETUP_RUNS.with_borrow_mut(|c| c.as_mut()?.try_wait().ok()?);
        if let Some(code) = code {
            SETUP_RUNS.set(None);
            log::write(&format!("the installer gave up: {code}"));
            state.gave_up(now);
        }
        match state.step(now, moment) {
            Step::Nothing => {}
            Step::Look => {
                state.busy = true;
                let known = state.ready.clone();
                let thread = std::thread::Builder::new().name("update".into());
                if let Err(error) = thread.spawn(move || finish(look(known))) {
                    state.busy = false;
                    state.next_look = Some(now + AGAIN);
                    log::write(&format!("no thread to look for updates: {error}"));
                }
            }
            Step::Install => {
                let Some(release) = state.ready.clone() else { return None };
                state.tries += 1;
                match install(&release, state.tries) {
                    Ok(setup) => {
                        SETUP_RUNS.set(Some(setup));
                        state.started = Some(now);
                    }
                    Err(error) => {
                        log::write(&format!("version {} not installed: {error}", release.name()));
                        // Look again, which brings a good copy.
                        let _ = std::fs::remove_dir_all(folder());
                        (state.ready, state.tries) = (None, 0);
                        state.next_look = Some(now + AGAIN);
                        state.say("The new version could not be installed. See the log.");
                    }
                }
            }
        }
        state.news.take()
    }

    fn finish(found: Result<Option<Release>, String>) {
        let mut state = state();
        let Some(state) = state.as_mut() else { return };
        state.busy = false;
        let now = Instant::now();
        state.next_look = Some(now + if found.is_ok() { EVERY } else { AGAIN });
        match found {
            Ok(Some(release)) => {
                // `asked` stays, so the next turn installs it.
                if state.ready.as_ref() != Some(&release) {
                    (state.ready, state.tries, state.rest) = (Some(release), 0, None);
                }
            }
            Ok(None) => {
                // Also when a release was taken back.
                (state.ready, state.tries) = (None, 0);
                state.say("You have the latest version.");
            }
            Err(error) => {
                log::write(&format!("no update: {error}"));
                state.say("Could not look for a new version. Try again later.");
            }
        }
    }

    /// Looks for a newer version and downloads it, unless it is the one that waits already.
    fn look(known: Option<Release>) -> Result<Option<Release>, String> {
        let feed = FEED.unwrap_or_default();
        let url = |file| address(feed, file).ok_or("the address is not valid");
        let note = http::get(&url(NOTE)?).map_err(|e| e.to_string())?;
        let release = Release::parse(&note.body).ok_or("the note about the latest version can't be read")?;
        if !release.is_newer() {
            let _ = std::fs::remove_dir_all(folder());
            return Ok(None);
        }
        if known.as_ref() == Some(&release) {
            return Ok(known);
        }
        let name = release.name();
        log::write(&format!("downloading version {name}"));
        let patience = Duration::from_secs(15 * 60);
        let (setup, _) = http::bytes(&url(SETUP)?, release.size + 1, patience).map_err(|e| e.to_string())?;
        if !release.fits(&setup) {
            return Err(format!("version {name} arrived damaged, {} of {} bytes", setup.len(), release.size));
        }
        keep(&folder(), &release, &setup).map_err(|e| format!("version {name} not saved: {e}"))?;
        log::write(&format!("version {name} is ready to install"));
        Ok(Some(release))
    }

    fn install(release: &Release, tries: u32) -> std::io::Result<Child> {
        let (folder, name) = (folder(), release.name());
        let path = folder.join(SETUP);
        // Shared for reading only, so that it stays as checked until it runs.
        let mut file = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path)?;
        let mut setup = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut setup)?;
        if !release.fits(&setup) {
            return Err(std::io::Error::other("the download is damaged"));
        }
        // Counted before, because this copy may not be there afterwards.
        write_note(&folder, release, tries)?;
        log::write(&format!("installing version {name}"));
        Command::new(&path).arg("/S").current_dir(std::env::temp_dir()).spawn()
    }
}

#[cfg(windows)]
fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut sum = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut sum) }.is_ok().then_some(sum)
}

#[cfg(not(windows))]
fn sha256(_: &[u8]) -> Option<[u8; 32]> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUM: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn release(version: [u32; 3]) -> Release {
        Release { version, size: 3, sha256: [7; 32] }
    }

    #[test]
    fn reads_the_note_and_nothing_less() {
        let good = format!("version = 0.1.250\r\nsize = 3\r\nsha256 = {SUM}\r\n");
        let read = Release::parse(&good).unwrap();
        assert_eq!((read.version, read.size, read.sha256[0]), ([0, 1, 250], 3, 0xba));
        assert_eq!(Release::parse(&read.format()), Some(read.clone()));
        if cfg!(windows) {
            assert!(read.fits(b"abc") && !read.fits(b"abd") && !read.fits(b"abcd"));
        }
        for (from, to) in [("0.1.250", "0.1"), ("0.1.250", "0.1.x"), ("= 3", "= 0"), ("= 3", "= 99999999999"), ("ba78", "b"), ("ba78", "éé"), ("ba", "zz")] {
            assert_eq!(Release::parse(&good.replace(from, to)), None, "{to}");
        }
        assert_eq!(Release::parse("<html>Sign in</html>"), None);
    }

    #[test]
    fn versions_are_numbers() {
        assert!(release([0, 1, 1000]).version > release([0, 1, 999]).version);
        assert!(release([99, 0, 0]).is_newer() && !release(version(MINE).unwrap()).is_newer());
    }

    #[test]
    fn addresses_are_encrypted() {
        let url = address("https://github.com/a/b/releases/latest/download/", NOTE).unwrap();
        assert!(url.secure && url.port == 443 && url.host == "github.com");
        assert_eq!(url.path, "/a/b/releases/latest/download/update.txt");
        assert!(address("http://example.com/", NOTE).is_none());
        assert!(!address("http://127.0.0.1:80/", NOTE).unwrap().secure);
    }

    #[test]
    fn a_note_cut_short_does_not_count() {
        let folder = std::env::temp_dir().join(format!("wx-update-{}", std::process::id()));
        keep(&folder, &release([1, 2, 3]), b"abc").unwrap();
        write_note(&folder, &release([1, 2, 3]), 2).unwrap();
        assert_eq!(read_note(&folder), Some((release([1, 2, 3]), 2)));
        let text = std::fs::read_to_string(folder.join(NOTE)).unwrap();
        std::fs::write(folder.join(NOTE), &text[..text.len() - 12]).unwrap();
        assert_eq!(read_note(&folder), None);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn installs_only_when_nobody_looks() {
        let now = Instant::now();
        let seen = Moment { on: true, starting: false, unseen: false, engaged: false };
        let away = Moment { unseen: true, ..seen };
        let starting = Moment { starting: true, ..seen };
        let ready = || State { able: true, ready: Some(release([9, 0, 0])), ..State::default() };
        assert_eq!(ready().step(now, seen), Step::Nothing);
        assert_eq!(ready().step(now, away), Step::Install);
        assert_eq!(ready().step(now, starting), Step::Install);
        assert_eq!(ready().step(now, Moment { engaged: true, ..away }), Step::Nothing);
        assert_eq!(ready().step(now, Moment { on: false, ..away }), Step::Nothing);
        assert_eq!(State { asked: true, ..ready() }.step(now, Moment { on: false, ..seen }), Step::Install);
        assert_eq!(State { tries: 1, ..ready() }.step(now, starting), Step::Nothing);
        assert_eq!(State { tries: TRIES, ..ready() }.step(now, away), Step::Nothing);
        assert_eq!(State { able: false, ..ready() }.step(now, away), Step::Nothing);
    }

    #[test]
    fn a_failed_install_waits_before_the_next() {
        let now = Instant::now();
        let away = Moment { on: true, starting: false, unseen: true, engaged: false };
        let mut state = State { able: true, asked: true, tries: 1, started: Some(now), ready: Some(release([9, 0, 0])), ..State::default() };
        assert_eq!(state.step(now, away), Step::Nothing);
        let later = now + INSTALLING;
        assert_eq!(state.step(later, away), Step::Nothing);
        assert!(state.news.is_some() && !state.asked);
        assert_eq!(state.step(later + AGAIN, away), Step::Install);
    }

    #[test]
    fn looks_when_due_or_asked() {
        let now = Instant::now();
        let seen = Moment { on: true, starting: false, unseen: false, engaged: false };
        let off = Moment { on: false, ..seen };
        let mut state = State { able: true, next_look: Some(now), ..State::default() };
        assert_eq!(state.step(now, seen), Step::Look);
        assert_eq!(state.step(now, off), Step::Nothing);
        state.asked = true;
        assert_eq!(state.step(now, off), Step::Look);
        state.busy = true;
        assert_eq!(state.step(now, seen), Step::Nothing);
    }
}
