//! What the visual effects of the game look like (K1 0x006a1880, 0x006a5fc0, 0x006a6590, 0x006a6a50).
//!
//! A row of `visualeffects.2da` brings models to somebody's head, chest and feet, or runs programs of the original: a beam, a
//! shield, a mask, a picture that bends. A model plays its clip `impact` once, then `duration` for as long as the effect
//! lasts, and `cessation` when it ends.

use std::collections::{BTreeMap, BTreeSet};

use ke_assets::{Assets, Hold, Priority, Rig, State};
use ke_formats::model::Animation;
use ke_formats::{ResRef, ResType, TwoDa};
use ke_frame::{EffectLook, EffectTarget, Instance, Motion, ObjectId, Snapshot, VisualEffect};
use ke_math::{Affine3, Quat, Vec3};

use super::STEPS_PER_SECOND;
use crate::scene::{Extra, ExtraId, Extras, Hook, Seat, turn_towards};

/// The visual effects that can be seen, by their numbers.
#[derive(Debug)]
pub(super) struct Sights {
    assets: Assets,
    /// The rows of the table by their labels, once one is needed.
    rows: Option<BTreeMap<u16, Row>>,
    all: BTreeMap<u32, Sight>,
    /// The textures of shields. Of two around the same body only the later one is seen, and when one of them ends, both are
    /// gone (K1 0x00448130, 0x004485c0).
    shells: BTreeMap<ObjectId, ResRef>,
    step: u64,
    /// Whether the picture may bend behind somebody who hides.
    bends: bool,
}

/// The row for somebody who hides, and the one that takes its place when the picture may not bend (K1 0x0061d750).
const VEIL: u16 = 8000;
const PLAIN_VEIL: u16 = 8002;

/// What can be seen of a row.
#[derive(Clone, Debug, Default, PartialEq)]
struct Row {
    models: Vec<(Hook, ResRef)>,
    /// Whether the models stay turned as they were made, however the body lies.
    keeps_its_turn: bool,
    /// Whether the models play `cast01` instead of `impact`, as those at the hand of somebody who casts (K1 0x00696250).
    is_cast: bool,
    /// What runs for the first second.
    impact: Option<Program>,
    /// What runs as long as the effect lasts, after that second.
    duration: Option<Program>,
}

/// One of the original's programs.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Program {
    /// A model with emitters that goes from whoever makes the effect to the chest of the other one.
    Beam(ResRef),
    /// A shield with this texture.
    Shell(ResRef),
    /// A model on the body. It may look at whoever makes the effect.
    Model { model: ResRef, hook: Hook, looks_at_source: bool },
    /// The picture behind the body bends.
    Bend,
    /// Everything blurs for the player while the body moves as fast as the Force lets it (K1 0x006a14e0, K2 0x00879310).
    Speed,
}

/// An effect.
#[derive(Debug)]
struct Sight {
    row: Row,
    /// The clips of its models.
    rigs: Vec<Hold<Rig>>,
    on: Target,
    source: Option<ObjectId>,
    /// Where on the body of the source a beam begins.
    source_hook: Hook,
    /// How a model turns that looks at the source.
    turn: Quat,
    since: u64,
    lasts: bool,
    /// The step in which it was over, if it lasts.
    stopped: Option<u64>,
    /// Whether its shield is up.
    is_worn: bool,
    is_veil: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Object(ObjectId),
    Place(Affine3),
}

/// For how many steps a program runs, or a model stays that has no clip for it (K1 0x006a0620, 0x006a5fc0).
const SECOND: u64 = STEPS_PER_SECOND as u64;
/// How long a model stays after its last clip, so that its particles can fly on (K1 0x006a05e0).
const FADE: u64 = 3 * SECOND;

impl Sights {
    pub(super) fn new(assets: Assets) -> Self {
        Self { assets, rows: None, all: BTreeMap::new(), shells: BTreeMap::new(), step: 0, bends: true }
    }

    /// Says whether the picture may bend behind somebody who hides. Those who do so now begin anew.
    pub(super) fn set_bends(&mut self, bends: bool) {
        if self.bends != bends {
            self.bends = bends;
            self.all.retain(|_, sight| !sight.is_veil);
        }
    }

    /// What the effects of a snapshot add to the world. `node` knows where a node of somebody was in the last frame.
    pub(super) fn update(&mut self, snapshot: &Snapshot, node: impl Fn(ObjectId, &str) -> Option<Vec3>) -> Extras {
        let step = snapshot.step;
        // In another game the numbers mean other effects.
        if step < self.step {
            self.all.clear();
            self.shells.clear();
        }
        self.step = step;
        if snapshot.effects.is_empty() && self.all.is_empty() {
            return Extras::default();
        }
        let there: BTreeMap<ObjectId, &Instance> =
            snapshot.instances.iter().map(|instance| (instance.object, instance)).collect();
        let listed: BTreeSet<u32> = snapshot.effects.iter().map(|effect| effect.id).collect();
        for (id, sight) in &mut self.all {
            if sight.lasts && !listed.contains(id) {
                sight.stopped.get_or_insert(step);
            }
        }
        for effect in &snapshot.effects {
            if !self.all.contains_key(&effect.id) {
                let sight = self.begin(effect, &there, &node);
                self.all.insert(effect.id, sight);
            }
        }
        let mut extras = Extras::default();
        let shells = &mut self.shells;
        self.all.retain(|id, sight| {
            let is_there = match sight.on {
                Target::Object(object) => there.contains_key(&object),
                Target::Place(_) => true,
            };
            let is_seen = is_there && sight.show(*id, step, &mut extras, shells);
            is_seen || listed.contains(id)
        });
        shells.retain(|object, _| there.contains_key(object));
        extras.shells.clone_from(shells);
        extras
    }

    fn begin(
        &mut self,
        effect: &VisualEffect,
        there: &BTreeMap<ObjectId, &Instance>,
        node: impl Fn(ObjectId, &str) -> Option<Vec3>,
    ) -> Sight {
        let is_veil = effect.look == EffectLook::Row(VEIL);
        let row = match effect.look {
            EffectLook::Row(_) if is_veil && !self.bends => self.rows().get(&PLAIN_VEIL).cloned().unwrap_or_default(),
            EffectLook::Row(label) => self.rows().get(&label).cloned().unwrap_or_default(),
            EffectLook::Model(model) => Row { models: vec![(Hook::Ground, model)], ..Row::default() },
            EffectLook::Hand(model) => Row { models: vec![(Hook::Palm, model)], is_cast: true, ..Row::default() },
        };
        let position = |object: ObjectId| there.get(&object).map(|instance| instance.place.position);
        let on = match effect.on {
            EffectTarget::Object(object) => Target::Object(object),
            EffectTarget::Place(place) => Target::Place(Affine3::from_rotation_translation(place.turn, place.position)),
            EffectTarget::Node(object, name) => {
                let place = node(object, name.as_str()).or_else(|| Some(position(object)? + Vec3::Z));
                Target::Place(Affine3::from_translation(place.unwrap_or_default()))
            }
        };
        let target = match on {
            Target::Object(object) => position(object),
            Target::Place(place) => Some(place.translation),
        };
        let from = effect.source.and_then(position);
        let hold =
            |(_, model): &(Hook, ResRef)| self.assets.hold(self.assets.handle::<Rig>(model.as_str()), Priority::Now);
        Sight {
            rigs: row.models.iter().map(hold).collect(),
            row,
            on,
            source: effect.source,
            // The numbers are those of scripts (K1 0x006a1880).
            source_hook: match effect.source_node {
                0 => Hook::Palm,
                1 => Hook::Chest,
                2 => Hook::Halo,
                3 => Hook::LeftHand,
                4 => Hook::RightHand,
                _ => Hook::Ground,
            },
            turn: target.zip(from).map_or(Quat::IDENTITY, |(target, from)| turn_towards(target, from)),
            since: effect.since,
            lasts: effect.lasts,
            stopped: None,
            is_worn: false,
            is_veil,
        }
    }

    fn rows(&mut self) -> &BTreeMap<u16, Row> {
        let layers = self.assets.layers();
        self.rows.get_or_insert_with(|| {
            let table = layers.find("visualeffects", ResType::TWO_DA).and_then(|file| file.read().ok());
            table.and_then(|bytes| TwoDa::read(&bytes).ok()).map(|table| read(&table)).unwrap_or_default()
        })
    }
}

/// The rows of the table. Both games leave the models for large, small and huge bodies out, as well as those for the end.
fn read(table: &TwoDa) -> BTreeMap<u16, Row> {
    let column = |name| table.column(name);
    let models =
        [("Imp_HeadCon_Node", Hook::Mouth), ("Imp_Impact_Node", Hook::Chest), ("Imp_Root_M_Node", Hook::Ground)]
            .map(|(name, hook)| (column(name), hook));
    let programs = ["ProgFX_Impact", "ProgFX_Duration"].map(column);
    let keeps_its_turn = column("OrientationOff");
    let row = |row: usize| {
        let model = |(column, hook)| Some((hook, ResRef::new(table.text(row, column)?)?)).filter(|it| !it.1.is_empty());
        let models: Vec<(Hook, ResRef)> = models.into_iter().filter_map(model).collect();
        // A model at the feet takes the place of programs (K1 0x006a1880).
        let has_programs = models.iter().all(|(hook, _)| *hook != Hook::Ground);
        let [impact, duration] = programs.map(|column| Program::new(table.int(row, column).filter(|_| has_programs)?));
        let keeps_its_turn = table.int(row, keeps_its_turn).is_some_and(|value| value != 0);
        Row { models, keeps_its_turn, is_cast: false, impact, duration }
    };
    (0..table.rows()).filter_map(|number| Some((table.label(number)?.parse().ok()?, row(number)))).collect()
}

impl Program {
    /// The program with a number (K1 0x006a54d0, K2 0x00872910).
    ///
    /// Of the others the tables only use two: 1300 throws a lightsaber, and 1500 widens the view of the player. Neither belongs
    /// to a model.
    fn new(number: i32) -> Option<Self> {
        /// From 608 on (K1 0x006a0680). The last two are only in K2.
        const BEAMS: [&str; 16] = [
            "v_lightns_dur",
            "v_lightnx_dur",
            "v_drddisab_dur",
            "v_drdkill_dur",
            "v_deathfld_dur",
            "v_drain_dur",
            "v_flame_dur",
            "v_stunray_dur",
            "v_coldray_dur",
            "v_ionray01_dur",
            "v_ionray02_dur",
            "v_fstorm_dur",
            "v_drdstun_dur",
            "v_fshock_dur",
            "v_flamep_dur",
            "v_flamepl_dur",
        ];
        let model =
            |name: &str, hook, looks_at_source| Some(Self::Model { model: ResRef::new(name)?, hook, looks_at_source });
        match number {
            608..=623 => ResRef::new(BEAMS[number as usize - 608]).map(Self::Beam),
            1201 => model("v_fizzle_imp", Hook::Palm, false),
            1202 => model("v_fresist_imp", Hook::Chest, true),
            // There is no thirteenth texture (K1 0x006a1220).
            1401..=1412 => ResRef::new(&format!("fx_tex_{:02}", number - 1400)).map(Self::Shell),
            1413..=1425 => ResRef::new(&format!("fx_tex_{:02}", number - 1399)).map(Self::Shell),
            1426 => ResRef::new("fx_tex_stealth").map(Self::Shell),
            1700 => model("v_medal_dur", Hook::Medal, false),
            1701 => model("v_revmask1_dur", Hook::FirstMask, false),
            1702 => model("v_revmask2_dur", Hook::SecondMask, false),
            1703 => model("v_mthmst", Hook::Mask, false),
            1601 | 1602 => Some(Self::Speed),
            1800 => Some(Self::Bend),
            _ => None,
        }
    }
}

impl Sight {
    /// Adds what is to be seen in a step, and says whether there will ever be anything again.
    fn show(&mut self, id: u32, step: u64, extras: &mut Extras, shells: &mut BTreeMap<ObjectId, ResRef>) -> bool {
        let on = self.on;
        let seat = |hook, turn| match on {
            Target::Object(object) => Seat::On { object, hook, turn },
            Target::Place(place) => Seat::At(place),
        };
        let mut is_seen = self.lasts && self.stopped.is_none();
        for (number, ((hook, model), rig)) in (0..).zip(self.row.models.iter().zip(&self.rigs)) {
            let motions = match rig.get() {
                State::Ready(rig) => self.motions(&rig.model().animations, step),
                State::Waiting => Some(Vec::new()),
                // The original leaves out what its files don't have.
                State::StandIn(_) => None,
            };
            if let Some(motions) = motions {
                is_seen = true;
                let seat = seat(*hook, self.row.keeps_its_turn.then_some(Quat::IDENTITY));
                let id = ExtraId::Sight(id, number);
                extras.models.push(Extra { id, model: *model, seat, motions, aim: None });
            }
        }
        let running = self.program(step);
        self.wear(running, shells);
        let Some((program, since, number)) = running else { return is_seen };
        let play = |clip: &str, looping| motion(ResRef::new(clip).unwrap_or_default(), since, looping, 0.0);
        let (model, seat, motion, aim) = match program {
            Program::Beam(model) => {
                let Some(object) = self.source else { return true };
                let from = Seat::On { object, hook: self.source_hook, turn: None };
                (model, from, play("cast01", true), Some(seat(Hook::Chest, None)))
            }
            Program::Model { model, hook, looks_at_source } => {
                (model, seat(hook, looks_at_source.then_some(self.turn)), play("impact", false), None)
            }
            Program::Bend => {
                if let Target::Object(object) = on {
                    extras.bent.insert(object);
                }
                return true;
            }
            Program::Speed => {
                if let Target::Object(object) = on {
                    extras.fast.insert(object);
                }
                return true;
            }
            Program::Shell(_) => return true,
        };
        extras.models.push(Extra { id: ExtraId::Sight(id, number), model, seat, motions: vec![motion], aim });
        true
    }

    /// Raises its shield when that begins, and takes away any at its end.
    fn wear(&mut self, running: Option<(Program, u64, u8)>, shells: &mut BTreeMap<ObjectId, ResRef>) {
        let Target::Object(object) = self.on else { return };
        let texture = match running {
            Some((Program::Shell(texture), ..)) => Some(texture),
            _ => None,
        };
        match (texture, self.is_worn) {
            (Some(texture), false) => drop(shells.insert(object, texture)),
            (None, true) => drop(shells.remove(&object)),
            _ => {}
        }
        self.is_worn = texture.is_some();
    }

    /// The program that runs in a step, since when, and a number for its model.
    fn program(&self, step: u64) -> Option<(Program, u64, u8)> {
        if self.stopped.is_some_and(|stop| step >= stop) {
            return None;
        }
        let Row { impact, duration, .. } = self.row;
        let arrived = self.since + if impact.is_some() { SECOND } else { 0 };
        if step < arrived {
            Some((impact?, self.since, u8::MAX - 1))
        } else {
            Some((duration.filter(|_| self.lasts)?, arrived, u8::MAX))
        }
    }

    /// The clips of a model that have begun by a step, or nothing when the model is gone. `clips` are all it has.
    fn motions(&self, clips: &[Animation], step: u64) -> Option<Vec<Motion>> {
        let find = |name: &str| clips.iter().find(|clip| clip.name.eq_ignore_ascii_case(name));
        let steps = |clip: &Animation| (clip.length * f32::from(STEPS_PER_SECOND)).ceil() as u64;
        let [impact, duration, cessation] =
            [if self.row.is_cast { "cast01" } else { "impact" }, "duration", "cessation"].map(find);
        let arrived = self.since + impact.map_or(if self.lasts { 0 } else { SECOND }, steps);
        let gone = match self.stopped {
            Some(stop) => stop + cessation.map_or(0, |clip| steps(clip) + FADE),
            None if self.lasts => u64::MAX,
            None => arrived + FADE,
        };
        let goes_on = self.lasts && self.stopped.is_none_or(|stop| arrived < stop);
        let phases = [
            (impact, Some(self.since), false),
            (duration.filter(|_| goes_on), Some(arrived), true),
            (cessation, self.stopped, false),
        ];
        let begun = phases.into_iter().filter_map(|(clip, since, looping)| {
            let (clip, since) = (clip?, since.filter(|since| *since <= step)?);
            Some(motion(ResRef::new(&clip.name)?, since, looping, clip.transition))
        });
        (step < gone).then(|| begun.collect())
    }
}

/// A clip that plays since a step, once or over and over.
pub(super) fn motion(clip: ResRef, since: u64, looping: bool, blend: f32) -> Motion {
    Motion { clip, since, from: 0.0, speed: 1.0, looping, overlay: false, blend, weight: 0.0, fade: None, cut: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(name: &str, length: f32) -> Animation {
        let (nodes, tracks, events) = Default::default();
        Animation { name: name.into(), length, transition: 0.0, nodes, tracks, events }
    }

    fn name(name: &str) -> ResRef {
        ResRef::new(name).expect("short enough")
    }

    /// An effect on somebody since step 100.
    fn sight(row: Row, lasts: bool) -> Sight {
        Sight {
            row,
            rigs: Vec::new(),
            on: Target::Object(ObjectId::new(7)),
            source: Some(ObjectId::new(8)),
            source_hook: Hook::Palm,
            turn: Quat::IDENTITY,
            since: 100,
            lasts,
            stopped: None,
            is_worn: false,
            is_veil: false,
        }
    }

    /// The clips that play in a step, and since when.
    fn playing(sight: &Sight, clips: &[Animation], step: u64) -> Option<Vec<String>> {
        let motions = sight.motions(clips, step)?;
        Some(motions.iter().map(|motion| format!("{} {}", motion.clip, motion.since)).collect())
    }

    #[test]
    fn a_model_plays_once_and_leaves_time_for_its_particles() {
        let clips = [clip("Impact", 0.5), clip("duration", 1.0), clip("cessation", 1.0)];
        let once = sight(Row::default(), false);
        for step in [100, 130, 309] {
            assert_eq!(playing(&once, &clips, step), Some(vec!["impact 100".into()]), "step {step}");
        }
        assert_eq!(playing(&once, &clips, 310), None, "half a second and three more");
        assert_eq!(playing(&once, &[], 339), Some(Vec::new()), "without a clip it takes a second");
        assert_eq!(playing(&once, &[], 340), None);
    }

    #[test]
    fn a_model_that_lasts_goes_on_until_its_end() {
        let clips = [clip("impact", 0.5), clip("duration", 1.0), clip("cessation", 1.0)];
        let mut lasting = sight(Row::default(), true);
        assert_eq!(playing(&lasting, &clips, 129), Some(vec!["impact 100".into()]));
        assert_eq!(playing(&lasting, &clips, 5000), Some(vec!["impact 100".into(), "duration 130".into()]));
        lasting.stopped = Some(5001);
        let last = playing(&lasting, &clips, 5001).and_then(|clips| clips.last().cloned());
        assert_eq!(last, Some("cessation 5001".into()));
        assert!(playing(&lasting, &clips, 5240).is_some(), "its clip and three seconds");
        assert_eq!(playing(&lasting, &clips, 5241), None);
        assert_eq!(playing(&lasting, &clips[..2], 5001), None, "without a clip for it the end comes at once");
        lasting.stopped = Some(110);
        let ended = playing(&lasting, &clips, 200);
        assert_eq!(ended, Some(vec!["impact 100".into(), "cessation 110".into()]), "it never got that far");
        let field = sight(Row::default(), true);
        assert_eq!(playing(&field, &clips[1..], 100), Some(vec!["duration 100".into()]), "nothing comes before it");
    }

    #[test]
    fn a_row_says_what_is_seen() {
        let table = b"2DA V2.0\n\n\
            Imp_HeadCon_Node Imp_Impact_Node Imp_Root_M_Node ProgFX_Impact ProgFX_Duration OrientationOff\n\
            1001 v_head v_chest **** 1405 **** 0\n\
            1038 **** **** v_feet 1405 1800 1\n\
            2037 **** **** **** **** 608 0\n\
            2000 **** **** **** **** 2000 0\n";
        let rows = read(&TwoDa::read(table).expect("a table"));
        assert_eq!(rows[&1001].models, [(Hook::Mouth, name("v_head")), (Hook::Chest, name("v_chest"))]);
        assert_eq!(rows[&1001].impact, Some(Program::Shell(name("fx_tex_05"))));
        let feet = Row { models: vec![(Hook::Ground, name("v_feet"))], keeps_its_turn: true, ..Row::default() };
        assert_eq!(rows[&1038], feet, "with a model at the feet there are no programs");
        assert_eq!(rows[&2037].duration, Some(Program::Beam(name("v_lightns_dur"))));
        assert_eq!(rows[&2000], Row::default(), "a program that does nothing");
        assert_eq!(Program::new(1413), Some(Program::Shell(name("fx_tex_14"))));
        assert_eq!(Program::new(623), Some(Program::Beam(name("v_flamepl_dur"))));
        assert_eq!([607, 624, 1200, 1427].map(Program::new), [None; 4]);
    }

    #[test]
    fn a_shield_that_ends_takes_a_later_one_with_it() {
        let shell = |texture: &str| Some(Program::Shell(name(texture)));
        let mut lasting = sight(Row { duration: shell("blue"), ..Row::default() }, true);
        let mut brief = Sight { since: 200, ..sight(Row { impact: shell("red"), ..Row::default() }, false) };
        let mut shells = BTreeMap::new();
        let mut worn = |step| {
            let mut extras = Extras::default();
            assert!(lasting.show(1, step, &mut extras, &mut shells), "it lasts");
            if step >= 200 {
                assert_eq!(brief.show(2, step, &mut extras, &mut shells), step < 260, "it runs for a second");
            }
            shells.get(&ObjectId::new(7)).map(ToString::to_string)
        };
        assert_eq!([100, 200, 259].map(&mut worn), ["blue", "red", "red"].map(|texture| Some(texture.into())));
        assert_eq!(worn(260), None, "the blue one still protects, but can't be seen");
    }

    #[test]
    fn a_beam_goes_from_one_body_to_the_other() {
        let mut beam = sight(Row { duration: Program::new(608), ..Row::default() }, true);
        let mut extras = Extras::default();
        assert!(beam.show(3, 100, &mut extras, &mut BTreeMap::new()));
        let [model] = &extras.models[..] else { panic!("one model: {extras:?}") };
        assert_eq!(model.seat, Seat::On { object: ObjectId::new(8), hook: Hook::Palm, turn: None });
        assert_eq!(model.aim, Some(Seat::On { object: ObjectId::new(7), hook: Hook::Chest, turn: None }));
        assert_eq!((model.motions[0].clip.as_str(), model.motions[0].looping), ("cast01", true));
        beam.stopped = Some(150);
        assert!(!beam.show(3, 150, &mut Extras::default(), &mut BTreeMap::new()), "it is gone at once");
    }

    #[test]
    fn something_that_looks_at_somebody_stays_upright() {
        let east = turn_towards(Vec3::ZERO, Vec3::new(5.0, 0.0, 3.0)) * Vec3::Y;
        assert!(east.distance(Vec3::X) < 1e-6, "{east:?}");
        assert_eq!(turn_towards(Vec3::X, Vec3::X), Quat::IDENTITY);
    }
}
