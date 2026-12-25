use crate::table::{Source, Table, TableError};
use crate::{Abilities, Ability, FeatId, Save, Skill};
use ke_formats::TwoDa;

/// A row of `classes.2da` with everything the other tables say about the class.
#[derive(Clone, Debug)]
pub struct Class {
    /// The hit points of a level. They are never rolled. K1 0x00527560 and 0x005b27e0.
    pub hit_die: u8,
    /// The Force points of a level, 0 for a class without the Force.
    pub force_die: u8,
    /// What the skill points of a level start from.
    pub skill_points: u8,
    /// The ability that levels gained by themselves raise.
    pub primary_ability: Ability,
    /// The scores that a new character is recommended.
    pub recommended_abilities: Abilities,
    /// Whether it is a class of Jedi or Sith, which gains Force powers.
    pub uses_force: bool,
    attack_bonus: Vec<u8>,
    saves: [Vec<u8>; 3],
    defence: Vec<u8>,
    feat_gains: Vec<FeatGain>,
    power_gains: Vec<u8>,
    feats: Vec<ClassFeat>,
    skills: [ClassSkill; Skill::ALL.len()],
}

/// How many feats a level gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FeatGain {
    pub normal: u8,
    /// Feats from the class's shorter list of bonus feats. The games give none.
    pub bonus: u8,
}

/// What a class makes of a feat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassFeat {
    pub feat: FeatId,
    pub offer: FeatOffer,
    pub rank: Rank,
    /// K2: whether the player's own character starts with it, although others of the class don't.
    pub is_for_new_player: bool,
}

/// How a class comes by a feat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeatOffer {
    /// It can be chosen as one of the normal feats of a level.
    Normal,
    /// It can be chosen as a normal feat or as a bonus feat.
    NormalOrBonus,
    /// It can be chosen as a bonus feat only.
    Bonus,
    /// It comes by itself at this level of the class, and can't be chosen.
    Granted(u8),
}

/// What a class makes of a skill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassSkill {
    /// Whether a rank costs one point instead of two and the ranks go up twice as far.
    pub class_skill: bool,
    pub rank: Rank,
}

/// A place in the order in which skills, feats and powers are recommended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rank {
    /// The place, from 1.
    At(u16),
    /// Without a place. One of these stands in for a place that nothing has.
    Unranked,
    /// Never recommended.
    Never,
}

impl Class {
    /// What the class adds to attack rolls at `level`. K1 0x005bccb0.
    pub fn attack_bonus(&self, level: u8) -> i32 {
        at_level(&self.attack_bonus, level).into()
    }

    /// What the class adds to a saving throw at `level`. K1 0x005bccd0.
    pub fn save_bonus(&self, save: Save, level: u8) -> i32 {
        at_level(&self.saves[save as usize - 1], level).into()
    }

    /// What the class adds to the defence at `level`. The first row of the table is for level 0. K1 0x005be770.
    pub fn defence_bonus(&self, level: u8) -> i32 {
        self.defence.get(usize::from(level)).copied().unwrap_or(0).into()
    }

    /// The feats that `level` lets a character choose. K1 0x005a6f40.
    pub fn feat_gain(&self, level: u8) -> FeatGain {
        at_level(&self.feat_gains, level)
    }

    /// The Force powers that `level` lets a character choose. K1 0x00649070.
    pub fn power_gain(&self, level: u8) -> u8 {
        at_level(&self.power_gains, level)
    }

    /// The feats that belong to the class, in the order of their rows.
    pub fn feats(&self) -> &[ClassFeat] {
        &self.feats
    }

    /// What the class makes of `feat`, or `None` when it can't have it.
    pub fn feat(&self, feat: FeatId) -> Option<ClassFeat> {
        self.feats.binary_search_by_key(&feat, |entry| entry.feat).ok().map(|index| self.feats[index])
    }

    /// What the class makes of `skill`.
    pub fn skill(&self, skill: Skill) -> ClassSkill {
        self.skills[skill as usize]
    }

    /// The skill recommended at `place`, from 1. K1 0x005be430.
    pub fn recommended_skill(&self, place: u16) -> Option<Skill> {
        let skills = Skill::ALL.iter().map(|skill| (*skill, self.skill(*skill).rank));
        recommended(skills, place, usize::from(place) + 1)
    }

    /// The feat recommended at `place`, from 1. K1 0x005be3c0.
    pub fn recommended_feat(&self, place: u16) -> Option<FeatId> {
        recommended(self.feats.iter().map(|entry| (entry.feat, entry.rank)), place, usize::from(place) + 1)
    }
}

/// What has `place`. When nothing has it, the stand-in is the last of the first `stand_ins` entries without a place.
pub(crate) fn recommended<T: Copy>(
    entries: impl Iterator<Item = (T, Rank)> + Clone,
    place: u16,
    stand_ins: usize,
) -> Option<T> {
    let exact = entries.clone().find(|(_, rank)| *rank == Rank::At(place));
    let stand_in = || entries.filter(|(_, rank)| *rank == Rank::Unranked).take(stand_ins).last();
    exact.or_else(stand_in).map(|(entry, _)| entry)
}

fn at_level<T: Copy + Default>(values: &[T], level: u8) -> T {
    usize::from(level).checked_sub(1).and_then(|row| values.get(row)).copied().unwrap_or_default()
}

/// The tables that all classes share.
pub(crate) struct SharedTables<'a> {
    pub feats: &'a Table,
    pub skills: &'a Table,
    pub feat_gains: &'a Table,
    pub power_gains: &'a Table,
    pub defence: &'a Table,
}

/// Reads all classes. `is_feat` says which rows of the feat table are feats. K1 0x0054f2c0.
pub(crate) fn read_classes<F: FnMut(&str) -> Option<TwoDa>>(
    source: &mut Source<F>,
    shared: &SharedTables,
    is_feat: impl Fn(usize) -> bool,
) -> Result<Vec<Class>, TableError> {
    let table = source.table("classes")?;
    let [hit_die, force_die, skill_points, uses_force] =
        ["hitdie", "forcedie", "skillpointbase", "spellcaster"].map(|name| table.column(name));
    let (hit_die, force_die, skill_points, uses_force) = (hit_die?, force_die?, skill_points?, uses_force?);
    let primary = table.column("primaryabil")?;
    let abilities = ["str", "dex", "con", "int", "wis", "cha"].map(|name| table.column(name));
    let [attack, saves, feats, skills, powers, defence, gains] = [
        "attackbonustable",
        "savingthrowtable",
        "featstable",
        "skillstable",
        "spellgaintable",
        "armorclasscolumn",
        "featgain",
    ]
    .map(|name| table.column(name));
    let (attack, saves, feats, skills) = (attack?, saves?, feats?, skills?);
    let (powers, defence, gains) = (powers?, defence?, gains?);

    let mut classes = Vec::with_capacity(table.rows());
    for row in 0..table.rows() {
        let mut recommended_abilities = Abilities::default();
        for (ability, column) in Ability::ALL.into_iter().zip(&abilities) {
            recommended_abilities[ability] = column.clone()?.number(row)?;
        }
        let primary_name = primary.text(row).unwrap_or_default();
        classes.push(Class {
            hit_die: hit_die.number(row)?,
            force_die: force_die.number(row)?,
            skill_points: skill_points.number(row)?,
            primary_ability: Ability::from_name(primary_name)
                .ok_or_else(|| primary.error(row, format!("{primary_name:?} is no ability")))?,
            recommended_abilities,
            uses_force: uses_force.flag(row),
            attack_bonus: match attack.text(row) {
                Some(name) => all_rows(&source.table(name)?, "bab")?,
                None => Vec::new(),
            },
            saves: match saves.text(row) {
                Some(name) => {
                    let table = source.table(name)?;
                    [all_rows(&table, "fortsave")?, all_rows(&table, "refsave")?, all_rows(&table, "willsave")?]
                }
                None => Default::default(),
            },
            defence: by_name(shared.defence, defence.text(row))?,
            feat_gains: match gains.text(row) {
                Some(name) => {
                    let normal = all_rows(shared.feat_gains, &format!("{name}_reg"))?;
                    let bonus = all_rows(shared.feat_gains, &format!("{name}_bon"))?;
                    normal.into_iter().zip(bonus).map(|(normal, bonus)| FeatGain { normal, bonus }).collect()
                }
                None => Vec::new(),
            },
            power_gains: by_name(shared.power_gains, powers.text(row))?,
            feats: match feats.text(row) {
                Some(name) => class_feats(shared.feats, name, &is_feat)?,
                None => Vec::new(),
            },
            skills: class_skills(shared.skills, skills.text(row))?,
        });
    }
    Ok(classes)
}

fn all_rows(table: &Table, column: &str) -> Result<Vec<u8>, TableError> {
    let column = table.column(column)?;
    (0..table.rows()).map(|row| column.number(row)).collect()
}

fn by_name(table: &Table, column: Option<&str>) -> Result<Vec<u8>, TableError> {
    column.map_or(Ok(Vec::new()), |column| all_rows(table, column))
}

/// K1 0x005bd0f0.
fn class_feats(table: &Table, class: &str, is_feat: impl Fn(usize) -> bool) -> Result<Vec<ClassFeat>, TableError> {
    let list = table.column(&format!("{class}_list"))?;
    let granted = table.column(&format!("{class}_granted"))?;
    let place = table.column(&format!("{class}_recom"))?;
    let for_new_player = table.column(&format!("{class}_pc_granted")).ok();
    let mut feats = Vec::new();
    for row in (0..table.rows()).filter(|row| is_feat(*row)) {
        let offer = match list.int(row) {
            0 => FeatOffer::Normal,
            1 => FeatOffer::NormalOrBonus,
            2 => FeatOffer::Bonus,
            3 => FeatOffer::Granted(granted.number(row)?),
            4 => continue,
            other => return Err(list.error(row, format!("{other} is out of range"))),
        };
        let rank = match place.number(row)? {
            0 => Rank::Unranked,
            place => Rank::At(place),
        };
        let is_for_new_player = for_new_player.as_ref().is_some_and(|column| column.int(row) == 1);
        feats.push(ClassFeat { feat: FeatId(row as u16), offer, rank, is_for_new_player });
    }
    Ok(feats)
}

/// K1 0x005bd6c0.
fn class_skills(table: &Table, class: Option<&str>) -> Result<[ClassSkill; Skill::ALL.len()], TableError> {
    let mut skills = [ClassSkill { class_skill: false, rank: Rank::Never }; Skill::ALL.len()];
    let Some(class) = class else { return Ok(skills) };
    let class_skill = table.column(&format!("{class}_class"))?;
    let place = table.column(&format!("{class}_reco"))?;
    for (row, skill) in skills.iter_mut().enumerate() {
        skill.class_skill = class_skill.flag(row);
        skill.rank = match place.find(row) {
            None => Rank::Never,
            Some(0) => Rank::Unranked,
            Some(_) => Rank::At(place.number(row)?),
        };
    }
    Ok(skills)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_that_nothing_has_goes_to_one_without_a_place() {
        let entries =
            [(10, Rank::At(1)), (11, Rank::Unranked), (12, Rank::Never), (13, Rank::Unranked), (14, Rank::At(3))];
        let find = |place, stand_ins| recommended(entries.into_iter(), place, stand_ins);
        assert_eq!([find(1, 2), find(3, 4)], [Some(10), Some(14)]);
        assert_eq!(find(2, 1), Some(11), "the first without a place");
        assert_eq!(find(2, 3), Some(13), "there are only two, so the last of them");
        assert_eq!(recommended([(1, Rank::Never)].into_iter(), 1, 2), None);
    }

    #[test]
    fn levels_start_at_one_and_end_with_the_table() {
        assert_eq!(
            [at_level(&[7_u8, 8], 0), at_level(&[7, 8], 1), at_level(&[7, 8], 2), at_level(&[7, 8], 3)],
            [0, 7, 8, 0]
        );
    }
}
