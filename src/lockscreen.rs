//! The sky on the Windows lock screen: a still picture, renewed now and then. Off until
//! asked for in the menu. Owner: "Show the sky on the lock screen".
//!
//! Windows lets a desktop app set and read one picture (Windows.System.UserProfile.LockScreen)
//! and nothing more: nothing can move there, and Spotlight or a slideshow cannot be turned
//! back on. So the picture that was there is copied before the first one of ours, and the menu
//! asks first when a copy is not enough.
//!
//! Windows calls are slow, so they run on a thread of their own. What was there before is
//! remembered in a file: turning this off works after a restart or a crash too.

use std::fs;
use std::io::Write;
use std::path::PathBuf;

/// What the person had chosen in Settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Picture,
    Spotlight,
    Slideshow,
}

const KINDS: [(Kind, &str); 3] =
    [(Kind::Picture, "picture"), (Kind::Spotlight, "spotlight"), (Kind::Slideshow, "slideshow")];

fn name(kind: Kind) -> &'static str {
    KINDS[kind as usize].1
}

fn kind_named(text: &str) -> Option<Kind> {
    KINDS.iter().find(|k| k.1 == text).map(|k| k.0)
}

/// The lock screen itself, so that tests can stand in for it.
trait Screen {
    fn kind(&self) -> Kind;
    /// The picture there now, as the bytes of an image file.
    fn picture(&self) -> Result<Vec<u8>, String>;
    /// The same picture from the file it came from, if that is still there.
    fn source(&self) -> Option<PathBuf> {
        None
    }
    fn set(&self, picture: &[u8]) -> Result<(), String>;
    /// A policy decides the picture, so ours would fail or go unseen.
    fn blocked(&self) -> bool {
        false
    }
    /// Whether setting has taken effect may take a moment to show.
    fn wait(&self) {}
}

/// Kept in a file next to the settings.
#[derive(Clone, Debug, Default, PartialEq)]
struct State {
    /// What to go back to. None while the lock screen is not ours.
    before: Option<Kind>,
    /// What Windows called it after our latest picture.
    after: Option<Kind>,
    /// Mark of the copy, to tell when it is damaged.
    copy: Option<u64>,
    /// The file the copied picture came from, should the copy be of no use.
    source: Option<PathBuf>,
    /// Windows showed our last picture when asked for it, so a different one is not ours.
    seen: bool,
    /// Marks of our own pictures, oldest first.
    ours: Vec<u64>,
}

/// Two are added for each picture, so this covers some days.
const REMEMBERED: usize = 600;

impl State {
    fn parse(text: &str) -> State {
        let mut state = State::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once(" = ") else { continue };
            match key {
                "before" => state.before = kind_named(value),
                "after" => state.after = kind_named(value),
                "copy" => state.copy = u64::from_str_radix(value, 16).ok(),
                "source" => state.source = Some(value.into()),
                "seen" => state.seen = value == "yes",
                "ours" => state.ours.extend(u64::from_str_radix(value, 16)),
                _ => {}
            }
        }
        state
    }

    fn format(&self) -> String {
        let mut text = String::new();
        for (key, kind) in [("before", self.before), ("after", self.after)] {
            if let Some(kind) = kind {
                text += &format!("{key} = {}\n", name(kind));
            }
        }
        if let Some(copy) = self.copy {
            text += &format!("copy = {copy:016x}\n");
        }
        if let Some(source) = self.source.as_ref().and_then(|s| s.to_str()) {
            text += &format!("source = {source}\n");
        }
        text += if self.seen { "seen = yes\n" } else { "seen = no\n" };
        for mark in &self.ours {
            text += &format!("ours = {mark:016x}\n");
        }
        text
    }

    fn is_ours(&self, picture: &[u8]) -> bool {
        self.ours.contains(&mark(picture))
    }

    fn remember(&mut self, picture: &[u8]) {
        let mark = mark(picture);
        // Never the person's own, whatever Windows reports.
        if self.copy != Some(mark) && !self.ours.contains(&mark) {
            self.ours.push(mark);
        }
        let extra = self.ours.len().saturating_sub(REMEMBERED);
        self.ours.drain(..extra);
    }
}

/// FNV-1a: the same on every start, which Rust's own hash does not promise.
fn mark(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

#[derive(Debug, PartialEq)]
enum Shown {
    Yes,
    /// The person has picked something else in Settings since. Left as it is.
    Theirs,
}

#[derive(Debug, PartialEq)]
enum Restored {
    /// There was nothing to undo, or the person has picked something else since.
    Nothing,
    Picture,
    /// Only the person can bring back what was there.
    ChooseAgain,
}

const STATE: &str = "lock-screen.txt";
/// The person's own picture. While this file exists it is never written over, whatever the
/// state file says: that one can be lost or damaged in a power cut.
const COPY: &str = "lock-screen-before.img";
/// The copy from the last time, kept because Windows may still be showing our picture.
const LAST: &str = "lock-screen-last.img";

struct Keeper<S> {
    screen: S,
    dir: PathBuf,
}

impl<S: Screen> Keeper<S> {
    fn state(&self) -> State {
        // Not read as text at once, because damage would make all of it unreadable.
        fs::read(self.dir.join(STATE)).map(|t| State::parse(&String::from_utf8_lossy(&t))).unwrap_or_default()
    }

    fn save(&self, state: &State) -> Result<(), String> {
        self.write(STATE, state.format().as_bytes())
    }

    /// Whether there is something to put back.
    fn active(&self) -> bool {
        self.state().before.is_some() || self.copy().exists()
    }

    /// Written aside, brought safely to disk and swapped in, so there is never half a file.
    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let path = self.dir.join(name);
        let new = path.with_extension("new");
        let written = fs::create_dir_all(&self.dir).and_then(|()| {
            let mut file = fs::File::create(&new)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&new, &path)
        });
        written.map_err(|e| {
            // Half a file on a full disk only makes things worse.
            let _ = fs::remove_file(&new);
            format!("{name} not saved: {e}")
        })
    }

    fn copy(&self) -> PathBuf {
        self.dir.join(COPY)
    }

    fn last(&self) -> PathBuf {
        self.dir.join(LAST)
    }

    /// The lock screen is no longer ours. The copy goes last: until then there is a way back.
    fn let_go(&self, mut state: State) -> Result<(), String> {
        state.before = None;
        self.save(&state)?;
        if self.copy().exists() {
            fs::rename(self.copy(), self.last()).map_err(|e| format!("copy not set aside: {e}"))?;
        }
        Ok(())
    }

    /// Whether the person has chosen something else while the lock screen was ours.
    fn theirs(&self, state: &State) -> bool {
        let kind = self.screen.kind();
        if kind != Kind::Picture && Some(kind) != state.after {
            return true;
        }
        state.seen && self.screen.picture().is_ok_and(|p| !state.is_ours(&p))
    }

    /// Copies what is there now. Nothing of ours is shown before this has worked.
    fn keep(&self, state: &mut State, now: &Result<Vec<u8>, String>) -> Result<(), String> {
        let kind = self.screen.kind();
        if self.copy().exists() {
            // The state file was lost, or the app stopped right after making the copy.
            state.copy = fs::read(self.copy()).ok().map(|c| mark(&c));
        } else {
            match now {
                // Windows still shows our picture from the last time, so what we kept then
                // is the right one.
                Ok(p) if state.is_ours(p) && self.last().exists() => {
                    let last = fs::read(self.last()).map_err(|e| format!("last copy not read: {e}"))?;
                    self.write(COPY, &last)?;
                    state.copy = Some(mark(&last));
                }
                Ok(p) if !p.is_empty() => {
                    self.write(COPY, p)?;
                    state.copy = Some(mark(p));
                    state.source = self.screen.source();
                }
                _ if kind == Kind::Picture => {
                    let why = now.as_ref().err().map_or("it is empty", |e| e);
                    return Err(format!("no copy of the picture there now, so it stays: {why}"));
                }
                _ => (state.copy, state.source) = (None, None),
            }
        }
        state.before = Some(kind);
        state.after = None;
        Ok(())
    }

    fn show(&self, picture: &[u8]) -> Result<Shown, String> {
        if self.screen.blocked() {
            return Err("a policy decides the lock screen picture".into());
        }
        let mut state = self.state();
        let first = state.before.is_none();
        let old = self.screen.picture();
        if first {
            self.keep(&mut state, &old)?;
        } else if self.theirs(&state) {
            self.let_go(state)?;
            return Ok(Shown::Theirs);
        } else if let (false, Ok(old)) = (state.seen, &old) {
            // Windows took its time to report our last picture.
            state.remember(old);
        }
        // Before Windows is asked, so that a crash in between loses nothing.
        state.remember(picture);
        state.seen = false;
        self.save(&state)?;
        if let Err(error) = self.screen.set(picture) {
            if first {
                self.let_go(state)?;
            }
            return Err(error);
        }
        for _ in 0..5 {
            match self.screen.picture() {
                // Windows may keep it in a form of its own.
                Ok(now) if old.as_ref() != Ok(&now) => {
                    state.remember(&now);
                    state.seen = true;
                    break;
                }
                _ => self.screen.wait(),
            }
        }
        state.after = Some(self.screen.kind());
        self.save(&state)?;
        Ok(Shown::Yes)
    }

    /// The person's picture, if it is still in one piece somewhere.
    fn original(&self, state: &State) -> Option<Vec<u8>> {
        let copy = fs::read(self.copy()).ok().filter(|c| !c.is_empty());
        copy.filter(|c| state.copy.is_none_or(|m| m == mark(c)))
            .or_else(|| fs::read(state.source.as_ref()?).ok().filter(|c| !c.is_empty()))
    }

    /// Puts back what was there. After an error everything is kept for another try.
    fn restore(&self) -> Result<Restored, String> {
        if !self.active() {
            return Ok(Restored::Nothing);
        }
        let state = self.state();
        if self.theirs(&state) {
            self.let_go(state)?;
            return Ok(Restored::Nothing);
        }
        let mut whole = state.before.unwrap_or(Kind::Picture) == Kind::Picture;
        if let Some(picture) = self.original(&state) {
            self.screen.set(&picture)?;
            // A policy can make Windows accept a picture and then ignore it.
            let still_ours = || self.screen.picture().is_ok_and(|p| state.is_ours(&p));
            let mut tries = 0;
            while still_ours() {
                tries += 1;
                if tries == 5 {
                    return Err("Windows still reports our picture".into());
                }
                self.screen.wait();
            }
        } else {
            whole = false;
        }
        self.let_go(state)?;
        Ok(if whole { Restored::Picture } else { Restored::ChooseAgain })
    }
}

#[cfg(windows)]
pub use on_windows::*;

#[cfg(windows)]
mod on_windows {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use windows::core::{w, Interface, Result, HSTRING, PCWSTR, PWSTR};
    use windows::Foundation::PropertyValue;
    use windows::Graphics::Imaging::*;
    use windows::Storage::Streams::*;
    use windows::System::UserProfile::LockScreen as WindowsLockScreen;
    use windows::Win32::Foundation::{E_OUTOFMEMORY, HWND};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows::Win32::System::Registry::*;
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
    use windows::Win32::UI::Shell::{PathCreateFromUrlW, ShellExecuteW};
    use windows::Win32::UI::WindowsAndMessaging::*;

    use super::{Keeper, Kind, Restored, Screen, Shown};
    use crate::{log, settings};

    /// Often enough to follow the day; every change is written to disk by Windows.
    const EVERY: Duration = Duration::from_secs(15 * 60);
    /// After the app starts, for the weather to arrive.
    const SETTLE: Duration = Duration::from_secs(60);

    /// After something went wrong.
    const RETRY: Duration = Duration::from_secs(60);
    /// Windows has never been seen to take this long; it is not coming back.
    const STUCK: Duration = Duration::from_secs(120);

    static NOT_SHOWN: AtomicBool = AtomicBool::new(false);
    static NOT_BACK: AtomicBool = AtomicBool::new(false);

    /// What the menu says after the item's name when something is wrong.
    pub fn trouble() -> &'static str {
        if NOT_BACK.load(SeqCst) {
            " (old picture not back yet, see log)"
        } else if NOT_SHOWN.load(SeqCst) {
            " (did not work, see log)"
        } else {
            ""
        }
    }

    enum Job {
        Show { size: (u32, u32), bgra: Vec<u8> },
        Restore,
    }

    /// Decides when a new picture is due and hands it to the thread that talks to Windows.
    pub struct LockScreen {
        on: bool,
        next: Instant,
        waiting: Arc<AtomicUsize>,
        /// When the last job was handed over, until it has been called stuck.
        sent: Option<Instant>,
        /// Started with the first job, so it costs nothing while this is off.
        worker: Option<(Sender<Job>, Receiver<()>)>,
    }

    impl LockScreen {
        pub fn new(on: bool) -> LockScreen {
            let mut new = LockScreen {
                on,
                next: Instant::now() + SETTLE,
                waiting: Arc::default(),
                sent: None,
                worker: None,
            };
            if !on && keeper().active() {
                new.send(Job::Restore);
            }
            new
        }

        /// Whether a picture is wanted now. Told each time whether the setting is on.
        pub fn due(&mut self, on: bool) -> bool {
            let now = Instant::now();
            if on != self.on {
                self.on = on;
                self.next = now;
                if !on {
                    self.send(Job::Restore);
                }
            }
            let busy = self.waiting.load(SeqCst) > 0;
            if busy && self.sent.is_some_and(|sent| now.duration_since(sent) > STUCK) {
                self.sent = None;
                log::write("Windows does not answer about the lock screen");
            }
            on && now >= self.next && !busy
        }

        /// No picture could be drawn. Not tried again at once, which would only add load.
        pub fn postpone(&mut self, why: &str) {
            self.next = Instant::now() + RETRY;
            log::write(&format!("no picture for the lock screen: {why}"));
        }

        pub fn show(&mut self, size: (u32, u32), bgra: Vec<u8>) {
            // It may have been turned off while the picture was being drawn.
            if self.on {
                self.next = Instant::now() + EVERY;
                self.send(Job::Show { size, bgra });
            }
        }

        fn send(&mut self, job: Job) {
            if self.worker.is_none() {
                let (jobs, todo) = channel();
                let (finished, done) = channel();
                let waiting = self.waiting.clone();
                let work = move || {
                    let _finished = finished; // dropped at the end, which ends the wait below
                    unsafe {
                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                        // The wallpaper and everything else goes first.
                        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
                    }
                    for job in todo {
                        run(job);
                        waiting.fetch_sub(1, SeqCst);
                    }
                };
                match std::thread::Builder::new().name("lock screen".into()).spawn(work) {
                    Ok(_) => self.worker = Some((jobs, done)),
                    Err(error) => return log::write(&format!("no thread for the lock screen: {error}")),
                }
            }
            if let Some((jobs, _)) = &self.worker {
                self.waiting.fetch_add(1, SeqCst);
                self.sent = Some(Instant::now());
                let _ = jobs.send(job);
            }
        }

        /// Before the app closes: lets a change that is under way finish. If it does not, the
        /// next start picks it up.
        pub fn finish(&mut self) {
            if let Some((jobs, done)) = self.worker.take() {
                drop(jobs);
                let _ = done.recv_timeout(Duration::from_secs(3));
            }
        }
    }

    fn run(job: Job) {
        match job {
            Job::Show { size, bgra } => {
                let shown = encode(size, &bgra).map_err(|e| format!("picture: {e}")).and_then(|jpeg| {
                    drop(bgra);
                    keeper().show(&jpeg)
                });
                let state = keeper().state();
                match shown {
                    Ok(Shown::Yes) => {
                        log::write(&format!("lock screen renewed, seen by Windows: {}", state.seen));
                        NOT_SHOWN.store(false, SeqCst);
                    }
                    Ok(Shown::Theirs) => {
                        log::write("lock screen was changed in Settings: leaving it alone from now on");
                        settings::update(|s| s.lock_screen = false);
                    }
                    Err(error) => {
                        log::write(&format!("lock screen not renewed: {error}"));
                        if state.before.is_none() {
                            NOT_SHOWN.store(true, SeqCst);
                            settings::update(|s| s.lock_screen = false);
                        }
                    }
                }
            }
            Job::Restore => {
                let restored = keeper().restore();
                NOT_BACK.store(restored.is_err(), SeqCst);
                match restored {
                    Ok(Restored::Nothing) => {}
                    Ok(Restored::Picture) => log::write("lock screen put back"),
                    Ok(Restored::ChooseAgain) => {
                        log::write("lock screen: what was there has to be chosen again in Settings");
                        unsafe {
                            let page = w!("ms-settings:lockscreen");
                            ShellExecuteW(None, w!("open"), page, None, None, SW_SHOWNORMAL);
                        }
                    }
                    Err(error) => {
                        log::write(&format!("lock screen not put back, will retry at the next start: {error}"))
                    }
                }
            }
        }
    }

    /// `--restore-lock-screen`, for the uninstaller. The exit code: 0 all is as it was,
    /// 1 failed, 2 the person has to choose again in Settings.
    pub fn restore_and_exit() -> ! {
        let (send, receive) = channel();
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let _ = send.send(keeper().restore());
        });
        let code = match receive.recv_timeout(Duration::from_secs(20)) {
            Ok(Ok(Restored::Nothing | Restored::Picture)) => 0,
            Ok(Ok(Restored::ChooseAgain)) => 2,
            _ => 1,
        };
        std::process::exit(code)
    }

    /// Asked when the menu item is ticked, before anything changes.
    pub fn agreed(window: HWND) -> bool {
        let say = |text: String, buttons| unsafe {
            MessageBoxW(Some(window), &HSTRING::from(text), w!("WX-DynamicDesktop"), buttons | MB_SETFOREGROUND)
        };
        if set_by_policy() {
            say(
                "A policy on this PC decides the lock screen picture, so it cannot be changed here.".into(),
                MB_OK | MB_ICONINFORMATION,
            );
            return false;
        }
        let what = match Desk.kind() {
            Kind::Picture => return true,
            Kind::Spotlight => "Windows Spotlight",
            Kind::Slideshow => "a slideshow",
        };
        let text = format!(
            "Your lock screen shows {what} now. The sky will replace it, and Windows does not let \
             apps turn it back on.\n\nWhen you turn this off, the Windows lock screen settings will \
             open so that you can choose it again yourself.\n\nShow the sky on the lock screen?"
        );
        say(text, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES
    }

    fn set_by_policy() -> bool {
        const POLICY: PCWSTR = w!("SOFTWARE\\Policies\\Microsoft\\Windows\\Personalization");
        const MANAGED: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\PersonalizationCSP");
        let there = |key, value| unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, key, value, RRF_RT_REG_SZ, None, None, None).is_ok()
        };
        number(HKEY_LOCAL_MACHINE, POLICY, w!("NoChangingLockScreen")) == Some(1)
            || there(POLICY, w!("LockScreenImage"))
            || there(MANAGED, w!("LockScreenImagePath"))
    }

    fn number(root: HKEY, key: PCWSTR, value: PCWSTR) -> Option<u32> {
        let (mut data, mut bytes) = (0u32, 4u32);
        let to = Some(&mut data as *mut u32 as *mut _);
        let result = unsafe { RegGetValueW(root, key, value, RRF_RT_REG_DWORD, None, to, Some(&mut bytes)) };
        result.is_ok().then_some(data)
    }

    fn keeper() -> Keeper<Desk> {
        let dir = log::path().parent().map(Into::into).unwrap_or_default();
        Keeper { screen: Desk, dir }
    }

    struct Desk;

    impl Screen for Desk {
        /// Microsoft documents no way to ask. These are the values its Settings app writes.
        fn kind(&self) -> Kind {
            let on = |key, value| number(HKEY_CURRENT_USER, key, value) == Some(1);
            const BASE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Lock Screen");
            const CONTENT: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager");
            if on(BASE, w!("SlideshowEnabled")) {
                Kind::Slideshow
            } else if on(CONTENT, w!("RotatingLockScreenEnabled")) {
                Kind::Spotlight
            } else {
                Kind::Picture
            }
        }

        fn picture(&self) -> std::result::Result<Vec<u8>, String> {
            let picture = || -> Result<Vec<u8>> {
                let stream = WindowsLockScreen::GetImageStream()?;
                // A copy that Windows itself cannot open is no copy.
                BitmapDecoder::CreateAsync(&stream)?.join()?;
                bytes(&stream)
            };
            picture().map_err(|e| e.to_string())
        }

        fn source(&self) -> Option<PathBuf> {
            let address = WindowsLockScreen::OriginalImageFile().ok()?.AbsoluteUri().ok()?;
            let (mut path, mut length) = ([0u16; 1024], 1024u32);
            unsafe { PathCreateFromUrlW(&address, PWSTR(path.as_mut_ptr()), &mut length, 0).ok()? };
            let path = PathBuf::from(String::from_utf16_lossy(path.get(..length as usize)?));
            path.is_file().then_some(path)
        }

        fn blocked(&self) -> bool {
            set_by_policy()
        }

        /// As a stream: with a file, Windows has kept showing an earlier one of the same app.
        fn set(&self, picture: &[u8]) -> std::result::Result<(), String> {
            let set = || -> Result<()> {
                let stream = InMemoryRandomAccessStream::new()?;
                let writer = DataWriter::CreateDataWriter(&stream)?;
                writer.WriteBytes(picture)?;
                writer.StoreAsync()?.join()?;
                writer.DetachStream()?;
                stream.Seek(0)?;
                WindowsLockScreen::SetImageStreamAsync(&stream)?.join()
            };
            set().map_err(|e| e.to_string())
        }

        fn wait(&self) {
            std::thread::sleep(Duration::from_millis(400));
        }
    }

    fn bytes(stream: &IRandomAccessStream) -> Result<Vec<u8>> {
        // No picture is this big, and running out of memory would end the wallpaper.
        let size = stream.Size()?;
        if size > 200 << 20 {
            return Err(E_OUTOFMEMORY.into());
        }
        let size = size as u32;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        let mut bytes = vec![0; reader.LoadAsync(size)?.join()? as usize];
        reader.ReadBytes(&mut bytes)?;
        Ok(bytes)
    }

    /// JPEG, because a PNG of a 4K sky is many megabytes.
    fn encode(size: (u32, u32), bgra: &[u8]) -> Result<Vec<u8>> {
        let stream = InMemoryRandomAccessStream::new()?;
        let options = BitmapPropertySet::new()?;
        // Higher than usual, or smooth skies show bands.
        let quality = BitmapTypedValue::Create(
            &PropertyValue::CreateSingle(0.95)?,
            windows::Foundation::PropertyType::Single,
        )?;
        options.Insert(&HSTRING::from("ImageQuality"), &quality)?;
        let encoder = BitmapEncoder::CreateWithEncodingOptionsAsync(
            BitmapEncoder::JpegEncoderId()?,
            &stream,
            &options,
        )?
        .join()?;
        let (w, h) = size;
        encoder.SetPixelData(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, w, h, 96.0, 96.0, bgra)?;
        encoder.FlushAsync()?.join()?;
        bytes(&stream.cast()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    struct Fake {
        kind: Cell<Kind>,
        picture: RefCell<Result<Vec<u8>, String>>,
        refuses: Cell<bool>,
        blocked: Cell<bool>,
        /// Accepts pictures but goes on reporting the old one.
        stuck: Cell<bool>,
        /// The app is killed in the middle of the next set, before or after it took effect.
        dies: Cell<Option<bool>>,
        source: Option<PathBuf>,
    }

    impl Fake {
        fn put(&self, picture: &[u8]) {
            *self.picture.borrow_mut() = Ok(picture.to_vec());
        }
    }

    impl Screen for Fake {
        fn kind(&self) -> Kind {
            self.kind.get()
        }
        fn picture(&self) -> Result<Vec<u8>, String> {
            self.picture.borrow().clone()
        }
        fn source(&self) -> Option<PathBuf> {
            self.source.clone()
        }
        fn blocked(&self) -> bool {
            self.blocked.get()
        }
        fn set(&self, picture: &[u8]) -> Result<(), String> {
            if self.refuses.get() {
                return Err("refused".into());
            }
            let dies = self.dies.take();
            if !self.stuck.get() && dies != Some(false) {
                self.kind.set(Kind::Picture);
                // Windows may store ours in its own way.
                self.put(&if picture.starts_with(b"sky") { [picture, b"."].concat() } else { picture.into() });
            }
            if dies.is_some() {
                panic!("killed");
            }
            Ok(())
        }
    }

    fn keeper(test: &str, kind: Kind) -> Keeper<Fake> {
        let dir = std::env::temp_dir().join(format!("wx-lock-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let screen = Fake {
            kind: Cell::new(kind),
            picture: RefCell::new(Ok(b"beach".to_vec())),
            refuses: Cell::new(false),
            blocked: Cell::new(false),
            stuck: Cell::new(false),
            dies: Cell::new(None),
            source: None,
        };
        Keeper { screen, dir }
    }

    fn beach(k: &Keeper<Fake>) -> bool {
        k.screen.picture() == Ok(b"beach".to_vec())
    }

    #[test]
    fn their_picture_comes_back() {
        let k = keeper("back", Kind::Picture);
        assert_eq!(k.restore(), Ok(Restored::Nothing));
        for round in 0..2 {
            for sky in [b"sky1", b"sky2", b"sky3"] {
                assert_eq!(k.show(sky), Ok(Shown::Yes));
                assert!(!beach(&k) && k.active(), "round {round}");
            }
            assert_eq!(k.restore(), Ok(Restored::Picture));
            assert!(beach(&k) && !k.active());
            assert_eq!(k.restore(), Ok(Restored::Nothing));
        }
    }

    #[test]
    fn a_new_choice_in_settings_is_left_alone() {
        let k = keeper("choice", Kind::Picture);
        k.show(b"sky1").unwrap();
        k.screen.put(b"cat");
        assert_eq!(k.show(b"sky2"), Ok(Shown::Theirs));
        assert_eq!(k.restore(), Ok(Restored::Nothing));
        assert_eq!(k.screen.picture(), Ok(b"cat".to_vec()));
        // Turned on again: now the cat is what comes back.
        k.show(b"sky3").unwrap();
        assert_eq!(fs::read(k.copy()).unwrap(), b"cat");
        k.screen.kind.set(Kind::Spotlight);
        assert_eq!(k.restore(), Ok(Restored::Nothing), "Spotlight was turned on meanwhile");
    }

    #[test]
    fn spotlight_and_slideshows_are_reported() {
        for (kind, there) in [(Kind::Spotlight, Err("none".into())), (Kind::Slideshow, Ok(b"beach".to_vec()))] {
            let k = keeper(name(kind), kind);
            *k.screen.picture.borrow_mut() = there.clone();
            assert_eq!(k.show(b"sky1"), Ok(Shown::Yes));
            assert_eq!(k.show(b"sky2"), Ok(Shown::Yes));
            assert_eq!(k.restore(), Ok(Restored::ChooseAgain));
            assert_eq!(beach(&k), there.is_ok());
        }
    }

    #[test]
    fn nothing_is_replaced_without_a_copy() {
        let k = keeper("copy", Kind::Picture);
        *k.screen.picture.borrow_mut() = Err("none".into());
        assert!(k.show(b"sky1").is_err());
        k.screen.put(b"");
        assert!(k.show(b"sky1").is_err());
        k.screen.put(b"beach");
        k.screen.blocked.set(true);
        assert!(k.show(b"sky1").is_err());
        k.screen.blocked.set(false);
        // As good as a full disk: a file is in the way of the folder.
        fs::write(&k.dir, b"").unwrap();
        assert!(k.show(b"sky1").is_err());
        assert!(beach(&k) && !k.active());
        fs::remove_file(&k.dir).unwrap();
    }

    #[test]
    fn a_disk_that_fills_up_later_changes_nothing() {
        let k = keeper("full", Kind::Picture);
        k.show(b"sky1").unwrap();
        // Nothing can be written any more: the new state would go through this name.
        let way = k.dir.join("lock-screen.new");
        fs::create_dir(&way).unwrap();
        assert!(k.show(b"sky2").is_err());
        assert_eq!(k.screen.picture(), Ok(b"sky1.".to_vec()));
        fs::remove_dir(&way).unwrap();
        assert_eq!(k.show(b"sky2"), Ok(Shown::Yes), "not taken for theirs");
        assert_eq!(k.restore(), Ok(Restored::Picture));
        assert!(beach(&k));
    }

    #[test]
    fn a_crash_halfway_loses_nothing() {
        for (i, (pictures, took_effect)) in
            [(1, false), (1, true), (2, false), (2, true)].into_iter().enumerate()
        {
            for state_lost in [false, true] {
                let k = keeper(&format!("crash{i}{state_lost}"), Kind::Picture);
                for n in 1..pictures {
                    k.show(format!("sky{n}").as_bytes()).unwrap();
                }
                k.screen.dies.set(Some(took_effect));
                let killed = std::panic::AssertUnwindSafe(|| k.show(b"sky9"));
                assert!(std::panic::catch_unwind(killed).is_err());
                if state_lost {
                    fs::write(k.dir.join(STATE), [0; 64]).unwrap();
                }
                assert!(k.active());
                assert_eq!(k.show(b"sky10"), Ok(Shown::Yes));
                assert_eq!(k.restore(), Ok(Restored::Picture));
                assert!(beach(&k), "{pictures} {took_effect} {state_lost}");
            }
        }
    }

    #[test]
    fn a_damaged_copy_is_not_put_back() {
        let mut k = keeper("damaged", Kind::Picture);
        k.show(b"sky1").unwrap();
        fs::write(k.copy(), b"bea").unwrap();
        assert_eq!(k.restore(), Ok(Restored::ChooseAgain));
        assert_eq!(k.screen.picture(), Ok(b"sky1.".to_vec()));

        // The file it came from is the second chance, also when the copy is gone.
        let source = std::env::temp_dir().join(format!("wx-lock-beach-{}", std::process::id()));
        fs::write(&source, b"beach").unwrap();
        k = keeper("source", Kind::Picture);
        k.screen.source = Some(source.clone());
        k.show(b"sky1").unwrap();
        fs::remove_file(k.copy()).unwrap();
        assert_eq!(k.restore(), Ok(Restored::Picture));
        assert!(beach(&k));
        fs::remove_file(source).unwrap();
    }

    #[test]
    fn refusal_and_retry() {
        let k = keeper("refusal", Kind::Picture);
        k.screen.refuses.set(true);
        assert!(k.show(b"sky1").is_err());
        assert_eq!(k.restore(), Ok(Restored::Nothing), "nothing was replaced");
        k.screen.refuses.set(false);
        k.show(b"sky1").unwrap();
        k.screen.refuses.set(true);
        assert!(k.restore().is_err());
        k.screen.refuses.set(false);
        k.screen.stuck.set(true);
        assert!(k.restore().is_err(), "accepted but ignored");
        k.screen.stuck.set(false);
        assert_eq!(k.restore(), Ok(Restored::Picture), "remembered for the next try");
        assert!(beach(&k));
    }

    #[test]
    fn a_picture_windows_does_not_report_is_not_taken_for_theirs() {
        let k = keeper("stuck", Kind::Picture);
        k.screen.stuck.set(true);
        assert_eq!(k.show(b"sky1"), Ok(Shown::Yes));
        assert_eq!(k.show(b"sky2"), Ok(Shown::Yes));
        assert_eq!(fs::read(k.copy()).unwrap(), b"beach");
        assert_eq!(k.restore(), Ok(Restored::Picture));
    }

    #[test]
    fn our_own_picture_is_never_kept_as_theirs() {
        let k = keeper("own", Kind::Picture);
        k.show(b"sky1").unwrap();
        k.restore().unwrap();
        // Windows goes back to an older picture by itself, which it has been known to do.
        k.screen.put(b"sky1.");
        k.show(b"sky2").unwrap();
        assert_eq!(k.restore(), Ok(Restored::Picture));
        assert!(beach(&k));
    }

    #[test]
    fn state_survives_a_round_trip() {
        let mut state = State {
            before: Some(Kind::Slideshow),
            after: Some(Kind::Picture),
            copy: Some(7),
            source: Some("C:\\My pictures\\a = b.jpg".into()),
            seen: true,
            ours: vec![1, u64::MAX],
        };
        assert_eq!(State::parse(&state.format()), state);
        assert_eq!(State::parse("?"), State::default());
        (0..700u32).for_each(|i| state.remember(&i.to_le_bytes()));
        assert_eq!(state.ours.len(), REMEMBERED);
    }
}
