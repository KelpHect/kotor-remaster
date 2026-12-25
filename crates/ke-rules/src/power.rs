use crate::chain::{ChainPlace, Purpose};
use crate::class::{Rank, recommended};
use crate::table::{Column, Table, TableError};
use crate::{Alignment, AlignmentGroup, ClassId, PowerId};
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
    /// The kinds of items, as a set of bits, that must not be worn. The restricted powers have all six kinds of armor.
    pub forbidden_items: u32,
    /// The kinds of items, as a set of bits, of which one must be worn.
    pub required_items: u32,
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

    /// What it costs someone in the party, whose alignment makes one side cheap and the other dear. Everyone else pays
    /// `cost`. K1 0x0059b8a0.
    ///
    /// The factor is a 32-bit number that the original multiplies with more digits and then cuts off. So nine tenths of 10
    /// are 8, because 0.9 is stored a little too small.
    pub fn cost_for(&self, alignment: Alignment, factors: &ForceCosts) -> i32 {
        let row = (alignment.value() / 10) as usize;
        let factor = match self.side {
            Some(Side::Light) => factors.light.get(row),
            Some(Side::Dark) => factors.dark.get(row),
            None => None,
        };
        (f64::from(self.cost) * f64::from(*factor.unwrap_or(&1.0))) as i32
    }
}

/// How alignment changes the cost of powers, by tens of alignment. From `forceadjust.2da`.
#[derive(Clone, Debug, Default)]
pub struct ForceCosts {
    light: Vec<f32>,
    dark: Vec<f32>,
}

impl ForceCosts {
    pub(crate) fn read(table: &Table) -> Result<Self, TableError> {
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
pub(crate) fn read_powers(table: &Table, class_levels: &[Option<&str>]) -> Result<Vec<Power>, TableError> {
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
    let light = table.column("light_recom")?;
    let dark = table.column("dark_recom")?;
    // The first of them that isn't empty counts.
    let purposes = [
        (Purpose::Helping, table.column("forcefriendly")?),
        (Purpose::Harming, table.column("forcehostile")?),
        (Purpose::Passive, table.column("forcepassive")?),
    ];
    let step = table.column("forcepriority")?;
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
            forbidden_items: forbidden.number(row)?,
            required_items: required.number(row)?,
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
