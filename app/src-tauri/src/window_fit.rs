//! Where the window has to be so that all of it is on its screen (SPEC-11 §4.9).
//!
//! The sizes are physical pixels. `inner` is the page, `frame` is what Windows adds to it: the
//! title above and the borders around. Windows 10 and 11 do not draw the borders on the left,
//! on the right and below: a window that takes half of the screen has them outside of it.

use tauri::{LogicalSize, PhysicalPosition, PhysicalRect, PhysicalSize};

/// The position with the frame and the size without it, as Tauri sets them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub position: PhysicalPosition<i32>,
    pub inner: PhysicalSize<u32>,
}

/// The nearest place inside `area`, the screen without the taskbar. In the direction where the
/// window is on the screen already, nothing changes. Without a known screen nothing at all does.
pub fn fit(place: Place, frame: PhysicalSize<u32>, area: Option<&PhysicalRect<i32, u32>>) -> Place {
    let Some(area) = area.filter(|area| area.size.width > 0 && area.size.height > 0) else {
        return place;
    };
    let border = frame.width / 2;
    let (x, width) = Axis {
        frame: frame.width,
        before: border,
        after: border,
        area: (area.position.x, area.size.width),
    }
    .fit(place.position.x, place.inner.width);
    let (y, height) = Axis {
        frame: frame.height,
        before: 0,
        after: border,
        area: (area.position.y, area.size.height),
    }
    .fit(place.position.y, place.inner.height);
    Place {
        position: PhysicalPosition::new(x, y),
        inner: PhysicalSize::new(width, height),
    }
}

/// One direction of the screen.
struct Axis {
    frame: u32,
    /// The part of the frame that is not drawn, on both sides.
    before: u32,
    after: u32,
    /// The start and the length.
    area: (i32, u32),
}

impl Axis {
    fn fit(&self, start: i32, inner: u32) -> (i32, u32) {
        let area = i64::from(self.area.0)..=i64::from(self.area.0) + i64::from(self.area.1);
        let end = |inner: u32| i64::from(start) + i64::from(self.frame) + i64::from(inner);
        let drawn = i64::from(start) + i64::from(self.before);
        if drawn >= *area.start() && end(inner) - i64::from(self.after) <= *area.end() {
            return (start, inner);
        }
        let inner = inner.min(self.area.1.saturating_sub(self.frame)).max(1);
        let over = (end(inner) - area.end()).max(0);
        let start = (i64::from(start) - over).max(*area.start());
        (i32::try_from(start).unwrap_or(self.area.0), inner)
    }
}

/// The least size for a window that had to become smaller than `min`: otherwise Windows makes it
/// bigger again. `None` if `min` can stay.
pub fn lower_min(
    min: LogicalSize<f64>,
    inner: PhysicalSize<u32>,
    scale: f64,
) -> Option<LogicalSize<f64>> {
    let inner = inner.to_logical::<f64>(scale);
    (inner.width < min.width || inner.height < min.height)
        .then(|| LogicalSize::new(inner.width.min(min.width), inner.height.min(min.height)))
}

#[cfg(test)]
#[path = "window_fit_tests.rs"]
mod tests;
