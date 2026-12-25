//! Where a panel and the art around it lie on displays of different sizes.

use ke_frame::{DrawItem, DrawList, ImageId, ProgramView, Rect};
use ke_math::Vec2;
use ke_ui::{Interface, Look, Screen, Ui};

use crate::memory::{Memory, control, with_text};

/// A page of 640 by 480 with a button.
struct Page {
    fills_display: bool,
}

impl Screen for Page {
    fn look(&self) -> Look {
        Look { layout: "page", backdrop: Some("back"), fills_display: self.fills_display, ..Look::default() }
    }

    fn update(&mut self, _: &mut Ui) {}
}

fn page(fills_display: bool) -> Interface {
    let button = with_text(control(6, 0, "BUTTON", [100, 40, 80, 20]), "Button");
    let mut files = Memory::with_layout("page", [640, 480], vec![button]);
    for size in [[800, 600], [1024, 768], [1280, 960], [1280, 1024], [1600, 1200]] {
        files.images.insert(format!("{}x{}back", size[0], size[1]), size);
    }
    let mut interface = Interface::new(files);
    interface.open(Page { fills_display });
    interface
}

fn rect([left, top, right, bottom]: [f32; 4]) -> Rect {
    Rect::new(Vec2::new(left, top), Vec2::new(right, bottom))
}

#[test]
fn a_page_lies_in_the_middle_and_grows_with_the_display() {
    let mut interface = page(false);
    for (size, place) in [
        // The original's sizes: as large as the layout says.
        ([640, 480], [100.0, 40.0, 180.0, 60.0]),
        ([1024, 768], [292.0, 184.0, 372.0, 204.0]),
        ([1600, 1200], [580.0, 400.0, 660.0, 420.0]),
        // 720 lines are as many units.
        ([1280, 720], [420.0, 160.0, 500.0, 180.0]),
        ([2560, 1440], [840.0, 320.0, 1000.0, 360.0]),
        ([3440, 1440], [1280.0, 320.0, 1440.0, 360.0]),
        ([3840, 2160], [1260.0, 480.0, 1500.0, 540.0]),
        // It never gets larger than the display.
        ([720, 1440], [112.5, 495.0, 202.5, 517.5]),
    ] {
        interface.frame(&ProgramView::default(), &[], 0.0, size);
        assert_eq!(interface.describe(size)[0].place, rect(place), "{size:?}");
    }
    let mut interface = page(true);
    interface.frame(&ProgramView::default(), &[], 0.0, [1600, 1200]);
    assert_eq!(interface.describe([1600, 1200])[0].place, rect([250.0, 100.0, 450.0, 150.0]));
}

#[test]
fn the_art_around_a_page_covers_the_display() {
    let art = |list: &DrawList| -> Vec<Rect> {
        let places = list.items.iter().filter_map(|item| match item {
            DrawItem::Quad(quad) if quad.image == Some(ImageId(1)) => Some(Rect::new(quad.corners[0], quad.corners[2])),
            _ => None,
        });
        places.collect()
    };
    let mut interface = page(false);
    for (size, expected) in [
        ([1024, 768], vec![[0.0, 0.0, 1024.0, 768.0]]),
        // The smallest one that covers 1280 by 720 units is 1280 by 960.
        ([2560, 1440], vec![[0.0, -240.0, 2560.0, 1680.0]]),
        // A display that is wider than all of them has the art again at both sides, as in a mirror.
        (
            [3440, 1440],
            vec![[120.0, -480.0, 3320.0, 1920.0], [-3080.0, -480.0, 120.0, 1920.0], [3320.0, -480.0, 6520.0, 1920.0]],
        ),
    ] {
        let (list, _) = interface.frame(&ProgramView::default(), &[], 0.0, size);
        assert_eq!(art(&list), expected.into_iter().map(rect).collect::<Vec<Rect>>(), "{size:?}");
    }
}
