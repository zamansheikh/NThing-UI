//! Keeps widgets reachable when monitors are unplugged or change size.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    /// Distance along x plus distance along y to a point; 0 when inside.
    fn distance(&self, x: i64, y: i64) -> i64 {
        let dx = (self.left as i64 - x).max(x - (self.right as i64 - 1)).max(0);
        let dy = (self.top as i64 - y).max(y - (self.bottom as i64 - 1)).max(0);
        dx + dy
    }
}

/// Returns `position` unchanged while the widget's centre is on a monitor.
/// Otherwise moves the widget fully onto the nearest one.
pub fn keep_visible(position: (i32, i32), size: (i32, i32), monitors: &[Area]) -> (i32, i32) {
    let (x, y) = position;
    let (cx, cy) = (x as i64 + size.0 as i64 / 2, y as i64 + size.1 as i64 / 2);
    let Some(near) = monitors.iter().min_by_key(|m| m.distance(cx, cy)) else {
        return position;
    };
    if near.distance(cx, cy) == 0 {
        return position;
    }
    (x.min(near.right - size.0).max(near.left), y.min(near.bottom - size.1).max(near.top))
}

/// The strip kept free at the bottom or top of a monitor. `None` if there is
/// none, or if it is at a side.
pub fn space_beside(monitor: Area, work: Area) -> Option<Area> {
    let bottom = Area { top: work.bottom, ..monitor };
    let top = Area { bottom: work.top, ..monitor };
    [bottom, top].into_iter().find(|a| a.bottom - a.top >= 24)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Area = Area { left: 0, top: 0, right: 1920, bottom: 1040 };
    const LEFT: Area = Area { left: -1280, top: 100, right: 0, bottom: 1124 };

    #[test]
    fn leaves_reachable_widgets_alone() {
        for p in [(0, 0), (-80, 10), (1820, 900), (-1200, 200)] {
            assert_eq!(keep_visible(p, (180, 180), &[MAIN, LEFT]), p);
        }
    }

    #[test]
    fn brings_lost_widgets_back() {
        assert_eq!(keep_visible((-1200, 200), (180, 180), &[MAIN]), (0, 200));
        assert_eq!(keep_visible((3000, 2000), (180, 180), &[MAIN, LEFT]), (1740, 860));
        assert_eq!(keep_visible((i32::MAX, i32::MIN), (180, 180), &[MAIN]), (1740, 0));
    }

    #[test]
    fn a_widget_larger_than_the_screen_starts_at_its_corner() {
        let tiny = Area { left: 10, top: 10, right: 100, bottom: 100 };
        assert_eq!(keep_visible((500, 500), (180, 180), &[tiny]), (10, 10));
    }

    #[test]
    fn finds_the_space_of_the_taskbar() {
        let monitor = Area { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert_eq!(space_beside(monitor, MAIN), Some(Area { top: 1040, ..monitor }));
        assert_eq!(space_beside(monitor, Area { top: 40, ..monitor }), Some(Area { bottom: 40, ..monitor }));
        assert_eq!(space_beside(monitor, monitor), None);
        assert_eq!(space_beside(monitor, Area { left: 62, ..monitor }), None);
        // The two free pixels of a taskbar that hides itself are no place.
        assert_eq!(space_beside(monitor, Area { bottom: 1078, ..monitor }), None);
    }

    #[test]
    fn no_monitor_changes_nothing() {
        assert_eq!(keep_visible((5, 5), (180, 180), &[]), (5, 5));
    }
}
