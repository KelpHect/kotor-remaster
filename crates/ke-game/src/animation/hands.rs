use ke_formats::ResRef;
use ke_frame::{ObjectId, Sound, SoundChange, SoundEvent, SoundGroup, SoundId};
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::{BaseItem, BaseItemId, Rules, Slot, SwitchSounds};

use super::clips::Traits;
use super::number::{Stance, Wield};
use super::plays::{Play, Plays};
use super::state::Moment;
use crate::content::Content;
use crate::object::{Creature, Objects};

/// What a creature holds in its hands, as the picture shows it: first the right one, then the left one.
///
/// A blade of light is lit when a fight begins, when it is taken into the hand, and when a script says so. It goes out with
/// the fight and with the life of who holds it.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Hands {
    held: [Option<Held>; 2],
    /// Whether a script decides about the blades and nobody else.
    pub(super) is_overridden: bool,
    /// Whether nothing of it is to be seen, because the hands are needed for something else.
    pub(super) is_hidden: bool,
    /// Whether the creature stood ready for a fight when the blades last heard of it.
    was_ready: bool,
    /// Where they hummed last.
    place: Vec3,
}

/// Something in a hand.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "HeldWeapon")]
struct Held {
    item: ObjectId,
    base: BaseItemId,
    model: ResRef,
    /// Whether it is switched on, if it is something that can be.
    is_on: bool,
    /// The clips of its own model.
    plays: Plays,
}

/// A weapon to draw.
pub(crate) struct Weapon<'a> {
    /// The node of the body that it hangs on.
    pub node: &'static str,
    pub model: ResRef,
    /// Whether it reflects what is around it.
    pub is_shiny: bool,
    pub plays: &'a [Play],
}

/// How something is switched on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Switching {
    /// With its clip and its sounds.
    Slowly,
    /// At once. Its hum begins.
    AtOnce,
    /// At once, and nothing is heard of it.
    Silently,
}

/// Where and when something happens, and where its sounds go.
pub(super) struct Scene<'a> {
    pub now: Moment,
    pub content: &'a Content,
    pub place: Vec3,
    pub sounds: &'a mut Vec<SoundEvent>,
}

const HANDS: [Slot; 2] = [Slot::RightWeapon, Slot::LeftWeapon];

// The rows of the clips that a thing has for being switched on, being on, being switched off and being off.
const ON_COMES: u16 = 296;
const ON: u16 = 297;
const OFF_COMES: u16 = 298;
const OFF: u16 = 356;

impl Hands {
    /// What there is to draw.
    pub(crate) fn weapons<'a>(&'a self, content: &'a Content) -> impl Iterator<Item = Weapon<'a>> {
        let nodes = ["rhand", "lhand"];
        let held = self.held.iter().zip(nodes).filter(|_| !self.is_hidden);
        held.filter_map(move |(held, node)| {
            let held = held.as_ref()?;
            let is_shiny = held.base(content).is_some_and(|base| base.is_shiny);
            Some(Weapon { node, model: held.model, is_shiny, plays: held.plays.all() })
        })
    }

    /// How the weapons change the way in which somebody moves (K1 0x00613710, 0x00646ba0, K2 0x0076d590, 0x007fecc0).
    pub(super) fn stance(&self, content: &Content) -> Stance {
        let [right, left] = [0, 1].map(|hand| self.held[hand].as_ref());
        let wield = |held: Option<&Held>| {
            held.map(|held| held.base(content).and_then(|base| base.wield).map_or(0, |wield| wield as i32))
        };
        // The one that was looked at last decides.
        let decides = left.or(right);
        let is_saber = |held: &Held| held.base.is_lightsaber();
        Stance {
            wield: Wield::new(wield(right), wield(left)),
            drawn: decides.is_some_and(|held| held.is_on || !is_saber(held)),
            sabers: decides.is_some() && [right, left].into_iter().flatten().all(is_saber),
            ..Stance::default()
        }
    }

    /// Whether anything here may change in this step.
    pub(super) fn may_change(&self, creature: &Creature) -> bool {
        self.is_busy() || self.hums() || self.expects(creature.manner.is_ready()) || self.is_outdated(creature)
    }

    /// Whether the hands hold something else than this says.
    pub(super) fn is_outdated(&self, creature: &Creature) -> bool {
        self.held
            .iter()
            .zip(HANDS)
            .any(|(held, slot)| held.as_ref().map(|held| held.item) != creature.goods.worn.get(slot))
    }

    /// The hands of a creature with what it holds now (K1 0x00610f40). A weapon that comes into the hand while others can see
    /// it is lit.
    pub(super) fn taking_up(
        &self,
        creature: &Creature,
        objects: &Objects,
        is_seen: bool,
        scene: &mut Scene<'_>,
    ) -> Self {
        let mut hands = self.clone();
        for (hand, slot) in HANDS.into_iter().enumerate() {
            let item = creature.goods.worn.get(slot);
            if hands.held[hand].as_ref().map(|held| held.item) == item {
                continue;
            }
            if let Some(old) = &mut hands.held[hand] {
                old.switch(false, Switching::AtOnce, scene);
            }
            hands.held[hand] = item.and_then(|id| {
                let item = objects.get(id)?.item()?;
                let model = scene.content.rules()?.base_item(item.base)?.model(item.model, creature.is_female())?;
                let mut held = Held { item: id, base: item.base, model, is_on: false, plays: Plays::default() };
                held.play(OFF, true, scene);
                Some(held)
            });
            if let Some(new) = hands.held[hand].as_mut().filter(|_| is_seen && !hands.is_overridden) {
                new.switch(true, Switching::Slowly, scene);
            }
        }
        hands
    }

    /// Switches on or off what is in the hands.
    pub(super) fn switch(&mut self, on: bool, switching: Switching, scene: &mut Scene<'_>) {
        self.held.iter_mut().flatten().for_each(|held| held.switch(on, switching, scene));
    }

    /// Whether the blades have to hear of the creature being ready or not.
    pub(super) fn expects(&self, is_ready: bool) -> bool {
        self.was_ready != is_ready
    }

    /// Lights the blades when the creature gets ready for a fight, and puts them out when it is over (K1 0x006182a0).
    pub(super) fn get_ready(&mut self, is_ready: bool, scene: &mut Scene<'_>) {
        if std::mem::replace(&mut self.was_ready, is_ready) != is_ready && !self.is_overridden {
            self.switch(is_ready, Switching::Slowly, scene);
        }
    }

    /// Whether anything here changes by itself.
    pub(super) fn is_busy(&self) -> bool {
        self.held
            .iter()
            .flatten()
            .any(|held| held.plays.all().len() > 1 || held.plays.all().iter().any(|play| !play.looping))
    }

    /// Whether one of the weapons hums.
    pub(super) fn hums(&self) -> bool {
        self.held.iter().flatten().any(|held| held.is_on)
    }

    /// Lets the weapons go on with their clips, and takes their hum along.
    pub(super) fn advance(&mut self, scene: &mut Scene<'_>) {
        let has_moved = std::mem::replace(&mut self.place, scene.place) != scene.place;
        for held in self.held.iter_mut().flatten() {
            held.advance(scene);
            if held.is_on && has_moved {
                scene.sounds.push(SoundEvent::Change(held.hum(), SoundChange::Place(scene.place)));
            }
        }
    }
}

impl Held {
    fn base<'a>(&self, content: &'a Content) -> Option<&'a BaseItem> {
        content.rules()?.base_item(self.base)
    }

    /// The name of its hum. An item makes no other sound.
    fn hum(&self) -> SoundId {
        SoundId { owner: self.item, slot: 0 }
    }

    /// Switches it on or off, if it is something that can be (K1 0x00647130, K2 0x007fe6c0).
    fn switch(&mut self, on: bool, switching: Switching, scene: &mut Scene<'_>) {
        let Some(SwitchSounds { on: up, off: down, hum }) = self.base(scene.content).and_then(|base| base.switch)
        else {
            return;
        };
        if self.is_on == on {
            return;
        }
        self.is_on = on;
        let sound = |name, place| Sound {
            name,
            group: SoundGroup::Once,
            place: Some(place),
            volume: 127,
            reach: None,
            variance: None,
        };
        let place = scene.place;
        match hum.filter(|_| on && switching != Switching::Silently) {
            Some(hum) => scene.sounds.push(SoundEvent::Start(self.hum(), sound(hum, place))),
            None if !on => scene.sounds.push(SoundEvent::Stop(self.hum())),
            None => {}
        }
        if switching != Switching::Slowly {
            return self.play(if on { ON } else { OFF }, true, scene);
        }
        scene.sounds.extend(if on { up } else { down }.map(|name| SoundEvent::Play(sound(name, place))));
        self.play(if on { ON_COMES } else { OFF_COMES }, false, scene);
    }

    /// Goes on from being switched to being on or off.
    fn advance(&mut self, scene: &mut Scene<'_>) {
        let step = scene.now.step;
        self.plays.forget(step);
        let is_over =
            |play: &Play| !play.looping && play.time(step) == if play.speed < 0.0 { 0.0 } else { play.length };
        if self.plays.all().last().is_some_and(is_over) {
            self.play(if self.is_on { ON } else { OFF }, true, scene);
        }
    }

    fn play(&mut self, row: u16, looping: bool, scene: &Scene<'_>) {
        let Some(&Traits { name, .. }) = scene.content.animations().get(row) else { return };
        let Some(clip) = scene.content.models().find(self.model, name) else { return };
        self.plays.start(Play {
            clip: name,
            since: scene.now.step,
            from: 0.0,
            speed: 1.0,
            looping,
            overlay: false,
            blend: clip.transition,
            weight: 0.0,
            fade: None,
            cut: None,
            length: clip.length,
            has_events: false,
        });
    }
}

/// The models of everything that can be switched on and off, as far as the game has them. They are numbered without a gap.
pub(crate) fn models(rules: &Rules, is_there: impl Fn(ResRef) -> bool) -> Vec<ResRef> {
    let bases = (0..).map_while(|row| rules.base_item(BaseItemId(row))).filter(|base| base.switch.is_some());
    let named = |base: &BaseItem| (1..=u8::MAX).map_while(|number| base.model(number, false)).collect::<Vec<_>>();
    bases.flat_map(|base| named(base).into_iter().take_while(|model| is_there(*model)).collect::<Vec<_>>()).collect()
}
