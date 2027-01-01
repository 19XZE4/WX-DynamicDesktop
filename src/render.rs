//! Draws a `Scene` with Direct3D 11. Clouds go into a half-resolution texture first,
//! then everything is put together at full
//! resolution, then particles go on top. Owner: the skeleton.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use windows::core::{Error, Interface, Result};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

use crate::quality::{Quality, STEPS};
use crate::sky::Paint;
use crate::state::Scene;
use crate::usage::GpuTimer;
use crate::weather::{self, Format, Texture};
use crate::{fault, shaders};

// Constant buffers are made of 16-byte rows.
const _: () = assert!(size_of::<Uniforms>() % 16 == 0 && size_of::<Paint>() % 16 == 0);

/// Clouds drift slowly enough to be redrawn this often while rain falls in front of them...
const CLOUDS_EVERY: Duration = Duration::from_millis(50);
/// ...unless the nearest, which cross 3.4 screen heights for every 1 of drift, would jump by
/// more than this many pixels.
const CLOUDS_STEP: f32 = 1.5;
/// Fog is so soft that it is drawn only this many pixels high, or wide on a vertical monitor.
const FOG_SIZE: u32 = 270;
/// The maker of the software renderer, among the makers of graphics cards.
const MICROSOFT: u32 = 0x1414;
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
    star_angle: f32,
    drift: [f32; 2],
    wind: [f32; 2],
    lightning: f32,
    ground: f32,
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
    unused: f32,
}

pub struct Renderer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    factory: IDXGIFactory2,
    programs: Programs,
    uniforms: ID3D11Buffer,
    light: ID3D11Buffer,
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

/// Something to draw into.
struct Canvas {
    size: (u32, u32),
    quality: Quality,
    target: ID3D11RenderTargetView,
    clouds: RefCell<Option<Clouds>>,
    fog: RefCell<Option<Clouds>>,
    started: Cell<bool>,
}

/// The finished clouds or fog of one canvas, at a lower resolution.
struct Clouds {
    target: ID3D11RenderTargetView,
    view: ID3D11ShaderResourceView,
    /// When they were last drawn, and how far they had drifted. None before the first time.
    drawn: Option<(Instant, [f32; 2])>,
    used: Instant,
}

/// A finished picture, to fade from.
pub struct Kept(ID3D11ShaderResourceView);

/// A window's drawing surface.
pub struct Surface {
    chain: IDXGISwapChain1,
    monitor: (u32, u32),
    /// None only while it is being replaced.
    canvas: RefCell<Option<Canvas>>,
}

struct Programs {
    vs: ID3D11VertexShader,
    ps_clouds: ID3D11PixelShader,
    ps_fog: ID3D11PixelShader,
    ps_compose: ID3D11PixelShader,
    vs_particles: ID3D11VertexShader,
    ps_particles: ID3D11PixelShader,
    ps_kept: ID3D11PixelShader,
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
        let [vs, ps_clouds, ps_fog, ps_compose, vs_particles, ps_particles, ps_kept] = code;
        Ok(Programs {
            vs: vertex(vs)?,
            ps_clouds: pixel(ps_clouds)?,
            ps_fog: pixel(ps_fog)?,
            ps_compose: pixel(ps_compose)?,
            vs_particles: vertex(vs_particles)?,
            ps_particles: pixel(ps_particles)?,
            ps_kept: pixel(ps_kept)?,
        })
    }
}

impl Renderer {
    /// Draws on the graphics card, or in software where that does not work.
    pub fn new() -> Result<Renderer> {
        Renderer::on(D3D_DRIVER_TYPE_HARDWARE).or_else(|error| {
            crate::log::write(&format!("no graphics card to draw on: {error}"));
            Renderer::software()
        })
    }

    /// With WARP, Windows' software renderer: for PCs without a usable graphics driver, or
    /// with one that fails or is too old for the compressed cloud textures.
    pub fn software() -> Result<Renderer> {
        Renderer::on(D3D_DRIVER_TYPE_WARP)
    }

    fn on(kind: D3D_DRIVER_TYPE) -> Result<Renderer> {
        if kind == D3D_DRIVER_TYPE_HARDWARE {
            fault::check("card")?;
        }
        fault::check("device")?;
        let (device, context) = create_device(kind)?;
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
                clamp: sampler(&device, D3D11_TEXTURE_ADDRESS_CLAMP)?,
                wrap_u: sampler(&device, D3D11_TEXTURE_ADDRESS_WRAP)?,
                shapes: RefCell::new(Shapes::Absent),
                both_sides: both_sides.unwrap(),
                premultiplied: premultiplied.unwrap(),
                fade: fade.unwrap(),
                timer: GpuTimer::new(&device).ok(),
                coming: RefCell::new(None),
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
        unsafe {
            let make = |effect| self.factory.CreateSwapChainForHwnd(
                &self.device,
                hwnd,
                &DXGI_SWAP_CHAIN_DESC1 {
                    Width: size.0,
                    Height: size.1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    // A smaller picture is enlarged to fill the window.
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: effect,
                    AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                    ..Default::default()
                },
                None,
                None,
            );
            // Early versions of Windows 10 lack the first.
            let chain = match make(DXGI_SWAP_EFFECT_FLIP_DISCARD) {
                Err(error) if error.code() == DXGI_ERROR_INVALID_CALL => make(DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL)?,
                made => made?,
            };
            let buffer: ID3D11Texture2D = chain.GetBuffer(0)?;
            Ok(Surface { canvas: RefCell::new(Some(self.canvas(&buffer, size)?)), monitor, chain })
        }
    }

    /// False when the graphics card was too busy to take the frame. Waiting for it could
    /// hold the whole app up.
    ///
    /// `over` is an earlier picture to lay over this one, and how much of it still shows.
    pub fn draw(&self, surface: &Surface, scene: &Scene, over: Option<(&Kept, f32)>) -> Result<bool> {
        fault::check("lost")?;
        let mut canvas = surface.canvas.borrow_mut();
        if canvas.as_ref().is_none_or(|c| c.quality != self.quality()) {
            // Windows only resizes a surface that nothing is holding on to.
            *canvas = None;
            let size = self.quality().picture_size(surface.monitor);
            let buffer: ID3D11Texture2D = unsafe {
                self.context.ClearState();
                self.context.Flush();
                let chain = &surface.chain;
                chain.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
                chain.GetBuffer(0)?
            };
            *canvas = Some(self.canvas(&buffer, size)?);
        }
        let canvas = canvas.as_ref().unwrap();
        self.paint(canvas, scene)?;
        if let Some((kept, strength)) = over {
            self.lay_over(canvas, scene, kept, strength);
        }
        let shown = fault::check("busy")
            .and_then(|_| unsafe { surface.chain.Present(0, DXGI_PRESENT_DO_NOT_WAIT).ok() });
        match shown {
            Err(error) if error.code() == DXGI_ERROR_WAS_STILL_DRAWING => Ok(false),
            shown => shown.map(|_| true),
        }
    }

    /// Draws the picture that was last on this surface once more, to keep it.
    pub fn keep(&self, surface: &Surface, scene: &Scene, over: Option<(&Kept, f32)>) -> Result<Kept> {
        let size = self.quality().picture_size(surface.monitor);
        let bind = D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0;
        let texture = self.texture(size, D3D11_USAGE_DEFAULT, bind as u32, 0, DXGI_FORMAT_B8G8R8A8_UNORM)?;
        let canvas = self.canvas(&texture, size)?;
        self.paint(&canvas, scene)?;
        if let Some((kept, strength)) = over {
            self.lay_over(&canvas, scene, kept, strength);
        }
        let mut view = None;
        unsafe {
            // It cannot be read while it is still being drawn into.
            self.context.OMSetRenderTargets(None, None);
            self.device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
        }
        Ok(Kept(view.unwrap()))
    }

    fn lay_over(&self, canvas: &Canvas, scene: &Scene, kept: &Kept, strength: f32) {
        let c = &self.context;
        unsafe {
            c.VSSetShader(&self.programs.vs, None);
            c.OMSetBlendState(&self.fade, Some(&[strength; 4]), u32::MAX);
            c.PSSetShaderResources(0, Some(&[Some(kept.0.clone())]));
            self.pass(&canvas.target, canvas.size, &self.programs.ps_kept, scene);
            c.PSSetShaderResources(0, Some(&[None]));
            c.OMSetBlendState(None, None, u32::MAX);
        }
    }

    /// One frame as BGRA bytes, top row first.
    pub fn image(&self, width: u32, height: u32, scene: &Scene) -> Result<Vec<u8>> {
        let copy = self.draw_copy((width, height), scene)?;
        self.read(&copy, (width, height), 0)
    }

    /// Like `image`, but never holds up the wallpaper: fetch it with `take_image`. False
    /// means the clouds are still being unpacked, so nothing was started; try again soon.
    pub fn start_image(&self, size: (u32, u32), scene: &Scene) -> Result<bool> {
        let w = &scene.weather;
        let needed = weather::clouds_showing(w) || weather::air(w) > weather::AIR_NONE;
        if needed && self.shapes(false)?.is_none() {
            return Ok(false);
        }
        let copy = self.draw_copy(size, scene)?;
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

    /// Draws a frame and has it copied to where the processor can read it.
    fn draw_copy(&self, size: (u32, u32), scene: &Scene) -> Result<ID3D11Texture2D> {
        let texture =
            self.texture(size, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0 as u32, 0, DXGI_FORMAT_B8G8R8A8_UNORM)?;
        self.paint(&self.canvas(&texture, size)?, scene)?;
        let copy = self.texture(size, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32, DXGI_FORMAT_B8G8R8A8_UNORM)?;
        unsafe { self.context.CopyResource(&copy, &texture) };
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

    fn canvas(&self, buffer: &ID3D11Texture2D, size: (u32, u32)) -> Result<Canvas> {
        let mut target = None;
        unsafe { self.device.CreateRenderTargetView(buffer, None, Some(&mut target))? };
        Ok(Canvas {
            size,
            quality: self.quality(),
            target: target.unwrap(),
            clouds: RefCell::new(None),
            fog: RefCell::new(None),
            started: Cell::new(false),
        })
    }

    /// Somewhere to draw clouds or fog, of this size.
    fn clouds(&self, size: (u32, u32), format: DXGI_FORMAT) -> Result<Clouds> {
        let bind = D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0;
        let texture = self.texture(size, D3D11_USAGE_DEFAULT, bind as u32, 0, format)?;
        let (mut target, mut view) = (None, None);
        unsafe {
            self.device.CreateRenderTargetView(&texture, None, Some(&mut target))?;
            self.device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
        }
        Ok(Clouds { target: target.unwrap(), view: view.unwrap(), drawn: None, used: Instant::now() })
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
    fn clouds_or_none(&self, canvas: &Canvas, scene: &Scene) -> Result<[Option<ID3D11ShaderResourceView>; 2]> {
        match fault::check("clouds").and_then(|_| self.draw_clouds(canvas, scene)) {
            Err(error) if self.lost().is_none() => {
                crate::log::write(&format!("no clouds for now: {error}"));
                self.clouds_after.set(Some(Instant::now() + CLOUDS_AGAIN));
                *canvas.clouds.borrow_mut() = None;
                *canvas.fog.borrow_mut() = None;
                *self.shapes.borrow_mut() = Shapes::Absent;
                Ok([None, None])
            }
            drawn => drawn,
        }
    }

    /// Brings the canvas's clouds and fog up to date. None for what there is none of.
    fn draw_clouds(&self, canvas: &Canvas, scene: &Scene) -> Result<[Option<ID3D11ShaderResourceView>; 2]> {
        let w = &scene.weather;
        let (cloudy, foggy) = (weather::clouds_showing(w), weather::air(w) > weather::AIR_NONE);
        // The first picture must be complete; after that, clouds fade in, so they can wait.
        let shapes = if cloudy || foggy { self.shapes(!canvas.started.get())? } else { None };
        for kept in [&canvas.clouds, &canvas.fog] {
            let mut kept = kept.borrow_mut();
            if kept.as_ref().is_some_and(|c| c.used.elapsed() > KEEP_CLOUDS) {
                *kept = None;
            }
        }
        let Some(shapes) = shapes else {
            let mut shapes = self.shapes.borrow_mut();
            if matches!(&*shapes, Shapes::Ready { used, .. } if used.elapsed() > KEEP_CLOUDS) {
                *shapes = Shapes::Absent;
            }
            return Ok([None, None]);
        };
        let clouds = if cloudy {
            let size = canvas.quality.cloud_size(canvas.size);
            // Rain, snow and fog need more frames than the clouds behind them. Without those
            // the pace is set by the clouds themselves.
            let slow = (w.rain > 0.0 || w.snow > 0.0 || w.hail > 0.0 || foggy) && !crate::precipitation::flashing(w);
            let program = &self.programs.ps_clouds;
            Some(self.draw_soft(&canvas.clouds, size, DXGI_FORMAT_B8G8R8A8_UNORM, program, slow, &shapes, canvas, scene)?)
        } else {
            None
        };
        let fog = if foggy {
            let (width, height) = canvas.size;
            let short = width.min(height);
            let least = FOG_SIZE.min(short);
            let small = |side: u32| ((side as u64 * least as u64 + short as u64 / 2) / short as u64) as u32;
            // Finer than 8 bits: it is enlarged a lot, which would show as bands.
            let format = DXGI_FORMAT_R16G16B16A16_FLOAT;
            let size = (small(width), small(height));
            Some(self.draw_soft(&canvas.fog, size, format, &self.programs.ps_fog, false, &shapes, canvas, scene)?)
        } else {
            None
        };
        Ok([clouds, fog])
    }

    /// Draws clouds or fog, or with `slow` leaves them as they are while hardly anything moved.
    #[allow(clippy::too_many_arguments)]
    fn draw_soft(
        &self,
        kept: &RefCell<Option<Clouds>>,
        size: (u32, u32),
        format: DXGI_FORMAT,
        program: &ID3D11PixelShader,
        slow: bool,
        shapes: &Option<ID3D11ShaderResourceView>,
        canvas: &Canvas,
        scene: &Scene,
    ) -> Result<ID3D11ShaderResourceView> {
        let mut kept = kept.borrow_mut();
        if kept.is_none() {
            *kept = Some(self.clouds(size, format)?);
        }
        let clouds = kept.as_mut().unwrap();
        clouds.used = Instant::now();
        let fresh = clouds.drawn.is_some_and(|(at, drift)| {
            let step = (scene.drift[0] - drift[0]).hypot(scene.drift[1] - drift[1]);
            at.elapsed() < CLOUDS_EVERY && step * canvas.size.0.min(canvas.size.1) as f32 * 3.4 < CLOUDS_STEP
        });
        if !fresh || !slow {
            unsafe {
                // Neither can be read while it is being drawn.
                self.context.PSSetShaderResources(0, Some(&[None, shapes.clone(), None]));
                self.pass(&clouds.target, size, program, scene);
                // Direct3D silently refuses a texture that is still the target, so let go.
                self.context.OMSetRenderTargets(None, None);
            }
            clouds.drawn = Some((Instant::now(), scene.drift));
        }
        Ok(clouds.view.clone())
    }

    /// The time the graphics card has spent drawing so far, and on how many frames.
    pub fn time_drawing(&self) -> (Duration, u32) {
        self.timer.as_ref().map_or_else(Default::default, |t| t.total())
    }

    /// Graphics memory this program is using now, in bytes.
    pub fn memory(&self) -> Option<u64> {
        unsafe {
            let adapter: IDXGIAdapter3 =
                self.device.cast::<IDXGIDevice>().ok()?.GetAdapter().ok()?.cast().ok()?;
            let mut sum = 0;
            // On the card itself, and in the PC's own memory, which is all that graphics
            // built into the processor have.
            for group in [DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL] {
                let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                adapter.QueryVideoMemoryInfo(0, group, &mut info).ok()?;
                sum += info.CurrentUsage;
            }
            Some(sum)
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

    /// Hands working memory back while nothing is being drawn. The next frame takes it again.
    pub fn rest(&self) {
        unsafe {
            self.context.ClearState();
            if let Ok(device) = self.device.cast::<IDXGIDevice3>() {
                device.Trim();
            }
        }
    }

    fn paint(&self, canvas: &Canvas, scene: &Scene) -> Result<()> {
        if let Some(timer) = &self.timer {
            timer.begin(&self.context);
        }
        let painted = self.paint_all(canvas, scene);
        if let Some(timer) = &self.timer {
            timer.end(&self.context);
        }
        canvas.started.set(true);
        painted
    }

    fn paint_all(&self, canvas: &Canvas, scene: &Scene) -> Result<()> {
        let (main, units) = scene.view.picture(canvas.size);
        let light = crate::sky::paint(&scene.celestial, &scene.weather, scene.time)
            .seen_from(main, units, scene.time);
        let particles = crate::precipitation::particles(&scene.weather, units);
        let buffers = [Some(self.uniforms.clone()), Some(self.light.clone())];
        let c = &self.context;
        unsafe {
            c.UpdateSubresource(&self.light, 0, None, &light as *const _ as *const c_void, 0, 0);
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.RSSetState(&self.both_sides);
            c.OMSetBlendState(None, None, u32::MAX);
            c.VSSetShader(&self.programs.vs, None);
            c.VSSetConstantBuffers(0, Some(&buffers));
            c.PSSetConstantBuffers(0, Some(&buffers));
            c.PSSetSamplers(0, Some(&[Some(self.clamp.clone()), Some(self.wrap_u.clone())]));
            // With nothing bound the shader reads zeros, which is a sky without clouds or fog.
            let resting = self.clouds_after.get().is_some_and(|after| Instant::now() < after);
            let [clouds, fog] = if resting { [None, None] } else { self.clouds_or_none(canvas, scene)? };
            c.PSSetShaderResources(0, Some(&[clouds, None, fog]));
            self.pass(&canvas.target, canvas.size, &self.programs.ps_compose, scene);
            if particles > 0 {
                c.OMSetBlendState(&self.premultiplied, None, u32::MAX);
                c.VSSetShader(&self.programs.vs_particles, None);
                c.PSSetShader(&self.programs.ps_particles, None);
                c.DrawInstanced(6, particles, 0, 0);
            }
        }
        Ok(())
    }

    unsafe fn pass(
        &self,
        target: &ID3D11RenderTargetView,
        size: (u32, u32),
        shader: &ID3D11PixelShader,
        scene: &Scene,
    ) {
        let ([w, h], corner) = scene.view.pixels(size);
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
            star_angle: sky.star_angle,
            drift: scene.drift,
            wind: crate::state::screen_wind(weather, sky.morning_on_left),
            lightning: scene.lightning,
            ground: scene.ground,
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
            unused: 0.0,
        };
        let c = &self.context;
        c.UpdateSubresource(&self.uniforms, 0, None, &uniforms as *const _ as *const c_void, 0, 0);
        c.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
        // The whole picture; what is outside this monitor is cut off.
        c.RSSetViewports(Some(&[D3D11_VIEWPORT {
            TopLeftX: -corner[0],
            TopLeftY: -corner[1],
            Width: w,
            Height: h,
            MaxDepth: 1.0,
            ..Default::default()
        }]));
        c.PSSetShader(shader, None);
        c.Draw(3, 0);
    }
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

fn create_device(kind: D3D_DRIVER_TYPE) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    unsafe {
        D3D11CreateDevice(
            None,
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
