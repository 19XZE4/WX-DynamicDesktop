//! Several monitors: which part of the sky each of them shows. No Windows in here.
//! Owner: see PARTS.md.
//!
//! Either one picture is laid over all monitors as they are arranged in Windows, and each
//! shows its part of it, or each monitor has a whole sky. Lengths are in units of a shorter
//! side of a monitor, so nothing gets larger because there are more of them.

/// What a monitor shows. The default is a whole sky, as on a single monitor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    /// Moves on along the clouds, so that two whole skies do not look the same.
    pub left: f32,
    /// None for a whole sky.
    pub part: Option<Part>,
}

/// One monitor's part of a picture across several. Places are left, top, width and height as
/// shares of the whole picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub here: [f32; 4],
    /// The main monitor, over which the sun and moon stand.
    pub main: [f32; 4],
    /// Size of the whole picture in units.
    pub units: [f32; 2],
}

/// Direct3D draws no picture larger than this many pixels either way, not even a part of it.
const LARGEST: i32 = 32767;

const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

impl View {
    /// The place of the main monitor in the picture, and the picture's size in units.
    pub fn picture(&self, canvas: (u32, u32)) -> ([f32; 4], [f32; 2]) {
        self.part.map_or_else(|| (WHOLE, units(canvas)), |p| (p.main, p.units))
    }

    /// In pixels of a canvas that shows this view: the size of the whole picture, and how far
    /// the canvas is from its top left corner.
    pub fn pixels(&self, canvas: (u32, u32)) -> ([f32; 2], [f32; 2]) {
        let [x, y, w, h] = self.part.map_or(WHOLE, |p| p.here);
        let size = [canvas.0 as f32 / w, canvas.1 as f32 / h];
        (size, [x * size[0], y * size[1]])
    }
}

/// Width and height in units of the shorter side.
pub fn units(size: (u32, u32)) -> [f32; 2] {
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    [w / w.min(h), h / w.min(h)]
}

/// Left, top, right and bottom edge, in pixels.
pub type Edges = [i32; 4];

fn size(m: &Edges) -> [i32; 2] {
    [(m[2] - m[0]).max(1), (m[3] - m[1]).max(1)]
}

/// Windows puts the main monitor at 0,0.
fn main_of(monitors: &[Edges]) -> usize {
    monitors.iter().position(|m| m[0] == 0 && m[1] == 0).unwrap_or(0)
}

/// Around all monitors.
fn around(monitors: &[Edges]) -> Edges {
    monitors.iter().fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |a, m| {
        [a[0].min(m[0]), a[1].min(m[1]), a[2].max(m[2]), a[3].max(m[3])]
    })
}

/// One sky over all monitors: the view of each, in the order given. Whole skies if they are
/// too far apart for one picture.
pub fn across(monitors: &[Edges]) -> Vec<View> {
    if monitors.len() < 2 {
        return vec![View::default(); monitors.len()];
    }
    let all = around(monitors);
    if size(&all).iter().any(|&n| n > LARGEST) {
        return each(monitors);
    }
    let [w, h] = size(&all).map(|n| n as f32);
    let place = |m: &Edges| {
        let [mw, mh] = size(m).map(|n| n as f32);
        [(m[0] - all[0]) as f32 / w, (m[1] - all[1]) as f32 / h, mw / w, mh / h]
    };
    // A vertical monitor, or a smaller one, must not change how large the clouds are.
    let unit = monitors.iter().map(|m| size(m)[0].min(size(m)[1])).max().unwrap() as f32;
    let main = place(&monitors[main_of(monitors)]);
    let part = |m| Part { here: place(m), main, units: [w / unit, h / unit] };
    monitors.iter().map(|m| View { left: 0.0, part: Some(part(m)) }).collect()
}

/// A whole sky on each monitor.
pub fn each(monitors: &[Edges]) -> Vec<View> {
    let main = main_of(monitors);
    let mut others = 0;
    let mut left = |i| {
        others += (i != main) as i32;
        if i == main { 0.0 } else { 2.3 * others as f32 }
    };
    (0..monitors.len()).map(|i| View { left: left(i), part: None }).collect()
}

/// Where rain and snow land in each view, as a share of its picture's height. `taskbars` says
/// how far down each monitor its taskbar begins. In one sky they fall through a monitor onto
/// the one below it.
pub fn grounds(monitors: &[Edges], views: &[View], taskbars: &[f32]) -> Vec<f32> {
    let below = |i: usize| {
        let a = &monitors[i];
        let under = |m: &Edges| {
            let shared = a[2].min(m[2]) - a[0].max(m[0]);
            m[1] >= a[3] && 2 * shared >= size(a)[0].min(size(m)[0])
        };
        (0..monitors.len()).filter(|&j| under(&monitors[j])).max_by_key(|&j| monitors[j][3]).unwrap_or(i)
    };
    let land = |i: usize| match views[i].part {
        None => taskbars[i],
        Some(_) => {
            let floor = below(i);
            let [_, y, _, h] = views[floor].part.map_or(WHOLE, |p| p.here);
            y + h * taskbars[floor]
        }
    };
    (0..monitors.len()).map(land).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAIR: [Edges; 2] = [[0, 0, 1920, 1080], [-1920, 0, 0, 1080]];

    #[test]
    fn one_monitor_has_the_sky_to_itself() {
        for views in [across(&[[0, 0, 1920, 1080]]), each(&[[0, 0, 1920, 1080]])] {
            assert_eq!(views, [View::default()]);
            assert_eq!(views[0].pixels((1920, 1080)), ([1920.0, 1080.0], [0.0, 0.0]));
        }
        assert_eq!(across(&[]), []);
    }

    #[test]
    fn neighbours_show_adjoining_parts() {
        let views = across(&PAIR);
        assert_eq!(views[0].pixels((1920, 1080)), ([3840.0, 1080.0], [1920.0, 0.0]));
        // Also when drawn at half the resolution.
        assert_eq!(views[1].pixels((960, 540)), ([1920.0, 540.0], [0.0, 0.0]));
        let (main, units) = views[1].picture((1920, 1080));
        assert_eq!((main, units), ([0.5, 0.0, 0.5, 1.0], [3840.0 / 1080.0, 1.0]));
    }

    #[test]
    fn a_vertical_neighbour_does_not_enlarge_the_clouds() {
        let views = across(&[[0, 0, 1920, 1080], [1920, -400, 3000, 1520]]);
        assert_eq!(views[0].part.unwrap().units, [3000.0 / 1080.0, 1920.0 / 1080.0]);
    }

    #[test]
    fn no_gap_or_overlap_between_neighbours() {
        // Vertical, main ultrawide, vertical 4K.
        let row = [[-1080, 0, 0, 1920], [0, 0, 3440, 1440], [3440, -900, 5600, 2940]];
        for (pair, place) in across(&row).windows(2).zip(&row) {
            let [a, b] = [pair[0].part.unwrap().here, pair[1].part.unwrap().here];
            // Far less than a pixel.
            assert!((a[0] + a[2] - b[0]).abs() < 1e-6, "{place:?}");
        }
    }

    #[test]
    fn a_row_too_wide_for_direct3d_gets_whole_skies() {
        let row: Vec<Edges> = (0..5).map(|i| [i * 7680, 0, (i + 1) * 7680, 4320]).collect();
        assert_eq!(across(&row), each(&row));
        assert!(across(&row[..4]).iter().all(|v| v.part.is_some()));
    }

    #[test]
    fn whole_skies_differ() {
        let views = each(&[PAIR[1], PAIR[0], [1920, 0, 3840, 1080]]);
        assert_eq!(views[1], View::default());
        assert!(views[0].left != views[2].left && views[0].left != 0.0);
    }

    #[test]
    fn rain_falls_through_to_the_monitor_below() {
        let stack = [[0, 0, 1920, 1080], [200, 1080, 2120, 2160]];
        assert_eq!(grounds(&stack, &across(&stack), &[0.9, 0.96]), [0.98, 0.98]);
        assert_eq!(grounds(&stack, &each(&stack), &[0.9, 0.96]), [0.9, 0.96]);
        assert_eq!(grounds(&PAIR, &across(&PAIR), &[0.9, 1.0]), [0.9, 1.0]);
    }
}
