//! Several monitors, one sky: which part of it each of them shows. No Windows in here.
//! Owner: see PARTS.md.
//!
//! The monitors are lined up in one row, whatever their sizes. Clouds run through the whole
//! row; the sun and moon are up once, on the main monitor. Lengths are in units of each
//! monitor's shorter side, so a cloud keeps its share of the height from one to the next.

/// The part of the row one monitor shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    /// Where it starts; 0 on the main monitor, less than 0 to the left of it.
    pub left: f32,
    /// Size of the main monitor. None if this is the only one.
    pub main: Option<[f32; 2]>,
}

/// Width and height in units of the shorter side.
pub fn units(size: (u32, u32)) -> [f32; 2] {
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    [w / w.min(h), h / w.min(h)]
}

/// Left, top, right and bottom edge, in pixels.
pub type Edges = [i32; 4];

/// The view of each monitor, in the order given. Those side by side with the main one, which
/// Windows puts at 0,0, stay next to each other. Monitors above or below would show the same
/// clouds again, so they get a stretch of sky further along.
pub fn share(monitors: &[Edges]) -> Vec<View> {
    let width = |m: &Edges| units(((m[2] - m[0]) as u32, (m[3] - m[1]) as u32));
    let mut views = vec![View::default(); monitors.len()];
    let mut rest: Vec<usize> = (0..monitors.len()).collect();
    let is_main = |i: usize| monitors[i][0] == 0 && monitors[i][1] == 0;
    rest.sort_by_key(|&i| (!is_main(i), monitors[i][1], monitors[i][0]));
    let Some(&main) = rest.first() else { return views };
    if monitors.len() == 1 {
        return views;
    }

    let mut end = 0.0;
    while let Some(&first) = rest.first() {
        let (a, b) = (monitors[first], monitors);
        let beside = |i: usize| {
            let shared = a[3].min(b[i][3]) - a[1].max(b[i][1]);
            2 * shared >= (a[3] - a[1]).min(b[i][3] - b[i][1])
        };
        let (mut row, others): (Vec<usize>, Vec<usize>) = rest.iter().partition(|&&i| beside(i));
        rest = others;
        row.sort_by_key(|&i| monitors[i][0]);
        // The main monitor starts at 0, so what is left of it starts below.
        let before = row.iter().take_while(|&&i| i != main).map(|&i| width(&monitors[i])[0]).sum::<f32>();
        let mut left = if row.contains(&main) { -before } else { end };
        for i in row {
            views[i] = View { left, main: Some(width(&monitors[main])) };
            left += width(&monitors[i])[0];
        }
        // Exactly 0, whatever the sums above came to.
        views[main].left = 0.0;
        end = left;
    }
    views
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lefts(monitors: &[Edges]) -> Vec<f32> {
        share(monitors).iter().map(|v| (v.left * 100.0).round() / 100.0).collect()
    }

    #[test]
    fn one_monitor_has_the_sky_to_itself() {
        assert_eq!(share(&[[0, 0, 1920, 1080]]), [View::default()]);
        assert_eq!(share(&[]), []);
    }

    #[test]
    fn neighbours_carry_on_where_the_main_one_ends() {
        // A vertical one, the 4K main one, and a smaller one that is not quite level.
        let row = [[3840, 300, 5760, 1380], [0, 0, 3840, 2160], [-1080, 0, 0, 1920]];
        assert_eq!(lefts(&row), [1.78, 0.0, -1.0]);
        assert_eq!(share(&row)[0].main, Some([3840.0 / 2160.0, 1.0]));
    }

    #[test]
    fn no_gap_or_overlap_between_neighbours() {
        // Vertical, small, main ultrawide, vertical 4K.
        let row = [[-2446, 0, -1366, 1920], [-1366, 200, 0, 968], [0, 0, 3440, 1440], [3440, -900, 5600, 2940]];
        let views = share(&row);
        for (i, pair) in views.windows(2).enumerate() {
            let size = ((row[i][2] - row[i][0]) as u32, (row[i][3] - row[i][1]) as u32);
            // Far less than a pixel.
            assert!((pair[0].left + units(size)[0] - pair[1].left).abs() < 1e-5, "{views:?}");
        }
        assert_eq!(views[2].left, 0.0);
    }

    #[test]
    fn stacked_monitors_do_not_repeat_each_other() {
        // A laptop below the main one, and two above.
        let stack = [
            [200, 1440, 2120, 2520],
            [0, 0, 2560, 1440],
            [-1920, -1080, 0, 0],
            [0, -1080, 1920, 0],
        ];
        assert_eq!(lefts(&stack), [5.33, 0.0, 1.78, 3.56]);
    }
}
