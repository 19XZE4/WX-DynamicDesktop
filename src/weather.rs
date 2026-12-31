//! What the weather effects need from the processor. Owner: stage 3. Placeholder.

use crate::state::Conditions;

#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)] // until the real textures are in
pub enum Format {
    Rgba8,
    /// A quarter of the memory. Bc7 needs feature level 11, which old graphics may lack.
    Bc3,
    Bc7,
}

/// A texture array, bound at t1.
pub struct Texture {
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub slices: u32,
    pub mips: u32,
    /// Slice 0 from its largest mip to its smallest, then slice 1, and so on.
    pub data: Vec<Vec<u8>>,
}

/// Loaded once, when drawing starts.
pub fn cloud_texture() -> Texture {
    Texture {
        format: Format::Rgba8,
        width: 1,
        height: 1,
        slices: 1,
        mips: 1,
        data: vec![vec![255; 4]],
    }
}

/// How many particles to draw at this size, each two triangles. 0 skips the pass.
pub fn particles(_weather: &Conditions, _size: (u32, u32)) -> u32 {
    0
}
