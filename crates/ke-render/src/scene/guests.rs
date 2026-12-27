//! Models that visual effects bring into the world, on bodies and at places, and the shields around somebody.

use std::collections::{BTreeMap, BTreeSet};

use ke_anim::{Moment, Skeleton};
use ke_formats::ResRef;
use ke_frame::{Attachment, Instance, Motion, ObjectId, Snapshot};
use ke_math::{Affine3, Quat, Vec3};

use super::figure::{Dress, Figure, FigureId, Shade, Stance};
use super::{Object, Stock};

/// What visual effects add to the world in a frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Extras {
    pub(crate) models: Vec<Extra>,
    /// The textures of the shields that somebody has around him.
    pub(crate) shells: BTreeMap<ObjectId, ResRef>,
    /// Those behind whom the picture bends.
    pub(crate) bent: BTreeSet<ObjectId>,
    /// Those who move as fast as the Force lets them.
    pub(crate) fast: BTreeSet<ObjectId>,
}

/// A model that an effect brings.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Extra {
    pub(crate) id: ExtraId,
    pub(crate) model: ResRef,
    pub(crate) seat: Seat,
    /// Its clips, as those of an [`Instance`].
    pub(crate) motions: Vec<Motion>,
    /// What its beams end at.
    pub(crate) aim: Option<Seat>,
}

/// Names such a model for as long as it is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ExtraId {
    /// The number of a visual effect, and that of the model among those it brings.
    Sight(u32, u8),
    /// Something that flies, and the flash where it started.
    Flight(u32),
    Flash(u32),
    Lightning,
    /// What an emitter throws: the model with the emitter, its node, and the number of the throw.
    Thrown(FigureId, usize, u32),
}

/// Where such a model is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Seat {
    /// At a part of somebody's body, wherever that goes. With a turn it keeps to that and doesn't take over the node's.
    On { object: ObjectId, hook: Hook, turn: Option<Quat> },
    /// Where it stays.
    At(Affine3),
    /// Where it flies: at the moment of the frame, and in the steps before and after it.
    Flies([Affine3; 3]),
}

/// A part of a body that effects hang on (K1 0x006a1880, 0x006a5a40).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hook {
    /// The feet: where the model itself is.
    Ground,
    Chest,
    /// In the head, when that is a model of its own.
    Mouth,
    /// Above the head.
    Halo,
    /// Before a hand that casts something.
    Palm,
    LeftHand,
    RightHand,
    Medal,
    /// Two places for the mask of one and the same man.
    FirstMask,
    SecondMask,
    /// K2: the face.
    Mask,
    /// Where the weapon in a hand fires (K1 0x006501b0).
    RightMuzzle,
    LeftMuzzle,
}

impl Hook {
    /// The name of its node.
    fn name(self) -> Option<&'static str> {
        Some(match self {
            Self::Ground => return None,
            Self::Chest => "impact",
            Self::Mouth => "talkdummy",
            Self::Halo => "headconjure",
            Self::Palm => "handconjure",
            Self::LeftHand => "lhand",
            Self::RightHand => "rhand",
            Self::Medal => "medalhook",
            Self::FirstMask => "revmask1hook",
            Self::SecondMask => "revmask2hook",
            Self::Mask => "maskhook",
            Self::RightMuzzle => "rbullet",
            Self::LeftMuzzle => "lbullet",
        })
    }

    /// How the names of its nodes end in things. Each puts its own name before that.
    fn ending(self) -> Option<&'static str> {
        match self {
            Self::Chest => Some("_impact"),
            Self::Palm => Some("_hand"),
            _ => None,
        }
    }

    /// Where the weapon in the left or the right hand fires.
    pub(crate) fn muzzle(is_left: bool) -> Self {
        if is_left { Self::LeftMuzzle } else { Self::RightMuzzle }
    }

    /// The hand with the weapon, for bodies that have none built in, and the node of the weapon.
    pub(super) fn on_weapon(self) -> Option<[&'static str; 2]> {
        match self {
            Self::RightMuzzle => Some(["rhand", "bullethook"]),
            Self::LeftMuzzle => Some(["lhand", "bullethook"]),
            _ => None,
        }
    }

    /// Whether to look for it in the head first.
    pub(super) fn is_in_head(self) -> bool {
        matches!(self, Self::Mouth | Self::Mask)
    }

    /// Its node in a model.
    pub(super) fn find(self, skeleton: &Skeleton) -> Option<usize> {
        skeleton.find_node(self.name()?).or_else(|| {
            let ending = self.ending()?;
            skeleton.model().nodes.iter().position(|node| node.name.to_ascii_lowercase().ends_with(ending))
        })
    }
}

/// The figures of [`Extras`].
#[derive(Debug, Default)]
pub(super) struct Guests {
    models: BTreeMap<ExtraId, Guest>,
    shells: BTreeMap<ObjectId, Figure>,
}

#[derive(Debug)]
struct Guest {
    figure: Figure,
    /// Where it is in the steps of the game before and after the frame. Nowhere, as long as whoever has it isn't there.
    places: Option<[Affine3; 2]>,
    /// What its beams end at then.
    aims: Option<[Affine3; 2]>,
}

impl Guests {
    /// Makes figures for new models, and lets those go that nobody wants any more.
    pub(super) fn cast(&mut self, extras: &Extras, snapshot: &Snapshot, stock: &mut Stock) {
        let models: BTreeMap<ExtraId, ResRef> = extras.models.iter().map(|extra| (extra.id, extra.model)).collect();
        self.models.retain(|id, guest| {
            let stays = models.get(id) == Some(&guest.figure.dress().model);
            if !stays {
                guest.figure.leave(stock);
            }
            stays
        });
        for (id, model) in models {
            self.models.entry(id).or_insert_with(|| Guest {
                figure: Figure::new(Dress { model, ..Dress::default() }, stock),
                places: None,
                aims: None,
            });
        }

        let wanted: BTreeMap<ObjectId, (Dress, &Instance)> = snapshot
            .instances
            .iter()
            .filter(|instance| !extras.bent.contains(&instance.object))
            .filter_map(|instance| {
                let texture = Some(*extras.shells.get(&instance.object)?);
                let Instance { model, clips_of, .. } = *instance;
                Some((
                    instance.object,
                    (Dress { model, texture, environment: None, clips_of, is_shell: true }, instance),
                ))
            })
            .collect();
        self.shells.retain(|id, shell| {
            let stays = wanted.get(id).is_some_and(|(dress, _)| dress == shell.dress());
            if !stays {
                shell.leave(stock);
            }
            stays
        });
        for (id, (dress, instance)) in wanted {
            // It goes around the head as well, and what hangs on that, but not around weapons (K1 0x0069b870, 0x006a1220).
            let heads = instance.attachments.iter().filter(|worn| worn.follows);
            let heads: Vec<Attachment> = heads.map(|worn| wrapped(worn, dress.texture)).collect();
            self.shells.entry(id).or_insert_with(|| Figure::new(dress, stock)).wear(&heads, stock);
        }
    }

    pub(super) fn update(&mut self, stock: &mut Stock) {
        self.all_figures().for_each(|figure| figure.update(stock));
    }

    /// Everything among the guests that lamps shine on.
    pub(super) fn all_figures(&mut self) -> impl Iterator<Item = &mut Figure> {
        self.models.values_mut().map(|guest| &mut guest.figure).chain(self.shells.values_mut())
    }

    /// Brings the shield around somebody to the same moment as him.
    pub(super) fn pose_shell(&mut self, object: ObjectId, stance: &Stance<'_>, stock: &mut Stock) {
        if let Some(shell) = self.shells.get_mut(&object) {
            let shade = Shade { opacity: stance.shade.opacity, ..Shade::PLAIN };
            shell.pose(&Stance { shade, ..*stance }, stock);
        }
    }

    /// Brings the models to the moment of the frame, after everything that they hang on.
    pub(super) fn pose(
        &mut self,
        extras: &Extras,
        objects: &BTreeMap<ObjectId, Object>,
        moment: Moment,
        stock: &mut Stock,
    ) {
        let step = stock.step;
        // At the moment, and in the steps before and after it.
        let places = |seat: Seat| match seat {
            Seat::At(place) => Some([place; 3]),
            Seat::Flies(places) => Some(places),
            Seat::On { object, hook, turn } => {
                let Object { figure, places, .. } = objects.get(&object)?;
                figure.loaded()?;
                let [before, after] = [0, 1].map(|ahead| figure.hook_in(hook, step + ahead as u64, places[ahead]));
                let turned = |place: Affine3| match turn {
                    Some(turn) => Affine3::from_rotation_translation(turn, place.translation),
                    None => place,
                };
                Some([figure.hook(hook), before, after].map(turned))
            }
        };
        for extra in &extras.models {
            let Some(guest) = self.models.get_mut(&extra.id) else { continue };
            let there = places(extra.seat);
            guest.places = there.map(|[_, before, after]| [before, after]);
            guest.aims = extra.aim.and_then(places).map(|[_, before, after]| [before, after]);
            if let Some([now, _, ahead]) = there {
                let motions = &extra.motions;
                guest.figure.pose(&Stance { ahead, motions, ..Stance::at(now, moment) }, stock);
            }
        }
    }

    /// The models that are there, the shields not among them.
    pub(super) fn figures(&self) -> impl Iterator<Item = &Figure> {
        self.models.values().filter(|guest| guest.places.is_some()).map(|guest| &guest.figure)
    }

    pub(super) fn shells(&self) -> impl Iterator<Item = &Figure> {
        self.shells.values()
    }

    /// Calls `visit` with every model and what hangs on it, and where each is before the frame, or after it.
    pub(super) fn each_in<'a>(&'a self, step: u64, is_after: bool, visit: &mut impl FnMut(&'a Figure, Affine3)) {
        for guest in self.models.values() {
            if let Some(places) = guest.places {
                guest.figure.each_in(step, places[usize::from(is_after)], visit);
            }
        }
    }

    /// Where the beams of the models end before the frame, or after it.
    pub(super) fn aims(&self, is_after: bool) -> impl Iterator<Item = (FigureId, Affine3)> + '_ {
        self.models.values().filter_map(move |guest| Some((guest.figure.id(), guest.aims?[usize::from(is_after)])))
    }
}

/// Something that somebody wears, with a shield around it.
fn wrapped(worn: &Attachment, texture: Option<ResRef>) -> Attachment {
    let attachments = worn.attachments.iter().map(|worn| wrapped(worn, texture)).collect();
    Attachment { texture, environment: None, attachments, ..worn.clone() }
}

/// A turn that lets something look from one place at another, as far as that is possible while it stands upright (K1
/// 0x006a2e10).
pub(crate) fn turn_towards(from: Vec3, to: Vec3) -> Quat {
    let way = to - from;
    if way.length_squared() <= 1e-4 { Quat::IDENTITY } else { Quat::from_rotation_z((-way.x).atan2(way.y)) }
}
