//! What the screens draw, compared with a painter that does the same on the processor. The software adapter draws it, and a
//! test fails on any message of the debug layer.

#[expect(dead_code, reason = "not every test uses everything")]
mod common;
/// Says pixel by pixel what a list looks like. The tests of the screens use it too.
#[path = "../../ke-ui/tests/ui/painter.rs"]
#[expect(dead_code, reason = "nobody writes files here")]
mod painter;

use std::io::Cursor;

use common::model::{Lamp, Sheet, Source, model, model_with};
use common::{SIZE, Studio, color, tga};
use ke_frame::{
    Blend, DrawItem, DrawList, Filter, ImageId, Quad, Rect, Stage, StageCamera, StageClip, StageHook, StageModel,
    StageView,
};
use ke_math::{Vec2, Vec3};
use ke_movie::{Movie, VideoDecoder, testing};
use painter::{Picture, paint};

/// Numbers without a pattern, the same ones in every run.
struct Random(u32);

impl Random {
    fn below(&mut self, limit: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) % limit
    }

    fn color(&mut self) -> [u8; 4] {
        [0; 4].map(|_: u8| self.below(256) as u8)
    }

    /// A place between `low` and `high`. It is never the middle of a pixel, where nobody could say which side it is on.
    fn place(&mut self, low: i32, high: i32) -> f32 {
        (low + self.below((high - low) as u32) as i32) as f32 + self.below(4) as f32 / 4.0 + 0.125
    }
}

fn noise(size: [u32; 2], random: &mut Random) -> Picture {
    let pixels = (0..size[0] * size[1]).map(|_| random.color()).collect();
    Picture { size, pixels }
}

/// The file of a texture whose first row is the lowest one of the picture.
fn file(picture: &Picture) -> Vec<u8> {
    let [width, height] = picture.size;
    tga(width as u8, height as u8, |x, y| picture.at(x.into(), height - 1 - u32::from(y)))
}

fn corners(min: Vec2, max: Vec2) -> [Vec2; 4] {
    [min, Vec2::new(min.x, max.y), max, Vec2::new(max.x, min.y)]
}

const EVERYWHERE: Rect = Rect::new(Vec2::ZERO, Vec2::new(SIZE as f32, SIZE as f32));

/// Draws a list on the graphics card and paints it, and compares every pixel.
fn check(test: &str, list: &DrawList, pictures: &[Picture]) {
    let names = ["first", "second", "third"];
    let files: Vec<(String, Vec<u8>)> =
        names.iter().zip(pictures).map(|(name, picture)| (format!("{name}.tga"), file(picture))).collect();
    let files: Vec<(&str, Vec<u8>)> = files.iter().map(|(name, file)| (name.as_str(), file.clone())).collect();
    let mut studio = Studio::new(test, &files);
    let drawn = studio.interface(list, &names[..pictures.len()]);
    studio.assert_clean();
    let mut painted = Picture::new([SIZE; 2], [0; 4]);
    paint(&mut painted, list, |id| &pictures[id.0 as usize]);
    for (x, y) in (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (x, y))) {
        let (drawn, painted) = (drawn.texel(x, y), painted.at(x, y));
        let is_close = drawn.iter().zip(&painted[..3]).all(|(a, b)| a.abs_diff(*b) <= 3);
        assert!(is_close, "{drawn:?} is drawn at {x}, {y}, and {painted:?} painted");
    }
}

#[test]
fn a_list_looks_as_the_painter_says() {
    let mut random = Random(7);
    let pictures = [noise([16, 16], &mut random), noise([32, 8], &mut random), noise([4, 4], &mut random)];
    let size = SIZE as i32;
    let quad = |random: &mut Random| {
        let min = Vec2::new(random.place(-20, size), random.place(-20, size));
        let max = min + Vec2::new(random.place(2, 60), random.place(2, 60));
        let image = random.below(4);
        let part = match pictures.get(image as usize) {
            // Whole texels, as letters lie in their picture.
            Some(picture) => {
                let place = |side: u32, random: &mut Random| {
                    let start = random.below(side / 2);
                    [start, start + 1 + random.below(side / 2)].map(|place| place as f32 / side as f32)
                };
                let [across, down] = picture.size.map(|side| place(side, random));
                [Vec2::new(across[0], down[0]), Vec2::new(across[1], down[1])]
            }
            None => [Vec2::ZERO, Vec2::ONE],
        };
        let clip = Vec2::new(random.place(-10, 40), random.place(-10, 40));
        let mut uv = corners(part[0], part[1]);
        uv.rotate_left(random.below(2) as usize * 2);
        Quad {
            corners: corners(min, max),
            uv,
            image: (image < 3).then_some(ImageId(image)),
            filter: [Filter::Linear, Filter::Nearest][random.below(2) as usize],
            color: random.color(),
            blend: [Blend::Alpha, Blend::Add][random.below(2) as usize],
            clip: Rect::new(clip, clip + Vec2::new(random.place(40, 120), random.place(40, 120))),
        }
    };
    let items = (0..40).map(|_| DrawItem::Quad(quad(&mut random))).collect();
    check("a_list", &DrawList { items }, &pictures);
}

#[test]
fn enlarged_letters_have_sharp_edges_and_nothing_of_their_neighbours() {
    let mut random = Random(3);
    let atlas = noise([16, 16], &mut random);
    let letter = |number: u32| {
        let column = Vec2::new((number % 4) as f32, (number / 4) as f32);
        let min = column * 30.0 + Vec2::splat(4.25);
        Quad {
            corners: corners(min, min + Vec2::new(24.5, 26.0)),
            uv: corners(column / 4.0, (column + Vec2::ONE) / 4.0),
            image: Some(ImageId(0)),
            filter: Filter::Sharp,
            color: [255, 200, 90, 230],
            blend: Blend::Alpha,
            clip: EVERYWHERE,
        }
    };
    let items = (0..16).map(|number| DrawItem::Quad(letter(number))).collect();
    check("letters", &DrawList { items }, &[atlas]);
}

/// A screen may have nothing to show, as while the game starts.
#[test]
fn without_anything_to_draw_the_display_is_only_cleared() {
    check("nothing", &DrawList::default(), &[]);
}

/// Mesh shader groups run side by side. What they make has to lie in the order of the list all the same.
#[test]
fn the_last_of_many_lies_on_top() {
    let step = |number: u32| {
        let min = Vec2::splat((number % 100) as f32);
        DrawItem::Quad(Quad {
            corners: corners(min, min + Vec2::splat(28.0)),
            uv: corners(Vec2::ZERO, Vec2::ONE),
            image: None,
            filter: Filter::Linear,
            color: [(number % 251) as u8, (number / 8) as u8, 9, 255],
            blend: Blend::Alpha,
            clip: EVERYWHERE,
        })
    };
    check("order", &DrawList { items: (0..2000).map(step).collect() }, &[]);
}

#[test]
fn a_movie_has_the_colours_of_the_originals_decoder() {
    let mut random = Random(11);
    let mut block = || random.color()[0];
    // As wide as the display and half as high: black remains above and below.
    let columns = SIZE / 8;
    let (rows, shared) = (columns / 2, (columns / 2 * columns / 4) as usize);
    let y: Vec<u8> = (0..columns * rows).map(|_| block()).collect();
    let [cb, cr]: [Vec<u8>; 2] = [(); 2].map(|()| (0..shared).map(|_| block()).collect());
    let mut movie = Movie::new(Cursor::new(testing::still(columns, &y, [&cb, &cr]))).expect("a whole movie");
    let info = movie.info().clone();
    let mut picture = ke_movie::Picture::new(info.width, info.height);
    let before = picture.clone();
    let frame = movie.read(0).expect("a whole frame");
    VideoDecoder::new(&info).decode(frame.video(), &before, &mut picture).expect("a whole picture");

    let mut studio = Studio::new("movie", &[]);
    let drawn = studio.draw(|renderer, frame, output| renderer.draw_movie(frame, &picture, output));
    studio.assert_clean();
    let colors = picture.to_rgba();
    let top = SIZE / 4;
    for (x, y) in (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (x, y))) {
        let expected = match y.checked_sub(top).filter(|row| *row < info.height) {
            Some(row) => &colors[((row * SIZE + x) * 4) as usize..][..4],
            None => &[0, 0, 0, 255],
        };
        assert_eq!(drawn.texel(x, y), expected, "at {x}, {y}");
    }
}

#[test]
fn a_stage_lies_between_the_quads_around_it_in_the_light_of_its_own_models() {
    let plain = |min: Vec2, max: Vec2, color: [u8; 4]| {
        DrawItem::Quad(Quad {
            corners: corners(min, max),
            uv: corners(Vec2::ZERO, Vec2::ONE),
            image: None,
            filter: Filter::Linear,
            color,
            blend: Blend::Alpha,
            clip: EVERYWHERE,
        })
    };
    // The camera is at the light, which looks down, and the black light is the hook.
    let light = Lamp {
        texture: "white",
        position: Vec3::new(0.0, 0.0, 3.0),
        color: Vec3::new(1.0, 0.5, 0.0),
        radius: 0.0,
        size: 0.0,
        along: 0.0,
    };
    let hook = Lamp { position: Vec3::new(0.5, 0.0, 0.0), color: Vec3::ZERO, ..light };
    let [stage, stage_mdx] = model_with(&[], &[], &[light, hook]);
    let [thing, thing_mdx] = model(&[Sheet::floor("white", Vec3::ZERO)]);
    let mut studio = Studio::new(
        "a_stage",
        &[
            ("stage.mdl", stage),
            ("stage.mdx", stage_mdx),
            ("thing.mdl", thing),
            ("thing.mdx", thing_mdx),
            ("white.tga", tga(1, 1, |_, _| [255; 4])),
        ],
    );
    let stands_on = Some(StageHook { model: 0, node: "node2".into() });
    let stage = Stage {
        models: vec![
            StageModel { model: "stage".into(), ..StageModel::default() },
            StageModel { model: "thing".into(), stands_on, ..StageModel::default() },
        ],
        camera: StageCamera { model: 0, node: "node1".into(), field_of_view: 90.0, raise: None },
    };
    let view = StageView {
        place: Rect::new(Vec2::new(20.0, 30.0), Vec2::new(84.0, 94.0)),
        clip: Rect::new(Vec2::ZERO, Vec2::new(60.0, 128.0)),
        stage,
    };
    let items = vec![
        plain(Vec2::ZERO, EVERYWHERE.max, [255, 0, 0, 255]),
        DrawItem::Stage(Box::new(view)),
        plain(Vec2::new(50.0, 60.0), Vec2::new(54.0, 64.0), [0, 0, 255, 255]),
    ];
    let picture = studio.interface(&DrawList { items }, &[]);
    studio.assert_clean();
    // The middle of the stage is at 52, 62, and a metre is 64 / 6 pixels. The thing is half a metre to the right of it.
    assert_eq!(color(&picture, 45, 62), [255, 0, 0], "the ground shows beside the thing");
    assert_eq!(color(&picture, 52, 62), [0, 0, 255], "what comes after lies on top");
    assert_eq!(color(&picture, 61, 62), [255, 0, 0], "the rest is cut off");
    let [red, green, blue] = color(&picture, 48, 62);
    assert!((40..250).contains(&red), "the light of the stage falls on it: {red}");
    assert!(green.abs_diff(red / 2) <= 1 && blue == 0, "in its colour: {green}, {blue}");
}

#[test]
fn particles_on_a_stage_go_on_with_its_clips() {
    // One every tenth of a second that stays where it is.
    const NUMBERS: &[(u32, &[f32])] = &[
        (88, &[10.0]),
        (120, &[60.0]),
        (144, &[0.5]),
        (148, &[0.5]),
        (84, &[1.0]),
        (80, &[1.0]),
        (392, WHITE),
        (380, WHITE),
    ];
    const WHITE: &[f32] = &[1.0, 1.0, 1.0];
    let light =
        Lamp { texture: "", position: Vec3::new(0.0, 0.0, 3.0), color: Vec3::ONE, radius: 0.0, size: 0.0, along: 0.0 };
    let smoke = Source {
        texture: "",
        update: "Fountain",
        shape: "Normal",
        blend: "Lighten",
        chunk: "",
        position: Vec3::ZERO,
        numbers: NUMBERS,
    };
    let [mdl, mdx] = model_with(&[], &[smoke], &[light]);
    let mut studio = Studio::new("smoke", &[("stage.mdl", mdl), ("stage.mdx", mdx)]);
    let mut middle = |seconds: f32| {
        let clip = StageClip { name: "any".into(), seconds, ..StageClip::default() };
        let stage = Stage {
            models: vec![StageModel { model: "stage".into(), clips: vec![clip], ..StageModel::default() }],
            camera: StageCamera { model: 0, node: "node2".into(), field_of_view: 90.0, raise: None },
        };
        let view = StageView { place: EVERYWHERE, clip: EVERYWHERE, stage };
        let picture = studio.interface(&DrawList { items: vec![DrawItem::Stage(Box::new(view))] }, &[]);
        studio.assert_clean();
        color(&picture, SIZE / 2, SIZE / 2)
    };
    assert_eq!(middle(0.0), [0; 3], "nothing has been born yet");
    assert_eq!(middle(0.05), [0; 3], "the first one comes after a tenth of a second");
    assert_eq!(middle(0.15), [255; 3], "it shines where nothing else stands");
    assert_eq!(middle(0.0), [255; 3], "another clip begins, and the smoke stays");
}
