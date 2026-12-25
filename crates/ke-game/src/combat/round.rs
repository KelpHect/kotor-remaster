use ke_frame::ObjectId;
use ke_reflect::Reflect;

/// How long a round lasts, in milliseconds (K1 0x004d5f70).
const ROUND: i32 = 3000;

/// How long an attack takes, whatever its clip is (K1 0x004d38b0).
pub(super) const ATTACK: i32 = 1500;

/// The three seconds in which a creature attacks, casts a power or uses an item.
///
/// Two who fight each other share them: first one is busy, then the other, and each waits for the other. While a creature
/// is busy its round stands still, and what that takes comes off its length (K1's `CSWSCombatRound`).
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "CombatRound")]
pub struct Round {
    running: Option<Running>,
    hold: Option<Hold>,
    /// The creature it is shared with. The first of the two remembers it when the round is over, and then only that one
    /// can start the next round between them.
    duel: Option<Duel>,
    /// The object the round is with. When that is gone, the round ends.
    with: ObjectId,
}

/// A round that has begun.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "RunningRound")]
struct Running {
    /// How long it has run, without the time in which it stood still.
    elapsed: i32,
    /// After how long it is over.
    length: i32,
    purpose: Purpose,
    /// Whether the creature has done what it can do in a round.
    has_acted: bool,
}

/// What a round is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "RoundPurpose")]
pub enum Purpose {
    /// Attacks.
    Attack,
    /// An attack that a script has written down to its end.
    Scripted,
    /// Casting a power or using an item.
    Deed {
        /// Whether the script for the end of a round doesn't run.
        is_silent: bool,
    },
}

/// What makes a round stand still.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "RoundHold")]
struct Hold {
    /// Who is busy.
    by: ObjectId,
    /// How much longer, in milliseconds. Below 0 it only waits for the other.
    left: i32,
    /// Whether only the end of the other's attack lets it go on.
    waits: bool,
}

/// Two creatures that take turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "CombatDuel")]
pub struct Duel {
    /// The other one.
    pub partner: ObjectId,
    /// Who goes first.
    pub role: Role,
}

/// The place of a creature in a duel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "CombatRole")]
pub enum Role {
    /// It goes first, and starts the rounds of both.
    First,
    /// It waits until the other is done.
    Second,
}

impl Role {
    /// The place of the other one.
    pub(super) fn other(self) -> Self {
        match self {
            Self::First => Self::Second,
            Self::Second => Self::First,
        }
    }
}

/// What becomes of a round when time passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    GoesOn,
    /// It is over, and the creature hears of it.
    Over,
}

impl Round {
    /// Starts a round with `target`. A round that runs is replaced; the caller has ended it if that has to be noticed.
    pub(super) fn begin(&mut self, me: ObjectId, target: ObjectId, duel: Option<Role>, purpose: Purpose) {
        let duel = duel.map(|role| Duel { partner: target, role });
        let with = if duel.is_some_and(|duel| duel.role == Role::First) { me } else { target };
        let running = Running { elapsed: 0, length: ROUND, purpose, has_acted: false };
        *self = Self { running: Some(running), hold: None, duel, with };
    }

    /// Ends it. Who it was shared with is remembered.
    pub(super) fn end(&mut self) -> Option<Purpose> {
        self.hold = None;
        self.running.take().map(|running| running.purpose)
    }

    /// Whether one runs.
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Whether the creature or the one it fights with is busy.
    pub fn is_held(&self) -> bool {
        self.hold.is_some()
    }

    /// Whether the creature has already attacked, cast or used something in the round that runs.
    pub fn has_acted(&self) -> bool {
        self.running.as_ref().is_some_and(|running| running.has_acted)
    }

    /// With whom the creature takes turns.
    pub fn duel(&self) -> Option<Duel> {
        self.duel
    }

    /// The object that has to exist for the round to go on.
    pub(super) fn with(&self) -> ObjectId {
        self.with
    }

    /// Notes that the round is for a power or an item.
    pub(super) fn set_purpose(&mut self, purpose: Purpose) {
        if let Some(running) = &mut self.running {
            running.purpose = purpose;
        }
    }

    pub(super) fn note_deed(&mut self) {
        if let Some(running) = &mut self.running {
            running.has_acted = true;
        }
    }

    /// Gives the creature its place beside another one before the round of both begins.
    pub(super) fn pair(&mut self, partner: ObjectId, role: Role) {
        self.duel = Some(Duel { partner, role });
    }

    /// The other one no longer takes turns with this creature.
    pub(super) fn part(&mut self) {
        (self.duel, self.hold) = (None, None);
    }

    /// Lets the round stand still for some milliseconds because `by` is busy. More of it adds up (K1 0x004d2920).
    pub(super) fn hold(&mut self, by: ObjectId, millis: i32) {
        let before = self.hold.map_or(0, |hold| hold.left.max(0));
        self.hold = Some(Hold { by, left: before + millis, waits: false });
    }

    /// Lets the round stand still until `by` is done with an attack that takes `millis`.
    pub(super) fn wait_for(&mut self, by: ObjectId, millis: i32) {
        self.hold = Some(Hold { by, left: millis, waits: true });
    }

    /// Lets it go on.
    pub(super) fn release(&mut self) {
        self.hold = None;
    }

    /// How long the creature is still busy, unless it waits for the other one.
    pub(super) fn busy_for(&self) -> Option<i32> {
        self.hold.filter(|hold| !hold.waits).map(|hold| hold.left)
    }

    /// Takes time off a hold. One that isn't for the other one ends by itself (K1 0x004d4e80).
    pub(super) fn wear_hold(&mut self, millis: i32) {
        if let Some(hold) = &mut self.hold {
            hold.left -= millis;
            if hold.left < 1 && !hold.waits {
                self.hold = None;
            }
        }
    }

    /// Lets the round run (K1 0x004d4c10).
    pub(super) fn run(&mut self, millis: i32) -> Outcome {
        let Some(running) = &mut self.running else { return Outcome::GoesOn };
        running.elapsed += millis;
        if running.elapsed >= running.length || running.elapsed < 0 { Outcome::Over } else { Outcome::GoesOn }
    }

    /// Takes `millis` off the length of the round, and as large a share off the time it has run (K1 0x004d3440).
    pub(super) fn shorten(&mut self, millis: i32) {
        let Some(running) = &mut self.running else { return };
        // A round that is almost over gets what is missing, up to a second.
        if (1..=1000).contains(&(millis - running.length)) {
            running.length = millis + 1;
        }
        let share = if running.length == 0 { 1.0 } else { f64::from(running.elapsed) / f64::from(running.length) };
        let rest = running.length - millis;
        running.elapsed = (f64::from(rest) * share) as i32;
        running.length = rest.max(0);
    }

    /// Whether something that takes `millis` still fits in, as far as `who` sees it (K1 0x004d2970). It may last a second
    /// longer than the round. While somebody else is busy nothing fits.
    pub(super) fn has_room(&self, who: ObjectId, millis: i32) -> bool {
        if self.hold.is_some_and(|hold| hold.by != who && hold.left > 0) {
            return false;
        }
        self.running.as_ref().is_none_or(|running| millis <= running.length - running.elapsed + 1000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: ObjectId = ObjectId::new(1);
    const YOU: ObjectId = ObjectId::new(2);

    fn begun(role: Option<Role>) -> Round {
        let mut round = Round::default();
        round.begin(ME, YOU, role, Purpose::Attack);
        round
    }

    /// Lets it run in steps of 100 ms, and gives back when it is over.
    fn length(round: &mut Round) -> i32 {
        (1..=100).find(|_| round.run(100) == Outcome::Over).map_or(0, |steps| steps * 100)
    }

    #[test]
    fn a_round_lasts_three_seconds() {
        assert_eq!(length(&mut begun(None)), 3000);
    }

    #[test]
    fn an_attack_takes_half_of_it() {
        let mut round = begun(None);
        round.hold(ME, ATTACK);
        round.shorten(ATTACK);
        assert_eq!((round.is_held(), round.busy_for()), (true, Some(1500)));
        round.wear_hold(1499);
        assert!(round.is_held());
        round.wear_hold(1);
        assert!(!round.is_held());
        assert_eq!(length(&mut round), 1500);
    }

    #[test]
    fn in_a_duel_nothing_is_left_after_both_attacks() {
        let mut round = begun(Some(Role::Second));
        round.shorten(ATTACK);
        round.shorten(ATTACK);
        assert_eq!(round.run(0), Outcome::Over);
    }

    #[test]
    fn who_waits_for_the_other_is_held_until_released() {
        let mut round = begun(Some(Role::Second));
        round.wait_for(YOU, ATTACK);
        round.wear_hold(5000);
        assert_eq!((round.is_held(), round.busy_for()), (true, None));
        round.release();
        assert!(!round.is_held());
    }

    #[test]
    fn time_that_has_passed_shrinks_with_the_round() {
        let mut round = begun(None);
        assert_eq!(round.run(1000), Outcome::GoesOn);
        round.shorten(ATTACK);
        assert_eq!(length(&mut round), 1000, "500 of 1500 have passed");
    }

    #[test]
    fn a_reaction_fits_while_nobody_else_is_busy_and_a_second_longer() {
        let mut round = begun(Some(Role::Second));
        round.wait_for(YOU, ATTACK);
        assert!(round.has_room(YOU, ATTACK) && !round.has_room(ME, ATTACK));
        round.release();
        round.run(2500);
        assert!(round.has_room(ME, ATTACK));
        round.run(1);
        assert!(!round.has_room(ME, ATTACK));
        assert!(Round::default().has_room(ME, ATTACK), "someone without a round is free");
    }

    #[test]
    fn who_went_first_is_remembered_after_the_round() {
        let mut round = begun(Some(Role::First));
        assert_eq!(round.end(), Some(Purpose::Attack));
        assert_eq!(round.duel(), Some(Duel { partner: YOU, role: Role::First }));
        assert!(!round.is_running() && !round.has_acted());
        assert_eq!(round.end(), None);
        round.part();
        assert_eq!(round.duel(), None);
    }
}
