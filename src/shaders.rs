//! Compiles the shaders, and keeps the result on disk. Windows' shader compiler is a large
//! library that needs a lot of memory while it works, and it can be missing or broken. So
//! installer/build.sh puts compiled shaders into the app. Without those, the compiler is loaded
//! on the first start of a new version, and let go of straight after. Owner: the skeleton.

use std::ffi::c_void;
use std::path::PathBuf;

use windows::core::{s, w, Error, Interface, Result, PCSTR};
use windows::Win32::Foundation::{FreeLibrary, E_FAIL, E_NOINTERFACE, HMODULE};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCOMPILE_OPTIMIZATION_LEVEL3;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
};

const SOURCE: &str = concat!(
    "#line 1 \"common.hlsl\"\n",
    include_str!("../shaders/common.hlsl"),
    "\n#line 1 \"sky_light.hlsl\"\n",
    include_str!("../shaders/sky_light.hlsl"),
    "\n#line 1 \"sky.hlsl\"\n",
    include_str!("../shaders/sky.hlsl"),
    "\n#line 1 \"fog.hlsl\"\n",
    include_str!("../shaders/fog.hlsl"),
    "\n#line 1 \"precipitation.hlsl\"\n",
    include_str!("../shaders/precipitation.hlsl"),
    "\n#line 1 \"weather.hlsl\"\n",
    include_str!("../shaders/weather.hlsl"),
    "\n#line 1 \"compose.hlsl\"\n",
    include_str!("../shaders/compose.hlsl"),
);

/// Entry point and kind.
const ENTRIES: [(PCSTR, PCSTR); 9] = [
    (s!("vs_full"), s!("vs_4_0")),
    (s!("ps_clouds"), s!("ps_4_0")),
    (s!("ps_soft"), s!("ps_4_0")),
    (s!("ps_compose"), s!("ps_4_0")),
    (s!("vs_particles"), s!("vs_4_0")),
    (s!("ps_particles"), s!("ps_4_0")),
    (s!("ps_kept"), s!("ps_4_0")),
    (s!("ps_sun"), s!("ps_4_0")),
    (s!("ps_finish"), s!("ps_4_0")),
];

/// The compiled shaders, in the order of `ENTRIES`.
pub type Compiled = [Vec<u8>; ENTRIES.len()];

/// From build.rs. Empty unless this is a build for people.
const SHIPPED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/shaders.bin"));

/// The shipped ones, or from disk if this version was compiled before.
pub fn load() -> Result<Compiled> {
    if let Some(shipped) = unpack(SHIPPED) {
        return Ok(shipped);
    }
    match std::fs::read(path()).ok().and_then(|file| unpack(&file)) {
        Some(saved) => Ok(saved),
        None => compile(),
    }
}

/// For installer/build.sh: `--compile-shaders <file>`.
pub fn compile_to(file: &str) -> Result<()> {
    Ok(std::fs::write(file, pack(&compile_all()?))?)
}

fn compile_all() -> Result<Compiled> {
    with_compiler(|compiler| {
        let mut compiled = Compiled::default();
        for (code, (entry, target)) in compiled.iter_mut().zip(ENTRIES) {
            *code = compile_one(compiler, entry, target)?;
        }
        Ok(compiled)
    })
}

/// Always compiles, and saves the result for the next start.
pub fn compile() -> Result<Compiled> {
    let compiled = compile_all()?;
    // Replaced in one step: the wallpaper and its preview may both be starting.
    let part = path().with_extension(format!("{}.part", std::process::id()));
    if let Some(folder) = part.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let saved = std::fs::write(&part, pack(&compiled)).and_then(|_| std::fs::rename(&part, path()));
    if let Err(error) = saved {
        let _ = std::fs::remove_file(&part);
        crate::log::write(&format!("shaders not saved: {error}"));
    }
    Ok(compiled)
}

fn path() -> PathBuf {
    crate::log::path().with_file_name("shaders.bin")
}

/// Changes whenever the shaders do (64-bit FNV-1a).
fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// What it was compiled from, a check of the rest, then each length and its bytes.
fn pack(compiled: &Compiled) -> Vec<u8> {
    let mut body = Vec::new();
    for code in compiled {
        body.extend((code.len() as u32).to_le_bytes());
        body.extend(code);
    }
    let mut file = hash(SOURCE.as_bytes()).to_le_bytes().to_vec();
    file.extend(hash(&body).to_le_bytes());
    file.extend(body);
    file
}

fn unpack(file: &[u8]) -> Option<Compiled> {
    let (source, rest) = file.split_first_chunk::<8>()?;
    let (check, mut body) = rest.split_first_chunk::<8>()?;
    if u64::from_le_bytes(*source) != hash(SOURCE.as_bytes()) || u64::from_le_bytes(*check) != hash(body) {
        return None;
    }
    let mut compiled = Compiled::default();
    for code in &mut compiled {
        let (length, after) = body.split_first_chunk::<4>()?;
        let (this, after) = after.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        *code = this.to_vec();
        body = after;
    }
    Some(compiled)
}

type D3DCompile = unsafe extern "system" fn(
    *const c_void, usize, PCSTR, *const c_void, *mut c_void, PCSTR, PCSTR, u32, u32,
    *mut *mut c_void, *mut *mut c_void,
) -> windows::core::HRESULT;

fn with_compiler<T>(work: impl FnOnce(D3DCompile) -> Result<T>) -> Result<T> {
    struct Library(HMODULE);
    impl Drop for Library {
        fn drop(&mut self) {
            unsafe {
                let _ = FreeLibrary(self.0);
            }
        }
    }
    unsafe {
        let library = Library(LoadLibraryExW(
            w!("d3dcompiler_47.dll"),
            None,
            LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        )?);
        let address = GetProcAddress(library.0, s!("D3DCompile")).ok_or(Error::from(E_NOINTERFACE))?;
        work(std::mem::transmute::<unsafe extern "system" fn() -> isize, D3DCompile>(address))
    }
}

fn compile_one(compiler: D3DCompile, entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let (mut code, mut errors) = (std::ptr::null_mut(), std::ptr::null_mut());
    let (result, code, errors) = unsafe {
        let result = compiler(
            SOURCE.as_ptr() as *const c_void,
            SOURCE.len(),
            PCSTR::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            &mut errors,
        );
        // Owned from here on, and gone before the library is.
        let own = |blob: *mut c_void| (!blob.is_null()).then(|| ID3DBlob::from_raw(blob));
        (result, own(code), own(errors))
    };
    if let Some(errors) = errors {
        let text = String::from_utf8_lossy(bytes(&errors)).into_owned();
        crate::log::write(&format!("shader: {text}"));
        eprintln!("{text}");
    }
    result.ok()?;
    code.map(|code| bytes(&code).to_vec()).ok_or(Error::from(E_FAIL))
}

fn bytes(blob: &ID3DBlob) -> &[u8] {
    unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize())
    }
}
