//! Draws a `Scene` with Direct3D 11. Clouds go into a half-resolution texture first,
//! then everything is put together at full
//! resolution, then particles go on top. Owner: the skeleton.

use std::ffi::c_void;
use windows::core::{s, Interface, Result, PCSTR};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCompile, D3DCOMPILE_OPTIMIZATION_LEVEL3};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

use crate::sky::Paint;
use crate::state::Scene;
use crate::weather::Format;

// Constant buffers are made of 16-byte rows.
const _: () = assert!(size_of::<Uniforms>() % 16 == 0 && size_of::<Paint>() % 16 == 0);

const SHADER: &str = concat!(
    "#line 1 \"common.hlsl\"\n",
    include_str!("../shaders/common.hlsl"),
    "\n#line 1 \"sky_light.hlsl\"\n",
    include_str!("../shaders/sky_light.hlsl"),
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
    lightning: f32,
    unused: [f32; 3],
}

pub struct Renderer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    factory: IDXGIFactory2,
    vs: ID3D11VertexShader,
    ps_clouds: ID3D11PixelShader,
    ps_compose: ID3D11PixelShader,
    vs_particles: ID3D11VertexShader,
    ps_particles: ID3D11PixelShader,
    uniforms: ID3D11Buffer,
    light: ID3D11Buffer,
    clamp: ID3D11SamplerState,
    wrap_u: ID3D11SamplerState,
    cloud_shapes: ID3D11ShaderResourceView,
    both_sides: ID3D11RasterizerState,
    premultiplied: ID3D11BlendState,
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
        // WARP is Windows' software renderer, for PCs without a usable graphics driver or
        // with one too old for the compressed cloud textures.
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
            let vs_particles_code = compile(s!("vs_particles"), s!("vs_4_0"))?;
            let ps_particles_code = compile(s!("ps_particles"), s!("ps_4_0"))?;
            let (mut vs, mut ps_clouds, mut ps_compose) = (None, None, None);
            let (mut vs_particles, mut ps_particles) = (None, None);
            device.CreateVertexShader(bytes(&vs_particles_code), None, Some(&mut vs_particles))?;
            device.CreatePixelShader(bytes(&ps_particles_code), None, Some(&mut ps_particles))?;
            device.CreateVertexShader(bytes(&vs_code), None, Some(&mut vs))?;
            device.CreatePixelShader(bytes(&clouds_code), None, Some(&mut ps_clouds))?;
            device.CreatePixelShader(bytes(&compose_code), None, Some(&mut ps_compose))?;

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
            Ok(Renderer {
                vs: vs.unwrap(),
                ps_clouds: ps_clouds.unwrap(),
                ps_compose: ps_compose.unwrap(),
                vs_particles: vs_particles.unwrap(),
                ps_particles: ps_particles.unwrap(),
                uniforms: constants(&device, size_of::<Uniforms>())?,
                light: constants(&device, size_of::<Paint>())?,
                clamp: sampler(&device, D3D11_TEXTURE_ADDRESS_CLAMP)?,
                wrap_u: sampler(&device, D3D11_TEXTURE_ADDRESS_WRAP)?,
                cloud_shapes: cloud_shapes(&device)?,
                both_sides: both_sides.unwrap(),
                premultiplied: premultiplied.unwrap(),
                adapter,
                factory,
                context,
                device,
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
        let light = crate::sky::paint(&scene.celestial, &scene.weather, scene.time);
        let particles = crate::weather::particles(&scene.weather, canvas.size);
        let shapes = Some(self.cloud_shapes.clone());
        let buffers = [Some(self.uniforms.clone()), Some(self.light.clone())];
        let c = &self.context;
        unsafe {
            c.UpdateSubresource(&self.light, 0, None, &light as *const _ as *const c_void, 0, 0);
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.RSSetState(&self.both_sides);
            c.OMSetBlendState(None, None, u32::MAX);
            c.VSSetShader(&self.vs, None);
            c.VSSetConstantBuffers(0, Some(&buffers));
            c.PSSetConstantBuffers(0, Some(&buffers));
            c.PSSetSamplers(0, Some(&[Some(self.clamp.clone()), Some(self.wrap_u.clone())]));
            // The cloud texture cannot be read while it is being drawn.
            c.PSSetShaderResources(0, Some(&[None, shapes]));
            self.pass(&canvas.clouds_target, half(canvas.size), &self.ps_clouds, scene);
            // Direct3D silently refuses a texture that is still the target, so let go first.
            c.OMSetRenderTargets(None, None);
            c.PSSetShaderResources(0, Some(&[Some(canvas.clouds_view.clone())]));
            self.pass(&canvas.target, canvas.size, &self.ps_compose, scene);
            if particles > 0 {
                c.OMSetBlendState(&self.premultiplied, None, u32::MAX);
                c.VSSetShader(&self.vs_particles, None);
                c.PSSetShader(&self.ps_particles, None);
                c.DrawInstanced(6, particles, 0, 0);
            }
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
            lightning: scene.lightning as u32 as f32,
            unused: [0.0; 3],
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

fn cloud_shapes(device: &ID3D11Device) -> Result<ID3D11ShaderResourceView> {
    let t = crate::weather::cloud_texture();
    assert_eq!(t.data.len(), (t.slices * t.mips) as usize, "cloud texture levels");
    let (format, block, bytes) = match t.format {
        Format::Rgba8 => (DXGI_FORMAT_R8G8B8A8_UNORM, 1, 4),
        Format::Bc3 => (DXGI_FORMAT_BC3_UNORM, 4, 16),
        Format::Bc7 => (DXGI_FORMAT_BC7_UNORM, 4, 16),
    };
    let mut levels = Vec::with_capacity(t.data.len());
    for (i, data) in t.data.iter().enumerate() {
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

fn create_device(kind: D3D_DRIVER_TYPE) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    unsafe {
        D3D11CreateDevice(
            None,
            kind,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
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
