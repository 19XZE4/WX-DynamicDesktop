//! Renders the cloud textures that shaders/weather.hlsl lights and moves.
//!
//!     cargo run --release -- draw <folder> [width]     about 15 minutes at 2048
//!     cargo run --release -- pack <folder> ../../assets/clouds.bin
//!
//! Each cloud is a pile of spheres, roughened with noise into a block of density, lit by
//! marching light through that block, and photographed from slightly below. A texture is
//! 2 wide by 1 high and tiles sideways. Channels, for the bodies of cloud:
//!   R  sunlight arriving from the upper left     G  the same from the upper right
//!   B  light from the open sky                   A  coverage
//! The last texture holds four separate greyscale maps; see `sheets`.

mod noise;

use noise::*;
use rayon::prelude::*;
use std::{fs::File, io::BufWriter, path::Path};

/// Box: x repeats over 0..1, y is up over 0..0.5, z is away from the viewer over 0..DEPTH.
const DEPTH: f32 = 0.36;

struct Block {
    n: [usize; 3],
    cell: f32,
    d: Vec<f32>,
}

impl Block {
    fn new(width: usize) -> Block {
        let n = [width, width / 2, (width as f32 * DEPTH) as usize];
        Block { n, cell: 1.0 / width as f32, d: vec![0.0; n[0] * n[1] * n[2]] }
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
        (a[x0] * (1.0 - fx) + a[x1] * fx) * (1.0 - fz) + (b[x0] * (1.0 - fx) + b[x1] * fx) * fz
    }
    fn sample(&self, p: [f32; 3]) -> f32 {
        let y = (p[1] / self.cell - 0.5).clamp(0.0, self.n[1] as f32 - 1.001);
        let (x, z) = (p[0] / self.cell, p[2] / self.cell);
        let f = y.fract();
        self.at(x, y as usize, z) * (1.0 - f) + self.at(x, y as usize + 1, z) * f
    }
}

#[derive(Clone, Copy)]
struct Ball {
    c: [f32; 3],
    r: f32,
}

/// A heap with a flat base: big balls in a mound, smaller ones budding from their upper sides.
fn heap(rng: &mut Rng, at: [f32; 3], w: f32, h: f32, balls: &mut Vec<Ball>) {
    let mut level = Vec::new();
    let count = (12.0 + 10.0 * w / h.max(0.01) * 0.5) as usize;
    for i in 0..count {
        let t = rng.range(-1.0, 1.0);
        let mound = (1.0 - t * t).max(0.05).sqrt();
        let r = h * rng.range(0.26, 0.42) * (0.45 + 0.55 * mound);
        let y = r * 0.55 + (h * mound - 1.5 * r).max(0.0) * if i % 2 == 0 { 0.0 } else { rng.next() };
        let z = rng.range(-0.5, 0.5) * w * 0.7 * mound;
        level.push(Ball { c: [at[0] + t * w * 0.5, at[1] + y, at[2] + z], r });
    }
    for step in 0..2 {
        balls.extend(&level);
        let mut next = Vec::new();
        for b in &level {
            for _ in 0..[8, 7][step] {
                let a = rng.range(0.0, std::f32::consts::TAU);
                let up = rng.range(-0.35, 1.0);
                let s = (1.0 - up * up).sqrt();
                let r = b.r * rng.range(0.36, 0.58);
                let c = [
                    b.c[0] + b.r * 0.86 * s * a.cos(),
                    b.c[1] + b.r * 0.86 * up,
                    b.c[2] + b.r * 0.86 * s * a.sin(),
                ];
                if c[1] - r * 0.4 > at[1] {
                    next.push(Ball { c, r });
                }
            }
        }
        level = next;
    }
    balls.extend(&level);
}

struct Look {
    seed: u32,
    /// How ragged the surface is, and how soft its edge.
    rough: f32,
    lumpy: f32,
    soft: f32,
    /// Opacity per unit of length.
    thick: f32,
    /// Camera looks up by this slope.
    tilt: f32,
}

/// Torn, streaky cloud in a thin sheet, for middling heights.
fn streaks(width: usize, seed: u32) -> Block {
    let mut b = Block::new(width);
    let (n, cell, layer) = (b.n, b.cell, b.layer());
    b.d.par_chunks_mut(layer).enumerate().for_each(|(yi, plane)| {
        let y = (yi as f32 + 0.5) * cell;
        for z in 0..n[2] {
            for x in 0..n[0] {
                let p = [(x as f32 + 0.5) * cell, y, (z as f32 + 0.5) * cell];
                let lean = 0.05 * perlin(p.map(|v| v * 5.0), 5, seed + 3);
                let q = [p[0], (p[1] + lean) * 3.0, p[2] * 1.6];
                let big = fbm(q, 4, 3, seed);
                // Each band has a firm top and trails off below.
                let band = ((p[1] + lean) * 9.0 + 0.6 * big).fract();
                let band = smooth(0.0, 0.55, band) * (1.0 - smooth(0.82, 1.0, band));
                let torn = fbm([q[0], q[1] * 0.75, q[2]], 14, 6, seed + 20);
                let edge = smooth(0.03, 0.16, y) * (1.0 - smooth(0.40, 0.49, y));
                let near = smooth(0.0, 0.08, p[2]) * (1.0 - smooth(0.26, 0.35, p[2]));
                let v = 0.9 * big + 0.55 * band + 0.75 * torn - 0.30 - 0.7 * (1.0 - edge * near);
                let d = smooth(0.0, 0.5, v);
                plane[z * n[0] + x] = d;
            }
        }
    });
    b
}

fn density(width: usize, balls: &[Ball], look: &Look) -> Block {
    let mut b = Block::new(width);
    let (n, cell, layer) = (b.n, b.cell, b.layer());
    b.d.par_chunks_mut(layer).enumerate().for_each(|(yi, plane)| {
        let y = (yi as f32 + 0.5) * cell;
        // How deep inside the nearest ball, relative to its size.
        let mut depth = vec![-1.0f32; layer];
        for ball in balls {
            let reach = ball.r * 1.35;
            let dy = y - ball.c[1];
            if dy.abs() >= reach {
                continue;
            }
            let half = (reach * reach - dy * dy).sqrt();
            let z0 = (((ball.c[2] - half) / cell) as i32).max(0);
            let z1 = (((ball.c[2] + half) / cell) as i32).min(n[2] as i32 - 1);
            let x0 = ((ball.c[0] - half) / cell).floor() as i32;
            let x1 = ((ball.c[0] + half) / cell).ceil() as i32;
            for z in z0..=z1 {
                let dz = (z as f32 + 0.5) * cell - ball.c[2];
                for x in x0..=x1 {
                    let dx = (x as f32 + 0.5) * cell - ball.c[0];
                    let v = 1.0 - ((dx * dx + dy * dy + dz * dz).sqrt() / ball.r);
                    // Small balls count a little less, so they read as texture.
                    let v = v * (0.35 + 0.65 * (ball.r / 0.06).min(1.0));
                    let slot = &mut depth[z as usize * n[0] + x.rem_euclid(n[0] as i32) as usize];
                    *slot = slot.max(v);
                }
            }
        }
        for z in 0..n[2] {
            for x in 0..n[0] {
                let v = depth[z * n[0] + x];
                if v <= -0.35 {
                    continue;
                }
                let p = [(x as f32 + 0.5) * cell, y, (z as f32 + 0.5) * cell];
                let warp = 0.012 * perlin(p.map(|v| v * 24.0), 24, look.seed + 9);
                let q = [p[0] + warp, p[1] - warp, p[2] + warp];
                let lump = billows(q, 22, 3, look.seed) - 0.55;
                let wisp = fbm(q, 18, 6, look.seed + 40);
                // Bases are ragged and thin, tops are firm.
                let fine = billows(q, 90, 2, look.seed + 60) - 0.55;
                let v = v + look.rough * (lump * look.lumpy + wisp * 0.95 + fine * 0.22);
                let d = smooth(0.0, look.soft, v);
                plane[z * n[0] + x] = d * (0.35 + 0.65 * d);
            }
        }
    });
    b
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn halved(b: &Block) -> Block {
    let mut h = Block::new(b.n[0] / 2);
    let (n, layer) = (h.n, h.layer());
    h.d.par_chunks_mut(layer).enumerate().for_each(|(y, plane)| {
        for z in 0..n[2] {
            for x in 0..n[0] {
                let mut s = 0.0;
                for c in 0..8 {
                    let q = [x * 2 + (c & 1), y * 2 + (c >> 1 & 1), z * 2 + (c >> 2)];
                    s += b.d[q[1] * b.layer() + q[2].min(b.n[2] - 1) * b.n[0] + q[0]];
                }
                plane[z * n[0] + x] = s / 8.0;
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

fn photograph(block: Block, look: &Look) -> Vec<[f32; 4]> {
    let width = block.n[0];
    let half = halved(&block);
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

/// Separate heaps with sky between them.
fn cumulus(seed: u32) -> Vec<Ball> {
    let mut rng = Rng(seed);
    let mut balls = Vec::new();
    let n = 7;
    for i in 0..n {
        let x = (i as f32 + rng.range(0.25, 0.75)) / n as f32;
        let w = rng.range(0.13, 0.29);
        let h = w * rng.range(0.36, 0.54);
        let y = [0.10, 0.27, 0.15, 0.31, 0.08, 0.23, 0.18][i % 7] + rng.range(-0.02, 0.02);
        heap(&mut rng, [x, y, rng_depth(i)], w, h, &mut balls);
    }
    balls
}

fn rng_depth(i: usize) -> f32 {
    [0.13, 0.23, 0.18, 0.25, 0.15][i % 5]
}

/// A closed bank, billowing along its lower edge.
fn bank(seed: u32) -> Vec<Ball> {
    let mut rng = Rng(seed);
    let mut balls = Vec::new();
    for row in 0..5 {
        let n = [6, 7, 8, 9, 9][row];
        for i in 0..n {
            let x = (i as f32 + rng.range(0.0, 1.0)) / n as f32;
            let w = rng.range(0.18, 0.32);
            let h = w * rng.range(0.40, 0.62);
            let y = 0.05 + 0.085 * row as f32 + rng.range(-0.03, 0.03);
            let z = 0.13 + 0.03 * row as f32 + rng.range(-0.02, 0.02);
            heap(&mut rng, [x, y, z], w, h, &mut balls);
        }
    }
    balls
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
    let width: usize = args.next().map_or(2048, |v| v.parse().unwrap());
    let only = args.next();
    let want = |n: &str| only.as_deref().map_or(true, |o| o == n);
    if want("cumulus") {
        let look = Look { seed: 11, rough: 0.8, lumpy: 0.55, soft: 0.36, thick: 170.0, tilt: 0.18 };
        let block = density(width, &cumulus(5), &look);
        save(&out.join("cumulus.png"), width, width / 2, &photograph(block, &look));
    }
    if want("bank") {
        let look = Look { seed: 77, rough: 0.9, lumpy: 0.45, soft: 0.42, thick: 110.0, tilt: 0.22 };
        let block = density(width, &bank(21), &look);
        save(&out.join("bank.png"), width, width / 2, &photograph(block, &look));
    }
    if want("streaks") {
        let look = Look { seed: 0, rough: 0.0, lumpy: 0.0, soft: 0.0, thick: 55.0, tilt: 0.35 };
        save(&out.join("streaks.png"), width, width / 2, &photograph(streaks(width, 400), &look));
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

/// All the drawings as one compressed BC7 texture array, the way src/weather.rs reads it:
/// width, height, slices and mips as u32, then every level of every slice.
fn pack(from: &Path, to: &Path) {
    let names = ["cumulus", "bank", "streaks", "sheets"];
    let mut out = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let file = File::open(from.join(format!("{name}.png"))).unwrap();
        let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().unwrap();
        let mut px = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut px).unwrap();
        let (mut w, mut h) = (info.width as usize, info.height as usize);
        // Down to 4 pixels high, the smallest whole block.
        let mips = h.ilog2() - 1;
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
