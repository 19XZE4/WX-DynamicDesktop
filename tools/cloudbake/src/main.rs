//! Renders the cloud textures that shaders/weather.hlsl lights and moves.
//!
//!     cargo run --release -- draw <folder> [width]     at 3072, about 20 minutes and 8 GB for each
//!     cargo run --release -- pack <folder> ../../assets/clouds.bin
//!
//! Each picture is noise, bent by slow swirls into a block of cloud, lit by marching light
//! through that block, and photographed from slightly below. A texture is
//! 2 wide by 1 high and tiles sideways. Channels, for the bodies of cloud:
//!   R  sunlight arriving from the upper left     G  the same from the upper right
//!   B  light from the open sky                   A  coverage
//! `sheets` holds four separate greyscale maps; see `sheets`.

mod noise;

use noise::*;
use rayon::prelude::*;
use std::{fs::File, io::BufWriter, path::Path};

/// Box: x repeats over 0..1, y is up over 0..0.5, z is away from the viewer over 0..DEPTH.
const DEPTH: f32 = 0.36;

/// What a block is made of: bytes for the finest one, which would not fit into memory otherwise.
trait Cell: Copy + Default + Send + Sync {
    fn value(self) -> f32;
}
impl Cell for f32 {
    fn value(self) -> f32 {
        self
    }
}
impl Cell for u8 {
    fn value(self) -> f32 {
        self as f32 / 255.0
    }
}

struct Block<T = f32> {
    n: [usize; 3],
    cell: f32,
    d: Vec<T>,
}

impl<T: Cell> Block<T> {
    fn new(width: usize) -> Block<T> {
        let n = [width, width / 2, (width as f32 * DEPTH) as usize];
        Block { n, cell: 1.0 / width as f32, d: vec![T::default(); n[0] * n[1] * n[2]] }
    }
    fn layer(&self) -> usize {
        self.n[0] * self.n[2]
    }
    /// Linear blend within one y layer.
    fn at(&self, x: f32, y: usize, z: f32) -> f32 {
        let (x, z) = (x - 0.5, (z - 0.5).clamp(0.0, self.n[2] as f32 - 1.001));
        let (xf, zf) = (x.floor(), z.floor());
        let (fx, fz) = (x - xf, z - zf);
        let x0 = (xf as i32).rem_euclid(self.n[0] as i32) as usize;
        let x1 = (x0 + 1) % self.n[0];
        let row = |z: usize| &self.d[y * self.layer() + z * self.n[0]..];
        let (a, b) = (row(zf as usize), row(zf as usize + 1));
        (a[x0].value() * (1.0 - fx) + a[x1].value() * fx) * (1.0 - fz)
            + (b[x0].value() * (1.0 - fx) + b[x1].value() * fx) * fz
    }
    fn sample(&self, p: [f32; 3]) -> f32 {
        let y = (p[1] / self.cell - 0.5).clamp(0.0, self.n[1] as f32 - 1.001);
        let (x, z) = (p[0] / self.cell, p[2] / self.cell);
        let f = y.fract();
        self.at(x, y as usize, z) * (1.0 - f) + self.at(x, y as usize + 1, z) * f
    }
}

struct Look {
    /// Opacity per unit of length.
    thick: f32,
    /// Camera looks up by this slope.
    tilt: f32,
}

/// How one kind of cloud is shaped.
struct Mass {
    seed: u32,
    /// Clumps across the texture, and how flat they are.
    clumps: i32,
    flat: f32,
    /// More of it covers more sky.
    cover: f32,
    /// Weight of the clump, of round lumps on it, and of torn detail.
    clump: f32,
    lumps: f32,
    lump_size: i32,
    torn: f32,
    /// How far wind has pulled the detail sideways.
    comb: f32,
    soft: f32,
    /// How strong the finest lumps are.
    grain: f32,
    /// Detail finer than all of that, for screens of 4K and more: too small to change a shape.
    fine: f32,
    /// Made of separate round heaps instead of clumps.
    round: bool,
    /// Where in the picture it hangs, from and to.
    low: [f32; 2],
    high: [f32; 2],
}

/// One round part of a heap: its middle and its size.
struct Dome {
    at: [f32; 3],
    size: f32,
}

/// Separate heaps, each a crowd of domes around a broad body: across, width, and lowest point.
/// Open sky has to stay between them, because the shader shows and hides each one whole.
const HEAPS: [[f32; 3]; 5] =
    [[0.10, 0.090, 0.095], [0.305, 0.063, 0.110], [0.485, 0.078, 0.090], [0.71, 0.093, 0.095], [0.90, 0.062, 0.110]];

fn domes(seed: u32) -> Vec<Dome> {
    let mut state = seed;
    let mut next = move || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state >> 8) as f32 / (1u32 << 24) as f32
    };
    let mut all = Vec::new();
    for [x, wide, low] in HEAPS {
        for i in 0..18 {
            // From left to right along the bottom, then the body above it.
            let across = if i < 5 { (i as f32 - 2.0) / 2.0 } else { next() * 1.7 - 0.85 };
            let size = wide * (0.62 - 0.22 * across.abs()) * (0.8 + 0.4 * next());
            let rise = next();
            let up = size + if i < 5 { 0.02 * rise + 0.02 * across * across } else { 0.02 + (0.15 - 0.08 * across.abs()) * rise };
            // Narrower towards the top, so that no heap looks like a box.
            let across = if i < 5 { across } else { across * (1.0 - 0.6 * rise) };
            all.push(Dome { at: [x + across * wide * 0.72, low + up, 0.17 + 0.05 * (next() - 0.5)], size });
        }
    }
    all
}

/// How deep inside the nearest dome a point is: 1 in its middle, 0 on its surface.
fn inside(domes: &[Dome], p: [f32; 3]) -> f32 {
    let mut sum = 0.0f32;
    for d in domes {
        let x = (p[0] - d.at[0] + 0.5).rem_euclid(1.0) - 0.5;
        if x.abs() > d.size * 1.6 {
            continue;
        }
        let (y, z) = (p[1] - d.at[1], (p[2] - d.at[2]) * 0.8);
        // Domed on top and nearly flat below.
        let y = if y < 0.0 { y * 1.5 } else { y };
        let depth = 1.0 - (x * x + y * y + z * z).sqrt() / d.size;
        // Neighbours melt together a little where they meet.
        sum += (depth * 9.0).exp();
    }
    (sum.max(1e-6).ln() / 9.0).max(-1.0)
}

/// Broad cloud with torn edges, the way a layer looks from below.
fn mass(width: usize, m: &Mass) -> Block<u8> {
    let domes = if m.round { domes(m.seed) } else { Vec::new() };
    let mut b = Block::new(width);
    let (n, cell, layer) = (b.n, b.cell, b.layer());
    b.d.par_chunks_mut(layer).enumerate().for_each(|(yi, plane)| {
        let y = (yi as f32 + 0.5) * cell;
        let edge = smooth(m.low[0], m.low[1], y) * (1.0 - smooth(m.high[0], m.high[1], y));
        for z in 0..n[2] {
            let pz = (z as f32 + 0.5) * cell;
            let t = (pz - 0.17) / 0.15;
            let slab = 1.0 - t * t;
            if slab <= 0.0 {
                continue;
            }
            for x in 0..n[0] {
                let p = [(x as f32 + 0.5) * cell, y, pz];
                // Bend everything by a slow swirl first, then a finer one: that is what
                // turns round noise into cloud that looks blown about.
                let w = p.map(|v| v * 5.0);
                let slow = [perlin(w, 5, m.seed + 1), perlin(w, 5, m.seed + 2)];
                let w = p.map(|v| v * 17.0);
                let fast = [perlin(w, 17, m.seed + 3), perlin(w, 17, m.seed + 4)];
                let q = [
                    p[0] + 0.040 * slow[0] + 0.010 * fast[0],
                    p[1] + 0.022 * slow[1] + 0.007 * fast[1],
                    p[2] + 0.020 * slow[1],
                ];
                let big = fbm([q[0], q[1] * m.flat, q[2] * 0.8], m.clumps, 3, m.seed);
                let v = if m.round {
                    m.cover + m.clump * inside(&domes, q) - 1.1 * (1.0 - edge)
                } else {
                    m.cover + m.clump * big - 0.75 * (1.0 - slab) - 1.1 * (1.0 - edge)
                };
                if v < -0.55 - 0.45 * m.round as u32 as f32 {
                    continue;
                }
                let lump = billows([q[0], q[1] * m.flat.sqrt(), q[2]], m.lump_size, 3, m.seed + 30) - 0.5;
                let torn = fbm([q[0], q[1] * m.comb, q[2]], 16, 5, m.seed + 40);
                let mut v = v + m.lumps * lump + m.torn * torn;
                let mut soft = m.soft;
                if m.grain > 0.0 {
                    // Fine grain all over, and a hazy underside.
                    v += m.grain * ( 1.7 * (billows(q, 34, 3, m.seed + 60) - 0.5) + 0.6 * fbm(q, 80, 2, m.seed + 70));
                    soft *= 1.0 + 1.2 * (1.0 - smooth(0.10, 0.19, y));
                }
                // Only where it can show: in the soft skin of the cloud.
                if v > -m.fine && v < soft + m.fine {
                    v += m.fine * fbm(q, 320, 3, m.seed + 80);
                }
                let d = smooth(0.0, soft, v);
                plane[z * n[0] + x] = (d * (0.25 + 0.75 * d) * 255.0 + 0.5) as u8;
            }
        }
    });
    b
}

/// Name, shape, opacity per unit of length, and how far up the camera looks.
fn masses() -> [(&'static str, Mass, f32, f32); 3] {
    [
        ("heaps", Mass { seed: 207, clumps: 8, flat: 1.3, cover: 0.10, clump: 1.8, lumps: 1.5, lump_size: 15,
            torn: 1.2, comb: 1.2, soft: 0.80, grain: 1.0, fine: 0.50, round: true, low: [0.02, 0.06], high: [0.25, 0.32] }, 60.0, 0.12),
        ("bank", Mass { seed: 11, clumps: 6, flat: 1.4, cover: 0.62, clump: 1.9, lumps: 1.3, lump_size: 16,
            torn: 0.90, comb: 1.1, soft: 0.60, grain: 0.65, fine: 0.40, round: false, low: [0.03, 0.13], high: [0.25, 0.32] }, 60.0, 0.12),
        ("bands", Mass { seed: 640, clumps: 6, flat: 3.4, cover: 0.12, clump: 1.8, lumps: 0.6, lump_size: 16,
            torn: 1.50, comb: 3.2, soft: 0.65, grain: 0.0, fine: 0.45, round: false, low: [0.03, 0.10], high: [0.40, 0.48] }, 50.0, 0.22),
    ]
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Light is soft, so shadows are worked out in a block of this width at most.
const SHADOWS: usize = 768;

fn reduced(b: &Block<u8>) -> Block {
    let by = (b.n[0] / SHADOWS).max(2);
    let mut h = Block::new(b.n[0] / by);
    let (n, layer) = (h.n, h.layer());
    h.d.par_chunks_mut(layer).enumerate().for_each(|(y, plane)| {
        for z in 0..n[2] {
            for x in 0..n[0] {
                let mut s = 0u32;
                for c in 0..by * by * by {
                    let q = [x * by + c % by, y * by + c / by % by, z * by + c / by / by];
                    s += b.d[q[1] * b.layer() + q[2].min(b.n[2] - 1) * b.n[0] + q[0]] as u32;
                }
                plane[z * n[0] + x] = s as f32 / (255 * by * by * by) as f32;
            }
        }
    });
    h
}

/// Cloud passed through on the way to a light. `slope` is sideways and depth movement per
/// step up (or down, for light from below).
fn shadow(b: &Block, thick: f32, slope: [f32; 2], from_above: bool) -> Block {
    let mut t = Block::new(b.n[0]);
    let (n, layer) = (b.n, b.layer());
    let step = b.cell * (1.0 + slope[0] * slope[0] + slope[1] * slope[1]).sqrt() * thick;
    for i in 1..n[1] {
        let y = if from_above { n[1] - 1 - i } else { i };
        let before = if from_above { y + 1 } else { y - 1 };
        let mut plane = vec![0.0; layer];
        plane.par_chunks_mut(n[0]).enumerate().for_each(|(z, row)| {
            let pz = z as f32 + 0.5 + slope[1];
            for (x, out) in row.iter_mut().enumerate() {
                let px = x as f32 + 0.5 + slope[0];
                let open = pz < 0.0 || pz > n[2] as f32;
                let above = if open { 0.0 } else { t.at(px, before, pz) };
                *out = above + b.at(px, before, pz) * step;
            }
        });
        t.d[y * layer..(y + 1) * layer].copy_from_slice(&plane);
    }
    t
}

/// Light left after `tau` of cloud. The later terms stand in for light that has bounced
/// about inside, which is what keeps real cloud white rather than grey.
fn through(tau: f32) -> f32 {
    0.55 * (-tau).exp() + 0.28 * (-tau * 0.28).exp() + 0.17 * (-tau * 0.07).exp()
}

fn photograph(block: Block<u8>, look: &Look) -> Vec<[f32; 4]> {
    let width = block.n[0];
    let half = reduced(&block);
    let left = shadow(&half, look.thick, [-0.75, -0.55], true);
    let right = shadow(&half, look.thick, [0.75, -0.55], true);
    let above = shadow(&half, look.thick, [0.0, 0.0], true);
    let front = shadow(&half, look.thick, [0.0, -1.6], true);
    let below = shadow(&half, look.thick, [0.0, 0.0], false);
    let (w, h) = (width, width / 2);
    let step = block.cell;
    let mut out = vec![[0.0f32; 4]; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(row, line)| {
        let y0 = (h - row) as f32 * block.cell - 0.5 * block.cell - look.tilt * DEPTH * 0.5;
        for (x, px) in line.iter_mut().enumerate() {
            let (mut clear, mut sum) = (1.0f32, [0.0f32; 3]);
            let mut z = 0.0;
            while z < DEPTH && clear > 0.004 {
                let p = [(x as f32 + 0.5) * block.cell, y0 + look.tilt * z, z];
                z += step;
                if p[1] < 0.0 || p[1] > 0.5 {
                    continue;
                }
                let d = block.sample(p);
                if d < 0.002 {
                    continue;
                }
                let a = 1.0 - (-d * look.thick * step).exp();
                let sky = 0.50 * (-above.sample(p) * 0.22).exp()
                    + 0.32 * (-front.sample(p) * 0.22).exp()
                    + 0.18 * (-below.sample(p) * 0.22).exp();
                let light = [through(left.sample(p)), through(right.sample(p)), sky];
                for c in 0..3 {
                    sum[c] += clear * a * light[c];
                }
                clear *= 1.0 - a;
            }
            let a = 1.0 - clear;
            let k = 1.0 / a.max(1e-4);
            *px = [sum[0] * k, sum[1] * k, sum[2] * k, a];
        }
    });
    spread(&mut out, w, h);
    out
}

/// Carries colour out into the empty sky, so filtering does not pull in black edges.
fn spread(img: &mut [[f32; 4]], w: usize, h: usize) {
    let mut levels = vec![(w, h, img.iter().map(|p| {
        let a = p[3].max(1e-5);
        [p[0] * a, p[1] * a, p[2] * a, a]
    }).collect::<Vec<_>>())];
    while levels.last().unwrap().1 > 1 {
        let (pw, ph, prev) = levels.last().unwrap();
        let (nw, nh) = (pw / 2, ph / 2);
        let mut next = vec![[0.0f32; 4]; nw * nh];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    next[y * nw + x][c] = (prev[y * 2 * pw + x * 2][c]
                        + prev[y * 2 * pw + x * 2 + 1][c]
                        + prev[(y * 2 + 1) * pw + x * 2][c]
                        + prev[(y * 2 + 1) * pw + x * 2 + 1][c]) / 4.0;
                }
            }
        }
        levels.push((nw, nh, next));
    }
    let _ = (w, h);
    // Coarse to fine: keep a level's own colour where it has any.
    for l in (0..levels.len() - 1).rev() {
        let (cw, ch, coarse) = levels[l + 1].clone();
        let (fw, fh, fine) = &mut levels[l];
        for y in 0..*fh {
            for x in 0..*fw {
                let c = coarse[(y / 2).min(ch - 1) * cw + (x / 2).min(cw - 1)];
                let f = &mut fine[y * *fw + x];
                let need = (0.02 - f[3]).max(0.0);
                for i in 0..4 {
                    f[i] += c[i] / c[3].max(1e-6) * need;
                }
            }
        }
    }
    for (p, f) in img.iter_mut().zip(&levels[0].2) {
        for i in 0..3 {
            p[i] = f[i] / f[3];
        }
    }
}

fn save(path: &Path, w: usize, h: usize, px: &[[f32; 4]]) {
    let bytes: Vec<u8> =
        px.iter().flatten().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
    let mut e = png::Encoder::new(BufWriter::new(File::create(path).unwrap()), w as u32, h as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::Best);
    e.set_adaptive_filter(png::AdaptiveFilterType::Adaptive);
    e.write_header().unwrap().write_image_data(&bytes).unwrap();
}

fn main() {
    let mut args = std::env::args().skip(1);
    let job = args.next().expect("draw or pack");
    let out = args.next().expect("folder for the drawings");
    let out = Path::new(&out);
    if job == "pack" {
        return pack(out, Path::new(&args.next().expect("file to write")));
    }
    let width: usize = args.next().map_or(3072, |v| v.parse().unwrap());
    let only = args.next();
    let want = |n: &str| only.as_deref().map_or(true, |o| o == n);
    for (name, m, thick, tilt) in masses() {
        if want(name) {
            let look = Look { thick, tilt };
            save(&out.join(format!("{name}.png")), width, width / 2, &photograph(mass(width, &m), &look));
        }
    }
    if want("sheets") {
        save(&out.join("sheets.png"), width, width / 2, &sheets(width));
    }
}

/// Flat maps: R high ice cloud, G fog, B patchiness, A a swirl for reshaping the others.
fn sheets(width: usize) -> Vec<[f32; 4]> {
    let mut out = vec![[0.0f32; 4]; width * width / 2];
    out.par_chunks_mut(width).enumerate().for_each(|(yi, line)| {
        let y = (yi as f32 + 0.5) / width as f32;
        for (xi, px) in line.iter_mut().enumerate() {
            let x = (xi as f32 + 0.5) / width as f32;
            let p = [x, y, 0.0];
            // Ice cloud: long combed fibres, bent by a slow swirl, gathered into plumes.
            let bend = fbm(p, 3, 3, 900);
            let curl = fbm([x, y * 1.5, 0.3], 5, 4, 905);
            let comb = [x + 0.10 * bend, y + 0.12 * bend + 0.018 * curl, 0.0];
            let fibre = |f: i32, s: u32| {
                1.0 - perlin([comb[0] * f as f32, comb[1] * f as f32 * 9.0, 0.5], f, s).abs() * 2.0
            };
            let thread = 0.5 * fibre(4, 31) + 0.3 * fibre(9, 32) + 0.2 * fibre(19, 33);
            let plume = smooth(-0.12, 0.38, fbm([comb[0], comb[1] * 2.6, 0.2], 3, 4, 910));
            let haze = fbm([comb[0], comb[1] * 4.0, 0.7], 6, 5, 920) + 0.5;
            let ice = plume * (0.30 * haze + 1.1 * smooth(0.25, 1.0, thread) * haze);
            let fog = 0.5 + 1.1 * fbm([x + 0.05 * bend, y * 2.2, 0.0], 3, 5, 930);
            let patch = 0.5 + 1.3 * fbm(p, 4, 2, 940);
            let swirl = 0.5 + 1.0 * fbm(p, 8, 3, 950);
            *px = [ice, fog, patch, swirl];
        }
    });
    out
}

/// Halves an image, averaging each group of four pixels.
fn smaller(w: usize, h: usize, px: &[u8]) -> Vec<u8> {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        for x in 0..nw {
            for c in 0..4 {
                let at = |dx: usize, dy: usize| {
                    let (x, y) = ((x * 2 + dx).min(w - 1), (y * 2 + dy).min(h - 1));
                    px[(y * w + x) * 4 + c] as u32
                };
                out.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
            }
        }
    }
    out
}

/// Clears away the scraps that float below the main body of cloud: hanging alone in the open
/// sky, they would catch the eye every time the texture comes round.
fn tidy(w: usize, h: usize, px: &mut [u8]) {
    let reach = 14 * (w as u32 / 1536).max(1);
    // Steps from the main body, which is all solid cloud connected to the middle row.
    let mut steps = vec![u32::MAX; w * h];
    let mut next: std::collections::VecDeque<usize> =
        (0..w).map(|x| h / 2 * w + x).filter(|&i| px[i * 4 + 3] > 200).collect();
    next.iter().for_each(|&i| steps[i] = 0);
    while let Some(i) = next.pop_front() {
        let (x, y) = (i % w, i / w);
        for n in [y * w + (x + 1) % w, y * w + (x + w - 1) % w, i.saturating_sub(w), (i + w).min(w * h - 1)] {
            let solid = steps[i] == 0 && px[n * 4 + 3] > 120;
            let far = if solid { 0 } else { steps[i] + 1 };
            if far < steps[n] && far <= reach {
                steps[n] = far;
                if solid { next.push_front(n) } else { next.push_back(n) }
            }
        }
    }
    for i in w * h / 2..w * h {
        let left = reach - steps[i].min(reach);
        px[i * 4 + 3] = (px[i * 4 + 3] as u32 * left / reach) as u8;
    }
}

/// Closes the holes right through a bank of cloud. The few there are would come round again and
/// again, and each looks like a dark slit in a closed sky. The cloud turns solid gradually, from
/// its edge inwards: all at once, that would draw a hard line inside its soft underside.
fn close(w: usize, h: usize, px: &mut [u8]) {
    let mut open = vec![false; w * h];
    let mut next: Vec<usize> = (0..w).chain((h - 1) * w..w * h).collect();
    while let Some(i) = next.pop() {
        if open[i] || px[i * 4 + 3] > 200 {
            continue;
        }
        open[i] = true;
        let (x, y) = (i % w, i / w);
        next.extend([y * w + (x + 1) % w, y * w + (x + w - 1) % w, i.saturating_sub(w), (i + w).min(w * h - 1)]);
    }
    let deep = 40 * (w as u32 / 1536).max(1);
    let mut depth: Vec<u32> = open.iter().map(|&open| if open { 0 } else { deep }).collect();
    let mut next: std::collections::VecDeque<usize> = (0..w * h).filter(|&i| open[i]).collect();
    while let Some(i) = next.pop_front() {
        let (x, y) = (i % w, i / w);
        for n in [y * w + (x + 1) % w, y * w + (x + w - 1) % w, i.saturating_sub(w), (i + w).min(w * h - 1)] {
            if depth[i] + 1 < depth[n] {
                depth[n] = depth[i] + 1;
                next.push_back(n);
            }
        }
    }
    for (i, &depth) in depth.iter().enumerate() {
        let a = px[i * 4 + 3] as f32;
        px[i * 4 + 3] = (a + (255.0 - a) * smooth(0.0, deep as f32, depth as f32)).round() as u8;
    }
}

/// All the drawings as one compressed BC7 texture array, the way src/weather.rs reads it:
/// width, height, slices and mips as u32, then every level of every slice.
fn pack(from: &Path, to: &Path) {
    let names = ["heaps", "bank", "bands", "sheets"];
    let mut out = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let file = File::open(from.join(format!("{name}.png"))).unwrap();
        let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().unwrap();
        let mut px = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut px).unwrap();
        let (mut w, mut h) = (info.width as usize, info.height as usize);
        if matches!(*name, "heaps" | "bank") {
            tidy(w, h, &mut px);
        }
        if *name == "bank" {
            close(w, h, &mut px);
        }
        // As long as both sides are whole blocks of 4 pixels.
        let mips = w.trailing_zeros().min(h.trailing_zeros()) - 1;
        if i == 0 {
            for v in [w as u32, h as u32, names.len() as u32, mips] {
                out.extend(v.to_le_bytes());
            }
        }
        for _ in 0..mips {
            let surface = intel_tex_2::RgbaSurface {
                data: &px,
                width: w as u32,
                height: h as u32,
                stride: w as u32 * 4,
            };
            out.extend(intel_tex_2::bc7::compress_blocks(&intel_tex_2::bc7::alpha_slow_settings(), &surface));
            px = smaller(w, h, &px);
            (w, h) = (w / 2, h / 2);
        }
    }
    let small = miniz_oxide::deflate::compress_to_vec(&out, 10);
    println!("{} bytes, {} packed", out.len(), small.len());
    std::fs::write(to, small).unwrap();
}

#[test]
fn closing_holes_leaves_the_edge_soft() {
    // Cloud that thins out over 100 pixels, with a hole deep inside.
    let (w, h) = (64, 256);
    let mut px = vec![0; w * h * 4];
    for i in 0..w * h {
        let y = i / w;
        px[i * 4 + 3] = if (120..124).contains(&y) && i % w < 4 { 90 } else { ((y.min(h - 1 - y)) as f32 * 2.55).min(255.0) as u8 };
    }
    close(w, h, &mut px);
    let at = |y: usize| px[(y * w + 1) * 4 + 3];
    assert_eq!(at(122), 255);
    for y in 1..h {
        assert!(at(y).abs_diff(at(y - 1)) <= 6, "{y}: {} then {}", at(y - 1), at(y));
    }
}
