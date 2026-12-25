use crate::Ability;
use crate::table::{Table, TableError};
use ke_formats::ResRef;

/// The skills of both games, by their row in `skills.2da`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Skill {
    ComputerUse,
    Demolitions,
    Stealth,
    Awareness,
    Persuade,
    Repair,
    Security,
    TreatInjury,
}

impl Skill {
    /// All of them, by number.
    pub const ALL: [Self; 8] = [
        Self::ComputerUse,
        Self::Demolitions,
        Self::Stealth,
        Self::Awareness,
        Self::Persuade,
        Self::Repair,
        Self::Security,
        Self::TreatInjury,
    ];

    /// The skill with this number.
    pub fn from_number(number: i32) -> Option<Self> {
        usize::try_from(number).ok().and_then(|index| Self::ALL.get(index)).copied()
    }
}

/// A row of `skills.2da`.
#[derive(Clone, Debug)]
pub struct SkillRule {
    /// The number of its name in the table of all texts.
    pub name: u32,
    /// The number of its description in the table of all texts.
    pub description: u32,
    pub icon: ResRef,
    /// The ability that adds to it.
    pub ability: Ability,
    /// Whether it can be used without a rank.
    pub untrained: bool,
    /// Whether companions learn it when they gain levels by themselves.
    pub companions: bool,
    /// Whether droids among them do.
    pub droids: bool,
}

/// K1 0x00550590.
pub(crate) fn read_skills(table: &Table) -> Result<[SkillRule; Skill::ALL.len()], TableError> {
    let name = table.column("name")?;
    let description = table.column("description")?;
    let icon = table.column("icon")?;
    let ability = table.column("keyability")?;
    let untrained = table.column("untrained")?;
    let companions = table.column("npccanuse")?;
    let droids = table.column("droidcanuse")?;
    let read = |row| {
        let ability_name = ability.text(row).unwrap_or_default();
        Ok(SkillRule {
            name: name.number(row)?,
            description: description.number(row)?,
            icon: icon.text(row).and_then(ResRef::new).unwrap_or_default(),
            ability: Ability::from_name(ability_name)
                .ok_or_else(|| ability.error(row, format!("{ability_name:?} is no ability")))?,
            untrained: untrained.flag(row),
            companions: companions.flag(row),
            droids: droids.flag(row),
        })
    };
    let rows = (0..table.rows()).map(read).collect::<Result<Vec<_>, _>>()?;
    let count = rows.len();
    rows.try_into().map_err(|_| table.error(format!("{count} skills instead of {}", Skill::ALL.len())))
}
