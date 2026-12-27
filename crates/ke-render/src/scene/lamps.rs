use ke_math::{Vec3, Vec4};

use crate::rows::rows;

/// A light in the area: of a room, of something in it, or of the sky.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lamp {
    pub(crate) id: LampId,
    pub(crate) position: Vec3,
    pub(crate) color: Vec3,
    /// Rooms see the colour this much stronger. Objects see it as it is.
    pub(crate) strength: f32,
    pub(crate) radius: f32,
    /// Lamps with a low number are chosen first.
    pub(crate) priority: u32,
    /// What it shines on.
    pub(crate) target: Target,
    /// Whether it brightens everything around it evenly, whatever way a surface faces.
    pub(crate) is_ambient: bool,
    /// Whether it comes and goes bit by bit.
    pub(crate) fades: bool,
    /// Whether it belongs to a room, so that the lightmaps have its light already.
    pub(crate) is_baked: bool,
    /// What the shadows are like that it throws, if it does.
    pub(crate) shadow: Option<LampShadow>,
}

/// The shadows that a lamp throws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LampShadow {
    /// How far they reach from the lamp.
    pub(crate) reach: f32,
    /// How far above itself the lamp throws them from.
    pub(crate) lift: f32,
}

/// Names a lamp: a figure and the node of its light.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct LampId(pub(crate) u32, pub(crate) u32);

/// What a lamp shines on, in the order in which it is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Target {
    /// Objects, and rooms without a lightmap.
    Everything,
    /// Objects.
    Objects,
    /// Objects, if there is no other.
    ObjectsAtLast,
}

rows! {
    /// The light on one object: `Lights` in `scene.hlsli`.
    pub(crate) struct LightsRow {
        /// The light from everywhere.
        ambient: Vec3,
        /// How many lamps there are.
        count: u32,
        /// For each lamp where it is and how it fades with the square of the distance, then its colour and the bits of
        /// [`Lamp::flags`].
        lamps: [Vec4; 2 * MOST],
    }
}

/// The most lamps that shine on one thing.
const MOST: usize = 3;

/// How much of its light a lamp wins or loses in a second on objects, and of its shadows.
const PACE: f32 = 3.0;

/// The lamps that shine on one thing now. They come and go bit by bit.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shine {
    /// Each with the part of its light that has arrived.
    lamps: Vec<(LampId, f32)>,
}

impl LightsRow {
    /// Only the same light everywhere.
    pub(crate) fn ambient(ambient: Vec3) -> Self {
        Self { ambient, count: 0, lamps: [Vec4::ZERO; 2 * MOST] }
    }

    /// Adds a lamp (K1 0x004a2a00).
    fn add(&mut self, lamp: &Lamp, color: Vec3) {
        /// A lamp isn't smaller than this, in metres.
        const SMALLEST: f32 = 0.1;
        let radius = lamp.radius.max(SMALLEST);
        let at = self.count as usize * 2;
        self.lamps[at] = lamp.position.extend(9.0 / (2.0 * radius * radius));
        self.lamps[at + 1] = color.extend(f32::from_bits(lamp.flags()));
        self.count += 1;
    }
}

impl Lamp {
    /// The radius of the lamps that stand for the sun or the moon.
    pub(crate) const FAR: f32 = 100_000.0;

    /// Whether it shines from a place that the Remaster can tell, unlike the sun.
    pub(crate) fn is_local(&self) -> bool {
        !self.is_ambient && self.radius > 0.0 && self.radius < Self::FAR
    }

    /// `LAMP_AMBIENT` and `LAMP_CAME` in `scene.hlsli`.
    fn flags(&self) -> u32 {
        u32::from(self.is_ambient) | u32::from(self.is_local() && !self.is_baked) << 1
    }

    /// Whether it gives any light (K1 0x004a3cf0). Dark ones, with a colour below 0, do.
    fn is_on(&self) -> bool {
        self.radius != 0.0 && self.color != Vec3::ZERO
    }

    /// How far it is away, as a part of its radius. Height doesn't count (K1 0x004a2f30).
    fn reach(&self, from: Vec3) -> f32 {
        if self.radius > 0.0 { (self.position - from).truncate().length() / self.radius } else { 100_000.0 }
    }
}

impl Shine {
    /// Lets the lamps shine on an object for `seconds`: the three that come first of those whose radius it is in (K1
    /// 0x004a3f70).
    pub(crate) fn on_object(&mut self, at: Vec3, lamps: &[Lamp], ambient: Vec3, seconds: f32) -> LightsRow {
        let best = first(lamps.iter().filter(|lamp| lamp.is_on() && lamp.reach(at) <= 1.0), at);
        self.lamps.retain_mut(|(id, light)| {
            let Some(lamp) = lamps.iter().find(|lamp| lamp.id == *id) else { return false };
            let stays = best.iter().flatten().any(|best| best.id == *id);
            *light = match (stays, lamp.fades) {
                (true, true) => (*light + PACE * seconds).min(1.0),
                (true, false) => 1.0,
                (false, true) => *light - PACE * seconds,
                (false, false) => 0.0,
            };
            *light > 0.0 || stays
        });
        for lamp in best.iter().flatten() {
            if self.lamps.len() < MOST {
                self.join(lamp);
            }
        }
        self.row(lamps, ambient, |lamp| lamp.color)
    }

    /// Lets the lamps shine on the rooms, all with the same light: the three that come first of those that shine on
    /// everything, however far they are (K1 0x004a4480, 0x004a4580).
    pub(crate) fn on_rooms(&mut self, focus: Vec3, lamps: &[Lamp], seconds: f32) -> LightsRow {
        let best = first(lamps.iter().filter(|lamp| lamp.is_on() && lamp.target == Target::Everything), focus);
        self.lamps.retain_mut(|(id, light)| {
            let stays = best.iter().flatten().any(|best| best.id == *id);
            *light = if stays { (*light + seconds).min(1.0) } else { *light - seconds };
            stays || *light > 0.0 && lamps.iter().any(|lamp| lamp.id == *id)
        });
        // One that is there at once doesn't wait for one that goes.
        let is_known = |lamp: &Lamp| self.lamps.iter().any(|(id, _)| *id == lamp.id);
        let urgent = best.iter().flatten().filter(|lamp| !lamp.fades && !is_known(lamp)).count();
        while self.lamps.len() + urgent > MOST {
            let going = |(id, _): &(LampId, f32)| !best.iter().flatten().any(|best| best.id == *id);
            let Some(last) = self.lamps.iter().rposition(going) else { break };
            self.lamps.remove(last);
        }
        // As long as fewer than three shine, each gets more light once again.
        for lamp in best.iter().flatten() {
            if self.lamps.len() == MOST {
                break;
            }
            let light = self.join(lamp);
            *light = (*light + seconds).min(1.0);
        }
        self.row(lamps, Vec3::ZERO, |lamp| lamp.color * lamp.strength)
    }

    /// The light of a lamp. A new one starts with none of it, or all when it doesn't fade.
    fn join(&mut self, lamp: &Lamp) -> &mut f32 {
        let place = self.lamps.iter().position(|(id, _)| *id == lamp.id).unwrap_or_else(|| {
            self.lamps.push((lamp.id, if lamp.fades { 0.0 } else { 1.0 }));
            self.lamps.len() - 1
        });
        &mut self.lamps[place].1
    }

    fn row(&self, lamps: &[Lamp], ambient: Vec3, color: impl Fn(&Lamp) -> Vec3) -> LightsRow {
        let mut row = LightsRow::ambient(ambient);
        for (id, light) in &self.lamps {
            if let Some(lamp) = lamps.iter().find(|lamp| lamp.id == *id) {
                row.add(lamp, color(lamp) * *light);
            }
        }
        row
    }
}

/// The lamp whose shadows are seen. They come and go bit by bit, one lamp's after the other's.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ShadowLamp {
    id: Option<LampId>,
    /// The part of its shadows that has arrived.
    strength: f32,
}

impl ShadowLamp {
    /// Lets `seconds` pass for the lamps that shine on the one whom the picture is about: the first of them that throws
    /// shadows (K1 0x004a3f70, for the object that 0x004512d0 puts there).
    pub(crate) fn follow(&mut self, focus: Vec3, lamps: &[Lamp], seconds: f32) {
        let throws = |lamp: &&Lamp| lamp.shadow.is_some() && lamp.is_on() && lamp.reach(focus) <= 1.0;
        let [best, ..] = first(lamps.iter().filter(throws), focus);
        let best = best.map(|lamp| lamp.id);
        if self.lamp(lamps).is_none() {
            *self = Self::default();
        }
        if self.id.is_some() && self.id != best {
            self.strength = (self.strength - PACE * seconds).max(0.0);
            if self.strength > 0.0 {
                return;
            }
        }
        self.id = best;
        if best.is_some() {
            self.strength = (self.strength + PACE * seconds).min(1.0);
        }
    }

    /// The lamp, and how strong its shadows are.
    pub(crate) fn lamp<'a>(&self, lamps: &'a [Lamp]) -> Option<(&'a Lamp, f32)> {
        let id = self.id?;
        Some((lamps.iter().find(|lamp| lamp.id == id)?, self.strength))
    }
}

/// The lamps that come first: by priority, then by what they shine on, then the nearer one (K1 0x004a28c0).
fn first<'a>(lamps: impl Iterator<Item = &'a Lamp>, from: Vec3) -> [Option<&'a Lamp>; MOST] {
    let mut best: [Option<(&Lamp, f32)>; MOST] = [None; MOST];
    for lamp in lamps {
        let reach = lamp.reach(from);
        let is_before = |other: &Option<(&Lamp, f32)>| {
            let Some((other, others_reach)) = other else { return true };
            let order = (lamp.priority, lamp.target).cmp(&(other.priority, other.target));
            order.then(reach.total_cmp(others_reach)).is_lt()
        };
        if let Some(place) = best.iter().position(is_before) {
            best[place..].rotate_right(1);
            best[place] = Some((lamp, reach));
        }
    }
    best.map(|lamp| lamp.map(|(lamp, _)| lamp))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lamp(number: u32, x: f32) -> Lamp {
        Lamp {
            id: LampId(1, number),
            position: Vec3::new(x, 0.0, 50.0),
            color: Vec3::ONE,
            strength: 2.0,
            radius: 10.0,
            priority: 5,
            target: Target::Objects,
            is_ambient: false,
            fades: false,
            is_baked: false,
            shadow: None,
        }
    }

    fn numbers(shine: &Shine) -> Vec<u32> {
        shine.lamps.iter().map(|(id, _)| id.1).collect()
    }

    #[test]
    fn an_object_gets_the_three_lamps_that_come_first() {
        let important = Lamp { priority: 1, ..lamp(4, 9.0) };
        let of_rooms = Lamp { target: Target::Everything, ..lamp(5, 8.0) };
        let too_far = Lamp { priority: 0, ..lamp(6, 10.1) };
        let black = Lamp { color: Vec3::ZERO, ..lamp(7, 0.0) };
        let lamps = [lamp(1, 3.0), lamp(2, 1.0), lamp(3, 2.0), important, of_rooms, too_far, black];
        let mut shine = Shine::default();
        let row = shine.on_object(Vec3::ZERO, &lamps, Vec3::splat(0.25), 0.1);
        assert_eq!(numbers(&shine), [4, 5, 2]);
        assert_eq!((row.count, row.ambient), (3, Vec3::splat(0.25)));
        assert_eq!(row.lamps[0], Vec4::new(9.0, 0.0, 50.0, 9.0 / 200.0));
        assert_eq!(
            row.lamps[1],
            Vec3::ONE.extend(f32::from_bits(2)),
            "objects don't see the strength; it came from outside"
        );
    }

    #[test]
    fn lamps_that_fade_take_a_third_of_a_second() {
        let fading = Lamp { fades: true, ..lamp(1, 0.0) };
        let mut shine = Shine::default();
        let mut light = |lamps: &[Lamp], seconds| {
            let row = shine.on_object(Vec3::ZERO, lamps, Vec3::ZERO, seconds);
            (row.count, row.lamps[1].x)
        };
        assert_eq!(light(&[fading], 0.1), (1, 0.0), "it starts in the dark");
        assert!((light(&[fading], 0.1).1 - 0.3).abs() < 1e-6);
        assert_eq!(light(&[fading], 1.0), (1, 1.0));
        let away = Lamp { position: Vec3::splat(20.0), ..fading };
        assert!((light(&[away], 0.1).1 - 0.7).abs() < 1e-6, "it goes slowly, too");
        assert_eq!(light(&[away], 1.0).0, 0);
        assert_eq!(light(&[lamp(1, 0.0)], 0.0), (1, 1.0), "others are there at once");
        assert_eq!(light(&[], 0.0).0, 0, "nothing shines without its lamp");
    }

    #[test]
    fn rooms_get_only_lamps_for_everything_from_any_distance() {
        let room = |number, x| Lamp { target: Target::Everything, ..lamp(number, x) };
        let lamps = [lamp(1, 0.0), room(2, 500.0), Lamp { is_ambient: true, ..room(3, 400.0) }];
        let mut shine = Shine::default();
        let row = shine.on_rooms(Vec3::ZERO, &lamps, 0.1);
        assert_eq!(numbers(&shine), [3, 2]);
        assert_eq!(
            row.lamps[1],
            Vec3::splat(2.0).extend(f32::from_bits(1)),
            "the strength counts, and it is an ambient one"
        );
        let row = shine.on_rooms(Vec3::ZERO, &[lamps[1], room(4, 1.0), room(5, 2.0), room(6, 3.0)], 0.1);
        assert_eq!((row.count, numbers(&shine)), (3, vec![4, 5, 6]), "new ones take the place of those that go");
    }
}
