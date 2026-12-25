use crate::casting::{Delivery, Gesture, Projectile, read_deliveries};
use crate::chain::{ChainPlace, Purpose};
use crate::class::{Rank, recommended};
use crate::table::{Column, Table, TableError};
use crate::talent::{Talent, read_talents};
use crate::{Ability, AlignmentGroup, BaseItem, ClassId, Creature, EffectKind, Form, PowerId};
use ke_formats::ResRef;

/// A row of `spells.2da`: a Force power, or another ability that works like one.
#[derive(Clone, Debug)]
pub struct Power {
    /// The number of its name in the table of all texts.
    pub name: u32,
    /// The number of its description in the table of all texts.
    pub description: u32,
    pub icon: ResRef,
    pub kind: PowerKind,
    /// What it costs in Force points, before the user's alignment changes it.
    pub cost: u8,
    /// The side it belongs to, if any.
    pub side: Option<Side>,
    /// Powers that are all needed to learn it.
    pub prerequisites: Vec<PowerId>,
    /// The script that does what the power does.
    pub impact_script: ResRef,
    /// The time to prepare it, in milliseconds.
    pub conjure_time: u32,
    /// The time to cast it, in milliseconds.
    pub cast_time: u32,
    /// The time to catch what was thrown, in milliseconds.
    pub catch_time: u32,
    /// How far away the target can be, in metres. The bodies of the two come on top of that.
    pub range: f32,
    /// The display doesn't offer it for a target that is nearer than that, in metres.
    pub min_range: f32,
    /// What the body does while the power is prepared.
    pub conjure_gesture: Gesture,
    /// What the body does while the power is cast.
    pub cast_gesture: Gesture,
    /// Whether the caster catches what he has thrown.
    pub is_caught: bool,
    /// What flies to the target, if something does.
    pub projectile: Option<Projectile>,
    pub talent: Talent,
    /// The kinds of targets, as a set of bits, for which the display doesn't offer it: see [`Excluded`].
    pub excluded: u32,
    /// From which class of powers it is. An item casts it on this level: twice as much, less 1.
    pub innate_level: u8,
    /// The kinds of items, as a set of bits, that must not be worn. The restricted powers have all six kinds of armor.
    pub forbidden_items: u32,
    /// The kinds of items, as a set of bits, of which one must be worn.
    pub required_items: u32,
    /// K2: the forms, as a set of bits, that make it stronger. Only scripts ask for them.
    pub forms: u32,
    pub light_rank: Rank,
    pub dark_rank: Rank,
    /// Where the screens show it. Some powers of K2 have no place.
    pub(crate) chain: Option<ChainPlace>,
    /// The character level that each class needs, by the number of the class.
    min_levels: Vec<Option<u8>>,
}

/// The two sides of the Force.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Light,
    Dark,
}

/// The kinds of targets that a power can be of no use for, by their bits in the table. K1 0x006191f0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Excluded {
    Human = 1,
    Droid = 2,
    /// Whatever is no creature.
    Thing = 4,
}

/// Who can use a row of `spells.2da`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PowerKind {
    /// A Force power that can be learned.
    Force,
    /// An ability that belongs to a feat, a class or a creature.
    Special,
    /// What an item does.
    Item,
    /// Any other row, by its number. The games leave these out of every list.
    Other(i32),
}

impl Power {
    /// The character level from which `class` can learn it. `None` when it never can. K1 0x0059b650.
    pub fn min_level(&self, class: ClassId) -> Option<u8> {
        self.min_levels.get(usize::from(class.0)).copied().flatten()
    }

    /// Whether it is meant for an enemy.
    pub fn is_harmful(&self) -> bool {
        self.chain.is_some_and(|place| place.purpose == Purpose::Harming)
    }

    /// Whether creatures never choose it by themselves. The table says from whom it is kept, but the original keeps it
    /// from everybody. K1 0x005a5df0.
    pub fn is_never_chosen(&self) -> bool {
        self.excluded != 0
    }
}

/// What casting a power takes from a creature.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Price {
    pub force_points: i32,
    /// K2: only while Force Body works on it.
    pub hit_points: i32,
}

impl Creature<'_> {
    /// What it pays for `power`. With Force Body it pays a part of the cost in Force points and as much in hit points. K1
    /// 0x005a55c0, K2 0x006b91b0.
    pub fn price(&self, power: &Power) -> Price {
        let cost = self.power_cost(power);
        match self.body_share(cost) {
            Some(share) => Price { force_points: share, hit_points: share },
            None => Price { force_points: cost, hit_points: 0 },
        }
    }

    /// Whether so many Force points and hit points are enough to cast `power`. K1 0x005a5550.
    ///
    /// The later stages of Force Body make the price lower, but the original still wants all the Force points that the hit
    /// points don't stand for, K2 0x006b8f40.
    pub fn can_pay(&self, power: &Power, force_points: i32, hit_points: i32) -> bool {
        let cost = self.power_cost(power);
        match self.body_share(cost) {
            Some(share) => cost - share <= force_points && hit_points - share >= 1,
            None => cost <= force_points,
        }
    }

    /// The part of a cost that Force Body lets the body bear.
    fn body_share(&self, cost: i32) -> Option<i32> {
        let stage = self.effects.iter().find_map(|effect| match effect.kind {
            EffectKind::ForceBody { stage } => Some(stage),
            _ => None,
        })?;
        let percent = [50, 40, 30].get(usize::from(stage)).copied().unwrap_or(0);
        Some(percent * cost / 100)
    }

    /// What `power` costs it now. The alignment makes one side cheap and the other dear, but only for the party. K1
    /// 0x0059b8a0, K2 0x006c4120.
    ///
    /// The factor is a 32-bit number that the original multiplies with more digits and then cuts off. So nine tenths of 10
    /// are 8, because 0.9 is stored a little too small.
    pub fn power_cost(&self, power: &Power) -> i32 {
        let mut factor = if self.is_in_party { self.alignment_factor(power) } else { 1.0 };
        let has_extras = self.rules.profile.costs_have_extras;
        if has_extras && factor > 1.0 {
            // Charisma takes a part of what makes a power dear.
            let charisma = f64::from(self.modifier(Ability::Charisma).max(0));
            factor = ((f64::from(factor) - charisma * f64::from(0.05_f32)) as f32).max(1.0);
        }
        let cost = (f64::from(power.cost) * f64::from(factor)) as i32;
        if !has_extras || power.cost == 0 {
            return cost;
        }
        let room = match self.sheet.alignment.value() / 10 {
            ..=4 => self.room_force / 20,
            5 => 0,
            6.. => -self.room_force / 20,
        };
        let cost = (cost + room).max(1);
        // The two forms that make powers stronger.
        if matches!(self.active_form(), Some(Form::ForcePotency | Form::ForceMastery)) {
            return (f64::from(cost) * f64::from(1.2_f32)) as i32;
        }
        cost
    }

    /// Whether what it wears allows a power. Heavy armor forbids some of them, and others need a lightsaber. K1 0x00514af0.
    pub fn is_dressed_for(&self, power: &Power) -> bool {
        !self.wears_forbidden(power) && self.wears_required(power)
    }

    /// Whether it wears something in which it can't use a power.
    pub fn wears_forbidden(&self, power: &Power) -> bool {
        self.worn_kinds() & power.forbidden_items != 0
    }

    /// Whether it wears what a power needs.
    pub fn wears_required(&self, power: &Power) -> bool {
        self.worn_kinds() & power.required_items == power.required_items
    }

    /// The kinds of items that it wears, as the set of bits that powers ask for. K1 0x004efa80.
    fn worn_kinds(&self) -> u32 {
        let bit = |base: &BaseItem| match base.item_type {
            kind @ 31..=36 => 1 << (kind - 31),
            39..=41 => 1 << 6,
            _ => 0,
        };
        let kinds = self.equipment.iter().filter_map(|(_, item)| self.rules.base_item(item.base));
        kinds.fold(0, |worn, base| worn | bit(base))
    }

    /// How much more than its cost the screens say that `power` takes, or how much less. K1 rounds that, unlike what the power
    /// really takes. K1 0x006acce0, K2 0x008a49d0.
    pub fn shown_surcharge(&self, power: &Power) -> i32 {
        let shown = if self.rules.profile.costs_have_extras {
            Self { is_in_party: true, ..*self }.power_cost(power)
        } else {
            (f64::from(power.cost) * f64::from(self.alignment_factor(power)) + 0.5) as i32
        };
        shown - i32::from(power.cost)
    }

    fn alignment_factor(&self, power: &Power) -> f32 {
        let costs = &self.rules.force_costs;
        let row = (self.sheet.alignment.value() / 10) as usize;
        let factor = match power.side {
            Some(Side::Light) => costs.light.get(row),
            Some(Side::Dark) => costs.dark.get(row),
            None => None,
        };
        factor.copied().unwrap_or(1.0)
    }
}

/// How alignment changes the cost of powers, by tens of alignment. From `forceadjust.2da`.
#[derive(Clone, Debug, Default)]
pub(crate) struct ForceCosts {
    light: Vec<f32>,
    dark: Vec<f32>,
}

impl ForceCosts {
    pub fn read(table: &Table) -> Result<Self, TableError> {
        let read = |name| {
            let column = table.column(name)?;
            Ok((0..table.rows()).map(|row| column.float(row)).collect())
        };
        Ok(Self { light: read("goodcost")?, dark: read("evilcost")? })
    }
}

/// The power recommended at `place`, from 1, to someone of `group`: from the dark side's order for the dark side, from the
/// light side's for all others. K1 0x005be6d0.
pub(crate) fn recommended_power(powers: &[Power], group: AlignmentGroup, place: u16) -> Option<PowerId> {
    let rank = |power: &Power| if group == AlignmentGroup::Dark { power.dark_rank } else { power.light_rank };
    let entries = powers.iter().enumerate().filter(|(_, power)| power.kind == PowerKind::Force);
    recommended(entries.map(|(row, power)| (PowerId(row as u16), rank(power))), place, place.into())
}

/// Reads all rows. `class_levels` has the column with the level that each class needs. K1 0x0059ba20.
pub(crate) fn read_powers(
    table: &Table,
    ranges: &Table,
    class_levels: &[Option<&str>],
) -> Result<Vec<Power>, TableError> {
    let name = table.column("name")?;
    let description = table.column("spelldesc")?;
    let icon = table.column("iconresref")?;
    let kind = table.column("usertype")?;
    let cost = table.column("forcepoints")?;
    let side = table.column("goodevil")?;
    let prerequisites = [table.column("prerequisites")?, table.column("masterspell")?];
    let impact_script = table.column("impactscript")?;
    let conjure_time = table.column("conjtime")?;
    let cast_time = table.column("casttime")?;
    let catch_time = table.column("catchtime")?;
    let forbidden = table.column("forbiditemmask")?;
    let required = table.column("requireitemmask")?;
    // K1 has no such column.
    let forms = table.column("formmask").ok();
    let light = table.column("light_recom")?;
    let dark = table.column("dark_recom")?;
    // The first of them that isn't empty counts.
    let purposes = [
        (Purpose::Helping, table.column("forcefriendly")?),
        (Purpose::Harming, table.column("forcehostile")?),
        (Purpose::Passive, table.column("forcepassive")?),
    ];
    let step = table.column("forcepriority")?;
    let (exclusion, innate_level) = (table.column("exclusion")?, table.column("inate")?);
    let (delivery, talent) = (read_deliveries(table, ranges)?, read_talents(table)?);
    let levels = class_levels.iter().map(|name| name.map(|name| table.column(name)).transpose());
    let levels = levels.collect::<Result<Vec<_>, _>>()?;
    let rank = |column: Column, row| {
        Ok(match column.number(row)? {
            0 => Rank::Unranked,
            place => Rank::At(place),
        })
    };
    let resource = |column: Column, row| column.text(row).and_then(ResRef::new).unwrap_or_default();
    let read = |row| {
        let mut needed = Vec::new();
        for column in prerequisites {
            for text in column.text(row).unwrap_or_default().split(['_', ':']).filter(|text| !text.is_empty()) {
                let power = text.parse().map_err(|_| column.error(row, format!("{text:?} is no power")))?;
                needed.push(PowerId(power));
            }
        }
        let Delivery { range, min_range, gestures: [conjure_gesture, cast_gesture], is_caught, projectile } =
            delivery(row);
        Ok(Power {
            name: name.int(row) as u32,
            description: description.int(row) as u32,
            icon: resource(icon, row),
            kind: match kind.int(row) {
                1 => PowerKind::Force,
                2 => PowerKind::Special,
                4 => PowerKind::Item,
                other => PowerKind::Other(other),
            },
            cost: cost.number(row)?,
            side: match side.text(row) {
                Some("G") => Some(Side::Light),
                Some("E") => Some(Side::Dark),
                _ => None,
            },
            prerequisites: needed,
            impact_script: resource(impact_script, row),
            conjure_time: conjure_time.number(row)?,
            cast_time: cast_time.number(row)?,
            catch_time: catch_time.number(row)?,
            range,
            min_range,
            conjure_gesture,
            cast_gesture,
            is_caught,
            projectile,
            talent: talent(row),
            excluded: exclusion.int(row) as u32,
            innate_level: innate_level.find(row).map_or(u8::MAX, |level| level as u8),
            forbidden_items: forbidden.number(row)?,
            required_items: required.number(row)?,
            forms: forms.as_ref().map_or(Ok(0), |forms| forms.number(row))?,
            light_rank: rank(light, row)?,
            dark_rank: rank(dark, row)?,
            chain: purposes.iter().find_map(|(purpose, column)| {
                Some(ChainPlace { purpose: *purpose, line: column.find(row)?, step: step.int(row) })
            }),
            // K2 writes -1 for a class that never learns the power.
            min_levels: levels
                .iter()
                .map(|level| match level.filter(|level| level.find(row).is_some_and(|number| number >= 0)) {
                    Some(level) => level.number(row).map(Some),
                    None => Ok(None),
                })
                .collect::<Result<_, _>>()?,
        })
    };
    (0..table.rows()).map(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{creature, k2_rules, rules, sheet};
    use crate::{Alignment, Effect, Equipment, Rules, Sheet, Source};

    /// What a power costs a member of the party with this charisma.
    fn cost(rules: &Rules, power: u16, alignment: i32, charisma: u8, change: impl FnOnce(&mut Creature)) -> i32 {
        let mut sheet = Sheet { alignment: Alignment::new(alignment), ..sheet(3, 1) };
        sheet.abilities[Ability::Charisma] = charisma;
        let equipment = Equipment::default();
        let mut creature = Creature { is_in_party: true, ..creature(rules, &sheet, &equipment, &[]) };
        change(&mut creature);
        creature.power_cost(rules.power(PowerId(power)).expect("a made-up power"))
    }

    const HEAL: u16 = 1;
    const PUSH: u16 = 3;

    #[test]
    fn force_body_lets_the_hit_points_pay_a_part() {
        let (rules, sheet, equipment) = (k2_rules(), sheet(3, 1), Equipment::default());
        // The Force points and hit points that it takes, and whether these many are enough.
        let ask = |stage: Option<u8>, points, hits| {
            let kind = stage.map(|stage| EffectKind::ForceBody { stage });
            let effects: Vec<_> = kind.map(|kind| Effect { kind, source: Source::default() }).into_iter().collect();
            let creature = creature(&rules, &sheet, &equipment, &effects);
            let heal = rules.power(PowerId(HEAL)).expect("a made-up power");
            let Price { force_points, hit_points } = creature.price(heal);
            ([force_points, hit_points], creature.can_pay(heal, points, hits))
        };
        assert_eq!(ask(None, 10, 1), ([10, 0], true));
        assert_eq!(ask(None, 9, 1), ([10, 0], false));
        assert_eq!(ask(Some(0), 5, 6), ([5, 5], true));
        assert_eq!(ask(Some(0), 5, 5), ([5, 5], false), "one hit point has to stay");
        assert_eq!(ask(Some(2), 7, 6), ([3, 3], true));
        assert_eq!(ask(Some(2), 6, 6), ([3, 3], false), "although that is more than it pays");
    }

    #[test]
    fn alignment_makes_powers_cheap_or_dear_for_the_party() {
        let rules = rules();
        let heal = |alignment| cost(&rules, HEAL, alignment, 10, |_| {});
        assert_eq!([heal(0), heal(50), heal(100)], [17, 10, 5]);
        assert_eq!(heal(60), 8, "nine tenths of 10 come out below 9");
        assert_eq!(cost(&rules, PUSH, 0, 10, |_| {}), 15, "a power of no side");
        assert_eq!(cost(&rules, HEAL, 0, 10, |jedi| jedi.is_in_party = false), 10);
    }

    #[test]
    fn the_screens_of_the_first_game_round_what_a_power_costs() {
        let shown = |rules: &Rules, alignment| {
            let sheet = Sheet { alignment: Alignment::new(alignment), ..sheet(3, 1) };
            let equipment = Equipment::default();
            let heal = rules.power(PowerId(HEAL)).expect("a made-up power");
            creature(rules, &sheet, &equipment, &[]).shown_surcharge(heal)
        };
        assert_eq!([0, 50, 60, 100].map(|alignment| shown(&rules(), alignment)), [8, 0, -1, -5]);
        assert_eq!([0, 50, 60, 100].map(|alignment| shown(&k2_rules(), alignment)), [7, 0, -2, -5]);
    }

    #[test]
    fn in_k2_charisma_makes_the_other_side_less_dear() {
        let heal = |alignment, charisma| cost(&k2_rules(), HEAL, alignment, charisma, |_| {});
        assert_eq!([cost(&rules(), HEAL, 0, 18, |_| {}), heal(0, 18)], [17, 15], "4 times 5 percent less");
        assert_eq!([heal(0, 44), heal(0, 4)], [10, 17], "but never cheap");
        assert_eq!(heal(100, 18), 5);
    }

    #[test]
    fn in_k2_the_room_and_some_forms_change_the_cost() {
        let rules = k2_rules();
        let push = |alignment, room_force| cost(&rules, PUSH, alignment, 10, |jedi| jedi.room_force = room_force);
        assert_eq!([push(80, 50), push(50, 50), push(40, 50)], [13, 15, 17], "2 for 50, for better or worse");
        assert_eq!([push(80, -50), push(80, 1000)], [17, 1]);
        let in_form = |form| cost(&rules, PUSH, 50, 10, |jedi| jedi.form = Some(form));
        assert_eq!([in_form(Form::ForcePotency), in_form(Form::ForceFocus)], [18, 15]);
    }
}
