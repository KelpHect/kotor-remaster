use ke_formats::Game;

use crate::canvas::{Canvas, Turn};
use crate::color::{self, Color};
use crate::face::{Face, FaceKind, FaceState, Frame};
use crate::source::Library;
use crate::text::{Across, Alignment, Down, Text};
use crate::{Border, Both, Extent, FillStyle, Image, Pulse};

/// A row of a list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// The text.
    pub text: String,
    /// Its color, when it isn't the layout's. A button that is lit has another one.
    pub color: Option<Color>,
    /// How tall the row is, when its look doesn't say so.
    pub height: RowHeight,
    /// Whether it is on, in a list of things that can be.
    pub on: bool,
    /// What it looks like.
    pub look: RowLook,
}

/// How tall a [`Row`] is. All rows of a list become as tall as the tallest, and a little more to fill the box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowHeight {
    /// As in the layout.
    #[default]
    Layout,
    /// As tall as its text.
    Text,
    /// This tall.
    Fixed(i32),
}

/// What a [`Row`] looks like.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum RowLook {
    /// As in the layout.
    #[default]
    Layout,
    /// With a frame in the colors of the interface, which pulses when the row is lit (K1 0x006cc680, 0x006dd910).
    Framed,
    /// The same for something that the player hasn't seen yet (K1 0x00644790).
    New,
    /// The same for the row that is chosen, so that it can be told from the others while another control is lit (K2
    /// 0x008fe150).
    Marked,
    /// Something to say in a conversation. When it is lit, only its text changes (K1 0x006a6fc0, 0x006a6fe0).
    Reply,
    /// A check box of the options.
    Check,
    /// An option among those that has more than two states: the same without the ring.
    Choice,
    /// An action, and the key for it in a box of its own (K1 0x006ec250).
    Key {
        /// The name of the key.
        key: String,
        /// The color of both frames.
        color: Color,
        /// Whether the box waits for a new key.
        is_waiting: bool,
    },
    /// A thing with its picture in a hexagon, or in a frame in K2 (K1 0x006b5270, 0x006b6710, K2 0x008b0c30, 0x008b1250).
    Item {
        /// The name of the picture.
        icon: String,
        /// How many there are. The number is shown from two on.
        count: u32,
        /// What is special about it.
        state: ItemState,
    },
    /// A skill with its picture in the same (K1 0x006ab8e0, K2 0x008a58e0). The value is the name of the picture.
    Skill(String),
    /// Up to three abilities that build on each other, with arrows between them (K1 0x006cce30, K2 0x00899cb0). The row itself
    /// has no text. [`Ui::column`](crate::Ui::column) says which of them is chosen.
    Chain(Vec<Ability>),
}

/// What is special about a thing in a list (K1 0x006b5060, 0x006b6710).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemState {
    /// Nothing.
    #[default]
    Usual,
    /// The character can't use it.
    Refused,
    /// The player hasn't seen it yet.
    New,
    /// K2: there is nothing to be done with it here (0x008ce930, 0x008d3900).
    Unfit,
}

/// A feat or power in a [`RowLook::Chain`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ability {
    /// What it is called, for players who can't see its picture.
    pub name: String,
    /// The name of its picture.
    pub icon: String,
    /// What the character has to do with it.
    pub state: AbilityState,
}

/// How far a character is with an ability (K1 0x006ccfd0, K2 0x0089a160).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AbilityState {
    /// Only shown, not to be chosen.
    #[default]
    Plain,
    /// It can be chosen now.
    Available,
    /// The character had it before.
    Known,
    /// The player has just chosen it.
    Chosen,
    /// It can't be chosen yet.
    OutOfReach,
}

/// The parts of a row that are worked out once.
#[derive(Clone, Debug, Default)]
pub(crate) struct RowState {
    text: Text,
    /// The text in the second box, or the number of things.
    second: Text,
    icons: Vec<Option<Image>>,
    /// How tall a row with icons is.
    side: i32,
    /// The hexagon around an icon, or what lies under those of a chain.
    ground: Option<Image>,
    arrow: Option<Image>,
    /// The frame of an ability.
    frame: Border,
}

/// The width of the box for a key, and how much of the row it takes with the gap before it.
const KEY_WIDTH: i32 = 195;
const KEY_ROOM: i32 = 197;

/// How tall the rows with pictures are. The hexagon of an icon is as wide.
const ITEM: Both<i32> = Both(56, 36);
const SKILL: Both<i32> = Both(42, 42);
const CHAIN: Both<i32> = Both(40, 44);

/// How much higher a chain is in K2 than what lies under each of its icons.
const GAP: i32 = 4;

/// The pictures around the icon of a thing: for a single one, for up to 99 and for more.
const HEXAGONS: [Both<&str>; 3] =
    [Both("lbl_hex_3", "uibit_eqp_itm1"), Both("lbl_hex_6", "uibit_eqp_itm2"), Both("lbl_hex_7", "uibit_eqp_itm3")];

const ARROW: i32 = 32;

/// How much is left of the picture of an ability that the character doesn't have.
const DIM: f32 = 0.25;

impl Row {
    /// A row with a text.
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }

    /// A row that is as tall as its text.
    pub fn fitting(text: impl Into<String>) -> Self {
        Self { height: RowHeight::Text, ..Self::new(text) }
    }

    /// In a look.
    pub fn looking(self, look: RowLook) -> Self {
        Self { look, ..self }
    }

    pub(crate) fn state(&self, face: &Face, library: &mut Library) -> RowState {
        let with = |content: &str| {
            let mut text = face.text.clone();
            text.set(content);
            text
        };
        let game = library.game;
        let mut state = RowState { text: with(&self.text), ..RowState::default() };
        match &self.look {
            RowLook::Layout
            | RowLook::Framed
            | RowLook::New
            | RowLook::Marked
            | RowLook::Reply
            | RowLook::Check
            | RowLook::Choice => {}
            RowLook::Key { key, .. } => state.second = with(key),
            RowLook::Item { icon, count, .. } => {
                state.icons = vec![library.image(icon)];
                let size = match count {
                    0..2 => 0,
                    2..100 => 1,
                    _ => 2,
                };
                (state.side, state.ground) = (ITEM.of(game), library.image(HEXAGONS[size].of(game)));
                if size > 0 {
                    let across = if size == 2 && game == Game::K2 { Across::Right } else { Across::Center };
                    let alignment = Alignment { across, down: Down::Bottom };
                    // In K2 it has the color of the name (0x008b3c00, 0x008d0780).
                    let color = Both(color::PLAIN.0, face.text.color.1);
                    state.second = Text::new(library.font("fnt_d16x16"), color, alignment, false);
                    state.second.set(&count.to_string());
                }
            }
            RowLook::Skill(icon) => {
                state.icons = vec![library.image(icon)];
                (state.side, state.ground) = (SKILL.of(game), library.image(HEXAGONS[0].of(game)));
            }
            RowLook::Chain(abilities) => {
                state.icons = abilities.iter().map(|ability| library.image(&ability.icon)).collect();
                (state.side, state.ground) =
                    (CHAIN.of(game), library.image(Both("lbl_indent", "uibit_abi_back").of(game)));
                state.arrow = library.image(Both("lbl_skarr", "uibit_abi_arrow").of(game));
                if game == Game::K1 {
                    (state.frame.corner, state.frame.edge) = (library.image("border2d"), library.image("border1d"));
                }
            }
        }
        state
    }

    pub(crate) fn height(&self, state: &mut RowState, face: &Face, place: Extent) -> i32 {
        match (&self.look, self.height) {
            (RowLook::Item { .. } | RowLook::Skill(_) | RowLook::Chain(_), _) => state.side,
            (_, RowHeight::Layout) => place.height,
            (_, RowHeight::Fixed(height)) => height,
            // K1 0x006ed610.
            (RowLook::Key { .. }, RowHeight::Text) => {
                let place = Extent { width: place.width - KEY_ROOM, ..place };
                2 * (face.plain.dimension.max(face.lit.dimension) + state.text.height(face.plain.inner(place).width))
            }
            (_, RowHeight::Text) => face.height_of(&mut state.text, place),
        }
    }

    /// The abilities in it, and where each of them is when the row lies at `place`.
    pub(crate) fn abilities(&self, place: Extent) -> impl Iterator<Item = (&Ability, Extent)> {
        let abilities = if let RowLook::Chain(abilities) = &self.look { &abilities[..] } else { &[] };
        let side = place.height;
        let free = place.width - side;
        let places = [0, free / 2, free].map(|way| Extent { left: place.left + way, width: side, ..place });
        abilities.iter().zip(places)
    }

    /// Draws it.
    pub(crate) fn draw(
        &self,
        state: &mut RowState,
        face: &Face,
        light: RowLight,
        canvas: &mut Canvas,
        place: Extent,
        pulse: &Pulse,
    ) {
        let lit = light.chosen.is_some();
        let color = self.color.filter(|_| !lit || face.kind != FaceKind::Button);
        let look = FaceState { lit, on: self.on, color, alpha: 1.0, ..FaceState::default() };
        match &self.look {
            RowLook::Layout => face.draw(&mut state.text, &look, canvas, place, pulse),
            RowLook::Framed | RowLook::New | RowLook::Marked => {
                let frame = match self.look {
                    RowLook::New => NEW,
                    RowLook::Marked => MARKED,
                    _ => USUAL,
                };
                face.draw(&mut state.text, &FaceState { frame: Some(frame), ..look }, canvas, place, pulse);
            }
            RowLook::Reply => {
                let color = if lit { Some(color::LIT) } else { self.color };
                face.draw(&mut state.text, &FaceState { color, ..look }, canvas, place, pulse);
            }
            RowLook::Check | RowLook::Choice => {
                let fill = (self.look == RowLook::Choice).then_some(None);
                let face = Face { kind: FaceKind::Check, ..face.clone() };
                face.draw(&mut state.text, &FaceState { fill, ..look }, canvas, place, pulse);
            }
            RowLook::Key { color, is_waiting, .. } => {
                let mut face = Face { plain: Border { color: *color, ..face.plain.clone() }, ..face.clone() };
                let name_place = Extent { width: place.width - KEY_ROOM, ..place };
                face.draw(&mut state.text, &look, canvas, name_place, pulse);
                if *is_waiting {
                    face.plain.color = color::LIT;
                    (face.plain.frame_pulses, face.plain.fill_pulses) = (true, true);
                }
                let left = place.left + name_place.width + KEY_ROOM - KEY_WIDTH;
                let key_place = Extent { left, width: KEY_WIDTH, ..place };
                face.draw(&mut state.second, &FaceState { lit: false, ..look }, canvas, key_place, pulse);
            }
            RowLook::Item { state: item, .. } => {
                let frame = match item {
                    // The lists of K2 have frames of different colors (0x008b38e0).
                    ItemState::Usual => Frame { plain: Both(USUAL.plain.0, face.plain.color.1), ..USUAL },
                    ItemState::Refused => REFUSED,
                    ItemState::New => NEW,
                    ItemState::Unfit => UNFIT,
                };
                let color = if *item == ItemState::Unfit && !lit { Some(color::DISABLED) } else { look.color };
                let icon = IconLook { side: state.side, style: FillStyle::Stretched, frame };
                // K1 0x006b7680.
                let strength = if light.is_usable { frame.strength } else { 0.0 };
                // It is a button in every list, whatever the layout says (K1 0x006b7ee0).
                let face = Face { kind: FaceKind::Button, ..face.clone() };
                icon.draw(
                    state,
                    &face,
                    &FaceState { frame: Some(Frame { strength, ..frame }), color, ..look },
                    canvas,
                    place,
                    pulse,
                );
            }
            RowLook::Skill(_) => {
                let (side, style) =
                    Both((state.side, FillStyle::Centered), (33, FillStyle::Stretched)).of(canvas.game());
                let icon = IconLook { side, style, frame: USUAL };
                icon.draw(state, face, &FaceState { frame: Some(USUAL), ..look }, canvas, place, pulse);
            }
            RowLook::Chain(_) => self.draw_chain(state, light.chosen, canvas, place, pulse),
        }
    }

    /// K1 0x006ccc40.
    fn draw_chain(&self, state: &RowState, chosen: Option<usize>, canvas: &mut Canvas, place: Extent, pulse: &Pulse) {
        let game = canvas.game();
        for (number, (ability, place)) in self.abilities(place).enumerate() {
            let is_chosen = chosen == Some(number);
            let look = ability.state.look(game, is_chosen);
            let (place, inside) = match game {
                Game::K1 => (place, state.frame.inner(place)),
                Game::K2 => {
                    let side = place.height - GAP;
                    let place = Extent::new(place.left, place.top + GAP / 2, side, side);
                    // The icon has four fifths of it.
                    let icon = side * 4 / 5;
                    let way = (side - icon) / 2;
                    (place, Extent::new(place.left + way, place.top + way, icon, icon))
                }
            };
            let ground = Border { fill: state.ground, ..Border::picture(FillStyle::Stretched) };
            let ground = Border { color: look.ground.0, fill_pulses: is_chosen && game == Game::K2, ..ground };
            ground.draw(canvas, place, look.ground.1, pulse);
            let icon = Border { fill: state.icons[number], ..Border::picture(FillStyle::Centered) };
            icon.draw(canvas, inside, look.icon, pulse);
            let frame = Border { color: look.frame.0, frame_pulses: is_chosen, ..state.frame.clone() };
            frame.draw(canvas, place, look.frame.1, pulse);
        }
        let Some(arrow) = &state.arrow else { return };
        let (width, height) = (place.width, place.height);
        let lefts = [(height + width) / 4, (3 * width - height) / 4];
        for ((ability, _), left) in self.abilities(place).skip(1).zip(lefts) {
            if ability.state != AbilityState::OutOfReach {
                let left = place.left + left - ARROW / 2;
                let place = Extent::new(left, place.top + (height - ARROW) / 2, ARROW, ARROW);
                canvas.image(arrow, place, Turn::default(), color::WHITE, 1.0);
            }
        }
    }
}

/// How an ability is shown.
struct AbilityLook {
    /// How strong its icon is.
    icon: f32,
    /// The color and the strength of what lies under the icon.
    ground: (Color, f32),
    /// The same for the frame around it, which only K1 has.
    frame: (Color, f32),
}

impl AbilityState {
    /// K1 0x006ccfd0, K2 0x0089a160.
    fn look(self, game: Game, is_chosen: bool) -> AbilityLook {
        let ground = match (game, self) {
            (Game::K1, Self::OutOfReach) => (color::WHITE, DIM),
            (Game::K1, _) => (color::WHITE, 1.0),
            (Game::K2, Self::OutOfReach) => (color::REFUSED, 1.0),
            (Game::K2, Self::Known) => (color::PLAIN, 1.0),
            (Game::K2, Self::Chosen) => (color::LIT, 1.0),
            (Game::K2, Self::Plain) if is_chosen => (color::LIT, 1.0),
            (Game::K2, Self::Plain | Self::Available) => (color::FRAME, 1.0),
        };
        let frame = match self {
            Self::Known if !is_chosen => (color::OWNED, 0.5),
            Self::Known | Self::Chosen => (color::OWNED, 1.0),
            _ if !is_chosen => (color::LIT, 0.0),
            Self::OutOfReach => (color::REFUSED, 1.0),
            Self::Plain | Self::Available => (color::LIT, 1.0),
        };
        AbilityLook { icon: if matches!(self, Self::Available | Self::OutOfReach) { DIM } else { 1.0 }, ground, frame }
    }
}

/// What the list does with a row at the moment.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RowLight {
    /// The number of the ability that is lit, if the row is. In rows without abilities it means nothing.
    pub chosen: Option<usize>,
    /// Whether the list can be used now. Things in one that can't have no frame around their names.
    pub is_usable: bool,
}

/// The frame of a row that has nothing special about it, of something the character can't use, and of something new.
const USUAL: Frame = Frame { plain: Both(color::PLAIN.0, color::FRAME.1), strength: 1.0, lit: color::LIT };
const REFUSED: Frame = Frame { plain: color::REFUSED, strength: 1.0, lit: color::REFUSED };
const NEW: Frame = Frame { plain: color::CHANGED, strength: 0.5, lit: color::CHANGED };
const UNFIT: Frame = Frame { plain: color::DISABLED, strength: 1.0, lit: color::LIT };
const MARKED: Frame = Frame { plain: color::CHANGED, strength: 1.0, lit: color::LIT };

/// How a row looks that has an icon in a hexagon at its left end.
struct IconLook {
    /// How large the icon is.
    side: i32,
    /// How it lies in its place.
    style: FillStyle,
    /// The colors of the hexagon.
    frame: Frame,
}

impl IconLook {
    /// K1 0x006b4d40, 0x006ab9f0, K2 0x008b0ec0, 0x008a5ad0.
    fn draw(
        &self,
        state: &mut RowState,
        face: &Face,
        look: &FaceState,
        canvas: &mut Canvas,
        place: Extent,
        pulse: &Pulse,
    ) {
        let side = state.side;
        let (color, alpha) = if look.lit { (self.frame.lit, 1.0) } else { (self.frame.plain, self.frame.strength) };
        let square = Extent { width: side, height: side, ..place };
        let ground = Border { fill: state.ground, color, fill_pulses: look.lit, ..Border::picture(FillStyle::Tiled) };
        ground.draw(canvas, square, alpha, pulse);
        let icon = Border { fill: state.icons[0], ..Border::picture(self.style) };
        let way = (side - self.side) / 2;
        icon.draw(canvas, Extent::new(place.left + way, place.top + way, self.side, self.side), 1.0, pulse);
        // However tall the list makes the row (K1 0x006b5270, 0x006ab8e0, K2 0x008b0c30).
        let text_place = Extent { left: place.left + side, width: place.width - side, ..square };
        face.draw(&mut state.text, look, canvas, text_place, pulse);
        // The number of things lies in a box that is part of the hexagon's picture. In K2 it is a unit larger.
        let (width, more) = Both((42, 0), (55, 1)).of(canvas.game());
        let width = if state.second.len() <= 2 { 21 } else { width };
        let count_place = Extent::new(place.left + side - width, place.top + side - 19, width + more, 19 + more);
        let color = state.second.color;
        state.second.draw(canvas, count_place, color, 1.0, pulse);
    }
}
