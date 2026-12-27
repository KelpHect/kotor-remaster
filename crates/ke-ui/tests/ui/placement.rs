//! Where a panel and the art around it lie on displays of different sizes.

use ke_frame::{DrawItem, DrawList, ImageId, Rect};
use ke_math::Vec2;
use ke_ui::front::Options;
use ke_ui::{Input, Interface, Look, Placement, Role, Screen, Ui};

use crate::memory::{self, Memory, control, linked, with_text};
use crate::player::Player;
use crate::{k2_play, play, reach};

/// A page of 640 by 480 with a button.
struct Page {
    placement: Placement,
}

impl Screen for Page {
    fn look(&self) -> Look {
        Look { layout: "page", backdrop: Some("back"), placement: self.placement, ..Look::default() }
    }

    fn update(&mut self, _: &mut Ui) {}
}

fn page(placement: Placement) -> Interface {
    let button = with_text(control(6, 0, "BUTTON", [100, 40, 80, 20]), "Button");
    let mut files = Memory::with_layout("page", [640, 480], vec![button]);
    for size in [[800, 600], [1024, 768], [1280, 960], [1280, 1024], [1600, 1200]] {
        files.images.insert(format!("{}x{}back", size[0], size[1]), size);
    }
    let mut interface = Interface::new(files);
    interface.open(Page { placement });
    interface
}

fn rect([left, top, right, bottom]: [f32; 4]) -> Rect {
    Rect::new(Vec2::new(left, top), Vec2::new(right, bottom))
}

#[test]
fn a_page_lies_in_the_middle_and_grows_with_the_display() {
    let mut interface = page(Placement::Middle);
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
        memory::frame(&mut interface, &[], 0.0, size);
        assert_eq!(interface.describe()[0].place, rect(place), "{size:?}");
    }
    let mut interface = page(Placement::Fill);
    memory::frame(&mut interface, &[], 0.0, [1600, 1200]);
    assert_eq!(interface.describe()[0].place, rect([250.0, 100.0, 450.0, 150.0]));
}

#[test]
fn the_art_around_a_page_covers_the_display() {
    let art = |list: &DrawList| -> Vec<Rect> {
        let places = list.items.iter().filter_map(|item| match item {
            DrawItem::Quad(quad) if quad.image != Some(ImageId(0)) => Some(Rect::new(quad.corners[0], quad.corners[2])),
            _ => None,
        });
        places.collect()
    };
    let mut interface = page(Placement::Middle);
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
        let (list, _) = memory::frame(&mut interface, &[], 0.0, size);
        assert_eq!(art(&list), expected.into_iter().map(rect).collect::<Vec<Rect>>(), "{size:?}");
    }
}

/// Four controls at the edges and in the middle of a display, in a layout for each of two sizes.
struct Edges;

impl Screen for Edges {
    fn look(&self) -> Look {
        Look { layout: "hud", placement: Placement::Spread, ..Look::default() }
    }

    fn update(&mut self, _: &mut Ui) {}
}

#[test]
fn a_screen_can_be_spread_over_the_display() {
    let mut files = Memory::default();
    for (name, size) in [("hud8x6", [800, 600]), ("hud10x7", [1024, 768])] {
        let [width, height] = size;
        let controls = [
            [6, 6, 100, 20],
            [width - 110, 6, 100, 20],
            [width / 2 - 50, height - 26, 100, 20],
            [200, 100, width - 400, 20],
        ];
        let control = |(id, place)| with_text(control(6, id, "BUTTON", place), "Button");
        files.add_layout(name, size, (0..).zip(controls).map(control).collect());
    }
    let mut interface = Interface::new(files);
    interface.open(Edges);
    let mut places = |size: [u32; 2]| -> Vec<Rect> {
        memory::frame(&mut interface, &[], 0.0, size);
        interface.describe().into_iter().map(|node| node.place).collect()
    };
    for (size, expected) in [
        (
            [800, 600],
            [
                [6.0, 6.0, 106.0, 26.0],
                [690.0, 6.0, 790.0, 26.0],
                [200.0, 100.0, 600.0, 120.0],
                [350.0, 574.0, 450.0, 594.0],
            ],
        ),
        (
            [1024, 768],
            [
                [6.0, 6.0, 106.0, 26.0],
                [914.0, 6.0, 1014.0, 26.0],
                [200.0, 100.0, 824.0, 120.0],
                [462.0, 742.0, 562.0, 762.0],
            ],
        ),
        // 1280 by 720 units of two pixels.
        (
            [2560, 1440],
            [
                [12.0, 12.0, 212.0, 52.0],
                [2340.0, 12.0, 2540.0, 52.0],
                [400.0, 200.0, 2160.0, 240.0],
                [1180.0, 1388.0, 1380.0, 1428.0],
            ],
        ),
    ] {
        assert_eq!(places(size), expected.map(rect), "{size:?}");
    }
}

/// A page with a bar laid over it.
struct WithBar {
    pressed: Option<&'static str>,
}

impl Screen for WithBar {
    fn look(&self) -> Look {
        Look { layout: "page", parts: &["bar"], first: "FIRST", ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        for tag in ["FIRST", "SECOND", "TAB"] {
            if ui.pressed(tag) {
                self.pressed = Some(tag);
            }
        }
        ui.name("FIRST", format!("pressed {}", self.pressed.unwrap_or("nothing")));
    }
}

#[test]
fn a_page_can_consist_of_several_layouts() {
    let first = linked(control(6, 0, "FIRST", [100, 100, 80, 20]), [-1, 1, -1, -1]);
    let second = linked(control(6, 1, "SECOND", [100, 200, 80, 20]), [0, -1, -1, -1]);
    let mut files = Memory::with_layout("page", [640, 480], vec![first, second]);
    // Its own numbers begin at 0, too.
    let tab = linked(control(6, 0, "TAB", [10, 5, 80, 20]), [-1, 1, -1, -1]);
    let other = control(6, 1, "OTHER", [10, 55, 80, 20]);
    files.add_layout("bar", [640, 80], vec![tab, other]);
    files.place_layout("bar", [320, 90]);
    let mut interface = Interface::new(files);
    interface.open(WithBar { pressed: None });
    let mut run = |inputs: &[Input]| {
        memory::frame(&mut interface, inputs, 0.0, [640, 480]);
        let nodes = interface.describe();
        let active = nodes.iter().find(|node| node.is_active).map(|node| node.tag.clone());
        (nodes.iter().find(|node| node.tag == "FIRST").map(|node| node.name.clone()), active)
    };
    let key = |key| Input::KeyDown { key, is_repeat: false };
    let (down, enter) = (key(0xD0), key(0x1C));
    assert_eq!(run(&[down, enter]), (Some("pressed SECOND".into()), Some("SECOND".into())));
    // The tab lies at (330, 95) now, and below it in the bar is OTHER.
    let click = [Input::PointerMoved(Vec2::new(335.0, 100.0)), Input::ButtonDown, Input::ButtonUp];
    assert_eq!(run(&click), (Some("pressed TAB".into()), Some("TAB".into())));
    assert_eq!(run(&[down]).1.as_deref(), Some("OTHER"));
}

/// A text that somebody calls out over the page.
struct Bark;

impl Screen for Bark {
    fn look(&self) -> Look {
        Look { layout: "bark", is_passive: true, ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        ui.put([10, ui.display[1] - 60]);
        if ui.seconds > 0.0 {
            ui.close();
        }
    }
}

#[test]
fn a_screen_that_only_shows_something_leaves_the_input_to_the_one_below() {
    let button = with_text(control(6, 0, "FIRST", [100, 400, 80, 20]), "");
    let mut files = Memory::with_layout("page", [640, 480], vec![button]);
    files.add_layout("bar", [640, 80], vec![]);
    files.add_layout("bark", [500, 50], vec![with_text(control(4, 0, "TEXT", [0, 0, 500, 50]), "Hello")]);
    let mut interface = Interface::new(files);
    interface.open(WithBar { pressed: None });
    interface.open(Bark);
    let click = [Input::PointerMoved(Vec2::new(110.0, 410.0)), Input::ButtonDown, Input::ButtonUp];
    memory::frame(&mut interface, &click, 0.0, [640, 480]);
    let said: Vec<(String, Vec2)> = interface.describe().into_iter().map(|node| (node.name, node.place.min)).collect();
    let expected = [("pressed FIRST", Vec2::new(100.0, 400.0)), ("Hello", Vec2::new(10.0, 420.0))];
    assert_eq!(said, expected.map(|(name, place)| (name.to_owned(), place)));
    // It closes itself, not the page that has been opened over it.
    interface.open(WithBar { pressed: None });
    memory::frame(&mut interface, &[], 0.1, [640, 480]);
    assert_eq!(interface.open_layouts().collect::<Vec<&str>>(), ["page", "page"]);
}

/// From the smallest display that counts to the widest one, and two that stand upright or have a size of the original.
const SIZES: [[u32; 2]; 7] =
    [[1280, 720], [1920, 1080], [3840, 2160], [3440, 1440], [5120, 1440], [1024, 768], [1080, 1920]];

/// Whatever the display and whatever size the player chooses, nothing lies beyond the edge.
fn everything_fits(pages: impl IntoIterator<Item = Player>) {
    let mut lost = Vec::new();
    for mut player in pages {
        for (size, percent) in SIZES.into_iter().flat_map(|size| [75, 100, 150].map(|percent| (size, percent))) {
            player.size = size;
            player.view.settings.feedback.interface_size = percent;
            player.wait(0.0);
            // A part of a unit is lost where K2 rounds up.
            let slack = size[1] as f32 / 300.0;
            for node in player.nodes().into_iter().filter(|node| node.role != Role::Row) {
                let (min, max) = (node.place.min, node.place.max);
                let is_inside = min.x >= -slack
                    && min.y >= -slack
                    && max.x <= size[0] as f32 + slack
                    && max.y <= size[1] as f32 + slack;
                // The frame of the small map goes a few units over the edge, and the bar of the Force, in the original too.
                if !is_inside && !["LBL_MAPBORDER", "PB_FORCE1"].contains(&node.tag.as_str()) {
                    lost.push(format!("{} at {size:?}, {percent}%: {} {:?}", player.screen(), node.tag, node.place));
                }
            }
        }
    }
    assert!(lost.is_empty(), "{} are lost:\n{}", lost.len(), lost[..lost.len().min(40)].join("\n"));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_page_of_k1_fits_on_every_display() {
    everything_fits(reach::pages_of_k1().into_iter().chain(play::every_display()));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_page_of_k2_fits_on_every_display() {
    let displays = k2_play::every_display([1280, 720]).into_iter().map(|(_, player)| player);
    everything_fits(reach::pages_of_k2().into_iter().chain(displays));
}

/// K2's pages are stretched to 16:9 and lie in the middle of anything wider.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn a_page_of_k2_keeps_its_shape_on_a_very_wide_display() {
    let wide = |size: [u32; 2]| {
        let place = Player::k2(Options::feedback(), size).find("LB_OPTIONS").expect("the list is there").place;
        (place.max - place.min, place.min.x)
    };
    let ((usual, _), (same, left)) = (wide([2560, 1440]), wide([5120, 1440]));
    assert!((usual - same).length() < 0.02 * usual.length() && left > 1280.0, "{usual:?} {same:?} {left}");
}

/// The last row of the page for feedback, which the original doesn't have.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_player_chooses_the_size_of_the_interface() {
    let mut player = Player::k1(Options::feedback(), [1920, 1080]);
    let width = |player: &Player| player.find("BTN_BACK").expect("the button is there").place;
    let width = |player: &Player| width(player).max.x - width(player).min.x;
    let before = width(&player);
    let last = player.rows("LB_OPTIONS").len() - 1;
    let mut seen = Vec::new();
    for _ in 0..6 {
        player.press_row("LB_OPTIONS", last);
        player.wait(0.0);
        let percent = player.view.settings.feedback.interface_size;
        assert!((width(&player) / before - f32::from(percent) / 100.0).abs() < 0.02, "{percent}%");
        seen.push(percent);
    }
    assert_eq!(seen, [110, 125, 150, 75, 90, 100]);
    // On a display that is just large enough for the original's page nothing gets larger, and nothing smaller than there.
    let mut player = Player::k1(Options::feedback(), [640, 480]);
    player.press_row("LB_OPTIONS", last);
    assert_eq!(player.view.settings.feedback.interface_size, 100);
}
