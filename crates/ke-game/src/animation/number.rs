use ke_formats::Game;
use ke_reflect::Reflect;

/// Something a body can do, by the number that the rules of the original use for it.
///
/// From 10000 on, a number means the same for everybody, and each body has a clip of its own for it, which depends on
/// its kind and on what it holds. Below 1000 it is a row of `animations.2da` and so one certain clip. Those between are the
/// numbered clips of cutscenes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub struct Animation(pub u16);

macro_rules! animations {
    ($($(#[$doc:meta])* $name:ident = $number:literal;)+) => {
        impl Animation {
            $($(#[$doc])* pub const $name: Self = Self($number);)+
        }
    };
}

animations! {
    /// A placeable opens.
    LID_OPENS = 312;
    /// A placeable closes.
    LID_SHUTS = 313;
    /// A door opens to one side.
    DOOR_OPENS = 334;
    /// A door opens to the other side.
    DOOR_OPENS_OTHER_WAY = 335;
    /// A door closes from the one side.
    DOOR_SHUTS = 336;
    /// A door closes from the other side.
    DOOR_SHUTS_OTHER_WAY = 337;
    /// Standing about. A creature that is stunned, asleep or dead does that instead, see [`Ambient`](super::Ambient).
    PAUSE = 10000;
    /// Standing ready to fight.
    READY = 10001;
    /// Walking.
    WALK = 10002;
    /// Walking backwards.
    WALK_BACK = 10003;
    /// Running.
    RUN = 10004;
    /// Lying dead on the back.
    DEAD = 10006;
    /// Lying dead on the face.
    DEAD_ON_FACE = 10008;
    /// An attack. Which clip it is depends on much more than the number.
    ATTACK = 10009;
    /// Avoiding a blow.
    DODGE = 10011;
    /// Parrying a blow.
    PARRY = 10012;
    /// Being hit.
    DAMAGE = 10014;
    /// Casting a power with the hand held out: the gesture and then its loop.
    CAST = 10015;
    /// See [`CAST`](Self::CAST).
    CAST_LOOP = 10017;
    /// Casting a power with both hands up.
    CAST_UP = 10016;
    /// See [`CAST_UP`](Self::CAST_UP).
    CAST_UP_LOOP = 10018;
    /// The loop of a third way of casting.
    CAST_WIDE_LOOP = 10019;
    /// K2: crushing somebody with the Force.
    CRUSH = 10415;
    /// K2: getting furious.
    FURY = 10414;
    /// K2: a beast that gets furious.
    MONSTER_FURY = 279;
    /// A closed door.
    CLOSED = 10022;
    /// Convulsions.
    SPASM = 10023;
    /// Mocking somebody.
    TAUNT = 10028;
    /// Greeting somebody.
    GREETING = 10029;
    /// Listening to somebody.
    LISTEN = 10030;
    /// Kneeling in prayer.
    WORSHIP = 10032;
    /// Kneeling in meditation.
    MEDITATE = 10033;
    /// Saluting.
    SALUTE = 10034;
    /// Bowing.
    BOW = 10035;
    /// Talking.
    TALK = 10038;
    /// Talking and pleading.
    TALK_PLEADING = 10039;
    /// Talking with force.
    TALK_FORCEFUL = 10040;
    /// Talking and laughing.
    TALK_LAUGHING = 10041;
    /// Talking sadly.
    TALK_SAD = 10042;
    /// Cheering.
    VICTORY = 10044;
    /// A door that is open to one side.
    OPEN_ONE_WAY = 10050;
    /// A door that is open to the other side.
    OPEN_OTHER_WAY = 10051;
    /// Standing about in another way.
    PAUSE_OTHER = 10052;
    /// A look to the left.
    LOOK_LEFT = 10053;
    /// A look to the right.
    LOOK_RIGHT = 10054;
    /// Scratching the head.
    SCRATCH_HEAD = 10055;
    /// Being bored.
    BORED = 10056;
    /// Being tired.
    TIRED = 10057;
    /// Swaying: drunk, poisoned or stunned.
    DIZZY = 10058;
    /// Picking something up from the ground.
    GET_LOW = 10059;
    /// Taking something from a table.
    GET_MIDDLE = 10060;
    /// Waiting for the thrown lightsaber to come back.
    THROW_SABER_LOOP = 10061;
    /// Giving oneself an injection.
    INJECT = 10070;
    /// A door or placeable that is broken for good.
    DESTROYED = 10072;
    /// A placeable that is switched on.
    ON = 10073;
    /// A placeable that is switched off.
    OFF = 10074;
    /// A placeable that is open.
    OPEN = 10075;
    /// A placeable that is closed.
    SHUT = 10076;
    /// Standing about with less than a fifth of the hit points.
    PAUSE_INJURED = 10092;
    /// Walking with less than a fifth of the hit points.
    WALK_INJURED = 10093;
    /// Running with less than a fifth of the hit points.
    RUN_INJURED = 10094;
    /// Lying where the wind of a power has thrown one.
    WHIRLWIND = 10117;
    /// A droid that is shut down.
    DISABLED = 10118;
    /// Flirting.
    FLIRT = 10120;
    /// Working at a computer.
    USE_COMPUTER_LOOP = 10121;
    /// Dancing.
    DANCE = 10122;
    /// Dancing in another way.
    DANCE_OTHER = 10123;
    /// Being horrified.
    HORROR = 10124;
    /// Using a computer.
    USE_COMPUTER = 10125;
    /// A wave of the hand that changes a mind.
    PERSUADE = 10126;
    /// Switching something on at the wrist.
    ACTIVATE = 10127;
    /// Picking the lock of a door.
    UNLOCK_DOOR = 10128;
    /// Throwing something far.
    THROW_HIGH = 10129;
    /// Throwing something low.
    THROW_LOW = 10130;
    /// Picking the lock of a container.
    UNLOCK_CONTAINER = 10131;
    /// Disarming a mine.
    DISABLE_MINE = 10132;
    /// Sneaking.
    SNEAK = 10133;
    /// Recovering a mine from a door.
    RECOVER_FROM_DOOR = 10134;
    /// Recovering a mine from a container.
    RECOVER_FROM_CONTAINER = 10135;
    /// Putting on something.
    EQUIP = 10136;
    /// Sleeping.
    SLEEP = 10137;
    /// Being paralysed.
    PARALYZED = 10138;
    /// Lying on the back.
    PRONE = 10139;
    /// Laying a mine.
    SET_MINE = 10140;
    /// Taking up a mine.
    RECOVER_MINE = 10141;
    /// Opening something with a switch.
    OPERATE = 10142;
    /// Warding off a power.
    WARD_OFF = 10145;
    /// Standing about in another way for a moment.
    PAUSE_BRIEFLY = 10147;
    /// Being choked.
    CHOKE = 10150;
    /// Standing about in a third way.
    PAUSE_THIRD = 10151;
    /// Welding.
    WELD = 10152;
    /// A door that is broken from the start and only scenery.
    BUSTED = 10153;
    /// A mine that lies hidden.
    MINE_HIDDEN = 10143;
    /// A mine that somebody has found.
    MINE_FOUND = 10144;
    /// A mine that goes off. The original names the row in its table (K1 0x0064f960).
    MINE_BURSTS = 348;
    /// A mine that somebody folds up.
    MINE_FOLDS = 349;
    /// Talking with pain.
    TALK_INJURED = 10154;
    /// Listening with pain.
    LISTEN_INJURED = 10155;
    /// Lying dead as one fell when one was lying already.
    DEAD_PRONE = 10156;
    /// A flourish with the weapon while one goes on with what one does.
    FLOURISH = 10157;
    /// A flourish of somebody who stands still.
    FLOURISH_STANDING = 10158;
    /// Treating somebody's wounds.
    TREAT_INJURED = 10159;
    /// Treating somebody's wounds for as long as it takes.
    TREAT_INJURED_LOOP = 10160;
    /// Catching the thrown lightsaber.
    CATCH_SABER = 10161;
    /// Throwing the lightsaber.
    THROW_SABER = 10162;
    /// Talking angrily on one's knees.
    KNEEL_TALK_ANGRY = 10163;
    /// Talking sadly on one's knees.
    KNEEL_TALK_SAD = 10164;
    /// Falling down.
    FALL = 10219;
    /// Falling on the face.
    FALL_ON_FACE = 10220;
    /// Dying, with a fall on the back.
    DIE = 10221;
    /// Dying, with a fall on the face.
    DIE_ON_FACE = 10222;
    /// Getting up again from the dead.
    GET_UP = 10223;
    /// Getting up again from the face.
    GET_UP_FROM_FACE = 10224;
    /// Going down on one's knees.
    KNEEL = 10237;
    /// Getting up from one's knees, which is the same clip backwards.
    STAND_UP = 10238;
    /// Drawing the weapon.
    DRAW = 10246;
    /// Getting up from one's knees after talking there, which is another clip backwards.
    STAND_UP_OTHER = 10271;
    /// Deflecting a shot.
    DEFLECT = 10300;
    /// Deflecting a shot in another way.
    DEFLECT_OTHER = 10301;
    /// Twitching from a hit while one goes on with what one does.
    FLINCH = 10302;
    /// Lying after a fall.
    KNOCKED_DOWN = 10400;
    /// Being pushed back by a power.
    PUSHED = 10401;
    /// Lying after a fall by a power.
    THROWN_DOWN = 10402;
    /// Firing a grenade or a rocket from the wrist. Only K2.
    FIRE_LAUNCHER = 10417;
    /// Casting a power with the third gesture.
    CAST_WIDE = 11000;
    /// Cutting a door open with a lightsaber. Only K2.
    CUT_DOOR = 10429;
    /// Rolling over the shoulder on the way. Only K2.
    DIVE_ROLL = 10509;
    /// A droid that uses its utility.
    DROID_CAST = 11001;
    /// See [`DROID_CAST`](Self::DROID_CAST).
    DROID_CAST_LOOP = 11002;
}

/// What decides which clip a body has for an [`Animation`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stance {
    /// Whether it moves like a person. All others have the clips of creatures.
    pub person: bool,
    /// What it holds.
    pub wield: Wield,
    /// Whether its weapons are out. Then it walks and runs with them in another way.
    pub drawn: bool,
    /// Whether it is so slow that running looks like walking.
    pub slow: bool,
    /// Whether all it holds are lightsabers. Only K2 asks.
    pub sabers: bool,
    /// Whether it fights without weapons in the way of the Echani. Only K2 asks.
    pub echani: bool,
}

/// What two hands hold, as far as it changes how one moves (K1 0x00613710, K2 0x0076d590).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[repr(u8)]
pub enum Wield {
    /// Something that doesn't go together, such as a weapon in the left hand only.
    #[default]
    Other = 0,
    /// A stun baton.
    Baton = 1,
    /// One blade.
    Blade = 2,
    /// A weapon for both hands, such as a staff.
    TwoHanded = 3,
    /// A blade in each hand.
    TwoBlades = 4,
    /// A pistol.
    Pistol = 5,
    /// A pistol in each hand.
    TwoPistols = 6,
    /// A rifle.
    Rifle = 7,
    /// Nothing.
    Unarmed = 8,
    /// A heavy weapon.
    Heavy = 9,
}

impl Wield {
    /// The class of what the hands hold, by the `weaponwield` of the items in `baseitems.2da`.
    pub fn new(right: Option<i32>, left: Option<i32>) -> Self {
        match (right, left) {
            (None, None) => Self::Unarmed,
            (Some(1), None) => Self::Baton,
            (Some(2), None) => Self::Blade,
            (Some(3), None) => Self::TwoHanded,
            (Some(4), None) => Self::Pistol,
            (Some(5), None) => Self::Rifle,
            (Some(6), None) => Self::Heavy,
            (Some(_), Some(2)) => Self::TwoBlades,
            (Some(_), Some(4)) => Self::TwoPistols,
            _ => Self::Other,
        }
    }
}

impl Animation {
    /// The row of `animations.2da` with the clip that a creature has for this (K1 0x0069f650, K2 0x00863650). A number that
    /// means nothing to the creature stays itself, and no such row exists.
    pub(crate) fn row(self, game: Game, stance: Stance) -> u16 {
        let row = if stance.person { self.person_row(game, stance) } else { self.creature_row(game, stance) };
        row.unwrap_or(self.0)
    }

    fn person_row(self, game: Game, stance: Stance) -> Option<u16> {
        use Wield::{Baton, Blade, Heavy, Pistol, Rifle, TwoBlades, TwoHanded, TwoPistols, Unarmed};
        let Stance { wield, drawn, slow, sabers, echani, .. } = stance;
        let k2 = game == Game::K2;
        // The row for each way to hold weapons.
        let by_wield = |rows: &[(Wield, u16)]| rows.iter().find(|(with, _)| *with == wield).map(|(_, row)| *row);
        let deflect = |rows: [u16; 4]| match wield {
            Blade | TwoHanded | TwoBlades if !k2 || sabers => {
                by_wield(&[(Blade, rows[0]), (TwoHanded, rows[1]), (TwoBlades, rows[2])])
            }
            Unarmed if k2 && echani => Some(rows[3]),
            _ if k2 => Some(455),
            _ => None,
        };
        Some(match self.0 {
            10000 | 10149 => 6,
            10001 | 10148 if k2 && echani && wield == Unarmed => 535,
            10001 | 10148 => by_wield(&[
                (Baton, 92),
                (Blade, 133),
                (TwoHanded, 174),
                (TwoBlades, 215),
                (Pistol, 223),
                (TwoPistols, 237),
                (Rifle, 245),
                (Heavy, 245),
                (Unarmed, 249),
            ])?,
            10002 | 10003 => match wield {
                Blade if drawn => 338,
                TwoBlades if drawn => 339,
                TwoHanded if drawn => 341,
                Rifle | Heavy => 340,
                _ => 0,
            },
            10004 => match wield {
                _ if slow => 0,
                Blade if drawn => 345,
                TwoBlades if drawn => 3,
                TwoHanded if drawn => 343,
                Rifle | Heavy => 342,
                _ => 2,
            },
            10005 | 10007 if k2 => 85,
            10006 => 81,
            10008 => 83,
            10009 | 10109 => 300,
            10011 => 302,
            10012 => 301,
            10014 | 10077 => 303,
            10015 => 62,
            10016 => 64,
            10017 => 63,
            10018 => 65,
            10019 => 67,
            10021 if k2 => 310,
            10022 if k2 => 333,
            10023 => 77,
            10028 => 33,
            10029 => 31,
            10030 => 18,
            10032 | 10033 => 24,
            10034 => 16,
            10035 => 19,
            10038 => 25,
            10039 => 27,
            10040 => 26,
            10041 => 29,
            10042 => 28,
            10044 => 17,
            10052 => 7,
            10053 => 11,
            10054 => 10,
            10055 => 12,
            10056 => 13,
            10057 => 14,
            10058 => 15,
            10059 => 40,
            10060 => 41,
            10061 => 70,
            10070 => 37,
            10092 => 8,
            10093 => 1,
            10094 => {
                if slow {
                    1
                } else {
                    4
                }
            }
            10117 => 75,
            10118 => 270,
            10120 => 32,
            10121 => 44,
            10122 => 53,
            10123 => 54,
            10124 => 74,
            10125 => 43,
            10126 => 68,
            10127 | 10136 => 38,
            10128 | 10134 => 47,
            10129 => 57,
            10130 => 58,
            10131 | 10135 => 48,
            10132 | 10141 => 51,
            10165 if k2 => 51,
            10133 => 5,
            10137 => 76,
            10138 => 78,
            10139 => 79,
            10140 => 52,
            10142 => 346,
            10145 => 355,
            10147 => 357,
            10150 => 72,
            10151 => 359,
            10152 => 360,
            10154 => 370,
            10155 => 371,
            10156 => 375,
            10157 if k2 => by_wield(&[
                (Blade, 377),
                (TwoHanded, 378),
                (TwoBlades, 376),
                (Pistol, 473),
                (TwoPistols, 474),
                (Rifle, 475),
                (Heavy, 476),
            ])?,
            10157 => by_wield(&[(Blade, 377), (TwoHanded, 378), (TwoBlades, 376)])?,
            10158 if k2 => by_wield(&[
                (Blade, 132),
                (TwoHanded, 173),
                (TwoBlades, 214),
                (Pistol, 222),
                (TwoPistols, 236),
                (Rifle, 244),
                (Heavy, 244),
            ])?,
            10158 => by_wield(&[(Blade, 132), (TwoHanded, 173), (TwoBlades, 214)])?,
            10159 => 34,
            10160 => 35,
            10161 => 71,
            10162 => 69,
            10163 => 384,
            10164 => 385,
            10219 | 10220 => 85,
            10221 => 80,
            10222 => 82,
            10223 => 381,
            10224 => 382,
            10237 | 10238 => 23,
            10246 if k2 && echani && wield == Unarmed => 534,
            10246 if wield == Unarmed => 373,
            10246 => draw(wield)?,
            10271 => 383,
            10300 if k2 => deflect([109, 150, 191, 492])?,
            10300 => deflect([109, 151, 192, 0])?,
            10301 => deflect([110, 151, 192, 493])?,
            10302 if k2 && echani && wield == Unarmed => 526,
            // The one for a two-handed weapon and the one for two blades have changed places.
            10302 => by_wield(&[
                (Blade, 124),
                (TwoHanded, 206),
                (TwoBlades, 165),
                (Pistol, 220),
                (TwoPistols, 234),
                (Rifle, 242),
                (Heavy, 242),
                (Unarmed, 280),
            ])?,
            10400 | 10402 => 84,
            10401 => 115,
            10403..=10413 if k2 => 462 + self.0 - 10403,
            10414 if k2 => 461,
            10415 if k2 => 459,
            10416 if k2 => 460,
            10417 if k2 => 536,
            10418 if k2 => 457,
            10419 if k2 => 458,
            10424..=10428 if k2 => 316 + self.0 - 10424,
            10429 if k2 => by_wield(&[(Blade, 389), (TwoHanded, 390), (TwoBlades, 391)])?,
            10499 if k2 => 557,
            10500 if k2 => 558,
            10501 if k2 => 560,
            10503..=10511 if k2 => 561 + self.0 - 10503,
            11000 => 66,
            11001 if k2 => 537,
            11002 if k2 => 538,
            11001 => 392,
            11002 => 393,
            _ => return None,
        })
    }

    fn creature_row(self, game: Game, stance: Stance) -> Option<u16> {
        let k2 = game == Game::K2;
        Some(match self.0 {
            10000 | 10055..=10058 | 10092 | 10149 => 256,
            10001 | 10148 => 278,
            10002 | 10003 | 10084 | 10133 => 253,
            10004 | 10094 => {
                if stance.slow {
                    253
                } else {
                    255
                }
            }
            10006 | 10008 | 10156 => 275,
            10009 | 10109 => 300,
            10011 => 302,
            10012 => 301,
            10014 | 10077 | 10302 => 280,
            10015 | 10016 => 379,
            10021 if k2 => 310,
            10022 if k2 => 333,
            10023 => 268,
            10028 => 263,
            10030 | 10155 => 18,
            10038..=10042 => 261,
            10044 => 260,
            10052 => 257,
            10053 => 258,
            10054 => 259,
            10074 => 299,
            10093 => 254,
            10117 => 266,
            10118 => 270,
            10124 => 74,
            10125 => 43,
            10137 => 267,
            10138 => 269,
            10142 => 346,
            10147 => 358,
            10150 => 264,
            10152 => 369,
            10154 => 372,
            10219 | 10220 => 272,
            10221 | 10222 => 274,
            10223 | 10224 => 273,
            10246 => draw(stance.wield)?,
            10400 | 10402 => 271,
            10401 => 115,
            10416 if k2 => 460,
            11000 => 380,
            11001 if k2 => 537,
            11002 if k2 => 538,
            11001 => 392,
            11002 => 393,
            _ => return None,
        })
    }

    /// Whether it takes the body somewhere else (K1 0x004cae60).
    pub(crate) fn is_walk(self) -> bool {
        matches!(self.0, 10002..=10004 | 10078 | 10079 | 10084..=10087 | 10093 | 10094 | 10133)
    }

    /// The clip of a cutscene that a number stands for, such as `cut012w` (K1 0x0069e620).
    pub(crate) fn of_cutscene(self) -> Option<(u16, &'static str)> {
        Some(match self.0 {
            1000..=1127 => (self.0 - 999, ""),
            1200..=1327 => (self.0 - 1199, "w"),
            1400..=1527 => (self.0 - 1399, "l"),
            1600..=1727 => (self.0 - 1599, "wl"),
            _ => return None,
        })
    }

    /// Whether the clip moves the body through the whole area instead of around its own place (K1 0x0063c470).
    pub(crate) fn is_out_of_place(self) -> bool {
        self.of_cutscene().is_some_and(|(_, suffix)| suffix.starts_with('w'))
    }
}

/// The row for drawing a weapon.
fn draw(wield: Wield) -> Option<u16> {
    Some(match wield {
        Wield::Baton => 91,
        Wield::Blade => 132,
        Wield::TwoHanded => 173,
        Wield::TwoBlades => 214,
        Wield::Pistol => 222,
        Wield::TwoPistols => 236,
        Wield::Rifle | Wield::Heavy => 244,
        Wield::Other | Wield::Unarmed => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The original's own function (K1 0x0069f650, K2 0x00863650) gave the rows with these checksums, run for every number,
    /// weapon and manner.
    #[test]
    fn every_animation_has_the_row_of_the_original() {
        use Wield::*;
        let wields = [Other, Baton, Blade, TwoHanded, TwoBlades, Pistol, TwoPistols, Rifle, Unarmed, Heavy];
        let checksum = |game| {
            let mut sum = 0xcbf2_9ce4_8422_2325_u64;
            for (person, wield) in [false, true].iter().flat_map(|person| wields.map(|wield| (*person, wield))) {
                // The first game doesn't ask for the last two.
                for bits in (0..16).step_by(if game == Game::K1 { 4 } else { 1 }) {
                    let [drawn, slow, sabers, echani] = [8, 4, 2, 1].map(|bit| bits & bit != 0);
                    let stance = Stance { person, wield, drawn, slow, sabers, echani };
                    for number in (10000..10600).chain(11000..=11002) {
                        for byte in Animation(number).row(game, stance).to_le_bytes() {
                            sum = (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
                        }
                    }
                }
            }
            sum
        };
        assert_eq!([Game::K1, Game::K2].map(checksum), [0x2c07_b811_8f27_c11e, 0xd5bd_64c3_e164_8319]);
    }
}
