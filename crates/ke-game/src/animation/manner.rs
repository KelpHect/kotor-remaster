use ke_reflect::Reflect;

use super::Animation;
use super::body::{Body, Kind};
use super::gait::Stand;
use super::hands::Hands;
use super::number::Stance;
use super::state::{Moment, State};
use crate::clock::Time;
use crate::content::Content;
use crate::random::Random;

/// How a creature holds itself when nothing is asked of it.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Manner {
    /// What it does instead of standing about.
    pub ambient: Ambient,
    /// Whether it stands ready for a fight, with its weapons out.
    pub(super) is_ready: bool,
    /// Whether it sneaks and hides from others.
    pub sneaks: bool,
    /// Whether its picture hides.
    pub(super) is_veiled: bool,
    /// What it holds.
    pub(crate) hands: Hands,
    /// Where its picture is and which way it looks.
    pub(crate) stand: Stand,
    /// When it whirled its weapon last.
    pub(super) whirled: Option<Time>,
    /// When it began to stand about.
    idle_since: Time,
    /// For how many milliseconds it stands about before it does something with its head or its arms. 0 before it stood
    /// about for the first time.
    patience: u32,
}

/// What a creature does instead of standing about, by the number that saved games have for it. Effects cause it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[repr(u8)]
pub enum Ambient {
    /// Nothing but standing about.
    #[default]
    None = 0,
    /// It sways, because it is stunned or confused.
    Dizzy = 2,
    /// It lies dead on its face.
    DeadOnFace = 3,
    /// It lies dead on its back.
    Dead = 4,
    /// It is choked.
    Choked = 5,
    /// It is in a whirlwind.
    InWhirlwind = 6,
    /// It is horrified.
    Horrified = 7,
    /// It is a droid without power.
    Disabled = 8,
    /// It has been thrown down.
    KnockedDown = 9,
    /// It is pushed back.
    Pushed = 10,
    /// It sleeps.
    Asleep = 11,
    /// It can't move.
    Paralyzed = 12,
    /// It lies where a power has thrown it.
    ThrownDown = 13,
    /// It lies dead as it was lying already.
    DeadProne = 14,
    /// It lies on its back. Only K2.
    Prone = 15,
    /// It is crushed by a power. Only K2.
    Crushed = 16,
    /// It meditates. Only K2.
    Meditating = 17,
}

impl Ambient {
    /// The one with this number. Numbers that nobody uses stand for nothing.
    pub fn from_number(number: u8) -> Self {
        use Ambient::*;
        const ALL: [Ambient; 16] = [
            Dizzy,
            DeadOnFace,
            Dead,
            Choked,
            InWhirlwind,
            Horrified,
            Disabled,
            KnockedDown,
            Pushed,
            Asleep,
            Paralyzed,
            ThrownDown,
            DeadProne,
            Prone,
            Crushed,
            Meditating,
        ];
        ALL.into_iter().find(|ambient| *ambient as u8 == number).unwrap_or_default()
    }

    /// How it looks (K1 0x004f0d70, K2 0x0056d350).
    fn animation(self) -> Option<Animation> {
        Some(match self {
            Self::None => return None,
            Self::Dizzy => Animation::DIZZY,
            Self::DeadOnFace => Animation::DEAD_ON_FACE,
            Self::Dead => Animation::DEAD,
            Self::Choked => Animation::CHOKE,
            Self::InWhirlwind => Animation::WHIRLWIND,
            Self::Horrified => Animation::HORROR,
            Self::Disabled => Animation::DISABLED,
            Self::KnockedDown => Animation::KNOCKED_DOWN,
            Self::Pushed => Animation::PUSHED,
            Self::Asleep => Animation::SLEEP,
            Self::Paralyzed => Animation::PARALYZED,
            Self::ThrownDown => Animation::THROWN_DOWN,
            Self::DeadProne => Animation::DEAD_PRONE,
            Self::Prone => Animation::PRONE,
            Self::Crushed => Animation(10416),
            Self::Meditating => Animation(10418),
        })
    }
}

impl Manner {
    /// The manner of a creature that comes from a file, where `ambient` is a number.
    pub(crate) fn stored(ambient: u8) -> Self {
        Self { ambient: Ambient::from_number(ambient), ..Self::default() }
    }

    /// How its weapons change the way in which it moves.
    pub(crate) fn stance(&self, content: &Content) -> Stance {
        self.hands.stance(content)
    }

    /// Whether it stands ready for a fight, with its weapons out.
    pub fn is_ready(&self) -> bool {
        self.is_ready
    }

    /// What a creature does when the rules want this of it (K1 0x004f0d70).
    pub(super) fn show(&self, animation: Animation, is_wounded: bool) -> Animation {
        match animation {
            Animation::PAUSE | Animation::READY => {
                let standing = if self.is_ready { Animation::READY } else { Animation::PAUSE };
                self.ambient.animation().unwrap_or(standing)
            }
            Animation::WALK if is_wounded => Animation::WALK_INJURED,
            Animation::RUN if is_wounded => Animation::RUN_INJURED,
            Animation::WALK | Animation::RUN if self.sneaks => Animation::SNEAK,
            other => other,
        }
    }

    /// Whether it has something to do by itself.
    pub(super) fn is_due(&self, state: &State, now: Time) -> bool {
        state.now() == Animation::PAUSE && now.since(self.idle_since) >= self.patience.into()
    }

    /// What a creature does by itself: it shows that it is wounded, and looks around when it has stood about for long
    /// (K1 0x0061a980, 0x0061ad60).
    pub(super) fn advance(
        &mut self,
        state: &mut State,
        now: Moment,
        body: &Body<'_>,
        is_wounded: bool,
        random: &mut Random,
    ) {
        if state.now() == Animation::READY && !self.is_ready {
            state.turn_to(Animation::PAUSE, now, body);
        }
        if is_wounded && body.traits(state.now()).pause && state.now() != Animation::CHOKE {
            state.turn_to(Animation::PAUSE_INJURED, now, body);
        }
        if self.patience == 0 {
            // Not all of them get bored at the same time (K1 0x00616a20).
            (self.idle_since, self.patience) = (now.time, 30_000 * (random.below(4) + 2) as u32);
        }
        if state.now() != Animation::PAUSE {
            self.idle_since = now.time;
        } else if now.time.since(self.idle_since) >= self.patience.into() {
            let is_person = matches!(body.kind, Kind::Creature(stance) if stance.person);
            let gesture = match (is_person, random.below(if is_person { 7 } else { 5 })) {
                (_, 0) => Animation::LOOK_LEFT,
                (_, 1) => Animation::LOOK_RIGHT,
                (true, 2) => Animation::SCRATCH_HEAD,
                (true, 3) => Animation::BORED,
                _ => Animation::PAUSE_BRIEFLY,
            };
            state.once(gesture, now, body);
            self.idle_since = now.time;
            self.patience = 5000 * (random.below(4) + 3) as u32;
        }
    }
}
