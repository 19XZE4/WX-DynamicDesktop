//! What the app costs this PC: processor and graphics time, and memory. The wallpaper
//! writes it to the log now and then; `--measure` makes a table of it. Owner: the skeleton.

use std::cell::Cell;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::core::Result;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

use crate::render::Renderer;

/// Times each frame on the graphics card. Answers arrive a few frames late, so several
/// can be on their way.
pub struct GpuTimer {
    slots: [Slot; 8],
    current: Cell<Option<usize>>,
    /// Time and number of all frames so far.
    sum: Cell<(Duration, u32)>,
}

struct Slot {
    span: ID3D11Query,
    from: ID3D11Query,
    to: ID3D11Query,
    waiting: Cell<bool>,
}

impl GpuTimer {
    pub fn new(device: &ID3D11Device) -> Result<GpuTimer> {
        let query = |kind| -> Result<ID3D11Query> {
            let mut query = None;
            let desc = D3D11_QUERY_DESC { Query: kind, MiscFlags: 0 };
            unsafe { device.CreateQuery(&desc, Some(&mut query))? };
            Ok(query.unwrap())
        };
        let slot = || -> Result<Slot> {
            Ok(Slot {
                span: query(D3D11_QUERY_TIMESTAMP_DISJOINT)?,
                from: query(D3D11_QUERY_TIMESTAMP)?,
                to: query(D3D11_QUERY_TIMESTAMP)?,
                waiting: Cell::new(false),
            })
        };
        Ok(GpuTimer {
            slots: [slot()?, slot()?, slot()?, slot()?, slot()?, slot()?, slot()?, slot()?],
            current: Cell::new(None),
            sum: Cell::default(),
        })
    }

    pub fn begin(&self, context: &ID3D11DeviceContext) {
        for slot in self.slots.iter().filter(|s| s.waiting.get()) {
            self.collect(context, slot);
        }
        // All busy: this frame goes untimed.
        self.current.set(self.slots.iter().position(|s| !s.waiting.get()));
        if let Some(i) = self.current.get() {
            unsafe {
                context.Begin(&self.slots[i].span);
                context.End(&self.slots[i].from);
            }
        }
    }

    pub fn end(&self, context: &ID3D11DeviceContext) {
        if let Some(i) = self.current.take() {
            unsafe {
                context.End(&self.slots[i].to);
                context.End(&self.slots[i].span);
            }
            self.slots[i].waiting.set(true);
        }
    }

    fn collect(&self, context: &ID3D11DeviceContext, slot: &Slot) {
        fn read<T>(context: &ID3D11DeviceContext, query: &ID3D11Query, into: &mut T) -> Result<()> {
            let into = into as *mut T as *mut c_void;
            let quietly = D3D11_ASYNC_GETDATA_DONOTFLUSH.0 as u32;
            unsafe { context.GetData(query, Some(into), size_of::<T>() as u32, quietly) }
        }
        // "Not yet" is no error either, but leaves the value alone.
        let mut span = D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default();
        let (mut from, mut to) = (0u64, 0u64);
        let answer = read(context, &slot.span, &mut span)
            .and_then(|_| read(context, &slot.from, &mut from))
            .and_then(|_| read(context, &slot.to, &mut to));
        if answer.is_ok() && (span.Frequency == 0 || from == 0 || to == 0) {
            return;
        }
        slot.waiting.set(false);
        if answer.is_ok() && !span.Disjoint.as_bool() && to >= from {
            let (sum, count) = self.sum.get();
            let took = Duration::from_secs_f64((to - from) as f64 / span.Frequency as f64);
            self.sum.set((sum + took, count + 1));
        }
    }

    pub fn total(&self) -> (Duration, u32) {
        self.sum.get()
    }
}

/// What was used over a stretch of time.
pub struct Usage {
    pub seconds: f64,
    pub frames: f64,
    /// Of the whole processor, all cores together, as Task Manager counts it.
    pub processor: f64,
    /// Average time the graphics card spent on a frame, in milliseconds.
    pub frame_cost: Option<f64>,
    /// Graphics memory in MB, and how much of it is not on the card.
    pub graphics_memory: Option<(f64, f64)>,
    pub memory: Memory,
}

/// In MB.
#[derive(Clone, Copy, Default)]
pub struct Memory {
    /// What Task Manager shows. Windows 10 and early Windows 11 do not tell.
    pub task_manager: Option<f64>,
    /// In memory now, including the parts of Windows that every program shares.
    pub with_shared: f64,
    /// Everything the app has asked for, in memory or not.
    pub reserved: f64,
}

impl Usage {
    /// Share of the time that the graphics card was busy with this app's drawing.
    pub fn graphics(&self) -> Option<f64> {
        self.frame_cost.map(|ms| ms * self.frames / self.seconds / 10.0)
    }
}

impl std::fmt::Display for Usage {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:.1} frames/s, processor {:.2}%", self.frames / self.seconds, self.processor)?;
        if let (Some(cost), Some(share)) = (self.frame_cost, self.graphics()) {
            write!(f, ", graphics {cost:.2} ms a frame = {share:.1}%")?;
        }
        let Memory { task_manager, with_shared, reserved } = self.memory;
        match task_manager {
            Some(mb) => write!(f, ", memory {mb:.0} MB ({with_shared:.0} with shared, {reserved:.0} reserved)")?,
            None => write!(f, ", memory {with_shared:.0} MB with shared ({reserved:.0} reserved)")?,
        }
        if let Some((mb, elsewhere)) = self.graphics_memory {
            write!(f, ", graphics memory {mb:.0} MB ({elsewhere:.0} not on the card)")?;
        }
        Ok(())
    }
}

/// Measures from one call of `read` to the next.
pub struct Meter {
    since: Instant,
    busy: Duration,
    frames: u64,
    drawing: (Duration, u32),
}

impl Meter {
    pub fn new(renderer: Option<&Renderer>, frames: u64) -> Meter {
        let drawing = renderer.map_or_else(Default::default, |r| r.time_drawing());
        Meter { since: Instant::now(), busy: processor_time(), frames, drawing }
    }

    pub fn running(&self) -> Duration {
        self.since.elapsed()
    }

    /// `frames` is the count so far, over the whole run.
    pub fn read(&mut self, renderer: Option<&Renderer>, frames: u64) -> Usage {
        let next = Meter::new(renderer, frames);
        // A new renderer starts again from nothing.
        let before = if next.drawing.1 < self.drawing.1 { Default::default() } else { self.drawing };
        let timed = next.drawing.1 - before.1;
        let frame_cost = (timed > 0).then(|| (next.drawing.0.saturating_sub(before.0)) / timed);
        let seconds = (next.since - self.since).as_secs_f64().max(0.001);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let usage = Usage {
            seconds,
            frames: (frames - self.frames) as f64,
            processor: (next.busy.saturating_sub(self.busy)).as_secs_f64() / seconds / cores as f64 * 100.0,
            frame_cost: frame_cost.map(|d| d.as_secs_f64() * 1000.0),
            graphics_memory: renderer.and_then(|r| r.memory()).filter(|m| *m != [0; 2]).map(|m| {
                let [on_card, elsewhere] = m.map(|b| b as f64 / MB);
                (on_card + elsewhere, elsewhere)
            }),
            memory: memory(),
        };
        *self = next;
        usage
    }
}

const MB: f64 = 1024.0 * 1024.0;

pub fn processor_time() -> Duration {
    let mut t = [FILETIME::default(); 4];
    let [made, ended, kernel, user] = &mut t;
    unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), made, ended, kernel, user);
    }
    // In units of 100 nanoseconds.
    let units = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    Duration::from_nanos((units(t[2]) + units(t[3])) * 100)
}

fn memory() -> Memory {
    unsafe {
        let mut all = PROCESS_MEMORY_COUNTERS_EX2::default();
        let into = &mut all as *mut _ as *mut PROCESS_MEMORY_COUNTERS;
        let new = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let old = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let known = GetProcessMemoryInfo(GetCurrentProcess(), into, new).is_ok();
        if !known && GetProcessMemoryInfo(GetCurrentProcess(), into, old).is_err() {
            return Memory::default();
        }
        Memory {
            task_manager: (known && all.PrivateWorkingSetSize > 0)
                .then(|| all.PrivateWorkingSetSize as f64 / MB),
            with_shared: all.WorkingSetSize as f64 / MB,
            reserved: all.PagefileUsage as f64 / MB,
        }
    }
}
