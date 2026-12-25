//! Mines: what the kinds of them are like, how hard they are to notice and to take away, and how a try at one ends.

use ke_formats::{Game, ResRef, TwoDa};
use ke_reflect::Reflect;

use crate::Dice;
use crate::table::{Source, TableError};

/// What the tables say about mines.
#[derive(Clone, Debug)]
pub struct TrapRules {
    game: Game,
    kinds: Vec<TrapKind>,
    radius: f32,
}

/// A kind of mine: a row of `traps.2da`.
#[derive(Clone, Debug, PartialEq)]
pub struct TrapKind {
    /// The script for mines that have none of their own for going off.
    pub script: Option<ResRef>,
    /// What it takes to lay one.
    pub set_dc: i32,
    /// What it takes to notice one that belongs to an area. For others it is added to the roll of whoever laid it.
    pub detect_modifier: i32,
    /// The same for making it harmless.
    pub disarm_modifier: i32,
    /// The number of the text with its name.
    pub name: Option<u32>,
    /// The item that one lays, and gets back for taking a mine along.
    pub item: Option<ResRef>,
    /// What it looks like.
    pub model: Option<ResRef>,
    /// What is heard when it goes off.
    pub explosion: Option<ResRef>,
}

/// What somebody wants to do with a mine that others have laid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum TrapWork {
    /// Make it harmless. Nothing stays of it.
    Disable,
    /// Take it along.
    Recover,
    /// Mark it, so that everybody sees it.
    Flag,
}

/// How a try at a mine ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrapTry {
    /// What the roll and the rank together had to be.
    pub needed: i32,
    /// Whether it worked.
    pub is_done: bool,
    /// Whether the mine goes off.
    pub sets_off: bool,
}

/// How somebody moves who looks for mines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// It stands still, and sees far.
    Still,
    /// It walks, or does something else.
    Moving,
    /// It runs.
    Running,
}

impl Pace {
    /// How often somebody looks, in milliseconds (K1 0x004fa390).
    pub fn interval(self) -> u64 {
        if self == Self::Still { 100 } else { 3000 }
    }

    /// How far, in metres.
    pub fn sight(self) -> f32 {
        if self == Self::Still { 20.0 } else { 3.0 }
    }
}

impl TrapRules {
    pub(crate) fn read<F: FnMut(&str) -> Option<TwoDa>>(
        game: Game,
        source: &mut Source<F>,
    ) -> Result<Self, TableError> {
        const RADIUS: usize = 17;
        let (table, ranges) = (source.table("traps")?, source.table("ranges")?);
        let names = ["trapscript", "resref", "model", "explosionsound"].map(|name| table.column(name));
        let [script, item, model, explosion] = names;
        let (script, item, model, explosion) = (script?, item?, model?, explosion?);
        let numbers = ["setdc", "detectdcmod", "disarmdcmod", "trapname"].map(|name| table.column(name));
        let [set_dc, detect, disarm, name] = numbers;
        let (set_dc, detect, disarm, name) = (set_dc?, detect?, disarm?, name?);
        let kind = |row: usize| TrapKind {
            script: script.text(row).and_then(ResRef::new),
            set_dc: set_dc.int(row),
            detect_modifier: detect.int(row),
            disarm_modifier: disarm.int(row),
            name: name.find(row).and_then(|number| u32::try_from(number).ok()),
            item: item.text(row).and_then(ResRef::new),
            model: model.text(row).and_then(ResRef::new),
            explosion: explosion.text(row).and_then(ResRef::new),
        };
        // K1 0x0058eae0.
        let radius = ranges.column("primaryrange")?.find_float(RADIUS).unwrap_or(1.0);
        Ok(Self { game, kinds: (0..table.rows()).map(kind).collect(), radius })
    }

    /// The kind of mine with this number.
    pub fn kind(&self, row: u8) -> Option<&TrapKind> {
        self.kinds.get(usize::from(row))
    }

    /// How near one has to come to the middle of a mine to set it off, in metres.
    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// How hard something about a mine is in a game that is easy (0), normal (1) or hard (2). Only K2 makes a difference
    /// (K2 0x0061fa00, 0x0061fa90).
    pub fn difficulty(&self, own: i32, game: u8) -> i32 {
        let handicap = match game {
            _ if self.game == Game::K1 => return own,
            0 => -5,
            2 => 5,
            _ => 0,
        };
        (own + handicap).max(1)
    }

    /// The die for noticing a mine, to which the rank in awareness is added (K1 0x004fa390, K2 0x0056c310).
    pub fn look(&self, pace: Pace, dice: &mut impl Dice) -> i32 {
        let roll = dice.roll(1, 10);
        match pace {
            Pace::Still => roll + 10,
            Pace::Running if self.game == Game::K2 => roll - 5,
            Pace::Moving | Pace::Running => roll,
        }
    }

    /// How a try at a mine ends for a roll and a rank in demolitions that make `total` together. `difficulty` is what it takes
    /// to make the mine harmless (K1 0x00519570, 0x00518c40, 0x0050e400, K2 0x005b43c0, 0x005b3380, 0x005b2c10).
    pub fn attempt(&self, work: TrapWork, difficulty: i32, total: i32) -> TrapTry {
        let needed = match work {
            TrapWork::Disable => difficulty,
            TrapWork::Recover => difficulty + 10,
            TrapWork::Flag => difficulty - 5,
        }
        .max(1);
        // Nobody can make the worst ones harmless, but take them along he could.
        let hardest = if self.game == Game::K1 { 35 } else { 65 };
        let is_done = total >= needed && (work != TrapWork::Disable || needed <= hardest);
        let sets_off = match work {
            TrapWork::Disable => !is_done && total < needed - 10,
            TrapWork::Recover => total < needed - 5,
            TrapWork::Flag => false,
        };
        TrapTry { needed, is_done, sets_off }
    }

    /// What the party learns from taking a mine away that needed so much, when the player has this level. In K1 only scripts
    /// give something for it (K2 0x005b43c0, 0x005b3380).
    pub fn experience(&self, needed: i32, level: u8) -> i32 {
        let level = i32::from(level);
        match self.game {
            Game::K1 => 0,
            Game::K2 if needed >= level + 20 => 15 * level,
            Game::K2 => 10 * level,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{dice, k2_tables, tables};

    fn rules(game: Game) -> TrapRules {
        let find = if game == Game::K1 { tables } else { k2_tables };
        TrapRules::read(game, &mut Source::new(find)).expect("the made-up tables are whole")
    }

    #[test]
    fn a_kind_is_what_its_row_says() {
        let rules = rules(Game::K1);
        let kind = rules.kind(0).expect("a mine");
        let name = |name: &str| ResRef::new(name);
        assert_eq!((kind.script, kind.item, kind.model), (name("goes_off"), name("mine_kit"), name("v_mine")));
        assert_eq!((kind.set_dc, kind.detect_modifier, kind.disarm_modifier, kind.name), (15, 20, 12, Some(501)));
        assert_eq!((rules.kind(1).and_then(|kind| kind.item), rules.kind(2)), (None, None));
        assert_eq!(rules.radius(), 1.5);
    }

    #[test]
    fn who_stands_still_looks_better_and_a_runner_of_k2_worse() {
        for (game, expected) in [(Game::K1, [17, 7, 7]), (Game::K2, [17, 7, 2])] {
            let rolls = [Pace::Still, Pace::Moving, Pace::Running].map(|pace| rules(game).look(pace, &mut dice([7])));
            assert_eq!(rolls, expected, "{game:?}");
        }
        assert_eq!((Pace::Still.interval(), Pace::Still.sight()), (100, 20.0));
        assert_eq!((Pace::Running.interval(), Pace::Running.sight()), (3000, 3.0));
    }

    #[test]
    fn only_k2_makes_mines_harder_in_a_hard_game() {
        let difficulties = |game: Game, own: i32| [0, 1, 2, 3].map(|level| rules(game).difficulty(own, level));
        assert_eq!(difficulties(Game::K1, 3), [3; 4]);
        assert_eq!(difficulties(Game::K2, 3), [1, 3, 8, 3]);
    }

    #[test]
    fn a_try_works_or_not_and_can_set_the_mine_off() {
        let result = |game: Game, work: TrapWork, difficulty: i32, total: i32| {
            let TrapTry { needed, is_done, sets_off } = rules(game).attempt(work, difficulty, total);
            (needed, is_done, sets_off)
        };
        let (disable, recover, flag) = (TrapWork::Disable, TrapWork::Recover, TrapWork::Flag);
        assert_eq!(result(Game::K1, disable, 20, 20), (20, true, false));
        assert_eq!(result(Game::K1, disable, 20, 19), (20, false, false));
        assert_eq!([10, 9].map(|total| result(Game::K1, disable, 20, total).2), [false, true]);
        assert_eq!(result(Game::K1, disable, -4, 1), (1, true, false));
        assert_eq!(result(Game::K1, recover, 20, 30), (30, true, false));
        assert_eq!([25, 24].map(|total| result(Game::K1, recover, 20, total).2), [false, true]);
        assert_eq!(result(Game::K1, flag, 20, 15), (15, true, false));
        assert_eq!(result(Game::K1, flag, 20, 1), (15, false, false));
        // However good somebody is.
        assert_eq!([35, 36].map(|difficulty| result(Game::K1, disable, difficulty, 99).1), [true, false]);
        assert_eq!([65, 66].map(|difficulty| result(Game::K2, disable, difficulty, 99).1), [true, false]);
        assert!(result(Game::K1, recover, 90, 100).1);
    }

    #[test]
    fn k2_pays_more_for_hard_mines() {
        assert_eq!(rules(Game::K1).experience(50, 9), 0);
        assert_eq!([28, 29].map(|needed| rules(Game::K2).experience(needed, 9)), [90, 135]);
    }
}
