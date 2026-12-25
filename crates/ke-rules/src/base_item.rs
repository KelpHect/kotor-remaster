use ke_formats::ResRef;

use crate::table::{Column, Table, TableError, feats_in};
use crate::{DamageTypes, DefencePart, FeatId, Slot};

/// A row of `baseitems.2da`: a kind of item.
#[derive(Clone, Debug)]
pub struct BaseItem {
    /// The number of its name in the table of all texts.
    pub name: u32,
    /// How the names of its models and icons begin.
    pub resource: String,
    /// Whether these names also have a letter for men or women.
    pub has_genders: bool,
    /// Whether it is a body of its own when it is worn, and not a model that hangs on one.
    pub is_body: bool,
    /// Which body that is, from 1: a letter of `appearance.2da`.
    pub body: u8,
    /// Its place among the others in the lists of a shop.
    pub store_order: u8,
    /// The places where it can be worn, as a set of bits.
    pub slots: u32,
    /// How it is held, if it is a weapon.
    pub wield: Option<Wield>,
    /// Whether it counts as a weapon in the other hand. Creature weapons have no way to be held but are weapons.
    pub is_weapon: bool,
    /// Whether it shoots.
    pub is_ranged: bool,
    /// The kinds of its damage. A weapon without any does universal damage. K1 0x00554050.
    pub damage: DamageTypes,
    /// From 1, tiny, to 4, large. A creature has a size on the same scale.
    pub size: u8,
    pub damage_dice: u8,
    pub damage_die: u8,
    /// How many of the highest numbers of the attack die threaten a critical hit.
    pub critical_threat: u8,
    /// How often a critical hit counts.
    pub critical_multiplier: u8,
    /// How far away an attack is possible, in metres. 0 for weapons to hit with.
    pub max_attack_range: f32,
    /// How many fit in one stack.
    pub stack: u16,
    /// Its part of the defence, when it is worn on the body.
    pub defence: u8,
    /// The largest dexterity bonus to defence that it leaves its wearer.
    pub max_dexterity: Option<u8>,
    /// Which part of the defence its armor bonuses add to. In both games all items add to dodge.
    pub defence_part: DefencePart,
    /// The kind of item for the purposes of upgrades and powers.
    pub item_type: u8,
    /// The feats needed to wear it.
    pub required_feats: Vec<FeatId>,
    /// The feat that adds to attack rolls with it.
    pub focus_feat: Option<FeatId>,
    /// The feat that adds to its damage.
    pub specialization_feat: Option<FeatId>,
    pub wearer: Wearer,
    /// The subraces that can't wear it, as a set of bits.
    pub denied_subraces: u32,
    /// How many charges a new one has.
    pub charges: u8,
    /// Whether its surface reflects what is around it.
    pub is_shiny: bool,
    /// The sounds of an item that is switched on and off, such as a lightsaber.
    pub switch: Option<SwitchSounds>,
    /// How it sounds as a weapon: a row of `weaponsounds.2da`.
    pub sounds: u8,
}

/// What is heard of an item that is switched on and off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SwitchSounds {
    /// When it is switched on.
    pub on: Option<ResRef>,
    /// When it is switched off.
    pub off: Option<ResRef>,
    /// As long as it is on, again and again.
    pub hum: Option<ResRef>,
}

/// How a weapon is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wield {
    StunBaton = 1,
    OneHanded = 2,
    /// Staffs and double blades. Such a weapon attacks like two.
    TwoHanded = 3,
    Pistol = 4,
    Rifle = 5,
    Heavy = 6,
}

/// Who can wear an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wearer {
    Anyone,
    Humans,
    Droids,
}

impl BaseItem {
    /// The icon with this number. K1 0x005b3050: both games always ask for the one of a man.
    pub fn icon(&self, variation: u8) -> Option<ResRef> {
        let gender = if self.has_genders { "m_" } else { "" };
        ResRef::new(&format!("i{}_{gender}{variation:03}", self.resource))
    }

    /// The model with this number. K1 0x005b30e0.
    pub fn model(&self, variation: u8, is_female: bool) -> Option<ResRef> {
        let gender = match (self.has_genders, is_female) {
            (false, _) => "",
            (true, false) => "m_",
            (true, true) => "f_",
        };
        ResRef::new(&format!("{}_{gender}{variation:03}", self.resource))
    }

    /// Whether it is made for a place. What fits into a hand fits into the same hand of K2's second pair. K2 0x005bd6a0.
    pub fn goes_into(&self, slot: Slot) -> bool {
        let place = match slot {
            Slot::RightWeapon2 => Slot::RightWeapon,
            Slot::LeftWeapon2 => Slot::LeftWeapon,
            slot => slot,
        };
        self.slots & place.mask() != 0
    }

    /// Whether it leaves no hand free. K1 0x005b3150.
    pub fn needs_both_hands(&self) -> bool {
        matches!(self.wield, Some(Wield::TwoHanded | Wield::Rifle | Wield::Heavy))
    }

    /// Whether another weapon fits in the other hand. K1 0x005b3170.
    pub fn can_be_paired(&self) -> bool {
        matches!(self.wield, Some(Wield::StunBaton | Wield::OneHanded | Wield::Pistol))
    }

    /// Whether it is a lightsaber of any kind. K2 0x0087bec0.
    pub fn is_lightsaber(&self) -> bool {
        matches!(self.item_type, 39..=41)
    }

    /// Whether it is a gauntlet or a band for the forearm. A blow with one has the dice of the bare hand. K1 0x005a9050.
    pub fn is_worn_on_hands(&self) -> bool {
        matches!(self.item_type, 19 | 20)
    }
}

/// K1 0x005b31d0.
pub(crate) fn read_base_items(table: &Table) -> Result<Vec<BaseItem>, TableError> {
    let name = table.column("name")?;
    let resource = table.column("itemclass")?;
    let genders = table.column("genderspecific")?;
    let body = table.column("bodyvar")?;
    let store_order = table.column("storepanelsort")?;
    let slots = table.column("equipableslots")?;
    let wield = table.column("weaponwield")?;
    let weapon_type = table.column("weapontype")?;
    let ranged = table.column("rangedweapon")?;
    let damage = table.column("damageflags")?;
    let size = table.column("weaponsize")?;
    let damage_dice = table.column("numdice")?;
    let damage_die = table.column("dietoroll")?;
    let threat = table.column("critthreat")?;
    let multiplier = table.column("crithitmult")?;
    let range = table.column("maxattackrange")?;
    let stack = table.column("stacking")?;
    let model = table.column("modeltype")?;
    let defence = table.column("baseac")?;
    let dexterity = table.column("dexbonus")?;
    let part = table.column("ac_enchant")?;
    let item_type = table.column("itemtype")?;
    let required = [
        table.column("reqfeat0")?,
        table.column("reqfeat1")?,
        table.column("reqfeat2")?,
        table.column("reqfeat3")?,
        table.column("reqfeat4")?,
    ];
    let focus = table.column("focfeat")?;
    let specialization = table.column("specfeat")?;
    let wearer = table.column("droidorhuman")?;
    let denied = table.column("denysubrace")?;
    let charges = table.column("chargesstarting")?;
    let shiny = table.column("partenvmap")?;
    let material = table.column("weaponmattype")?;
    let switched = table.column("powereditem")?;
    let sounds = [table.column("powerupsnd")?, table.column("powerdownsnd")?, table.column("poweredsnd")?];
    let read = |row| {
        // Row 0 of the feats is empty, and the original takes 0 for no feat.
        let feat = |column: Column| Ok(column.row_number(row)?.filter(|feat| *feat != 0).map(FeatId));
        let defence: u8 = defence.number(row)?;
        let is_body = model.int(row) == 1;
        // Only armor that is a body part of the model limits dexterity. The platings of droids are none. K1 0x00553cc0.
        let limits_dexterity = is_body && defence > 0;
        Ok(BaseItem {
            name: name.number(row)?,
            resource: resource.text(row).unwrap_or_default().to_ascii_lowercase(),
            has_genders: genders.flag(row),
            is_body,
            body: match body.text(row).unwrap_or_default().as_bytes() {
                [letter] if letter.is_ascii_alphabetic() => letter.to_ascii_uppercase() - b'A' + 1,
                _ => 1,
            },
            store_order: store_order.number(row)?,
            slots: slots.number(row)?,
            wield: match wield.int(row) {
                0 => None,
                1 => Some(Wield::StunBaton),
                2 => Some(Wield::OneHanded),
                3 => Some(Wield::TwoHanded),
                4 => Some(Wield::Pistol),
                5 => Some(Wield::Rifle),
                6 => Some(Wield::Heavy),
                other => return Err(wield.error(row, format!("{other} is out of range"))),
            },
            is_weapon: weapon_type.flag(row),
            is_ranged: ranged.flag(row),
            damage: match damage.number(row)? {
                0 => DamageTypes::UNIVERSAL,
                bits => DamageTypes::from_bits(bits),
            },
            size: size.number(row)?,
            damage_dice: damage_dice.number(row)?,
            damage_die: damage_die.number(row)?,
            critical_threat: threat.number(row)?,
            critical_multiplier: multiplier.number(row)?,
            max_attack_range: range.float(row),
            stack: stack.number(row)?,
            defence,
            max_dexterity: match dexterity.find(row).filter(|limit| limits_dexterity && *limit >= 0) {
                Some(_) => Some(dexterity.number(row)?),
                None => None,
            },
            defence_part: DefencePart::from_number(part.int(row))
                .ok_or_else(|| part.error(row, format!("{} is out of range", part.int(row))))?,
            item_type: item_type.number(row)?,
            required_feats: feats_in(&required, row)?,
            focus_feat: feat(focus)?,
            specialization_feat: feat(specialization)?,
            wearer: match wearer.int(row) {
                0 => Wearer::Anyone,
                1 => Wearer::Humans,
                2 => Wearer::Droids,
                other => return Err(wearer.error(row, format!("{other} is out of range"))),
            },
            denied_subraces: denied.number(row)?,
            charges: charges.number(row)?,
            is_shiny: shiny.int(row) == 1,
            sounds: material.number(row)?,
            switch: (switched.int(row) == 1).then(|| {
                let [on, off, hum] = sounds.map(|column| column.text(row).and_then(ResRef::new));
                SwitchSounds { on, off, hum }
            }),
        })
    };
    (0..table.rows()).map(read).collect()
}

#[cfg(test)]
mod tests {
    use crate::testing::rules;
    use crate::{BaseItem, BaseItemId, Rules, SwitchSounds};

    fn base(rules: &Rules, row: u16) -> &BaseItem {
        rules.base_item(BaseItemId(row)).expect("a kind of item")
    }

    #[test]
    fn icons_and_models_are_numbered() {
        let rules = rules();
        let (sword, gloves) = (base(&rules, 0), base(&rules, 6));
        let text = |name: Option<ke_formats::ResRef>| name.map(|name| name.to_string());
        assert_eq!(text(sword.icon(3)).as_deref(), Some("iw_sword_003"));
        assert_eq!(text(sword.model(12, true)).as_deref(), Some("w_sword_012"));
        assert_eq!(text(gloves.icon(1)).as_deref(), Some("ii_glove_m_001"), "always the one of a man");
        assert_eq!(text(gloves.model(1, true)).as_deref(), Some("i_glove_f_001"));
    }

    #[test]
    fn armor_names_its_body_by_a_letter() {
        let rules = rules();
        let look = |row| (base(&rules, row).is_body, base(&rules, row).body);
        assert_eq!([look(1), look(3), look(2)], [(true, 4), (true, 9), (false, 1)]);
    }

    #[test]
    fn a_blade_of_light_is_switched_on_and_a_sword_shines() {
        let rules = rules();
        let name = |name| ke_formats::ResRef::new(name);
        let sounds = SwitchSounds { on: name("saber_up"), off: name("saber_down"), hum: name("saber_hum") };
        assert_eq!((base(&rules, 8).switch, base(&rules, 8).is_shiny), (Some(sounds), false));
        assert_eq!((base(&rules, 0).switch, base(&rules, 0).is_shiny), (None, true));
    }
}
