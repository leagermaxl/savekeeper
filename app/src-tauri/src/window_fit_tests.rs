use super::*;

/// What `AdjustWindowRectExForDpi` of Windows 10 adds to the page, by the scale of the screen.
const FRAMES: [(f64, (u32, u32)); 3] = [(1.0, (16, 39)), (1.5, (22, 56)), (2.0, (26, 71))];

/// The highest taskbar of Windows 10 and 11, in logical pixels.
const TASKBAR: f64 = 48.0;

fn place(x: i32, y: i32, width: u32, height: u32) -> Place {
    Place {
        position: PhysicalPosition::new(x, y),
        inner: PhysicalSize::new(width, height),
    }
}

fn area(x: i32, y: i32, width: u32, height: u32) -> PhysicalRect<i32, u32> {
    PhysicalRect {
        position: PhysicalPosition::new(x, y),
        size: PhysicalSize::new(width, height),
    }
}

/// The work area of the main screen.
fn screen(width: u32, height: u32, scale: f64) -> PhysicalRect<i32, u32> {
    let taskbar = LogicalSize::new(0.0, TASKBAR).to_physical::<u32>(scale);
    area(0, 0, width, height - taskbar.height)
}

fn fitted(place: Place, frame: (u32, u32), area: &PhysicalRect<i32, u32>) -> Place {
    let frame = PhysicalSize::new(frame.0, frame.1);
    let new = fit(place, frame, Some(area));
    assert_eq!(fit(new, frame, Some(area)), new, "nothing more to do");
    new
}

/// All of the window with its frame is in the area.
fn assert_inside(place: Place, frame: (u32, u32), area: &PhysicalRect<i32, u32>) {
    let end = |start: i32, size: u32| i64::from(start) + i64::from(size);
    let (at, size) = (place.position, place.inner);
    let ends = (
        end(at.x, size.width + frame.0),
        end(at.y, size.height + frame.1),
    );
    let last = (
        end(area.position.x, area.size.width),
        end(area.position.y, area.size.height),
    );
    assert!(at.x >= area.position.x && at.y >= area.position.y, "{at:?}");
    assert!(ends.0 <= last.0 && ends.1 <= last.1, "{ends:?} of {last:?}");
}

/// The size and the least size of `tauri.conf.json`.
fn configured() -> (LogicalSize<f64>, LogicalSize<f64>) {
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    let window = &config["app"]["windows"][0];
    let size = |width: &str, height: &str| {
        LogicalSize::new(
            window[width].as_f64().unwrap(),
            window[height].as_f64().unwrap(),
        )
    };
    (size("width", "height"), size("minWidth", "minHeight"))
}

/// The first start and the least size on a screen of 1920×1080.
#[test]
fn the_window_fits_at_every_scale() {
    let (size, min) = configured();
    for (scale, frame) in FRAMES {
        let area = screen(1920, 1080, scale);
        let first = size.to_physical::<u32>(scale);
        // Windows puts a new window anywhere.
        let new = fitted(place(208, 208, first.width, first.height), frame, &area);
        assert_inside(new, frame, &area);
        assert_eq!(
            new.inner == first,
            scale < 1.5,
            "smaller only if it must be"
        );
        assert_eq!(lower_min(min, new.inner, scale), None, "{scale}");

        let min = min.to_physical::<u32>(scale);
        assert_inside(place(0, 0, min.width, min.height), frame, &area);
    }
}

#[test]
fn a_saved_size_bigger_than_the_screen_becomes_smaller() {
    let area = screen(1920, 1080, 1.0);
    let new = fitted(place(300, -20, 3000, 2000), (16, 39), &area);
    assert_eq!(new, place(0, 0, 1904, 993));
    // Only in the direction where it is too big.
    let new = fitted(place(300, 100, 1000, 2000), (16, 39), &area);
    assert_eq!(new, place(300, 0, 1000, 993));
}

#[test]
fn a_window_behind_the_edge_comes_back_with_its_size() {
    let area = screen(1920, 1080, 1.0);
    for (x, y, back) in [
        (1500, 100, (904, 100)),
        (-500, 100, (0, 100)),
        (100, 900, (100, 293)),
        (100, -30, (100, 0)),
        (i32::MAX, i32::MIN, (904, 0)),
    ] {
        let new = fitted(place(x, y, 1000, 700), (16, 39), &area);
        assert_eq!(new, place(back.0, back.1, 1000, 700), "{x} {y}");
    }
}

/// Their borders, which are not drawn, are outside of the screen.
#[test]
fn a_window_that_fits_stays_where_it_was() {
    let area = screen(1920, 1080, 1.0);
    for kept in [
        place(100, 100, 1200, 780),
        // Half of the screen on the left and on the right, as Windows arranges them.
        place(-7, 0, 958, 1000),
        place(953, 0, 958, 1000),
    ] {
        assert_eq!(fitted(kept, (16, 39), &area), kept);
    }
}

#[test]
fn the_screen_of_the_window_may_be_any_of_several() {
    // On the left of the main one, higher than it; on the right with the taskbar on top.
    for area in [
        area(-2560, -300, 2560, 1392),
        area(1920, 48, 1280, 976),
        area(0, -1080, 1920, 1032),
    ] {
        let PhysicalPosition { x, y } = area.position;
        let new = fitted(place(x + 200, y + 200, 5000, 5000), (16, 39), &area);
        assert_inside(new, (16, 39), &area);
        assert_eq!(new.position, area.position);
        let kept = place(x + 10, y + 10, 960, 600);
        assert_eq!(fitted(kept, (16, 39), &area), kept);
    }
}

#[test]
fn without_a_known_screen_nothing_changes() {
    let saved = place(-9000, 9000, 5000, 5000);
    let frame = PhysicalSize::new(16, 39);
    assert_eq!(fit(saved, frame, None), saved);
    assert_eq!(fit(saved, frame, Some(&area(0, 0, 0, 0))), saved);
}

/// 1366×768 at 150 %: even the least size is too big, so it is lowered.
#[test]
fn on_a_small_screen_the_least_size_gives_way() {
    let (size, min) = configured();
    let (scale, frame) = FRAMES[1];
    let area = screen(1366, 768, scale);
    let first = size.to_physical::<u32>(scale);
    let new = fitted(place(26, 26, first.width, first.height), frame, &area);
    assert_eq!(new, place(0, 0, 1344, 640));
    assert_inside(new, frame, &area);
    let lower = lower_min(min, new.inner, scale).unwrap();
    assert_eq!(lower.to_physical::<u32>(scale), new.inner);

    // A direction that is big enough keeps its least size.
    let low = PhysicalSize::new(3000, 640);
    assert_eq!(lower_min(min, low, scale).unwrap().width, min.width);
    // Smaller than the frame: the size is never zero.
    let tiny = fitted(place(0, 0, 900, 900), frame, &screen(100, 80, 1.0));
    assert_eq!(tiny.inner, PhysicalSize::new(78, 1));
}
