use crate::table::{Table, TableError};
use crate::{AlignmentGroup, Creature, Skill};
use ke_formats::{ResRef, TwoDa};

/// The two places in K2 where things are made out of other things and broken up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Station {
    /// It works with components.
    Workbench,
    /// It works with chemicals.
    Lab,
}

impl Station {
    /// The table that names what can be made here, unless a script asks for another one.
    pub fn table(self) -> &'static str {
        match self {
            Self::Workbench => "itemcreate",
            Self::Lab => "chemicalcreate",
        }
    }

    /// The components or chemicals that it takes to make a thing that is worth `price`. K2 0x008d6b40 and 0x008db5e0.
    pub fn cost(self, price: u32) -> u32 {
        let share = match self {
            Self::Workbench => 20,
            Self::Lab => 2,
        };
        (price / share).max(1)
    }

    /// What is left when `worker` breaks up a thing that is worth `price`. All of the cost comes back from rank 20 on. A
    /// thing with a part in it can't be broken up. K2 0x008d1020 and 0x008d6090, 0x008d6b90 and 0x008dac20.
    pub fn salvage(self, price: u32, worker: &Creature) -> u32 {
        let skill = match self {
            Self::Workbench => Skill::Repair,
            Self::Lab => Skill::TreatInjury,
        };
        let share = (f64::from(worker.skill(skill, None)) / 20.0).min(1.0) as f32;
        ((f64::from(self.cost(price)) * f64::from(share)) as i32).max(1) as u32
    }
}

/// A row of such a table: a thing that somebody can make.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    /// The template of the thing.
    pub item: ResRef,
    /// The page that shows it.
    pub page: i32,
    pub skill: Skill,
    /// The rank that it takes.
    pub rank: i32,
    /// The character level that it takes.
    pub min_level: u8,
    /// The side that it is for.
    pub alignment: Option<AlignmentGroup>,
}

impl Recipe {
    /// Reads such a table. K2 0x008d26b0 and 0x008d7fb0.
    ///
    /// # Errors
    ///
    /// Fails when a column is missing, or when a cell holds something that makes no sense there.
    pub fn read_all(name: &str, table: TwoDa) -> Result<Vec<Self>, TableError> {
        let table = Table::new(name.to_ascii_lowercase(), table);
        let item = table.column("label")?;
        let (page, skill) = (table.column("group")?, table.column("base_skill")?);
        let rank = table.column("skill").or_else(|_| table.column("skilllevel"))?;
        // Chemicals ask for neither.
        let (level, alignment) = (table.column("level").ok(), table.column("align").ok());
        let read = |row| {
            Ok(Self {
                item: item.text(row).and_then(ResRef::new).unwrap_or_default(),
                page: page.int(row),
                skill: Skill::from_number(skill.int(row))
                    .ok_or_else(|| skill.error(row, format!("there is no skill {}", skill.int(row))))?,
                rank: rank.int(row),
                min_level: level.as_ref().map_or(Ok(0), |level| level.number(row))?,
                alignment: alignment.as_ref().and_then(|alignment| AlignmentGroup::from_number(alignment.int(row))),
            })
        };
        (0..table.rows()).map(read).collect()
    }

    /// Whether the page shows it to `worker`. It already does so when he misses up to 8 ranks.
    pub fn is_shown_to(&self, worker: &Creature) -> bool {
        self.rank <= worker.skill(self.skill, None) + 8
            && worker.level() >= self.min_level.into()
            && self.alignment.is_none_or(|group| worker.sheet.alignment.group() == group)
    }

    /// Whether `worker` is skilled enough to make it. K2 0x008d3900.
    pub fn can_be_made_by(&self, worker: &Creature) -> bool {
        self.rank <= worker.skill(self.skill, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{creature, k2_rules, sheet, table};
    use crate::{Alignment, Equipment, Sheet};

    /// What `look` sees in someone with these ranks in repairing and healing.
    fn worker<T>(repair: i8, healing: i8, level: u8, alignment: i32, look: impl FnOnce(&Creature) -> T) -> T {
        let mut sheet = Sheet { alignment: Alignment::new(alignment), ..sheet(0, level) };
        sheet.skills.set(Skill::Repair, repair);
        sheet.skills.set(Skill::TreatInjury, healing);
        look(&creature(&k2_rules(), &sheet, &Equipment::default(), &[]))
    }

    #[test]
    fn a_thing_costs_a_part_of_its_price_but_never_nothing() {
        assert_eq!([Station::Workbench, Station::Lab].map(|station| station.cost(99)), [4, 49]);
        assert_eq!([Station::Workbench, Station::Lab].map(|station| station.cost(1)), [1, 1]);
    }

    #[test]
    fn skill_saves_components_and_chemicals() {
        let salvage =
            |station: Station, repair, healing| worker(repair, healing, 1, 50, |worker| station.salvage(1000, worker));
        assert_eq!([0, 5, 13, 20, 30].map(|rank| salvage(Station::Workbench, rank, 40)), [1, 12, 32, 50, 50]);
        assert_eq!([10, 20].map(|rank| salvage(Station::Lab, 40, rank)), [250, 500]);
    }

    #[test]
    fn a_page_shows_what_one_can_almost_make() {
        let text = "label skill group level align base_skill\n0 scope 10 1 0 0 5\n1 robe 0 2 3 2 5\n2 mask 0 2 0 3 5";
        let recipes = Recipe::read_all("itemcreate", table(text)).expect("a whole table");
        assert_eq!((recipes[0].page, recipes[0].skill, recipes[0].rank), (1, Skill::Repair, 10));
        let look = |repair, level, alignment| {
            worker(repair, 0, level, alignment, |worker| {
                recipes.iter().map(|it| (it.is_shown_to(worker), it.can_be_made_by(worker))).collect::<Vec<_>>()
            })
        };
        assert_eq!(
            [look(1, 1, 50)[0], look(2, 1, 50)[0], look(10, 1, 50)[0]],
            [(false, false), (true, false), (true, true)]
        );
        assert_eq!([look(0, 2, 80)[1].0, look(0, 3, 80)[1].0, look(0, 3, 50)[1].0], [false, true, false]);
        assert_eq!([look(0, 1, 20)[2].0, look(0, 1, 80)[2].0], [true, false]);
    }

    #[test]
    fn the_lab_asks_for_nothing_but_skill() {
        let recipes = Recipe::read_all("chemicalcreate", table("label skilllevel group base_skill\n0 medpac 1 0 7"));
        let medpac = &recipes.expect("a whole table")[0];
        assert_eq!((medpac.skill, medpac.rank, medpac.min_level, medpac.alignment), (Skill::TreatInjury, 1, 0, None));
        let broken = Recipe::read_all("chemicalcreate", table("label skilllevel group base_skill\n0 medpac 1 0 9"));
        assert!(broken.is_err(), "there is no skill 9");
    }
}
