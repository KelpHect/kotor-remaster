use crate::table::{Table, TableError, feats_in};
use crate::talent::{Talent, read_talents};
use crate::{Abilities, Ability, Companion, FeatId};
use ke_formats::ResRef;

/// A row of `feat.2da`.
#[derive(Clone, Debug)]
pub struct Feat {
    /// The number of its name in the table of all texts.
    pub name: u32,
    /// The number of its description in the table of all texts.
    pub description: u32,
    pub icon: ResRef,
    /// The character level from which it can be chosen.
    pub min_level: u8,
    pub min_attack_bonus: u8,
    /// The scores it needs, 0 where it doesn't matter. Only strength, dexterity, intelligence and wisdom do.
    pub min_abilities: Abilities,
    /// Feats that are all needed.
    pub prerequisites: Vec<FeatId>,
    /// Feats of which one is needed, if there are any.
    pub alternatives: Vec<FeatId>,
    /// The next better feat of the same line.
    pub successor: Option<FeatId>,
    pub talent: Talent,
    /// What K2 says about each of its companions: the character level at which he learns it by himself, 0 for none, or 255.
    companions: [u8; Companion::ALL.len()],
}

impl Feat {
    /// Whether `companion` learns it by himself at the character level `level`, from 1. K2 0x006bedf0.
    pub fn comes_to(&self, companion: Companion, level: u8) -> bool {
        self.companions[companion as usize] == level
    }

    /// Whether `companion` can't have it. K2 0x006be150 asks only for two of them.
    pub fn is_barred_to(&self, companion: Companion) -> bool {
        matches!(companion, Companion::BaoDur | Companion::Kreia) && self.companions[companion as usize] == 255
    }
}

/// Reads all rows. A row without a name is no feat. K1 0x005515e0.
pub(crate) fn read_feats(table: &Table) -> Result<Vec<Option<Feat>>, TableError> {
    let name = table.column("name")?;
    let description = table.column("description")?;
    let icon = table.column("icon")?;
    let min_level = table.column("mincharlevel")?;
    let min_attack_bonus = table.column("minattackbonus")?;
    let strength = table.column("minstr")?;
    let dexterity = table.column("mindex")?;
    let intelligence = table.column("minint")?;
    let wisdom = table.column("minwis")?;
    let prerequisites = [table.column("prereqfeat1")?, table.column("prereqfeat2")?];
    let alternatives = [
        table.column("orreqfeat0")?,
        table.column("orreqfeat1")?,
        table.column("orreqfeat2")?,
        table.column("orreqfeat3")?,
        table.column("orreqfeat4")?,
    ];
    let successor = table.column("successor")?;
    let talent = read_talents(table)?;
    let companions = Companion::ALL.map(|companion| table.column(companion.tag()).ok());
    let read = |row| {
        if name.find(row).is_none() {
            return Ok(None);
        }
        let mut min_abilities = Abilities::default();
        min_abilities[Ability::Strength] = strength.number(row)?;
        min_abilities[Ability::Dexterity] = dexterity.number(row)?;
        min_abilities[Ability::Intelligence] = intelligence.number(row)?;
        min_abilities[Ability::Wisdom] = wisdom.number(row)?;
        Ok(Some(Feat {
            name: name.number(row)?,
            description: description.number(row)?,
            icon: icon.text(row).and_then(ResRef::new).unwrap_or_default(),
            min_level: min_level.number(row)?,
            min_attack_bonus: min_attack_bonus.number(row)?,
            min_abilities,
            prerequisites: feats_in(&prerequisites, row)?,
            alternatives: feats_in(&alternatives, row)?,
            successor: successor.row_number(row)?.map(FeatId),
            talent: talent(row),
            companions: {
                let mut levels = [0; Companion::ALL.len()];
                for (level, column) in levels.iter_mut().zip(&companions) {
                    if let Some(column) = column {
                        *level = column.number(row)?;
                    }
                }
                levels
            },
        }))
    };
    (0..table.rows()).map(read).collect()
}
