//! Lattice noise that repeats in x, so the textures tile sideways.

fn hash(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut h = seed
        ^ (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    h ^ (h >> 15)
}

pub fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / 16_777_216.0
}

fn grad(h: u32, x: f32, y: f32, z: f32) -> f32 {
    match h & 15 {
        0 | 12 => x + y,
        1 | 13 => y - x,
        2 => x - y,
        3 => -x - y,
        4 => x + z,
        5 => z - x,
        6 => x - z,
        7 => -x - z,
        8 => y + z,
        9 | 14 => z - y,
        10 => y - z,
        _ => -y - z,
    }
}

/// Gradient noise, about -1 to 1. `period` is in lattice cells along x.
pub fn perlin(p: [f32; 3], period: i32, seed: u32) -> f32 {
    let i = p.map(|v| v.floor());
    let f = [p[0] - i[0], p[1] - i[1], p[2] - i[2]];
    let i = i.map(|v| v as i32);
    let w = f.map(|t| t * t * t * (t * (t * 6.0 - 15.0) + 10.0));
    let mut sum = 0.0;
    for c in 0..8 {
        let o = [c & 1, c >> 1 & 1, c >> 2 & 1];
        let h = hash((i[0] + o[0]).rem_euclid(period), i[1] + o[1], i[2] + o[2], seed);
        let g = grad(h, f[0] - o[0] as f32, f[1] - o[1] as f32, f[2] - o[2] as f32);
        let k = |a: usize| if o[a] == 1 { w[a] } else { 1.0 - w[a] };
        sum += g * k(0) * k(1) * k(2);
    }
    sum
}

/// 1 at cell centres falling to 0 between them: round billows.
pub fn billow(p: [f32; 3], period: i32, seed: u32) -> f32 {
    let i = p.map(|v| v.floor() as i32);
    let mut best = 9.0f32;
    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let c = [i[0] + dx, i[1] + dy, i[2] + dz];
                let h = hash(c[0].rem_euclid(period), c[1], c[2], seed);
                let q = [
                    c[0] as f32 + unit(h) - p[0],
                    c[1] as f32 + unit(h.wrapping_mul(0x9e37_79b1)) - p[1],
                    c[2] as f32 + unit(h.wrapping_mul(0x85eb_ca77)) - p[2],
                ];
                best = best.min(q[0] * q[0] + q[1] * q[1] + q[2] * q[2]);
            }
        }
    }
    1.0 - best.sqrt().min(1.0)
}

/// `freq` is in cells per x period and doubles each octave.
pub fn fbm(p: [f32; 3], freq: i32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut f) = (0.0, 0.5, freq);
    for o in 0..octaves {
        sum += amp * perlin(p.map(|v| v * f as f32), f, seed + o);
        amp *= 0.5;
        f *= 2;
    }
    sum
}

pub fn billows(p: [f32; 3], freq: i32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut f, mut total) = (0.0, 0.5, freq, 0.0);
    for o in 0..octaves {
        sum += amp * billow(p.map(|v| v * f as f32), f, seed + o);
        total += amp;
        amp *= 0.5;
        f *= 2;
    }
    sum / total
}

pub struct Rng(pub u32);
impl Rng {
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9);
        unit(hash(self.0 as i32, 17, 91, 0x1234_5678))
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}
