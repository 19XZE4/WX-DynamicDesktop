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
    fn set(&self, picture: &[u8]) -> Result<(), String>;
    /// Whether setting has taken effect may take a moment to show.
    fn wait(&self) {}
}

/// Kept in a file next to the settings.
#[derive(Clone, Debug, Default, PartialEq)]
struct State {
    /// What to go back to. None while the lock screen is not ours.
    before: Option<Kind>,
    /// What Windows called it after our first picture.
    after: Option<Kind>,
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
        if !self.ours.contains(&mark) {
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

struct Keeper<S> {
    screen: S,
    dir: PathBuf,
}

impl<S: Screen> Keeper<S> {
    fn state(&self) -> State {
        fs::read_to_string(self.dir.join("lock-screen.txt")).map(|t| State::parse(&t)).unwrap_or_default()
    }

    fn save(&self, state: &State) -> Result<(), String> {
        self.write("lock-screen.txt", state.format().as_bytes())
    }

    /// Written aside and swapped in, so there is never half a file.
    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let path = self.dir.join(name);
        let new = path.with_extension("new");
        fs::create_dir_all(&self.dir)
            .and_then(|()| fs::write(&new, bytes))
            .and_then(|()| fs::rename(&new, &path))
            .map_err(|e| format!("{name} not saved: {e}"))
    }

    fn copy(&self) -> PathBuf {
        self.dir.join("lock-screen-before.img")
    }

    /// Whether the person has chosen something else while the lock screen was ours.
    fn theirs(&self, state: &State) -> bool {
        let kind = self.screen.kind();
        if kind != Kind::Picture && Some(kind) != state.after {
            return true;
        }
        state.seen && self.screen.picture().is_ok_and(|p| !state.is_ours(&p))
    }

    fn show(&self, picture: &[u8]) -> Result<Shown, String> {
        let mut state = self.state();
        let first = state.before.is_none();
        let old = self.screen.picture();
        if !first && self.theirs(&state) {
            state.before = None;
            self.save(&state)?;
            return Ok(Shown::Theirs);
        }
        if first {
            let kind = self.screen.kind();
            match &old {
                // Left over from an earlier time: the copy we have is the right one.
                Ok(p) if state.is_ours(p) && self.copy().exists() => {}
                Ok(p) if !p.is_empty() => self.write("lock-screen-before.img", p)?,
                _ if kind == Kind::Picture => {
                    let why = old.err().unwrap_or("it is empty".into());
                    return Err(format!("no copy of the picture there now, so it stays: {why}"));
                }
                _ => {
                    let _ = fs::remove_file(self.copy());
                }
            }
            state.before = Some(kind);
        }
        // Before Windows is asked, so that a crash in between loses nothing.
        state.remember(picture);
        self.save(&state)?;
        if let Err(error) = self.screen.set(picture) {
            if first {
                state.before = None;
                self.save(&state)?;
            }
            return Err(error);
        }
        // Windows may keep it in a form of its own.
        state.seen = false;
        for _ in 0..5 {
            match self.screen.picture() {
                Ok(now) if old.as_ref() != Ok(&now) => {
                    state.remember(&now);
                    state.seen = true;
                    break;
                }
                _ => self.screen.wait(),
            }
        }
        if first {
            state.after = Some(self.screen.kind());
        }
        self.save(&state)?;
        Ok(Shown::Yes)
    }

    /// Puts back what was there and says what that was. None if there is nothing to undo.
    fn restore(&self) -> Result<Option<Kind>, String> {
        let mut state = self.state();
        let Some(before) = state.before else { return Ok(None) };
        let theirs = self.theirs(&state);
        if !theirs {
            match fs::read(self.copy()) {
                Ok(picture) => self.screen.set(&picture)?,
                Err(error) if before == Kind::Picture => return Err(format!("copy not read: {error}")),
                Err(_) => {}
            }
        }
        state.before = None;
        self.save(&state)?;
        Ok((!theirs).then_some(before))
    }
}

#[cfg(windows)]
pub use on_windows::*;

#[cfg(windows)]
mod on_windows {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
    use windows::Foundation::PropertyValue;
    use windows::Graphics::Imaging::*;
    use windows::Storage::Streams::*;
    use windows::System::UserProfile::LockScreen as WindowsLockScreen;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows::Win32::System::Registry::*;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::*;

    use super::{Keeper, Kind, Screen, Shown};
    use crate::{log, settings};

    /// Often enough to follow the day; every change is written to disk by Windows.
    const EVERY: Duration = Duration::from_secs(15 * 60);
    /// After the app starts, for the weather to arrive.
    const SETTLE: Duration = Duration::from_secs(60);

    static REFUSED: AtomicBool = AtomicBool::new(false);

    /// Windows did not take our first picture.
    pub fn refused() -> bool {
        REFUSED.load(SeqCst)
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
        /// Started with the first job, so it costs nothing while this is off.
        worker: Option<(Sender<Job>, Receiver<()>)>,
    }

    impl LockScreen {
        pub fn new(on: bool) -> LockScreen {
            let mut new = LockScreen {
                on,
                next: Instant::now() + SETTLE,
                waiting: Arc::default(),
                worker: None,
            };
            if !on && keeper().state().before.is_some() {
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
            on && now >= self.next && self.waiting.load(SeqCst) == 0
        }

        pub fn show(&mut self, size: (u32, u32), bgra: Vec<u8>) {
            self.next = Instant::now() + EVERY;
            self.send(Job::Show { size, bgra });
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
                let _ = jobs.send(job);
            }
        }

        /// Before the app closes: lets a change that is under way finish.
        pub fn finish(&mut self) {
            if let Some((jobs, done)) = self.worker.take() {
                drop(jobs);
                let _ = done.recv_timeout(Duration::from_secs(5));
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
                        REFUSED.store(false, SeqCst);
                    }
                    Ok(Shown::Theirs) => {
                        log::write("lock screen was changed in Settings: leaving it alone from now on");
                        settings::update(|s| s.lock_screen = false);
                    }
                    Err(error) => {
                        log::write(&format!("lock screen not renewed: {error}"));
                        if state.before.is_none() {
                            REFUSED.store(true, SeqCst);
                            settings::update(|s| s.lock_screen = false);
                        }
                    }
                }
            }
            Job::Restore => match keeper().restore() {
                Ok(None) => {}
                Ok(Some(kind)) => {
                    log::write(&format!("lock screen put back, it was: {}", super::name(kind)));
                    if kind != Kind::Picture {
                        unsafe {
                            let page = w!("ms-settings:lockscreen");
                            ShellExecuteW(None, w!("open"), page, None, None, SW_SHOWNORMAL);
                        }
                    }
                }
                Err(error) => log::write(&format!("lock screen not put back, will retry at the next start: {error}")),
            },
        }
    }

    /// `--restore-lock-screen`, for the uninstaller. The exit code: 0 all is as it was,
    /// 1 failed, 2 Spotlight or a slideshow has to be chosen again in Settings.
    pub fn restore_and_exit() -> ! {
        let (send, receive) = channel();
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let _ = send.send(keeper().restore());
        });
        let code = match receive.recv_timeout(Duration::from_secs(20)) {
            Ok(Ok(None | Some(Kind::Picture))) => 0,
            Ok(Ok(Some(_))) => 2,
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
            WindowsLockScreen::GetImageStream().and_then(|s| bytes(&s)).map_err(|e| e.to_string())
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
        let size = stream.Size()? as u32;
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
        /// Goes on reporting the old picture.
        stuck: Cell<bool>,
    }

    impl Screen for Fake {
        fn kind(&self) -> Kind {
            self.kind.get()
        }
        fn picture(&self) -> Result<Vec<u8>, String> {
            self.picture.borrow().clone()
        }
        fn set(&self, picture: &[u8]) -> Result<(), String> {
            if self.refuses.get() {
                return Err("refused".into());
            }
            if !self.stuck.get() {
                self.kind.set(Kind::Picture);
                // Windows may store it in its own way.
                let own_way = [picture, b"."].concat();
                let _ = self.picture.replace(Ok(if picture == b"beach" { picture.into() } else { own_way }));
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
            stuck: Cell::new(false),
        };
        Keeper { screen, dir }
    }

    #[test]
    fn their_picture_comes_back() {
        let k = keeper("back", Kind::Picture);
        assert_eq!(k.restore(), Ok(None));
        for sky in [b"sky1", b"sky2", b"sky3"] {
            assert_eq!(k.show(sky), Ok(Shown::Yes));
            assert_ne!(k.screen.picture(), Ok(b"beach".to_vec()));
        }
        assert_eq!(k.restore(), Ok(Some(Kind::Picture)));
        assert_eq!(k.screen.picture(), Ok(b"beach".to_vec()));
        assert_eq!(k.restore(), Ok(None));
    }

    #[test]
    fn a_new_choice_in_settings_is_left_alone() {
        let k = keeper("choice", Kind::Picture);
        k.show(b"sky1").unwrap();
        let _ = k.screen.picture.replace(Ok(b"cat".to_vec()));
        assert_eq!(k.show(b"sky2"), Ok(Shown::Theirs));
        assert_eq!(k.restore(), Ok(None));
        assert_eq!(k.screen.picture(), Ok(b"cat".to_vec()));
        // Turned on again: now the cat is what comes back.
        k.show(b"sky3").unwrap();
        k.screen.kind.set(Kind::Spotlight);
        assert_eq!(k.restore(), Ok(None), "Spotlight was turned on meanwhile");
        assert_eq!(fs::read(k.copy()).unwrap(), b"cat");
    }

    #[test]
    fn spotlight_is_reported() {
        let k = keeper("spotlight", Kind::Spotlight);
        let _ = k.screen.picture.replace(Err("none".into()));
        assert_eq!(k.show(b"sky1"), Ok(Shown::Yes));
        assert_eq!(k.show(b"sky2"), Ok(Shown::Yes));
        assert_eq!(k.restore(), Ok(Some(Kind::Spotlight)));
    }

    #[test]
    fn nothing_is_replaced_without_a_copy() {
        let k = keeper("copy", Kind::Picture);
        let _ = k.screen.picture.replace(Err("none".into()));
        assert!(k.show(b"sky1").is_err());
        assert_eq!(k.screen.picture(), Err("none".into()));
        assert_eq!(k.restore(), Ok(None));
    }

    #[test]
    fn refusal_and_retry() {
        let k = keeper("refusal", Kind::Picture);
        k.screen.refuses.set(true);
        assert!(k.show(b"sky1").is_err());
        assert_eq!(k.restore(), Ok(None), "nothing was replaced");
        k.screen.refuses.set(false);
        k.show(b"sky1").unwrap();
        k.screen.refuses.set(true);
        assert!(k.restore().is_err());
        k.screen.refuses.set(false);
        assert_eq!(k.restore(), Ok(Some(Kind::Picture)), "remembered for the next try");
        assert_eq!(k.screen.picture(), Ok(b"beach".to_vec()));
    }

    #[test]
    fn a_picture_windows_does_not_report_is_not_taken_for_theirs() {
        let k = keeper("stuck", Kind::Picture);
        k.screen.stuck.set(true);
        assert_eq!(k.show(b"sky1"), Ok(Shown::Yes));
        assert_eq!(k.show(b"sky2"), Ok(Shown::Yes));
        assert_eq!(fs::read(k.copy()).unwrap(), b"beach");
    }

    #[test]
    fn state_survives_a_round_trip() {
        let mut state = State { before: Some(Kind::Slideshow), after: Some(Kind::Picture), seen: true, ours: vec![1, u64::MAX] };
        assert_eq!(State::parse(&state.format()), state);
        assert_eq!(State::parse("?"), State::default());
        (0..700u32).for_each(|i| state.remember(&i.to_le_bytes()));
        assert_eq!(state.ours.len(), REMEMBERED);
    }
}
