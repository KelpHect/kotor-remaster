use crate::table::{Column, Table, TableError, feats_in};
use crate::{DamageTypes, DefencePart, FeatId};

/// A row of `baseitems.2da`: a kind of item.
#[derive(Clone, Debug)]
pub struct BaseItem {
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
    /// Whether it leaves no hand free. K1 0x005b3150.
    pub fn needs_both_hands(&self) -> bool {
        matches!(self.wield, Some(Wield::TwoHanded | Wield::Rifle | Wield::Heavy))
    }

    /// Whether another weapon fits in the other hand. K1 0x005b3170.
    pub fn can_be_paired(&self) -> bool {
        matches!(self.wield, Some(Wield::StunBaton | Wield::OneHanded | Wield::Pistol))
    }

    /// Whether it is a gauntlet or a band for the forearm. A blow with one has the dice of the bare hand. K1 0x005a9050.
    pub fn is_worn_on_hands(&self) -> bool {
        matches!(self.item_type, 19 | 20)
    }
}

/// K1 0x005b31d0.
pub(crate) fn read_base_items(table: &Table) -> Result<Vec<BaseItem>, TableError> {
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
    let read = |row| {
        // Row 0 of the feats is empty, and the original takes 0 for no feat.
        let feat = |column: Column| Ok(column.row_number(row)?.filter(|feat| *feat != 0).map(FeatId));
        let defence: u8 = defence.number(row)?;
        // Only armor that is a body part of the model limits dexterity. The platings of droids are none. K1 0x00553cc0.
        let limits_dexterity = model.int(row) == 1 && defence > 0;
        Ok(BaseItem {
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
        })
    };
    (0..table.rows()).map(read).collect()
}
