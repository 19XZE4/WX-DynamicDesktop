//! Draws a `Scene` with Direct3D 11. Clouds go into a half-resolution texture first,
//! then everything is put together at full resolution. Owner: the skeleton.

use std::ffi::c_void;
use windows::core::{s, Interface, Result, PCSTR};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCompile, D3DCOMPILE_OPTIMIZATION_LEVEL3};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

use crate::state::Scene;

const SHADER: &str = concat!(
    "#line 1 \"common.hlsl\"\n",
    include_str!("../shaders/common.hlsl"),
    "\n#line 1 \"sky.hlsl\"\n",
    include_str!("../shaders/sky.hlsl"),
    "\n#line 1 \"weather.hlsl\"\n",
    include_str!("../shaders/weather.hlsl"),
    "\n#line 1 \"compose.hlsl\"\n",
    include_str!("../shaders/compose.hlsl"),
);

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
}

pub struct Renderer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    factory: IDXGIFactory2,
    vs: ID3D11VertexShader,
    ps_clouds: ID3D11PixelShader,
    ps_compose: ID3D11PixelShader,
    uniforms: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    pub adapter: String,
}

/// Something to draw into, with the cloud texture that goes with its size.
struct Canvas {
    size: (u32, u32),
    target: ID3D11RenderTargetView,
    clouds_target: ID3D11RenderTargetView,
    clouds_view: ID3D11ShaderResourceView,
}

/// A window's drawing surface.
pub struct Surface {
    chain: IDXGISwapChain1,
    canvas: Canvas,
}

fn half(size: (u32, u32)) -> (u32, u32) {
    (size.0.div_ceil(2).max(1), size.1.div_ceil(2).max(1))
}

impl Renderer {
    pub fn new() -> Result<Renderer> {
        // WARP is Windows' software renderer, for PCs without a usable graphics driver.
        let (device, context) = create_device(D3D_DRIVER_TYPE_HARDWARE)
            .or_else(|_| create_device(D3D_DRIVER_TYPE_WARP))?;
        unsafe {
            let dxgi: IDXGIDevice1 = device.cast()?;
            dxgi.SetMaximumFrameLatency(1)?;
            let adapter = dxgi.GetAdapter()?;
            let factory: IDXGIFactory2 = adapter.GetParent()?;
            let desc = adapter.GetDesc()?;
            let len =
                desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
            let adapter = String::from_utf16_lossy(&desc.Description[..len]);

            let vs_code = compile(s!("vs_full"), s!("vs_4_0"))?;
            let clouds_code = compile(s!("ps_clouds"), s!("ps_4_0"))?;
            let compose_code = compile(s!("ps_compose"), s!("ps_4_0"))?;
            let (mut vs, mut ps_clouds, mut ps_compose) = (None, None, None);
            device.CreateVertexShader(bytes(&vs_code), None, Some(&mut vs))?;
            device.CreatePixelShader(bytes(&clouds_code), None, Some(&mut ps_clouds))?;
            device.CreatePixelShader(bytes(&compose_code), None, Some(&mut ps_compose))?;

            let (mut uniforms, mut sampler) = (None, None);
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<Uniforms>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut uniforms),
            )?;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
            Ok(Renderer {
                device,
                context,
                factory,
                vs: vs.unwrap(),
                ps_clouds: ps_clouds.unwrap(),
                ps_compose: ps_compose.unwrap(),
                uniforms: uniforms.unwrap(),
                sampler: sampler.unwrap(),
                adapter,
            })
        }
    }

    pub fn surface(&self, hwnd: HWND, size: (u32, u32)) -> Result<Surface> {
        unsafe {
            let chain = self.factory.CreateSwapChainForHwnd(
                &self.device,
                hwnd,
                &DXGI_SWAP_CHAIN_DESC1 {
                    Width: size.0,
                    Height: size.1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                    AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                    ..Default::default()
                },
                None,
                None,
            )?;
            let buffer: ID3D11Texture2D = chain.GetBuffer(0)?;
            Ok(Surface { canvas: self.canvas(&buffer, size)?, chain })
        }
    }

    pub fn draw(&self, surface: &Surface, scene: &Scene) -> Result<()> {
        self.paint(&surface.canvas, scene);
        unsafe { surface.chain.Present(0, DXGI_PRESENT(0)).ok() }
    }

    /// One frame as BGRA bytes, top row first.
    pub fn image(&self, width: u32, height: u32, scene: &Scene) -> Result<Vec<u8>> {
        let size = (width, height);
        let texture =
            self.texture(size, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0 as u32, 0)?;
        self.paint(&self.canvas(&texture, size)?, scene);
        let copy = self.texture(size, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32)?;
        let mut out = Vec::with_capacity((width * height * 4) as usize);
        unsafe {
            self.context.CopyResource(&copy, &texture);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            for y in 0..height as usize {
                let row = (map.pData as *const u8).add(y * map.RowPitch as usize);
                out.extend_from_slice(std::slice::from_raw_parts(row, width as usize * 4));
            }
            self.context.Unmap(&copy, 0);
        }
        Ok(out)
    }

    fn texture(
        &self,
        size: (u32, u32),
        usage: D3D11_USAGE,
        bind: u32,
        cpu: u32,
    ) -> Result<ID3D11Texture2D> {
        let mut texture = None;
        unsafe {
            self.device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: size.0,
                    Height: size.1,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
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
        let bind = D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0;
        let clouds = self.texture(half(size), D3D11_USAGE_DEFAULT, bind as u32, 0)?;
        let (mut target, mut clouds_target, mut clouds_view) = (None, None, None);
        unsafe {
            self.device.CreateRenderTargetView(buffer, None, Some(&mut target))?;
            self.device.CreateRenderTargetView(&clouds, None, Some(&mut clouds_target))?;
            self.device.CreateShaderResourceView(&clouds, None, Some(&mut clouds_view))?;
        }
        Ok(Canvas {
            size,
            target: target.unwrap(),
            clouds_target: clouds_target.unwrap(),
            clouds_view: clouds_view.unwrap(),
        })
    }

    fn paint(&self, canvas: &Canvas, scene: &Scene) {
        let c = &self.context;
        unsafe {
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.vs, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.uniforms.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            // The cloud texture cannot be read while it is being drawn.
            c.PSSetShaderResources(0, Some(&[None]));
            self.pass(&canvas.clouds_target, half(canvas.size), &self.ps_clouds, scene);
            c.PSSetShaderResources(0, Some(&[Some(canvas.clouds_view.clone())]));
            self.pass(&canvas.target, canvas.size, &self.ps_compose, scene);
        }
    }

    unsafe fn pass(
        &self,
        target: &ID3D11RenderTargetView,
        size: (u32, u32),
        shader: &ID3D11PixelShader,
        scene: &Scene,
    ) {
        let (w, h) = (size.0 as f32, size.1 as f32);
        let (sky, weather) = (&scene.celestial, &scene.weather);
        let uniforms = Uniforms {
            size: [w, h],
            time: scene.time,
            aspect: w / h,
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
            wind: crate::state::screen_wind(weather),
        };
        let c = &self.context;
        c.UpdateSubresource(&self.uniforms, 0, None, &uniforms as *const _ as *const c_void, 0, 0);
        c.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
        c.RSSetViewports(Some(&[D3D11_VIEWPORT {
            Width: w,
            Height: h,
            MaxDepth: 1.0,
            ..Default::default()
        }]));
        c.PSSetShader(shader, None);
        c.Draw(3, 0);
    }
}

fn create_device(kind: D3D_DRIVER_TYPE) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    unsafe {
        D3D11CreateDevice(
            None,
            kind,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    Ok((device.unwrap(), context.unwrap()))
}

fn compile(entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
    let (mut code, mut errors) = (None, None);
    let result = unsafe {
        D3DCompile(
            SHADER.as_ptr() as *const c_void,
            SHADER.len(),
            None,
            None,
            None,
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    if let Some(errors) = errors {
        let text = String::from_utf8_lossy(bytes(&errors)).into_owned();
        crate::log::write(&format!("shader: {text}"));
        eprintln!("{text}");
    }
    result?;
    Ok(code.unwrap())
}

fn bytes(blob: &ID3DBlob) -> &[u8] {
    unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize())
    }
}
