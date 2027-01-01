//! Draws a `Scene` with Direct3D 11. Clouds are drawn a few times a second, supersampled, and put
//! together for every frame from two such pictures (between.rs). What is soft is drawn small. The
//! rest is drawn at full resolution, then particles go on top. Colours have 16 bits all the way
//! and are rounded once, at the end, without dithering. Owner: the skeleton.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use windows::core::{Error, Interface, Owned, Result};
use windows::Win32::Foundation::{HANDLE, HMODULE, HWND, RECT, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::WaitForSingleObject;

use crate::between::{Between, Moment, Moved};
use crate::quality::{Quality, STEPS};
use crate::sky::Paint;
use crate::state::Scene;
use crate::usage::GpuTimer;
use crate::weather::{self, Format, Texture};
use crate::cards::{self, Card, MICROSOFT};
use crate::{fault, log, shaders};

// Constant buffers are made of 16-byte rows.
const _: () = assert!(size_of::<Uniforms>() % 16 == 0 && size_of::<Paint>() % 16 == 0);

/// When clouds are drawn in software: how old they may get in front of other things that move.
const CLOUDS_EVERY: Duration = Duration::from_millis(50);
/// In a sky that stands still, clouds are brought up to date with the light and the weather when
/// they are older than this.
const CLOUDS_OLD: Duration = Duration::from_millis(900);
/// A frame that Windows has not asked for after this long is drawn anyway.
const WAITED: Duration = Duration::from_millis(250);
/// After this many of those in a row, or frames refused for this long, the signal is given up.
const UNASKED_MOST: u32 = 4;
const REFUSED_MOST: Duration = Duration::from_secs(1);
/// A refused frame may be offered again for this long.
const FRESH: Duration = Duration::from_millis(50);
/// Clouds hang no lower than this, in units of the shorter side times `large` in weather.hlsl.
const CLOUDS_REACH: f32 = 0.57;
/// Pixels drawn to the left and right of the monitor, where clouds are about to come in.
const MARGIN: u32 = 16;
/// Fog and far rain are so soft that they are drawn only this many pixels high, or wide on a vertical monitor.
const SOFT_SIZE: u32 = 360;
/// As many as the processor's numbers have, in every step up to the finished picture.
const DEEP: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_UNORM;
/// How long to go without clouds after they failed.
const CLOUDS_AGAIN: Duration = Duration::from_secs(60);
/// How long everything to do with clouds is kept once the sky is clear. Long enough that
/// changeable weather does not load it over and over.
const KEEP_CLOUDS: Duration = Duration::from_secs(300);
/// How long to go on without the cloud texture before trying again, when graphics memory is full.
const RETRY_CLOUDS: Duration = Duration::from_secs(600);

/// The same layout as `Scene` in shaders/common.hlsl.
#[repr(C)]
struct Uniforms {
    size: [f32; 2],
    time: f32,
    aspect: f32,
    sun_dir: [f32; 3],
    sun_alt: f32,
    moon_dir: [f32; 3],
    moon_phase: f32,
    clouds: [f32; 3],
    fog: f32,
    rain: f32,
    snow: f32,
    thunder: f32,
    by_clock: f32,
    drift: [f32; 2],
    wind: [f32; 2],
    lightning: f32,
    struck: f32,
    tall: f32,
    left: f32,
    haze: f32,
    smoke: f32,
    dust: f32,
    air: f32,
    corner: [f32; 2],
    part: [f32; 2],
    sleet: f32,
    hail: f32,
    wisps: f32,
    points: f32,
}

/// The same layout as `Between` in shaders/common.hlsl.
#[repr(C)]
#[derive(Default)]
struct Putting {
    cloud_picture: [f32; 2],
    cloud_scale: f32,
    cloud_margin: f32,
    cloud_rows: f32,
    later: f32,
    drift_since: [f32; 2],
    white: f32,
    soft_shown: f32,
    spare: [f32; 2],
}

pub struct Renderer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    factory: IDXGIFactory2,
    programs: Programs,
    uniforms: ID3D11Buffer,
    light: ID3D11Buffer,
    putting: ID3D11Buffer,
    clamp: ID3D11SamplerState,
    wrap_u: ID3D11SamplerState,
    shapes: RefCell<Shapes>,
    both_sides: ID3D11RasterizerState,
    premultiplied: ID3D11BlendState,
    /// Lays one picture over another, as strongly as the blend factor says.
    fade: ID3D11BlendState,
    timer: Option<GpuTimer>,
    /// A picture the graphics card is still busy with, see `start_image`.
    coming: RefCell<Option<(ID3D11Texture2D, (u32, u32))>>,
    /// Where a picture is finished that needs more than one pass, for all monitors in turn.
    bench: RefCell<Option<Picture>>,
    /// Which of the `STEPS` to draw at. Surfaces follow with their next frame.
    step: Cell<usize>,
    pub adapter: String,
    /// Part of the processor or done in software, rather than a card with its own memory.
    pub integrated: bool,
    /// Nothing but the processor to draw with, as in many virtual machines.
    pub in_software: bool,
    /// Clouds could not be drawn, for want of memory. When to try again.
    clouds_after: Cell<Option<Instant>>,
}

/// The cloud texture, in memory only while there are clouds.
enum Shapes {
    Absent,
    /// Being unpacked on another thread, because that would hold up a frame.
    Coming(Receiver<Option<Texture>>),
    /// It could not be made. The rest of the sky is drawn without it until it is time to try again.
    Failed(Instant),
    Ready { view: ID3D11ShaderResourceView, used: Instant },
}

/// Something to draw into, and what is kept from one frame to the next.
struct Canvas {
    size: (u32, u32),
    quality: Quality,
    target: ID3D11RenderTargetView,
    /// Only one picture will be drawn, or the processor does the drawing: clouds are drawn for
    /// each frame as they are then.
    single: bool,
    clouds: RefCell<Option<Clouds>>,
    soft: RefCell<Option<Picture>>,
    sun: RefCell<Option<Picture>>,
    started: Cell<bool>,
}

/// A texture to draw into and then read.
struct Picture {
    size: (u32, u32),
    target: ID3D11RenderTargetView,
    view: ID3D11ShaderResourceView,
    used: Instant,
}

/// The clouds of one canvas.
struct Clouds {
    /// The size of the whole canvas at the clouds' resolution, and how many rows of it they fill.
    whole: (u32, u32),
    rows: u32,
    /// Colours, and what moves how. Of the moments `from`, `to` and `next`; only the first if `single`.
    pictures: Vec<(Picture, Picture)>,
    between: Between,
    /// Nothing is in the pictures yet.
    empty: bool,
    /// What `next` is drawn from, and how many rows are finished.
    next: (Scene, u32),
    /// When the light and weather in them were last looked at.
    fresh: Instant,
    used: Instant,
}

/// A finished picture, to fade from.
pub struct Kept(ID3D11ShaderResourceView);

/// A window's drawing surface.
pub struct Surface {
    chain: IDXGISwapChain1,
    flags: DXGI_SWAP_CHAIN_FLAG,
    /// Windows signals it when it can take the next frame, once for every refresh of the monitor.
    ready: Option<Owned<HANDLE>>,
    /// That signal has come, and no frame has been handed over since. Each frame needs one, or there
    /// are soon more of them on their way than buffers, and Windows refuses them.
    asked: Cell<bool>,
    /// The signal failed for this surface, so it goes by the clock alone.
    unpaced: Cell<bool>,
    /// Frames drawn without the signal, one after the other.
    unasked: Cell<u32>,
    /// When the last frame was handed over.
    handed: Cell<Instant>,
    /// Since when Windows refuses frames, and when it last did.
    refused: Cell<Option<(Instant, Instant)>>,
    /// `Putting::white`, for a screen that takes more than 8 bits a colour.
    white: Cell<f32>,
    monitor: (u32, u32),
    /// None only while it is being replaced.
    canvas: RefCell<Option<Canvas>>,
}

struct Programs {
    vs: ID3D11VertexShader,
    ps_clouds: ID3D11PixelShader,
    ps_soft: ID3D11PixelShader,
    ps_compose: ID3D11PixelShader,
    vs_particles: ID3D11VertexShader,
    ps_particles: ID3D11PixelShader,
    ps_kept: ID3D11PixelShader,
    ps_sun: ID3D11PixelShader,
    ps_finish: ID3D11PixelShader,
}

impl Programs {
    fn new(device: &ID3D11Device, code: &shaders::Compiled) -> Result<Programs> {
        let vertex = |code: &[u8]| -> Result<ID3D11VertexShader> {
            let mut made = None;
            unsafe { device.CreateVertexShader(code, None, Some(&mut made))? };
            Ok(made.unwrap())
        };
        let pixel = |code: &[u8]| -> Result<ID3D11PixelShader> {
            let mut made = None;
            unsafe { device.CreatePixelShader(code, None, Some(&mut made))? };
            Ok(made.unwrap())
        };
        let [vs, ps_clouds, ps_soft, ps_compose, vs_particles, ps_particles, ps_kept, ps_sun, ps_finish] = code;
        Ok(Programs {
            vs: vertex(vs)?,
            ps_clouds: pixel(ps_clouds)?,
            ps_soft: pixel(ps_soft)?,
            ps_compose: pixel(ps_compose)?,
            vs_particles: vertex(vs_particles)?,
            ps_particles: pixel(ps_particles)?,
            ps_kept: pixel(ps_kept)?,
            ps_sun: pixel(ps_sun)?,
            ps_finish: pixel(ps_finish)?,
        })
    }
}

impl Renderer {
    /// Draws on the graphics card, or in software where that does not work.
    pub fn new(card: Card) -> Result<Renderer> {
        let preferred = cards::find(card).map(|found| Renderer::on(D3D_DRIVER_TYPE_UNKNOWN, Some(&found)));
        if let Some(Ok(renderer)) = preferred {
            return Ok(renderer);
        }
        if let Some(Err(error)) = preferred {
            crate::log::write(&format!("the preferred graphics card does not work: {error}"));
        }
        // Whichever Windows picks.
        Renderer::on(D3D_DRIVER_TYPE_HARDWARE, None).or_else(|error| {
            crate::log::write(&format!("no graphics card to draw on: {error}"));
            Renderer::software()
        })
    }

    /// With WARP, Windows' software renderer: for PCs without a usable graphics driver, or
    /// with one that fails or is too old for the compressed cloud textures.
    pub fn software() -> Result<Renderer> {
        Renderer::on(D3D_DRIVER_TYPE_WARP, None)
    }

    fn on(kind: D3D_DRIVER_TYPE, card: Option<&IDXGIAdapter1>) -> Result<Renderer> {
        if kind != D3D_DRIVER_TYPE_WARP {
            fault::check("card")?;
        }
        fault::check("device")?;
        let (device, context) = create_device(kind, card)?;
        unsafe {
            let dxgi: IDXGIDevice1 = device.cast()?;
            // One frame on the screen and one on its way, so that a frame is hardly ever refused.
            dxgi.SetMaximumFrameLatency(2)?;
            let adapter = dxgi.GetAdapter()?;
            let factory: IDXGIFactory2 = adapter.GetParent()?;
            let desc = adapter.GetDesc()?;
            let len =
                desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
            let adapter = String::from_utf16_lossy(&desc.Description[..len]);

            let made = Programs::new(&device, &shaders::load()?);
            // Whatever is wrong with the saved ones, compiling them again puts it right.
            let programs = made.or_else(|_| Programs::new(&device, &shaders::compile()?))?;

            let mut both_sides = None;
            device.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    DepthClipEnable: true.into(),
                    ScissorEnable: true.into(),
                    ..Default::default()
                },
                Some(&mut both_sides),
            )?;
            let mut blend = D3D11_BLEND_DESC::default();
            blend.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut premultiplied = None;
            device.CreateBlendState(&blend, Some(&mut premultiplied))?;
            let target = &mut blend.RenderTarget[0];
            (target.SrcBlend, target.DestBlend) = (D3D11_BLEND_BLEND_FACTOR, D3D11_BLEND_INV_BLEND_FACTOR);
            (target.SrcBlendAlpha, target.DestBlendAlpha) = (target.SrcBlend, target.DestBlend);
            let mut fade = None;
            device.CreateBlendState(&blend, Some(&mut fade))?;
            Ok(Renderer {
                programs,
                uniforms: constants(&device, size_of::<Uniforms>())?,
                light: constants(&device, size_of::<Paint>())?,
                putting: constants(&device, size_of::<Putting>())?,
                clamp: sampler(&device, D3D11_TEXTURE_ADDRESS_CLAMP)?,
                wrap_u: sampler(&device, D3D11_TEXTURE_ADDRESS_WRAP)?,
                shapes: RefCell::new(Shapes::Absent),
                both_sides: both_sides.unwrap(),
                premultiplied: premultiplied.unwrap(),
                fade: fade.unwrap(),
                timer: GpuTimer::new(&device).ok(),
                coming: RefCell::new(None),
                bench: RefCell::new(None),
                step: Cell::new(0),
                integrated: integrated(&device, &desc),
                in_software: kind == D3D_DRIVER_TYPE_WARP || desc.VendorId == MICROSOFT,
                clouds_after: Cell::new(None),
                adapter,
                factory,
                context,
                device,
            })
        }
    }

    pub fn quality(&self) -> Quality {
        STEPS[self.step.get()]
    }

    pub fn quality_step(&self) -> usize {
        self.step.get()
    }

    pub fn set_quality(&self, step: usize) {
        self.step.set(step.min(STEPS.len() - 1));
    }

    pub fn surface(&self, hwnd: HWND, monitor: (u32, u32)) -> Result<Surface> {
        let size = self.quality().picture_size(monitor);
        fault::check("memory")?;
        let white = self.white(hwnd);
        unsafe {
            let make = |(effect, flags): (DXGI_SWAP_EFFECT, DXGI_SWAP_CHAIN_FLAG)| {
                let chain = self.factory.CreateSwapChainForHwnd(
                    &self.device,
                    hwnd,
                    &DXGI_SWAP_CHAIN_DESC1 {
                        Width: size.0,
                        Height: size.1,
                        Format: surface_format(white),
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                        // One on the screen, one on its way and one to draw into.
                        BufferCount: 3,
                        // A smaller picture is enlarged to fill the window.
                        Scaling: DXGI_SCALING_STRETCH,
                        SwapEffect: effect,
                        AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                        Flags: flags.0 as u32,
                        ..Default::default()
                    },
                    None,
                    None,
                )?;
                Ok((chain, flags))
            };
            let paced = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
            let plain = DXGI_SWAP_CHAIN_FLAG(0);
            // Early versions of Windows 10 lack the first.
            let kinds = [
                (DXGI_SWAP_EFFECT_FLIP_DISCARD, paced), (DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, paced),
                (DXGI_SWAP_EFFECT_FLIP_DISCARD, plain), (DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, plain),
            ];
            let mut made: Result<(IDXGISwapChain1, DXGI_SWAP_CHAIN_FLAG)> = make(kinds[0]);
            for &kind in &kinds[1..] {
                match &made {
                    Err(error) if error.code() == DXGI_ERROR_INVALID_CALL => made = make(kind),
                    _ => break,
                }
            }
            let (chain, flags) = made?;
            let ready = (flags == paced).then(|| {
                let chain: IDXGISwapChain2 = chain.cast().ok()?;
                // One on the screen and one on its way, so that a busy moment does not show.
                chain.SetMaximumFrameLatency(2).ok()?;
                let ready = chain.GetFrameLatencyWaitableObject();
                (!ready.is_invalid()).then(|| Owned::new(ready))
            });
            let ready = ready.flatten().or_else(fault::pace);
            let buffer: ID3D11Texture2D = chain.GetBuffer(0)?;
            let canvas = RefCell::new(Some(self.canvas(&buffer, size, self.in_software)?));
            Ok(Surface {
                canvas, monitor, chain, flags, ready, asked: Cell::new(false), white: Cell::new(white),
                unpaced: Cell::new(false), unasked: Cell::new(0), handed: Cell::new(Instant::now() - WAITED), refused: Cell::new(None),
            })
        }
    }

    /// Software drawing has more than enough to do as it is.
    fn white(&self, hwnd: HWND) -> f32 {
        if self.in_software { 0.0 } else { cards::white(hwnd) }
    }

    /// False if the window's screen has changed to or from taking more than 8 bits a colour, and the
    /// surface has to be made anew. How bright its white is can change without that.
    pub fn still_fits(&self, surface: &Surface, hwnd: HWND) -> bool {
        let white = self.white(hwnd);
        let fits = (white > 0.0) == (surface.white.get() > 0.0);
        if fits {
            surface.white.set(white);
        }
        fits
    }

    /// False when the graphics card was too busy to take the frame. Waiting for it could
    /// hold the whole app up.
    ///
    /// `over` is an earlier picture to lay over this one, and how much of it still shows. The frame
    /// stays up for `refreshes` of the monitor, 1 to 4, before `Surface::ready` asks for another.
    pub fn draw(&self, surface: &Surface, scene: &Scene, over: Option<(&Kept, f32)>, refreshes: u32) -> Result<bool> {
        fault::check("lost")?;
        if surface.ready().is_some() {
            if surface.asked() {
                surface.unasked.set(0);
            } else if surface.handed.get().elapsed() < WAITED {
                // It would only be refused.
                return Ok(false);
            } else {
                surface.unasked.set(surface.unasked.get() + 1);
                if surface.unasked.get() >= UNASKED_MOST {
                    surface.by_the_clock("no monitor asks for frames");
                }
            }
        }
        let mut canvas = surface.canvas.borrow_mut();
        if canvas.as_ref().is_none_or(|c| c.quality != self.quality()) {
            // Windows only resizes a surface that nothing is holding on to.
            *canvas = None;
            let size = self.quality().picture_size(surface.monitor);
            let buffer: ID3D11Texture2D = unsafe {
                self.context.ClearState();
                self.context.Flush();
                let chain = &surface.chain;
                chain.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, surface.flags)?;
                chain.GetBuffer(0)?
            };
            *canvas = Some(self.canvas(&buffer, size, self.in_software)?);
            surface.refused.set(None);
        }
        let canvas = canvas.as_ref().unwrap();
        // A frame that was just refused is as good as new, and drawing it again would keep the card busy.
        if surface.refused.get().is_none_or(|(since, _)| since.elapsed() > FRESH) {
            self.paint(canvas, scene, over, surface.white.get())?;
        }
        let shown = fault::check("busy")
            .and_then(|_| unsafe { surface.chain.Present(refreshes.clamp(1, 4) * surface.ready.is_some() as u32, DXGI_PRESENT_DO_NOT_WAIT).ok() });
        match shown {
            Err(error) if error.code() == DXGI_ERROR_WAS_STILL_DRAWING => {
                let now = Instant::now();
                let last = surface.refused.get().filter(|(_, last)| now - *last < WAITED);
                let since = last.map_or(now, |(since, _)| since);
                surface.refused.set(Some((since, now)));
                if now - since > REFUSED_MOST {
                    surface.by_the_clock("frames are refused");
                }
                Ok(false)
            }
            shown => shown.map(|_| {
                surface.asked.set(false);
                surface.handed.set(Instant::now());
                surface.refused.set(None);
                true
            }),
        }
    }

    /// Draws the picture that was last on this surface once more, to keep it.
    pub fn keep(&self, surface: &Surface, scene: &Scene, over: Option<(&Kept, f32)>) -> Result<Kept> {
        let canvas = surface.canvas.borrow();
        let Some(canvas) = canvas.as_ref() else { return Err(DXGI_ERROR_NOT_FOUND.into()) };
        let picture = self.picture(canvas.size, DEEP)?;
        let had_clouds = canvas.clouds.borrow().is_some();
        // With the clouds of the surface itself, or they would not be where they were.
        self.timed(|| {
            self.paint_onto(&picture.target, canvas, scene, over)?;
            // It cannot be read while it is still being drawn into.
            unsafe { self.context.OMSetRenderTargets(None, None) };
            Ok(())
        })?;
        if !had_clouds {
            // Made for this, in the light of then. The next frame needs them as they are by now.
            *canvas.clouds.borrow_mut() = None;
        }
        Ok(Kept(picture.view))
    }

    fn lay_over(&self, target: &ID3D11RenderTargetView, canvas: &Canvas, scene: &Scene, kept: &Kept, strength: f32) {
        let c = &self.context;
        unsafe {
            c.VSSetShader(&self.programs.vs, None);
            c.OMSetBlendState(&self.fade, Some(&[strength; 4]), u32::MAX);
            c.PSSetShaderResources(0, Some(&[Some(kept.0.clone())]));
            self.pass(&[target], canvas.size, &self.programs.ps_kept, scene);
            c.PSSetShaderResources(0, Some(&[None]));
            c.OMSetBlendState(None, None, u32::MAX);
        }
    }

    /// The last of these frames as BGRA bytes, top row first. Several are drawn as the wallpaper does.
    pub fn image(&self, size: (u32, u32), scenes: impl ExactSizeIterator<Item = Scene>) -> Result<Vec<u8>> {
        let texture = self.image_texture(size)?;
        let canvas = self.canvas(&texture, size, scenes.len() == 1)?;
        for scene in scenes {
            self.paint(&canvas, &scene, None, 0.0)?;
        }
        self.read(&self.copy(&texture, size)?, size, 0)
    }

    /// Like `image`, but never holds up the wallpaper: fetch it with `take_image`. False
    /// means the clouds are still being unpacked, so nothing was started; try again soon.
    pub fn start_image(&self, size: (u32, u32), scene: &Scene) -> Result<bool> {
        let w = &scene.weather;
        let needed = weather::clouds_showing(w) || weather::soft_showing(w);
        if needed && self.shapes(false)?.is_none() {
            return Ok(false);
        }
        let texture = self.image_texture(size)?;
        self.paint(&self.canvas(&texture, size, true)?, scene, None, 0.0)?;
        let copy = self.copy(&texture, size)?;
        // Without this nothing would get under way while the wallpaper is paused.
        unsafe { self.context.Flush() };
        *self.coming.borrow_mut() = Some((copy, size));
        Ok(true)
    }

    pub fn image_coming(&self) -> bool {
        self.coming.borrow().is_some()
    }

    /// The picture from `start_image` with its size, once it is finished.
    pub fn take_image(&self) -> Result<Option<((u32, u32), Vec<u8>)>> {
        let mut coming = self.coming.borrow_mut();
        let Some((copy, size)) = &*coming else { return Ok(None) };
        let size = *size;
        match self.read(copy, size, D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32) {
            Err(error) if error.code() == DXGI_ERROR_WAS_STILL_DRAWING => Ok(None),
            done => {
                *coming = None;
                done.map(|bgra| Some((size, bgra)))
            }
        }
    }

    fn image_texture(&self, size: (u32, u32)) -> Result<ID3D11Texture2D> {
        self.texture(size, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0 as u32, 0, DXGI_FORMAT_B8G8R8A8_UNORM)
    }

    /// Has it copied to where the processor can read it.
    fn copy(&self, texture: &ID3D11Texture2D, size: (u32, u32)) -> Result<ID3D11Texture2D> {
        let copy = self.texture(size, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32, DXGI_FORMAT_B8G8R8A8_UNORM)?;
        unsafe { self.context.CopyResource(&copy, texture) };
        Ok(copy)
    }

    fn read(&self, copy: &ID3D11Texture2D, (width, height): (u32, u32), flags: u32) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        unsafe {
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(copy, 0, D3D11_MAP_READ, flags, Some(&mut map))?;
            out.reserve_exact(width as usize * height as usize * 4);
            for y in 0..height as usize {
                let row = (map.pData as *const u8).add(y * map.RowPitch as usize);
                out.extend_from_slice(std::slice::from_raw_parts(row, width as usize * 4));
            }
            self.context.Unmap(copy, 0);
        }
        Ok(out)
    }

    fn texture(
        &self,
        size: (u32, u32),
        usage: D3D11_USAGE,
        bind: u32,
        cpu: u32,
        format: DXGI_FORMAT,
    ) -> Result<ID3D11Texture2D> {
        let mut texture = None;
        unsafe {
            self.device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: size.0,
                    Height: size.1,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: format,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: usage,
                    BindFlags: bind,
                    CPUAccessFlags: cpu,
                    MiscFlags: 0,
                },
                None,
                Some(&mut texture),
            )?;
        }
        Ok(texture.unwrap())
    }

    fn canvas(&self, buffer: &ID3D11Texture2D, size: (u32, u32), single: bool) -> Result<Canvas> {
        let mut target = None;
        unsafe { self.device.CreateRenderTargetView(buffer, None, Some(&mut target))? };
        Ok(Canvas {
            size,
            quality: self.quality(),
            target: target.unwrap(),
            single,
            clouds: RefCell::new(None),
            soft: RefCell::new(None),
            sun: RefCell::new(None),
            started: Cell::new(false),
        })
    }

    fn picture(&self, size: (u32, u32), format: DXGI_FORMAT) -> Result<Picture> {
        let bind = D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0;
        let texture = self.texture(size, D3D11_USAGE_DEFAULT, bind as u32, 0, format)?;
        let (mut target, mut view) = (None, None);
        unsafe {
            self.device.CreateRenderTargetView(&texture, None, Some(&mut target))?;
            self.device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
        }
        Ok(Picture { size, target: target.unwrap(), view: view.unwrap(), used: Instant::now() })
    }

    /// The cloud texture, or None while it is still being unpacked. With `wait`, never None.
    /// The one inside is None if there cannot be any: shaders then read zeros, which draws the
    /// grey of a closed sky, and fog, without shapes in them.
    fn shapes(&self, wait: bool) -> Result<Option<Option<ID3D11ShaderResourceView>>> {
        let mut shapes = self.shapes.borrow_mut();
        if matches!(&*shapes, Shapes::Failed(at) if at.elapsed() > RETRY_CLOUDS) {
            *shapes = Shapes::Absent;
        }
        if let Shapes::Absent = *shapes {
            let (send, receive) = sync_channel(1);
            let unpack = move || {
                let _ = send.send(weather::cloud_texture());
            };
            match std::thread::Builder::new().name("clouds".into()).spawn(unpack) {
                Ok(_) => *shapes = Shapes::Coming(receive),
                Err(error) => {
                    crate::log::write(&format!("no thread for the clouds: {error}"));
                    *shapes = self.upload(weather::cloud_texture())?;
                }
            }
        }
        if let Shapes::Coming(receive) = &*shapes {
            let texture = if wait {
                receive.recv().map_err(|_| TryRecvError::Disconnected)
            } else {
                receive.try_recv()
            };
            match texture {
                Ok(texture) => *shapes = self.upload(texture)?,
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => *shapes = self.upload(None)?,
            }
        }
        let Shapes::Ready { view, used } = &mut *shapes else { return Ok(Some(None)) };
        *used = Instant::now();
        Ok(Some(Some(view.clone())))
    }

    /// Hands the cloud texture to the graphics card. An error only if the card itself is gone,
    /// which needs a new renderer.
    fn upload(&self, texture: Option<Texture>) -> Result<Shapes> {
        let why = match texture.map(|t| cloud_shapes(&self.device, &t)) {
            Some(Ok(view)) => return Ok(Shapes::Ready { view, used: Instant::now() }),
            Some(Err(error)) => {
                unsafe { self.device.GetDeviceRemovedReason()? };
                error.to_string()
            }
            None => "it is damaged".into(),
        };
        crate::log::write(&format!("no cloud texture: {why}"));
        Ok(Shapes::Failed(Instant::now()))
    }

    /// A sky without clouds is better than none, so a lack of memory for them is no failure.
    fn clouds_or_none(&self, canvas: &Canvas, scene: &Scene, putting: &mut Putting) -> Result<Views> {
        match fault::check("clouds").and_then(|_| self.draw_clouds(canvas, scene, putting)) {
            Err(error) if self.lost().is_none() => {
                crate::log::write(&format!("no clouds for now: {error}"));
                self.clouds_after.set(Some(Instant::now() + CLOUDS_AGAIN));
                *canvas.clouds.borrow_mut() = None;
                *canvas.soft.borrow_mut() = None;
                *self.shapes.borrow_mut() = Shapes::Absent;
                *putting = Putting { white: putting.white, ..Putting::default() };
                Ok(Views::default())
            }
            drawn => drawn,
        }
    }

    /// Brings the canvas's clouds, fog and far rain up to date. None for what there is none of.
    fn draw_clouds(&self, canvas: &Canvas, scene: &Scene, putting: &mut Putting) -> Result<Views> {
        let w = &scene.weather;
        let (cloudy, soft) = (weather::clouds_showing(w), weather::soft_showing(w));
        // The first picture must be complete; after that, clouds fade in, so they can wait.
        let shapes = if cloudy || soft { self.shapes(!canvas.started.get())? } else { None };
        canvas.clouds.borrow_mut().take_if(|c| c.used.elapsed() > KEEP_CLOUDS);
        canvas.soft.borrow_mut().take_if(|s| s.used.elapsed() > KEEP_CLOUDS);
        let mut views = Views::default();
        let Some(shapes) = shapes else {
            let mut shapes = self.shapes.borrow_mut();
            if matches!(&*shapes, Shapes::Ready { used, .. } if used.elapsed() > KEEP_CLOUDS) {
                *shapes = Shapes::Absent;
            }
            return Ok(views);
        };
        if cloudy {
            self.draw_cloud_pictures(canvas, scene, &shapes, putting, &mut views)?;
        }
        if soft {
            let (width, height) = canvas.size;
            let short = width.min(height);
            let least = SOFT_SIZE.min(short);
            let small = |side: u32| ((side as u64 * least as u64 + short as u64 / 2) / short as u64) as u32;
            let size = (small(width), small(height));
            views[2] = Some(self.draw_small(&canvas.soft, size, &self.programs.ps_soft, &shapes, scene)?);
            putting.soft_shown = 1.0;
        }
        Ok(views)
    }

    /// Draws something soft into a picture of its own.
    fn draw_small(
        &self,
        kept: &RefCell<Option<Picture>>,
        size: (u32, u32),
        program: &ID3D11PixelShader,
        shapes: &Option<ID3D11ShaderResourceView>,
        scene: &Scene,
    ) -> Result<ID3D11ShaderResourceView> {
        let mut kept = kept.borrow_mut();
        let picture = match &mut *kept {
            Some(picture) => picture,
            none => none.insert(self.picture(size, DEEP)?),
        };
        picture.used = Instant::now();
        unsafe {
            // It cannot be read while it is being drawn.
            self.context.PSSetShaderResources(0, Some(&[None, shapes.clone(), None, None, None, None, None]));
            self.pass(&[&picture.target], size, program, scene);
            // Direct3D silently refuses a texture that is still the target, so let go.
            self.context.OMSetRenderTargets(None, None);
        }
        Ok(picture.view.clone())
    }

    /// Draws as much of the clouds as this frame has to, and says how to put them together.
    fn draw_cloud_pictures(
        &self,
        canvas: &Canvas,
        scene: &Scene,
        shapes: &Option<ID3D11ShaderResourceView>,
        putting: &mut Putting,
        views: &mut Views,
    ) -> Result<()> {
        let by = canvas.quality.clouds;
        let whole = (canvas.size.0.div_ceil(by), canvas.size.1.div_ceil(by));
        let rows = cloud_rows(&scene.view, whole);
        if rows == 0 {
            return Ok(());
        }
        let now = Moment { time: scene.time, drift: scene.drift };
        let wind = scene.wind;
        let at = |m: Moment| Scene { time: m.time, drift: m.drift, ..*scene };
        let mut kept = canvas.clouds.borrow_mut();
        if kept.as_ref().is_none_or(|c| (c.whole, c.rows) != (whole, rows)) {
            *kept = None;
            let size = (whole.0 + 2 * MARGIN, rows);
            let pictures = (0..if canvas.single { 1 } else { 3 })
                .map(|_| Ok((self.picture(size, DEEP)?, self.picture(size, DXGI_FORMAT_R8G8_UNORM)?)))
                .collect::<Result<_>>()?;
            let between = Between::new(now, wind);
            let now = Instant::now();
            *kept = Some(Clouds { whole, rows, pictures, between, empty: true, next: (*scene, 0), fresh: now, used: now });
        }
        let clouds = kept.as_mut().unwrap();
        let new = std::mem::replace(&mut clouds.empty, false);
        clouds.used = Instant::now();
        let draw = |clouds: &Clouds, which: usize, scene: &Scene, rows: std::ops::Range<u32>| {
            if !rows.is_empty() {
                self.draw_cloud_rows(&clouds.pictures[which], clouds.whole, scene, rows, shapes, canvas);
            }
        };
        if canvas.single {
            if new || clouds.fresh.elapsed() >= CLOUDS_EVERY {
                draw(clouds, 0, scene, 0..rows);
                clouds.fresh = Instant::now();
            }
        } else {
            let moved = if new { Moved::Elsewhere } else { clouds.between.go_on(now) };
            if moved == Moved::Elsewhere {
                clouds.between = Between::new(now, wind);
            }
            let again = moved == Moved::Elsewhere
                // The light and the weather go on while the clouds stand still.
                || moved == Moved::Not && clouds.fresh.elapsed() > CLOUDS_OLD;
            if again {
                draw(clouds, 0, &at(clouds.between.from), 0..rows);
                draw(clouds, 1, &at(clouds.between.to), 0..rows);
                clouds.next = (at(clouds.between.next), 0);
            }
            if again || moved == Moved::On {
                clouds.fresh = Instant::now();
            }
            while clouds.between.turn(now, wind) {
                let (next, done) = clouds.next;
                draw(clouds, 2, &next, done..rows);
                clouds.pictures.rotate_left(1);
                clouds.next = (at(clouds.between.next), 0);
            }
            let (next, done) = clouds.next;
            let needed = ((clouds.between.way * rows as f32).ceil() as u32).min(rows);
            draw(clouds, 2, &next, done..needed);
            clouds.next.1 = done.max(needed);
            putting.later = clouds.between.way;
            putting.drift_since = clouds.between.drift_since();
            let (color, moves) = &clouds.pictures[1];
            (views[3], views[5]) = (Some(color.view.clone()), Some(moves.view.clone()));
        }
        let (color, moves) = &clouds.pictures[0];
        (views[0], views[4]) = (Some(color.view.clone()), Some(moves.view.clone()));
        putting.cloud_picture = [color.size.0 as f32, color.size.1 as f32];
        putting.cloud_scale = 1.0 / by as f32;
        putting.cloud_margin = MARGIN as f32;
        putting.cloud_rows = (rows * by) as f32;
        Ok(())
    }

    fn draw_cloud_rows(
        &self,
        (color, moves): &(Picture, Picture),
        whole: (u32, u32),
        scene: &Scene,
        rows: std::ops::Range<u32>,
        shapes: &Option<ID3D11ShaderResourceView>,
        canvas: &Canvas,
    ) {
        unsafe {
            self.light(scene, canvas);
            // None of these can be read while it is being drawn.
            self.context.PSSetShaderResources(0, Some(&[None, shapes.clone(), None, None, None, None, None]));
            let targets = [&color.target, &moves.target];
            let points = canvas.quality.points as f32;
            self.pass_part(&targets, whole, &self.programs.ps_clouds, scene, MARGIN, rows, points);
            self.context.OMSetRenderTargets(None, None);
        }
    }

    /// The time the graphics card has spent drawing so far, and on how many frames.
    pub fn time_drawing(&self) -> (Duration, u32) {
        self.timer.as_ref().map_or_else(Default::default, |t| t.total())
    }

    /// Graphics memory this program is using now, in bytes: on the card itself, and in the PC's own
    /// memory, which is all that graphics built into the processor have.
    pub fn memory(&self) -> Option<[u64; 2]> {
        unsafe {
            let adapter: IDXGIAdapter3 =
                self.device.cast::<IDXGIDevice>().ok()?.GetAdapter().ok()?.cast().ok()?;
            let mut used = [0; 2];
            let groups = [DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL];
            for (group, used) in groups.into_iter().zip(&mut used) {
                let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                adapter.QueryVideoMemoryInfo(0, group, &mut info).ok()?;
                *used = info.CurrentUsage;
            }
            Some(used)
        }
    }

    /// Why Windows took the graphics card away, if it did: a crash, a hang or an update.
    pub fn lost(&self) -> Option<Error> {
        unsafe { self.device.GetDeviceRemovedReason().err() }
    }

    /// Whether there is a `time_drawing` to go by. Without a graphics card it says nothing.
    pub fn is_timed(&self) -> bool {
        self.timer.is_some() && !self.in_software
    }

    /// False once graphics cards or their drivers have come or gone since this was made.
    pub fn is_current(&self) -> bool {
        unsafe { self.factory.IsCurrent().as_bool() }
    }

    /// Gives back what only a moving sky needs, which is most of the memory. The next frame makes
    /// it again, and looks the same. The cloud texture stays: unpacking it takes a moment.
    pub fn let_go<'a>(&self, surfaces: impl Iterator<Item = &'a Surface>) {
        let mut held = self.bench.borrow_mut().take().is_some();
        for canvas in surfaces.map(|s| s.canvas.borrow()) {
            let Some(canvas) = canvas.as_ref() else { continue };
            held |= canvas.clouds.borrow_mut().take().is_some();
            held |= canvas.soft.borrow_mut().take().is_some();
            held |= canvas.sun.borrow_mut().take().is_some();
        }
        if held {
            unsafe {
                // Nothing goes before the card is done with it and has been told.
                self.context.ClearState();
                self.context.Flush();
            }
        }
    }

    /// Hands working memory back while nothing is being drawn. The next frame takes it again.
    pub fn rest(&self) {
        unsafe {
            self.context.ClearState();
            if let Ok(device) = self.device.cast::<IDXGIDevice3>() {
                device.Trim();
            }
        }
    }

    fn timed(&self, draw: impl FnOnce() -> Result<()>) -> Result<()> {
        if let Some(timer) = &self.timer {
            timer.begin(&self.context);
        }
        let drawn = draw();
        if let Some(timer) = &self.timer {
            timer.end(&self.context);
        }
        drawn
    }

    fn paint(&self, canvas: &Canvas, scene: &Scene, over: Option<(&Kept, f32)>, white: f32) -> Result<()> {
        self.timed(|| {
            self.bench.borrow_mut().take_if(|b| b.used.elapsed() > KEEP_CLOUDS);
            let simple = over.is_none() && white == 0.0 && self.particles(canvas, scene) == 0;
            if simple {
                return self.paint_onto(&canvas.target, canvas, scene, None);
            }
            // Laid over each other in 8 bits, things would be rounded every time.
            let mut bench = self.bench.borrow_mut();
            let (wide, high) = canvas.size;
            if bench.as_ref().is_none_or(|b| b.size.0 < wide || b.size.1 < high) {
                let had = bench.take().map_or((0, 0), |b| b.size);
                *bench = Some(self.picture((wide.max(had.0), high.max(had.1)), DEEP)?);
            }
            let bench = bench.as_mut().unwrap();
            bench.used = Instant::now();
            self.paint_onto(&bench.target, canvas, scene, over)?;
            let c = &self.context;
            unsafe {
                let putting = Putting { white, ..Putting::default() };
                c.UpdateSubresource(&self.putting, 0, None, &putting as *const _ as *const c_void, 0, 0);
                c.OMSetBlendState(None, None, u32::MAX);
                c.VSSetShader(&self.programs.vs, None);
                c.OMSetRenderTargets(None, None);
                c.PSSetShaderResources(0, Some(&[Some(bench.view.clone())]));
                self.pass(&[&canvas.target], canvas.size, &self.programs.ps_finish, scene);
                c.PSSetShaderResources(0, Some(&[None]));
            }
            Ok(())
        })?;
        canvas.started.set(true);
        Ok(())
    }

    fn particles(&self, canvas: &Canvas, scene: &Scene) -> u32 {
        crate::precipitation::particles(&scene.weather, scene.view.picture(canvas.size).1)
    }

    /// The light of this scene, for the passes that follow.
    unsafe fn light(&self, scene: &Scene, canvas: &Canvas) -> Paint {
        let (main, units) = scene.view.picture(canvas.size);
        let light = crate::sky::paint(&scene.celestial, &scene.weather, scene.time)
            .seen_from(main, units, scene.time);
        self.context.UpdateSubresource(&self.light, 0, None, &light as *const _ as *const c_void, 0, 0);
        light
    }

    fn paint_onto(
        &self,
        target: &ID3D11RenderTargetView,
        canvas: &Canvas,
        scene: &Scene,
        over: Option<(&Kept, f32)>,
    ) -> Result<()> {
        let particles = self.particles(canvas, scene);
        let buffers = [Some(self.uniforms.clone()), Some(self.light.clone()), Some(self.putting.clone())];
        let c = &self.context;
        unsafe {
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.RSSetState(&self.both_sides);
            c.OMSetBlendState(None, None, u32::MAX);
            c.VSSetShader(&self.programs.vs, None);
            c.VSSetConstantBuffers(0, Some(&buffers));
            c.PSSetConstantBuffers(0, Some(&buffers));
            c.PSSetSamplers(0, Some(&[Some(self.clamp.clone()), Some(self.wrap_u.clone())]));
            self.light(scene, canvas);
            let mut putting = Putting::default();
            // With nothing bound the shader reads zeros, which is a sky without clouds or fog.
            let resting = self.clouds_after.get().is_some_and(|after| Instant::now() < after);
            let mut views = if resting { Views::default() } else { self.clouds_or_none(canvas, scene, &mut putting)? };
            // The clouds may have been of another moment.
            let light = self.light(scene, canvas);
            canvas.sun.borrow_mut().take_if(|s| s.used.elapsed() > KEEP_CLOUDS);
            if light.sun_glow > 0.0 {
                // All of it is soft enough for half the resolution.
                let size = (canvas.size.0.div_ceil(2), canvas.size.1.div_ceil(2));
                views[6] = Some(self.draw_small(&canvas.sun, size, &self.programs.ps_sun, &None, scene)?);
            }
            c.UpdateSubresource(&self.putting, 0, None, &putting as *const _ as *const c_void, 0, 0);
            c.PSSetShaderResources(0, Some(&views));
            self.pass(&[target], canvas.size, &self.programs.ps_compose, scene);
            if particles > 0 {
                c.OMSetBlendState(&self.premultiplied, None, u32::MAX);
                c.VSSetShader(&self.programs.vs_particles, None);
                c.PSSetShader(&self.programs.ps_particles, None);
                c.DrawInstanced(6, particles, 0, 0);
                c.OMSetBlendState(None, None, u32::MAX);
            }
            if let Some((kept, strength)) = over {
                self.lay_over(target, canvas, scene, kept, strength);
            }
            c.PSSetShaderResources(0, Some(&Views::default()));
        }
        Ok(())
    }

    unsafe fn pass(&self, targets: &[&ID3D11RenderTargetView], size: (u32, u32), shader: &ID3D11PixelShader, scene: &Scene) {
        self.pass_part(targets, size, shader, scene, 0, 0..size.1, 1.0);
    }

    /// Draws only some rows, and `margin` pixels more on either side than the scene's view has.
    #[allow(clippy::too_many_arguments)]
    unsafe fn pass_part(
        &self,
        targets: &[&ID3D11RenderTargetView],
        size: (u32, u32),
        shader: &ID3D11PixelShader,
        scene: &Scene,
        margin: u32,
        rows: std::ops::Range<u32>,
        points: f32,
    ) {
        let ([w, h], [left, top]) = scene.view.pixels(size);
        let corner = [left - margin as f32, top];
        let [aspect, tall] = scene.view.picture(size).1;
        let (sky, weather) = (&scene.celestial, &scene.weather);
        let uniforms = Uniforms {
            size: [w, h],
            time: scene.time,
            aspect,
            sun_dir: sky.sun,
            sun_alt: sky.sun_altitude,
            moon_dir: sky.moon,
            moon_phase: sky.moon_phase,
            clouds: [weather.cloud_low, weather.cloud_mid, weather.cloud_high],
            fog: weather.fog,
            rain: weather.rain,
            snow: weather.snow,
            thunder: weather.thunder,
            by_clock: scene.by_clock,
            drift: scene.drift,
            wind: scene.wind,
            lightning: scene.lightning,
            struck: scene.struck,
            tall,
            left: scene.view.left,
            haze: weather.haze,
            smoke: weather.smoke,
            dust: weather.dust,
            air: scene.air[0],
            corner,
            part: [size.0 as f32, size.1 as f32],
            sleet: weather.sleet,
            hail: weather.hail,
            wisps: scene.air[1],
            points,
        };
        let c = &self.context;
        c.UpdateSubresource(&self.uniforms, 0, None, &uniforms as *const _ as *const c_void, 0, 0);
        let targets: Vec<_> = targets.iter().map(|&t| Some(t.clone())).collect();
        c.OMSetRenderTargets(Some(&targets), None);
        let (right, first, end) = ((size.0 + 2 * margin) as i32, rows.start as i32, rows.end as i32);
        c.RSSetScissorRects(Some(&[RECT { left: 0, top: first, right, bottom: end }]));
        // The whole picture; what is outside this monitor is cut off.
        c.RSSetViewports(Some(&[D3D11_VIEWPORT {
            TopLeftX: -left,
            TopLeftY: -top,
            Width: w + 2.0 * margin as f32,
            Height: h,
            MaxDepth: 1.0,
            ..Default::default()
        }]));
        c.PSSetShader(shader, None);
        c.Draw(3, 0);
    }
}

/// What the shaders read, by its place: see common.hlsl.
type Views = [Option<ID3D11ShaderResourceView>; 7];

impl Surface {
    /// Signalled when it is time for the next frame. Waiting for it uses that up: see `was_asked`.
    pub fn ready(&self) -> Option<HANDLE> {
        self.ready.as_ref().filter(|_| !self.unpaced.get()).map(|ready| **ready)
    }

    /// Somebody has waited for `ready`, which the next `asked` should know.
    pub fn was_asked(&self) {
        self.asked.set(true);
    }

    /// Whether it is time for the next frame. Stays true until one is handed over.
    pub fn asked(&self) -> bool {
        if !self.asked.get() {
            self.asked.set(self.ready().is_some_and(|ready| unsafe { WaitForSingleObject(ready, 0) } == WAIT_OBJECT_0));
        }
        self.asked.get()
    }

    /// Whatever is wrong with the signal, the sky must not stand still because of it.
    fn by_the_clock(&self, why: &str) {
        if !self.unpaced.replace(true) {
            let way = if self.ready.is_some() { "going by the clock from now on" } else { "still trying" };
            log::write(&format!("monitor {}x{}: {why}, {way}", self.monitor.0, self.monitor.1));
        }
    }

    /// For the log, when colours leave here with more than 8 bits.
    pub fn depth(&self) -> String {
        let white = self.white.get();
        if white > 0.0 { format!(", 16 bits a colour, white at {white:.2}") } else { String::new() }
    }
}

/// Plain amounts of light in 16 bits a colour, for a screen that takes more than 8 itself.
fn surface_format(white: f32) -> DXGI_FORMAT {
    if white > 0.0 { DXGI_FORMAT_R16G16B16A16_FLOAT } else { DXGI_FORMAT_B8G8R8A8_UNORM }
}

/// How many rows of this canvas, from its top, can have clouds in them.
fn cloud_rows(view: &crate::span::View, canvas: (u32, u32)) -> u32 {
    let ([_, high], [_, above]) = view.pixels(canvas);
    let tall = view.picture(canvas).1[1];
    let rows = CLOUDS_REACH * tall.clamp(1.0, 2.2) / tall * high - above;
    (rows.ceil().max(0.0) as u32).min(canvas.1)
}

fn constants(device: &ID3D11Device, size: usize) -> Result<ID3D11Buffer> {
    let mut buffer = None;
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: size as u32,
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        ..Default::default()
    };
    unsafe { device.CreateBuffer(&desc, None, Some(&mut buffer))? };
    Ok(buffer.unwrap())
}

fn sampler(device: &ID3D11Device, sideways: D3D11_TEXTURE_ADDRESS_MODE) -> Result<ID3D11SamplerState> {
    let mut sampler = None;
    let desc = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
        AddressU: sideways,
        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
        ComparisonFunc: D3D11_COMPARISON_NEVER,
        MaxLOD: f32::MAX,
        ..Default::default()
    };
    unsafe { device.CreateSamplerState(&desc, Some(&mut sampler))? };
    Ok(sampler.unwrap())
}

fn cloud_shapes(device: &ID3D11Device, t: &Texture) -> Result<ID3D11ShaderResourceView> {
    assert_eq!(t.levels.len(), (t.slices * t.mips) as usize, "cloud texture levels");
    let (format, block, bytes) = match t.format {
        Format::Rgba8 => (DXGI_FORMAT_R8G8B8A8_UNORM, 1, 4),
        Format::Bc3 => (DXGI_FORMAT_BC3_UNORM, 4, 16),
        Format::Bc7 => (DXGI_FORMAT_BC7_UNORM, 4, 16),
    };
    let mut levels = Vec::with_capacity(t.levels.len());
    for (i, place) in t.levels.iter().enumerate() {
        let data = &t.data[place.clone()];
        let mip = i as u32 % t.mips;
        let pitch = (t.width >> mip).max(1).div_ceil(block) * bytes;
        let rows = (t.height >> mip).max(1).div_ceil(block);
        assert_eq!(data.len(), (pitch * rows) as usize, "cloud texture level {i}");
        levels.push(D3D11_SUBRESOURCE_DATA {
            pSysMem: data.as_ptr() as *const c_void,
            SysMemPitch: pitch,
            SysMemSlicePitch: 0,
        });
    }
    let (mut texture, mut view) = (None, None);
    let desc = D3D11_TEXTURE2D_DESC {
        Width: t.width,
        Height: t.height,
        MipLevels: t.mips,
        ArraySize: t.slices,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        ..Default::default()
    };
    // Spelled out, because a single slice would otherwise not be viewed as an array.
    let as_array = D3D11_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2DARRAY,
        Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2DArray: D3D11_TEX2D_ARRAY_SRV {
                MostDetailedMip: 0,
                MipLevels: t.mips,
                FirstArraySlice: 0,
                ArraySize: t.slices,
            },
        },
    };
    unsafe {
        device.CreateTexture2D(&desc, Some(levels.as_ptr()), Some(&mut texture))?;
        device.CreateShaderResourceView(&texture.unwrap(), Some(&as_array), Some(&mut view))?;
    }
    Ok(view.unwrap())
}

/// Whether the graphics share the processor's memory, which is what sets graphics built
/// into a processor apart. Windows' software renderer counts too.
fn integrated(device: &ID3D11Device, desc: &DXGI_ADAPTER_DESC) -> bool {
    let mut options = D3D11_FEATURE_DATA_D3D11_OPTIONS2::default();
    let known = unsafe {
        device.CheckFeatureSupport(
            D3D11_FEATURE_D3D11_OPTIONS2,
            &mut options as *mut _ as *mut c_void,
            size_of_val(&options) as u32,
        )
    };
    desc.VendorId == MICROSOFT || (known.is_ok() && options.UnifiedMemoryArchitecture.as_bool())
}

fn create_device(kind: D3D_DRIVER_TYPE, card: Option<&IDXGIAdapter1>) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    unsafe {
        let card: Option<IDXGIAdapter> = card.map(|c| c.cast()).transpose()?;
        D3D11CreateDevice(
            card.as_ref(),
            kind,
            HMODULE::default(),
            // Only this thread ever draws, so Direct3D need not guard against others.
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    Ok((device.unwrap(), context.unwrap()))
}
