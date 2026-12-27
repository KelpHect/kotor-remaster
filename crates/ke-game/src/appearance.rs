//! What creatures, doors and placeables look like: their models, the textures on them, and what hangs on them.

use ke_formats::{Game, ResRef, TwoDa};
use ke_frame::{Attachment, FigureView};
use ke_reflect::Reflect;
use ke_rules::{Alignment, FeatId};

use crate::animation::Stance;
use crate::content::Content;
use crate::object::{Creature, Door, Object, Placeable};

/// The head of a creature, when it isn't the usual one of its appearance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Face {
    /// The row in `heads.2da` of the head that a script gave it.
    pub head: Option<u8>,
    /// Whether it has the second head of its appearance.
    pub is_second: bool,
}

/// What decides how somebody looks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Guise {
    /// The row in `appearance.2da`.
    pub appearance: i32,
    /// Its head.
    pub face: Face,
    /// The dark side shows in the face.
    pub alignment: Alignment,
    /// The clothes or the armor that it wears.
    pub clothes: Option<Clothes>,
    /// The model of what it wears before its face.
    pub mask: Option<ResRef>,
}

/// A body that somebody wears in the place of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clothes {
    /// Which of the bodies of its appearance, from 1.
    pub body: u8,
    /// Which of the textures of that body, from 1.
    pub texture: u8,
}

/// What the tables say about looks, by row.
#[derive(Clone, Debug, Default)]
pub(crate) struct Looks {
    creatures: Vec<Look>,
    heads: Vec<Head>,
    doors: Vec<Option<ResRef>>,
    placeables: Vec<Option<ResRef>>,
    mines: Vec<Option<ResRef>>,
}

/// A row of `appearance.2da`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Look {
    pub kind: Kind,
    /// The model of a creature in one piece, and the texture that takes the place of its own.
    model: Option<ResRef>,
    texture: Option<ResRef>,
    /// The bodies of a creature with a separate head, by what it wears. The first is that without clothes.
    bodies: Vec<Dress>,
    /// The rows of `heads.2da`: the usual head, and one for those who shouldn't look like somebody else.
    heads: [Option<i32>; 2],
    /// What it reflects, when that isn't the area around it.
    pub environment: Option<ResRef>,
    /// How many metres one round of its clip for walking covers, and one for running.
    pub strides: [f32; 2],
    /// How far its head turns to each side and up and down after somebody, in radians, if it does that.
    pub arcs: Option<[f32; 2]>,
    /// Whether it doesn't show that it is wounded.
    pub hides_wounds: bool,
    /// Whether it leans with the slope that it stands on.
    pub leans: bool,
    /// What is seen of it when it dies: a row of `visualeffects.2da`, and the node of its model where.
    pub death: Option<(u16, ResRef)>,
    /// How near the free camera comes to it, and how much higher than its head the camera takes it to be, in metres.
    pub camera: [f32; 2],
    /// How its feet sound: a row of `footstepsounds.2da`.
    pub feet: u16,
    /// The sound of its wheels, if it has them, and how much higher it gets when it is fast.
    pub wheels: Option<(ResRef, f32)>,
    /// How its body sounds: a row of `appearancesndset.2da`.
    pub sounds: Option<i32>,
    /// K2: the places for equipment where nothing can be changed, as bits (0x008ab3f0).
    pub locked_places: i32,
    /// The row of `videoeffects.2da` through which the player sees when he looks around with the eyes of this creature.
    pub free_look: Option<u8>,
}

/// A body of a creature with a separate head. The names of textures go on with a number of two digits.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Dress {
    model: Option<ResRef>,
    texture: Option<ResRef>,
    /// The texture for those who have fallen to the dark side.
    dark: Option<ResRef>,
}

/// A row of `heads.2da`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Head {
    model: Option<ResRef>,
    /// The texture that takes the place of the model's own. Only K2.
    texture: Option<ResRef>,
    /// The textures for those on the dark side, the darkest first.
    dark: [Option<ResRef>; 4],
}

/// How the model of a creature is made (K1 0x00696d40, K2 0x0085c150).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    /// In one piece, without hooks for weapons.
    #[default]
    Simple,
    /// In one piece, and it can hold weapons.
    Armed,
    /// In one piece, holds weapons and moves like a person.
    Person,
    /// A body for each kind of clothes and a separate head. It moves like a person.
    PersonWithHead,
}

impl Kind {
    /// The kind by `modeltype`. The original looks for letters in it, in this order.
    fn of(name: &str) -> Self {
        let kinds = [('S', Self::Simple), ('B', Self::PersonWithHead), ('L', Self::Armed), ('F', Self::Person)];
        kinds.into_iter().find(|(letter, _)| name.contains(*letter)).map(|(_, kind)| kind).unwrap_or_default()
    }

    /// Whether it has the clips of a person. All others have those of a creature (K1 0x00698b10).
    pub fn is_person(self) -> bool {
        matches!(self, Self::Person | Self::PersonWithHead)
    }
}

impl Look {
    /// The row in `heads.2da` of the usual head or of the second one.
    pub fn head(&self, is_second: bool) -> Option<i32> {
        self.heads[usize::from(is_second)]
    }
}

impl Looks {
    /// Reads the tables that `find` gives by their names. One that is missing has no rows.
    pub fn read<'a>(find: impl Fn(&str) -> Option<&'a TwoDa>) -> Self {
        let models = |table: &str, column: &str| {
            let Some(table) = find(table) else { return Vec::new() };
            let column = table.column(column);
            (0..table.rows()).map(|row| table.text(row, column).and_then(ResRef::new)).collect()
        };
        Self {
            creatures: find("appearance")
                .map(|table| Self::creatures(table, find("footstepsounds")))
                .unwrap_or_default(),
            heads: find("heads").map(Self::heads).unwrap_or_default(),
            doors: models("genericdoors", "modelname"),
            placeables: models("placeables", "modelname"),
            mines: models("traps", "model"),
        }
    }

    fn creatures(table: &TwoDa, footsteps: Option<&TwoDa>) -> Vec<Look> {
        let wheels = |feet: usize| {
            let footsteps = footsteps?;
            let name = ResRef::new(footsteps.text(feet, footsteps.column("rolling"))?)?;
            Some((name, footsteps.float(feet, footsteps.column("pitchoffset")).unwrap_or(0.0)))
        };
        let [feet, sounds, leans, death, death_node] =
            ["footsteptype", "soundapptype", "groundtilt", "deathvfx", "deathvfxnode"]
                .map(|column| table.column(column));
        let camera = ["cameraspace", "cameraheightoffset"].map(|column| table.column(column));
        let kind = table.column("modeltype");
        let model = table.column("race");
        let texture = table.column("racetex");
        // K2 has more bodies than K1.
        let bodies: Vec<_> = ('a'..='n')
            .map(|letter| {
                let columns = [format!("model{letter}"), format!("tex{letter}"), format!("tex{letter}evil")];
                columns.map(|column| table.column(&column))
            })
            .collect();
        let heads = ["normalhead", "backuphead"].map(|column| table.column(column));
        let environment = table.column("envmap");
        let strides = ["driveanimwalk", "driveanimrun"].map(|name| table.column(name));
        // K2 has a column each for the two machines it was made for.
        let run_in_k2 = table.column("driveanimrun_pc");
        let follows = table.column("headtrack");
        let arcs = ["head_arc_h", "head_arc_v"].map(|column| table.column(column));
        let hides_wounds = table.column("disableinjuredanim");
        let locked_places = table.column("equipslotslocked");
        let free_look = table.column("freelookeffect");
        let look = |row: usize| {
            let name = |column| table.text(row, column).and_then(ResRef::new);
            let [walk, run] = strides.map(|column| table.float(row, column));
            Look {
                kind: Kind::of(table.text(row, kind).unwrap_or_default()),
                model: name(model),
                texture: name(texture),
                bodies: bodies
                    .iter()
                    .map(|columns| {
                        let [model, texture, dark] = columns.map(name);
                        Dress { model, texture, dark }
                    })
                    .collect(),
                heads: heads.map(|column| table.int(row, column)),
                environment: name(environment).filter(|name| !name.as_str().eq_ignore_ascii_case("default")),
                strides: [walk.unwrap_or(0.0), run.or_else(|| table.float(row, run_in_k2)).unwrap_or(0.0)],
                // K1 0x0060e250, 0x0060e2a0.
                arcs: table.int(row, follows).filter(|flag| *flag != 0).map(|_| {
                    let [sideways, upwards] = arcs.map(|column| table.float(row, column));
                    [sideways.unwrap_or(40.0).to_radians(), upwards.unwrap_or(30.0).to_radians()]
                }),
                leans: table.int(row, leans).is_some_and(|value| value != 0),
                death: table.int(row, death).and_then(|effect| {
                    Some((u16::try_from(effect).ok()?, ResRef::new(table.text(row, death_node).unwrap_or("impact"))?))
                }),
                camera: camera.map(|column| table.float(row, column).unwrap_or(0.0)),
                feet: table.int(row, feet).and_then(|feet| u16::try_from(feet).ok()).unwrap_or(0),
                wheels: table.int(row, feet).and_then(|feet| wheels(usize::try_from(feet).ok()?)),
                sounds: table.int(row, sounds),
                hides_wounds: table.int(row, hides_wounds).is_some_and(|value| value != 0),
                locked_places: table.int(row, locked_places).unwrap_or(0),
                free_look: table.int(row, free_look).and_then(|effect| u8::try_from(effect).ok()),
            }
        };
        (0..table.rows()).map(look).collect()
    }

    fn heads(table: &TwoDa) -> Vec<Head> {
        let [model, texture] = ["head", "alttexture"].map(|column| table.column(column));
        let dark = ["headtexvvve", "headtexvve", "headtexve", "headtexe"].map(|column| table.column(column));
        let head = |row: usize| {
            let name = |column| table.text(row, column).and_then(ResRef::new);
            Head { model: name(model), texture: name(texture), dark: dark.map(name) }
        };
        (0..table.rows()).map(head).collect()
    }

    /// The look of an appearance.
    pub fn creature(&self, row: i32) -> Option<&Look> {
        self.creatures.get(usize::try_from(row).ok()?)
    }

    fn head(&self, row: i32) -> Option<&Head> {
        self.heads.get(usize::try_from(row).ok()?)
    }

    fn door(&self, row: i32) -> Option<ResRef> {
        *self.doors.get(usize::try_from(row).ok()?)?
    }

    fn placeable(&self, row: i32) -> Option<ResRef> {
        *self.placeables.get(usize::try_from(row).ok()?)?
    }

    /// Every model that a table names, with clips for the simulation to know.
    pub fn models(&self) -> impl Iterator<Item = ResRef> {
        let creatures = self.creatures.iter().flat_map(|look| match look.kind {
            Kind::PersonWithHead => look.bodies.iter().map(|body| body.model).collect(),
            _ => vec![look.model],
        });
        let others = [&self.doors, &self.placeables, &self.mines].into_iter().flatten().copied();
        creatures.chain(others).flatten()
    }
}

impl Clothes {
    /// What a creature wears. Something that isn't a body of its own, such as the plating of a droid, leaves it in the first.
    fn of(creature: &Creature, content: &Content) -> Option<Self> {
        let look = creature.goods.clothes.as_ref()?;
        let base = content.rules().and_then(|rules| rules.base_item(look.base)).filter(|base| base.is_body);
        Some(base.map_or(Self { body: 1, texture: 1 }, |base| Self { body: base.body, texture: look.texture }))
    }

    /// The place of the body among those of the appearance. K1 has ten of them and K2 fourteen (K1 0x00697610, K2 0x0085e320).
    fn place(self, game: Game) -> usize {
        let most = if game == Game::K1 { 10 } else { 14 };
        usize::from(self.body.clamp(1, most)) - 1
    }
}

impl Guise {
    /// How a creature looks as it is now.
    pub(crate) fn of(object: &Object, content: &Content) -> Option<Self> {
        let creature = object.creature()?;
        let clothes = Clothes::of(creature, content);
        let mask = creature.goods.mask.as_ref();
        let mask = mask.and_then(|look| content.rules()?.base_item(look.base)?.model(look.model, creature.is_female()));
        Some(Self {
            appearance: disguise(object, creature, clothes, content.game()).unwrap_or(creature.appearance),
            face: creature.face,
            alignment: creature.sheet.alignment,
            clothes,
            mask,
        })
    }
}

/// The Handmaiden has other bodies for her robes, and another one again when she has fallen to the dark side
/// (K2 0x0085d430).
fn disguise(object: &Object, creature: &Creature, clothes: Option<Clothes>, game: Game) -> Option<i32> {
    let is_she = game == Game::K2 && object.tag().as_bytes().eq_ignore_ascii_case(b"handmaiden");
    Some(match clothes.filter(|_| is_she)?.body {
        2 if creature.sheet.alignment.value() <= 40 => 669,
        2 => 454,
        _ => 638,
    })
}

/// What somebody looks like, apart from what it holds in its hands (K1 0x00698b10, K2 0x0085c490).
pub fn figure(content: &Content, guise: &Guise) -> Option<FigureView> {
    let look = content.looks().creature(guise.appearance)?;
    let is_there = |texture: &ResRef| content.has_texture(*texture);
    if look.kind != Kind::PersonWithHead {
        let texture = look.texture.filter(is_there);
        return Some(FigureView { model: look.model?, texture, attachments: Vec::new() });
    }
    let place = guise.clothes.map_or(0, |clothes| clothes.place(content.game()));
    let body = look.bodies.get(place)?;
    let numbered = |name: ResRef, number: u8| ResRef::new(&format!("{name}{number:02}"));
    let own = body.texture.and_then(|name| {
        let wanted = numbered(name, guise.clothes.map_or(1, |clothes| clothes.texture.max(1)));
        wanted.filter(is_there).or_else(|| numbered(name, 1))
    });
    // K1 0x00698150, K2 0x0085d430. Only K2 has dark clothes, and there the first ones have none.
    let is_k2 = content.game() == Game::K2;
    let is_dark = guise.alignment.value() <= if is_k2 { 40 } else { 30 };
    let dark = body.dark.filter(|_| is_dark && (guise.clothes.is_none() || is_k2 && place > 0));
    Some(FigureView {
        model: body.model?,
        texture: dark.and_then(|name| numbered(name, 1)).filter(is_there).or(own),
        attachments: head(content, look, guise).into_iter().collect(),
    })
}

/// The head, with what is before its face (K1 0x006964c0, 0x00698150, K2 0x0085a9e0, 0x0085d430).
fn head(content: &Content, look: &Look, guise: &Guise) -> Option<Attachment> {
    let row = guise.face.head.map(i32::from).or_else(|| look.head(guise.face.is_second));
    let head = content.looks().head(row?)?;
    let dark = match guise.alignment.value() {
        0..=10 => head.dark[0],
        11..=20 => head.dark[1],
        21..=30 => head.dark[2],
        31..=40 => head.dark[3],
        _ => None,
    };
    let is_there = |texture: &ResRef| content.has_texture(*texture);
    let mask = guise.mask.map(|model| Attachment { model, node: "gogglehook", ..Attachment::default() });
    Some(Attachment {
        model: head.model?,
        node: "headhook",
        texture: dark.filter(is_there).or(head.texture.filter(is_there)),
        follows: true,
        attachments: mask.into_iter().collect(),
        ..Attachment::default()
    })
}

/// The model that moves a creature: its body.
pub(crate) fn body_model(creature: &Creature, content: &Content) -> Option<ResRef> {
    let look = content.looks().creature(creature.appearance)?;
    if look.kind != Kind::PersonWithHead {
        return look.model;
    }
    let place = Clothes::of(creature, content).map_or(0, |clothes| clothes.place(content.game()));
    look.bodies.get(place)?.model
}

/// The model of a door.
pub(crate) fn door_model(door: &Door, content: &Content) -> Option<ResRef> {
    content.looks().door(door.appearance)
}

/// The model of a placeable.
pub(crate) fn placeable_model(placeable: &Placeable, content: &Content) -> Option<ResRef> {
    content.looks().placeable(placeable.appearance)
}

/// What decides which clips a creature has for what it does.
pub(crate) fn stance(creature: &Creature, content: &Content) -> Stance {
    /// Who has it fights with bare hands in the way of the Echani (K2 0x0076d590).
    const ECHANI_STRIKE: FeatId = FeatId(207);
    /// Somebody whose run covers less than this share of the stride of its clip only walks fast (K1 0x006975d0).
    const RUNNING: f32 = 0.37;
    let look = content.looks().creature(creature.appearance);
    let run = content.bodies().speed(creature.movement.speed).run(creature.condition.speed);
    Stance {
        person: look.is_some_and(|look| look.kind.is_person()),
        slow: look.is_some_and(|look| run < look.strides[1] * RUNNING),
        echani: creature.sheet.feats.contains(&ECHANI_STRIKE),
        ..creature.manner.stance(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_say_how_a_model_is_made() {
        use Kind::{Armed, Person, PersonWithHead, Simple};
        let kinds = ["S", "L", "F", "B", "FL", "SB", ""].map(Kind::of);
        assert_eq!(kinds, [Simple, Armed, Person, PersonWithHead, Armed, Simple, Simple]);
    }
}
