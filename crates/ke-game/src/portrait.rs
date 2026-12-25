//! The faces of creatures: the rows of `portraits.2da`.

use ke_formats::ResRef;
use ke_formats::gff::Gender;
use ke_formats::objects::Portrait;
use ke_rules::{Alignment, ClassId};

use crate::content::Content;
use crate::object::Creature;

/// The picture of a creature's face.
pub(crate) fn of(content: &Content, creature: &Creature) -> ResRef {
    picture(content, creature.portrait, creature.sheet.alignment)
}

/// The picture of a face. On the way to the dark side it gets worse in four steps, if there are pictures for them (K1
/// 0x00647e80).
pub(crate) fn picture(content: &Content, portrait: Portrait, alignment: Alignment) -> ResRef {
    let row = match portrait {
        Portrait::Row(row) => usize::from(row),
        Portrait::Texture(texture) => return texture,
    };
    let Some(table) = content.table("portraits") else { return ResRef::default() };
    let find = |column| table.text(row, table.column(column)).and_then(ResRef::new);
    let changed = match alignment.value() {
        ..=10 => find("baseresrefvvve"),
        11..=20 => find("baseresrefvve"),
        21..=30 => find("baseresrefve"),
        31..=40 => find("baseresrefe"),
        _ => None,
    };
    changed.or_else(|| find("baseresref")).unwrap_or_default()
}

/// The faces that the player can give to a man or a woman, by row (K1 0x006f90f0).
pub(crate) fn choices(content: &Content, gender: Gender) -> Vec<u16> {
    let Some(table) = content.table("portraits") else { return Vec::new() };
    let (sex, for_player) = (table.column("sex"), table.column("forpc"));
    let fits = |row: &usize| table.int(*row, sex) == Some(gender as i32) && table.int(*row, for_player) == Some(1);
    (0..table.rows()).filter(fits).map(|row| row as u16).collect()
}

/// The appearance of a new character with this face. Its class decides how strong the body is (K1 0x006f90f0, K2
/// 0x008f92b0).
pub(crate) fn appearance(content: &Content, portrait: u16, class: ClassId) -> Option<u16> {
    let column = match class {
        ClassId::SOLDIER | ClassId::JEDI_GUARDIAN => "appearance_l",
        ClassId::SCOUNDREL | ClassId::JEDI_CONSULAR => "appearance_s",
        _ => "appearancenumber",
    };
    let table = content.table("portraits")?;
    table.int(portrait.into(), table.column(column))?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use ke_formats::{Game, ResId, ResType, TwoDa};

    use super::*;

    fn content() -> Content {
        let table = "2DA V2.0

  baseresref sex appearancenumber appearance_s appearance_l forpc baseresrefe baseresrefve baseresrefvve baseresrefvvve
0 ****       4   ****             ****         ****         0     ****        ****         ****          ****
1 po_her     1   11               12           13           1     po_her1     po_her2      po_her3       po_her4
2 po_him     0   21               22           23           1     ****        ****         ****          ****
3 po_droid   0   31               ****         ****         0     ****        ****         ****          ****";
        let mut content = Content::new(Game::K1);
        let name = ResRef::new("portraits").expect("a short name");
        content.insert(ResId::new(name, ResType::TWO_DA), TwoDa::read(table.as_bytes()).expect("a table"));
        content
    }

    #[test]
    fn a_face_changes_on_the_way_to_the_dark_side() {
        let content = content();
        let at = |row, alignment| picture(&content, Portrait::Row(row), Alignment::new(alignment)).to_string();
        let steps = [100, 41, 40, 31, 30, 21, 20, 11, 10, 0].map(|alignment| at(1, alignment));
        let names = ["po_her", "po_her1", "po_her2", "po_her3", "po_her4"];
        assert_eq!(steps, std::array::from_fn(|step| names[step / 2]));
        assert_eq!([at(2, 0), at(0, 50), at(9, 50)], ["po_him", "", ""], "some have one picture or none");
        let own = ResRef::new("po_own").expect("a short name");
        assert_eq!(picture(&content, Portrait::Texture(own), Alignment::new(0)), own);
    }

    #[test]
    fn a_player_has_another_body_in_each_class() {
        let content = content();
        assert_eq!([Gender::Male, Gender::Female].map(|gender| choices(&content, gender)), [[2], [1]]);
        let bodies = [ClassId::SOLDIER, ClassId::SCOUT, ClassId::SCOUNDREL].map(|class| appearance(&content, 1, class));
        assert_eq!(bodies, [Some(13), Some(11), Some(12)]);
        assert_eq!(appearance(&content, 3, ClassId::SOLDIER), None);
    }
}
