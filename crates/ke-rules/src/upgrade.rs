use crate::table::{Source, TableError};
use crate::{BaseItemId, Rules};
use ke_formats::{ResRef, TwoDa};

/// The pages of the workbench.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bench {
    Lightsaber,
    Ranged,
    Melee,
    Armor,
}

impl Bench {
    /// Whether a part can be built in that is as good as `part`, when the item takes parts up to `item`. In K1 both are 0.
    /// K2 0x008ceb00.
    pub fn takes(self, item: u8, part: u8) -> bool {
        self == Self::Lightsaber || part <= item
    }
}

/// What fits into a place of an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fitting {
    /// The crystal that gives a lightsaber its colour.
    Color,
    /// The parts of one kind. A lightsaber has two places for the same kind, which can't hold the same part.
    Part(u8),
}

/// A part that can be built into items: a row of `upgrade.2da`.
#[derive(Clone, Debug)]
pub struct Part {
    pub template: ResRef,
    /// What places it fits into.
    pub kind: u8,
}

/// A crystal, and the lightsabers that have its colour: a row of `upcrystals.2da`.
#[derive(Clone, Debug)]
pub struct ColorCrystal {
    pub template: ResRef,
    long: ResRef,
    double: ResRef,
    short: ResRef,
}

impl ColorCrystal {
    /// The template of the lightsaber that this crystal makes of one of the kind `base`. `None` for any other item. K1
    /// 0x006c4d70, K2 0x008cdb00.
    pub fn lightsaber(&self, base: BaseItemId) -> Option<ResRef> {
        match base.0 {
            8 => Some(self.long),
            9 => Some(self.double),
            10 => Some(self.short),
            _ => None,
        }
    }
}

pub(crate) fn read_parts<F: FnMut(&str) -> Option<TwoDa>>(source: &mut Source<F>) -> Result<Vec<Part>, TableError> {
    let table = source.table("upgrade")?;
    let (template, kind) = (table.column("template")?, table.column("upgradetype")?);
    let read = |row| {
        Ok(Part { template: template.text(row).and_then(ResRef::new).unwrap_or_default(), kind: kind.number(row)? })
    };
    (0..table.rows()).map(read).collect()
}

pub(crate) fn read_color_crystals<F: FnMut(&str) -> Option<TwoDa>>(
    source: &mut Source<F>,
) -> Result<Vec<ColorCrystal>, TableError> {
    let table = source.table("upcrystals")?;
    let names = ["template", "longmdlvar", "doublemdlvar", "shortmdlvar"].map(|name| table.column(name));
    let [template, long, double, short] = names;
    let columns = [template?, long?, double?, short?];
    let read = |row| {
        let [template, long, double, short] =
            columns.each_ref().map(|column| column.text(row).and_then(ResRef::new).unwrap_or_default());
        ColorCrystal { template, long, double, short }
    };
    Ok((0..table.rows()).map(read).collect())
}

impl Rules {
    /// The page of the workbench that opens for an item, if there is one. K1 goes by the rows of `upgrade.2da` that the
    /// properties of the item wait for, K2 by its kind and by how good the parts can be that it takes. K1 0x005541c0, K2
    /// 0x006076d0.
    pub fn bench(&self, base: BaseItemId, waiting_for: impl IntoIterator<Item = u8>, level: u8) -> Option<Bench> {
        if self.profile.benches_by_item {
            return match self.base_item(base).filter(|_| level > 0)?.item_type {
                0..=2 => Some(Bench::Melee),
                3..=5 => Some(Bench::Ranged),
                31..=38 => Some(Bench::Armor),
                39..=41 => Some(Bench::Lightsaber),
                _ => None,
            };
        }
        let bench = |row: u8| match self.parts.get(usize::from(row))?.kind {
            0 => Some(Bench::Lightsaber),
            1..=3 => Some(Bench::Melee),
            4..=7 => Some(Bench::Ranged),
            8 | 9 => Some(Bench::Armor),
            _ => None,
        };
        // The last property decides.
        waiting_for.into_iter().filter_map(bench).last()
    }

    /// The places of a page and what fits into each. K2 stores the parts of an item by the numbers of their places. K1
    /// 0x00756fb0 is the list of them, K2 0x008ceb00 reads its own.
    pub fn places(&self, bench: Bench) -> &'static [(usize, Fitting)] {
        self.profile.places[bench as usize]
    }

    /// The parts, by the rows of their table.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// The crystals that colour lightsabers.
    pub fn color_crystals(&self) -> &[ColorCrystal] {
        &self.color_crystals
    }

    /// The crystal in a lightsaber of the kind `base`, which its tag tells. The workbench doesn't open for one whose tag it
    /// doesn't know. K1 0x006c4d70.
    pub fn crystal_in(&self, base: BaseItemId, tag: &str) -> Option<&ColorCrystal> {
        let tag = ResRef::new(tag)?;
        self.color_crystals.iter().find(|crystal| crystal.lightsaber(base) == Some(tag))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{k2_rules, rules};

    #[test]
    fn in_k1_the_parts_that_an_item_waits_for_open_a_page() {
        let rules = rules();
        let bench = |rows: &[u8]| rules.bench(BaseItemId(0), rows.iter().copied(), 0);
        assert_eq!([bench(&[]), bench(&[0]), bench(&[1])], [None, Some(Bench::Lightsaber), Some(Bench::Melee)]);
        assert_eq!([bench(&[2]), bench(&[3])], [Some(Bench::Ranged), Some(Bench::Armor)]);
        assert_eq!(bench(&[1, 2, 200]), Some(Bench::Ranged), "the last one that there is");
    }

    #[test]
    fn in_k2_the_kind_of_item_opens_a_page() {
        let rules = k2_rules();
        let bench = |base, level| rules.bench(BaseItemId(base), [0], level);
        let (sword, pistol, armor, gloves) = (0, 4, 1, 6);
        assert_eq!([bench(sword, 1), bench(sword, 0)], [Some(Bench::Melee), None], "level 0 can't be changed");
        assert_eq!(
            [bench(pistol, 1), bench(armor, 1), bench(gloves, 1)],
            [Some(Bench::Ranged), Some(Bench::Armor), None]
        );
    }

    #[test]
    fn a_part_fits_into_the_places_for_its_kind() {
        let places = |rules: &Rules, part: usize, bench| {
            let kind = Fitting::Part(rules.parts()[part].kind);
            let fits = rules.places(bench).iter().filter(|(_, fitting)| *fitting == kind);
            fits.map(|(place, _)| *place).collect::<Vec<_>>()
        };
        let (first, second) = (rules(), k2_rules());
        assert_eq!([places(&first, 0, Bench::Lightsaber), places(&second, 0, Bench::Lightsaber)], [[0, 2], [0, 2]]);
        assert_eq!(places(&first, 3, Bench::Armor), [2]);
        assert_eq!([places(&first, 1, Bench::Melee), places(&second, 1, Bench::Melee)], [vec![1], vec![]]);
        assert_eq!(places(&second, 1, Bench::Lightsaber), [4]);
        assert_eq!([Bench::Lightsaber, Bench::Armor].map(|bench| bench.takes(1, 2)), [true, false]);
        assert!(Bench::Armor.takes(2, 2));
    }

    #[test]
    fn another_crystal_makes_another_lightsaber() {
        let rules = rules();
        let base = |base| BaseItemId(base);
        let blue = rules.crystal_in(base(8), "LONG_BLUE").expect("a crystal");
        assert_eq!(blue.template, ResRef::new("c_blue").expect("a name"));
        assert!(rules.crystal_in(base(10), "long_blue").is_none(), "a short one can't be a long one");
        let red = &rules.color_crystals()[1];
        let made = |of| red.lightsaber(base(of)).map(|name| name.to_string());
        let expected =
            [Some("long_red"), Some("double_red"), Some("short_red"), None].map(|name| name.map(str::to_owned));
        assert_eq!([made(8), made(9), made(10), made(0)], expected);
    }
}
