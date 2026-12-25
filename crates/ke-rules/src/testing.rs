//! A small set of made-up tables, so that the rules can be tested without the games.
//!
//! Other crates get them with the feature `testing`.

use crate::{
    Abilities, Alignment, BaseItemId, ClassId, ClassLevels, Creature, Effect, Equipment, Growth, Item, ItemKey,
    ItemProperty, LevelDice, Property, Race, Rules, SaveBonuses, Sheet, SkillRanks,
};
use ke_formats::{Game, TwoDa};

/// The made-up rules.
pub fn rules() -> Rules {
    Rules::load(Game::K1, tables).expect("the made-up tables are whole")
}

/// The made-up rules with what the tables of K2 have otherwise.
pub fn k2_rules() -> Rules {
    Rules::load(Game::K2, k2_tables).expect("the made-up tables are whole")
}

/// Someone with 10 in every ability and one class.
pub fn sheet(class: u8, level: u8) -> Sheet {
    let rules = rules();
    let rule = rules.class(ClassId(class)).expect("a made-up class");
    let dice = LevelDice { hit_die: rule.hit_die, force_die: rule.force_die };
    Sheet {
        race: Race::HUMAN,
        subrace: 0,
        abilities: Abilities::new([10; 6]),
        classes: vec![ClassLevels { class: ClassId(class), level, drained: 0, powers: vec![] }],
        feats: vec![],
        skills: SkillRanks::default(),
        skill_points: 0,
        alignment: Alignment::NEUTRAL,
        experience: 0,
        natural_defence: 0,
        save_bonuses: SaveBonuses::default(),
        growth: Growth::Levels(vec![dice; level.into()]),
        bonus_force_points: 0,
    }
}

/// Someone of human size who can move and see.
pub fn creature<'a>(
    rules: &'a Rules,
    sheet: &'a Sheet,
    equipment: &'a Equipment,
    effects: &'a [Effect],
) -> Creature<'a> {
    Creature::new(rules, sheet, equipment, effects)
}

/// An item of the kind `base` that always has these properties.
pub fn item(key: u32, base: u16, properties: &[Property]) -> Item {
    let properties = properties.iter().map(|property| ItemProperty { property: *property, upgrade: None }).collect();
    Item { key: ItemKey(key), base: BaseItemId(base), properties, upgrades: 0 }
}

/// Dice that show these numbers, one after the other, and then stop the test.
pub fn dice(shown: impl IntoIterator<Item = u16>) -> impl FnMut() -> u16 {
    let mut shown = shown.into_iter();
    move || shown.next().expect("the rule draws more often than the test expects") - 1
}

/// The table with this name.
pub fn tables(name: &str) -> Option<TwoDa> {
    table_text(name).map(table)
}

/// The table with this name as K2 has it.
pub fn k2_tables(name: &str) -> Option<TwoDa> {
    k2_table_text(name).map(|text| table(&text)).or_else(|| tables(name))
}

/// The tables that are different in K2. Its classes from 4 to 16 are like class 3.
fn k2_table_text(name: &str) -> Option<String> {
    let base = || table_text(name).unwrap_or_default();
    Some(match name {
        "regeneration" => "label value\ntimeperhp x 4\noutofcombathpbase x 1\nincombathpbase x 0\nconmodbonus x 0.5
skillrankbonus x 9\nfpregentime x 40\noutofcombatfpbase x 1\nincombatfpbase x 0.25\nwismodbonus x 0"
            .to_owned(),
        "autobalance" => "vpmult tohitmult armormult damagemult savemult crmod levelmult\n0 0 0 0 0 0 0 0
1 0.5 0.9 0.6 0.12 0.85 -3 0.75"
            .to_owned(),
        "npc" => {
            let rows = (0..12).map(|row| format!("\n{row} Friend 80")).collect::<String>();
            format!("tag percentxp{rows}\n12 Remote 0\n13 All 100\n14 Each 0")
        }
        "classes" => {
            let like = base().lines().last().unwrap_or_default().trim_start_matches('3');
            (4..=16).fold(base().to_owned(), |text, row| format!("{text}\n{row}{like}"))
        }
        // Row 6 needs row 3, and the rows after it are only there to be given away, but for one that only the story teaches.
        "spells" => {
            let gale = "\n6 Gale 506 606 ip_gal 20 - 1 3 **** 0 0 0 0 sp_gal 500 1000 0 0x0000 0x0000 **** 6 **** 5 **** 0 \
                 L 0x1201 9 hand area **** 0 **** **** 0x00";
            let known = format!("{}{gale}", base().trim_start());
            let mut rows = known.lines();
            let columns = rows.next().unwrap_or_default();
            let known = rows.map(|row| format!("\n{row} 0 0 0 0 0 0")).collect::<String>();
            let empty = " ****".repeat(columns.split_whitespace().count() + 6);
            let others = (7..=268).map(|row| match row {
                176 => {
                    "\n176 Sight 507 607 ip_sig 15 - 1 **** **** -1 -1 -1 -1 sp_sig 500 1000 0 0x0000 0x0000 **** **** \
                        **** **** 8 0 0 S 0x1808 9 hand self **** 0 **** **** 0x00 -1 -1 -1 -1 -1 -1"
                        .to_owned()
                }
                _ => format!("\n{row}{empty}"),
            });
            let others = others.collect::<String>();
            format!("{columns} weapmstr jedimaster watchman marauder sithlord assassin{known}{others}")
        }
        // Feat 5 comes to the player's own mystic. Kreia can't have feat 1, nor Bao-Dur feat 2. Hanharr learns feat 3 by
        // himself, and two others feat 212.
        "feat" => {
            let mut rows = base().trim_start().lines();
            let columns = rows.next().unwrap_or_default();
            let companions = ["0 0 0 0 0 0 0", "0 0 0 0 0 0 255", "0 255 0 0 0 0 0", "0 0 5 0 0 0 0", "0 0 0 0 0 0 0"];
            let known = rows.zip(companions).map(|(row, others)| format!("\n{row} -1 {others}")).collect::<String>();
            let empty = " ****".repeat(columns.split_whitespace().count() + 8);
            let feat = |row: u16, mystic: &str, others: &str| {
                format!("\n{row} Feat 1 2 ip{} 4 -1 **** {mystic} {others}", " ****".repeat(16))
            };
            let others = (5..=238).map(|row| match row {
                5 => feat(row, "0 -1 **** 1", "0 0 0 0 0 0 0"),
                206 => feat(row, "4 -1 **** -1", "0 0 0 0 0 0 0"),
                207 | 238 => feat(row, "0 -1 **** -1", "0 0 0 0 0 0 0"),
                212 => feat(row, "3 3 **** -1", "2 2 0 0 0 0 0"),
                _ => format!("\n{row}{empty}"),
            });
            let companions = "mys_pc_granted handmaiden baodur hanharr hk47 g0t0 atton kreia";
            format!("{columns} {companions}{known}{}", others.collect::<String>())
        }
        // Every level takes 1000 more, up to level 30.
        "exptable" => {
            let rows = (0..30).map(|row| format!("\n{row} {} {}", row + 1, row * 1000)).collect::<String>();
            format!("level xp{rows}\n30 31 0xFFFFFFFF")
        }
        _ => return None,
    })
}

/// A table from rows of words; `****` is an empty cell. The first line has the columns.
pub fn table(text: &str) -> TwoDa {
    let text = text.trim_start_matches('\n');
    TwoDa::read(format!("2DA V2.0\n\n{text}").as_bytes()).expect("a table written by the test")
}

/// The text of the table with this name: the columns, then a label and the cells of each row. `****` is an empty cell.
pub fn table_text(name: &str) -> Option<&'static str> {
    Some(match name {
        "classes" => {
            "
label   hitdie attackbonustable featstable savingthrowtable skillstable skillpointbase spellgaintable spellcaster str dex con wis int cha primaryabil forcedie armorclasscolumn featgain
0 Fighter 10   atk_full  fig sav_fig fig 2 **** 0 16 14 14 12 10 10 STR 0 fig fig
1 Scout    8   atk_slow  fig sav_fig fig 6 **** 0 12 16 12 12 14 10 DEX 0 fig fig
2 Rogue    6   atk_slow  fig sav_fig fig 8 **** 0 10 16 10 12 14 14 DEX 0 mys fig
3 Mystic   6   atk_slow  mys sav_mys mys 2 mys  1 10 14 10 16 14 14 WIS 8 mys mys"
        }
        "atk_full" => "bab\n0 1\n1 2\n2 3",
        "atk_slow" => "bab\n0 0\n1 1\n2 2",
        "sav_fig" => "level fortsave refsave willsave\n0 1 2 0 0\n1 2 3 0 1\n2 3 3 1 1",
        "sav_mys" => "level fortsave refsave willsave\n0 1 0 0 2\n1 2 0 0 3\n2 3 1 1 3",
        "feat" => {
            "
label name description icon mincharlevel minattackbonus minstr mindex minint minwis prereqfeat1 prereqfeat2 orreqfeat0 orreqfeat1 orreqfeat2 orreqfeat3 orreqfeat4 successor category maxcr fig_list fig_granted fig_recom mys_list mys_granted mys_recom
0 ****     **** **** ****   **** **** **** **** **** **** **** **** **** **** **** **** **** **** **** **** ****   **** **** **** ****
1 Weapons  101  201  ip_wpn **** **** **** **** **** **** **** **** **** **** **** **** **** 2 **** ****      3 1  **** 3 1  ****
2 Focus    102  202  ip_foc **** 1    **** **** **** **** 1    **** **** **** **** **** **** -1 0x1104 3     1 -1 **** 1 -1 1
3 Master   103  203  ip_mas 4    **** **** 13   **** **** 1    2    4    **** **** **** ****    **** 0x1104 6   1 -1 1    0 -1 ****
4 Force    104  204  ip_frc **** **** **** **** **** **** **** **** **** **** **** **** **** **** 0x8000 3   4 -1 **** 3 2  ****"
        }
        "skills" => {
            "
label name description icon untrained keyability npccanuse droidcanuse fig_class fig_reco mys_class mys_reco
0 ComputerUse 301 401 is_cmp 1 INT 1 1 0 6    1 3
1 Demolitions 302 402 is_dem 0 INT 1 1 1 3    0 0
2 Stealth     303 403 is_stl 0 DEX 1 0 0 7    0 0
3 Awareness   304 404 is_awr 1 WIS 1 1 1 2    1 2
4 Persuade    305 405 is_per 1 CHA 0 0 0 **** 1 ****
5 Repair      306 406 is_rep 1 INT 1 1 0 4    0 4
6 Security    307 407 is_sec 0 WIS 1 1 0 5    0 6
7 TreatInjury 308 408 is_trt 1 WIS 1 0 1 1    1 5"
        }
        "featgain" => "fig_reg fig_bon mys_reg mys_bon\n0 1 0 1 0\n1 1 0 0 0\n2 1 0 1 0",
        "classpowergain" => "mys\n0 2\n1 1\n2 1",
        "acbonus" => "fig mys\n0 0 2\n1 0 2\n2 0 2\n3 0 4",
        "spells" => {
            "
label name spelldesc iconresref forcepoints goodevil usertype prerequisites masterspell guardian consular sentinel inate impactscript conjtime casttime catchtime forbiditemmask requireitemmask light_recom dark_recom forcefriendly forcehostile forcepassive forcepriority itemtargeting range category maxcr conjanim castanim catchanim proj projmodel projtype exclusion
0 Removed **** ****  ****   0  -    -2 ****  **** 0    0    0    0    ****   ****  **** **** 0x0000 0x0000 **** **** **** **** **** 0 0 **** **** **** **** **** **** 0 **** **** ****
1 Heal    501  601  ip_hea 10 G    1  ****  **** 0    0    0    0    sp_hea 500   1000 0    0x0000 0x0000 2    **** 7    1    **** 0 1 P 0x1808 3 hand self **** 0 **** **** 0x00
2 Cure    502  602  ip_cur 25 G    1  1_3   **** 6    6    6    6    sp_cur 500   1000 0    0x0000 0x0000 1    **** 7    **** **** 1 1 T 0x1808 6 hand self **** 0 **** **** 0x00
3 Push    503  603  ip_psh 15 -    1  ****  **** 0    0    0    0    sp_psh 500   1000 0    0x003f 0x0040 **** 5    **** 9    **** 0 0 M 0x1201 3 up up **** 0 **** **** 0x00
4 Stance  504  604  ip_sta 0  -    2  ****  **** -1   **** **** 1    sp_sta 0     0    0    0x0000 0x0000 **** **** **** **** **** 0 0 **** 0x8000 0 **** monster **** 0 **** **** 0x02
5 Fear    505  605  ip_fea 10 E    1  ****  **** 0    0    0    0    sp_fea 500   1000 0    0x0000 0x0000 9    3    **** 7    **** 0 0 S 0x2101 9 dark dark catch 1 w_fear ballistic 0x00"
        }
        "baseitems" => {
            "
label equipableslots weaponwield weapontype rangedweapon damageflags weaponsize numdice dietoroll critthreat crithitmult maxattackrange stacking modeltype baseac dexbonus ac_enchant itemtype reqfeat0 reqfeat1 reqfeat2 reqfeat3 reqfeat4 focfeat specfeat droidorhuman denysubrace chargesstarting name itemclass genderspecific bodyvar storepanelsort partenvmap powereditem powerupsnd powerdownsnd poweredsnd weaponmattype
0 Sword    0x00030 2    1    **** 4    3    1    8    2    2    **** 1     0 0 -1 0 2  1    **** **** **** **** 2    3    1 0x0 0 700 w_Sword  0 **** 20 1
1 Armor    0x00002 **** **** **** **** **** **** **** **** **** **** 1     1 5 3  0 32 1    **** **** **** **** **** **** 1 0x2 0 701 a_Armor  0 D    10
2 Plating  0x00002 **** **** **** **** **** **** **** **** **** **** 1     0 4 3  0 15 **** **** **** **** **** **** **** 2 0x0 0 702 I_Plate  0 **** 90
3 Robe     0x00002 **** **** **** **** **** **** **** **** **** **** 1     1 0 8  0 38 **** **** **** **** **** **** **** 1 0x2 0 703 a_Robe   0 I    5
4 Pistol   0x00030 4    4    1    4096 2    1    6    1    2    28   1     0 0 -1 0 3  1    **** **** **** **** 2    3    0 0x0 0 704 w_Pistol 0 **** 40
5 Staff    0x00010 3    1    **** 1    4    2    6    1    2    **** 1     0 0 -1 0 0  1    **** **** **** **** 2    3    1 0x0 0 705 w_Staff  0 **** 20
6 Gloves   0x00008 **** **** **** **** **** **** **** **** **** **** 1     0 0 -1 0 19 **** **** **** **** **** **** **** 1 0x0 0 706 I_Glove  1 **** 60
7 Medpac   ****    **** **** **** **** **** **** **** **** **** **** 99    0 0 -1 0 45 **** **** **** **** **** **** **** 1 0x0 0 707 I_Med    0 **** 1
8 Saber    0x00030 2    3    **** 4    2    2    8    1    2    **** 1     0 0 -1 0 41 1    **** **** **** **** **** **** 1 0x0 0 708 w_Saber  0 **** 30 0 1 saber_up saber_down saber_hum
9 Blade    0x00030 2    1    **** 4    3    1    8    2    2    **** 99    0 0 -1 0 2  **** **** **** **** **** **** **** 0 0x0 0 709 w_Blade  0 **** 25
10 Credits ****    **** **** **** **** **** **** **** **** **** **** 15000 0 0 -1 0 23 **** **** **** **** **** **** **** 0 0x0 0 710 I_Cash   0 **** ****
11 Grenade ****    **** **** **** **** **** **** **** **** **** **** 99    0 0 -1 0 6  **** **** **** **** **** **** **** 0 0x0 0 711 w_Bang   0 **** 50
12 Shield  0x00180 **** **** **** **** **** **** **** **** **** **** 99    0 0 -1 0 20 **** **** **** **** **** **** **** 0 0x0 0 712 I_Shield 0 **** 65
13 Card    ****    **** **** **** **** **** **** **** **** **** **** 99    0 0 -1 0 42 **** **** **** **** **** **** **** 0 0x0 0 713 I_Card   0 **** 95
14 Deck    ****    **** **** **** **** **** **** **** **** **** **** 99    0 0 -1 0 43 **** **** **** **** **** **** **** 0 0x0 0 714 I_Deck   0 **** 95
15 Potions ****    **** **** **** **** **** **** **** **** **** **** 15000 0 0 -1 0 50 **** **** **** **** **** **** **** 0 0x0 0 715 I_Potion 0 **** ****
16 Scrap   ****    **** **** **** **** **** **** **** **** **** **** 15000 0 0 -1 0 51 **** **** **** **** **** **** **** 0 0x0 0 716 I_Scrap  0 **** ****
17 Claw    0x1C030 **** 3    **** 4    2    1    4    1    2    **** 1     0 0 -1 0 **** **** **** **** **** **** **** **** 0 0x0 0 717 w_Claw   0 **** ****
18 Notes   ****    **** **** **** **** **** **** **** **** **** **** 99    0 0 -1 0 24 **** **** **** **** **** **** **** 0 0x0 0 718 I_Notes  0 **** 80
19 Veil    0x00400 **** **** **** **** **** **** **** **** **** **** 1     0 0 -1 0 44 **** **** **** **** **** **** **** 0 0x0 0 719 I_Veil   0 **** 70"
        }
        "forceadjust" => {
            "goodcost evilcost\n0 1.75 0.5\n1 1.5 0.7\n2 1.5 0.8\n3 1.25 0.85\n4 1.25 0.9\n5 1 1\n6 0.9 1.25\n7 0.85 1.25\n8 0.8 1.5\n9 0.7 1.5\n10 0.5 1.75"
        }
        // Its other rows are for senses and weapons.
        "ranges" => "primaryrange secondaryrange\n0 0 ****\n1 2 ****\n2 10 ****\n3 16 5\n4 30 ****\n5 0 ****\n6 0 ****\n7 0 ****\n8 0 ****\n9 0 ****\n10 0 ****\n11 0 ****\n12 0 ****\n13 0 ****\n14 0 ****\n15 0 ****\n16 0 ****\n17 1.5 ****\n18 0 ****\n19 12 5",
        "racialtypes" => {
            "
label stradjust dexadjust intadjust chaadjust wisadjust conadjust
0 **** **** **** **** **** **** ****
1 **** **** **** **** **** **** ****
2 **** **** **** **** **** **** ****
3 **** **** **** **** **** **** ****
4 **** **** **** **** **** **** ****
5 Droid 0 0 0 -2 0 0
6 Human 0 0 0 0 0 0"
        }
        "iprp_costtable" => {
            "
name\n0 ****\n1 t_bonus\n2 t_melee\n3 ****\n4 iprp_damagecost\n5 t_immune\n6 t_soak\n7 t_resist\n8 ****
9 ****\n10 ****\n11 t_force\n12 ****\n13 ****\n14 ****\n15 ****\n16 ****\n17 ****\n18 ****\n19 iprp_monstcost
20 t_minus\n21 t_minus10\n22 t_weak\n23 ****\n24 t_gone\n25 t_onhit\n26 t_score"
        }
        "t_bonus" | "t_melee" => "value\n0 0\n1 1\n2 2\n3 3\n4 4\n5 5\n6 6",
        "t_minus" | "t_minus10" => "value\n0 0\n1 -1\n2 -2\n3 -3",
        "t_immune" | "t_weak" => "value\n0 0\n1 10\n2 50",
        "t_soak" | "t_resist" => "amount\n0 ****\n1 5\n2 10",
        "t_force" => "value\n0 10\n1 12",
        "t_onhit" => "value\n0 10\n1 14",
        "t_score" => "value\n0 12\n1 14",
        "iprp_damagecost" => {
            "
numdice die rank\n0 **** **** ****\n1 **** **** 1\n2 **** **** 2\n3 **** **** 4\n4 **** **** 6\n5 **** **** 8\n6 1 4 3
7 2 6 10\n8 1 6 5"
        }
        "iprp_monstcost" => "numdice die\n0 **** ****\n1 1 4\n2 2 6",
        "iprp_onhit" => {
            "param1resref\n0 1\n1 1\n2 1\n3 1\n4 1\n5 1\n6 2\n7 10\n8 5\n9 3\n10 ****"
        }
        "iprp_onhitdur" => "effectchance durationrounds\n0 25 2\n1 50 3",
        "regeneration" => "healthregen forceregen\n0 0 0\n1 0 2",
        "upgrade" => "template upgradetype\n0 u_crystal 0\n1 u_alloy 2\n2 u_cell 5\n3 u_mesh 9",
        "upcrystals" => {
            "
template shortmdlvar longmdlvar doublemdlvar\n0 c_blue short_blue long_blue double_blue
1 c_red short_red long_red double_red"
        }
        "forceshields" => "damageflags vulnerflags resistance amount\n0 4224 2048 300 50\n1 4352 2048 300 20",
        "xptable" => "level c0 c1 c2\n0 1 50 75 200\n1 2 25 60 150\n2 3 20 50 100",
        "npc" => {
            "
tag percentxp\n0 Friend 80\n1 Robot 0\n2 c 80\n3 d 80\n4 e 80\n5 f 80\n6 g 80\n7 h 80\n8 i 80\n9 All 100\n10 Each 0"
        }
        "fractionalcr" => "min\n0 0.4\n1 0.3\n2 0.2\n3 0.15",
        "traps" => {
            "trapscript setdc detectdcmod disarmdcmod trapname resref model explosionsound
0 goes_off 15 20 12 501 mine_kit v_mine mine_sound\n1 goes_off 25 40 30 502 **** v_mine2 ****"
        }
        "encdifficulty" => "value\n0 0\n1 1\n2 2\n3 5\n4 9",
        "exptable" => {
            "level xp\n0 1 0\n1 2 1000\n2 3 3000\n3 4 6000\n4 5 10000\n5 6 15000\n6 7 21000\n7 8 28000\n8 9 0xFFFFFFFF"
        }
        _ => return None,
    })
}
