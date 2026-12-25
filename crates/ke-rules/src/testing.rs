//! A small set of made-up tables, so that the rules can be tested without the games.

use ke_formats::TwoDa;

/// The table with this name.
pub fn tables(name: &str) -> Option<TwoDa> {
    table_text(name).map(crate::table::tests::table)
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
label name description icon mincharlevel minattackbonus minstr mindex minint minwis prereqfeat1 prereqfeat2 orreqfeat0 orreqfeat1 orreqfeat2 orreqfeat3 orreqfeat4 reqskill successor fig_list fig_granted fig_recom mys_list mys_granted mys_recom
0 ****     **** **** ****   **** **** **** **** **** **** **** **** **** **** **** **** **** **** **** ****   **** **** **** ****
1 Weapons  101  201  ip_wpn **** **** **** **** **** **** **** **** **** **** **** **** **** **** 2      3 1  **** 3 1  ****
2 Focus    102  202  ip_foc **** 1    **** **** **** **** 1    **** **** **** **** **** **** **** -1     1 -1 **** 1 -1 1
3 Master   103  203  ip_mas 4    **** **** 13   **** **** 1    2    4    **** **** **** **** 0    ****   1 -1 1    0 -1 ****
4 Force    104  204  ip_frc **** **** **** **** **** **** **** **** **** **** **** **** **** **** ****   4 -1 **** 3 2  ****"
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
label name spelldesc iconresref forcepoints goodevil usertype prerequisites masterspell guardian consular sentinel inate impactscript conjtime casttime catchtime forbiditemmask requireitemmask light_recom dark_recom
0 Removed **** ****  ****   0  -    -2 ****  **** 0    0    0    0    ****   ****  **** **** 0x0000 0x0000 **** ****
1 Heal    501  601  ip_hea 10 G    1  ****  **** 0    0    0    0    sp_hea 500   1000 0    0x0000 0x0000 2    ****
2 Cure    502  602  ip_cur 25 G    1  1_3   **** 6    6    6    6    sp_cur 500   1000 0    0x0000 0x0000 1    ****
3 Push    503  603  ip_psh 15 -    1  ****  **** 0    0    0    0    sp_psh 500   1000 0    0x003f 0x0040 **** 5
4 Stance  504  604  ip_sta 0  -    2  ****  **** -1   **** **** 1    sp_sta 0     0    0    0x0000 0x0000 **** ****"
        }
        "baseitems" => {
            "
label equipableslots weaponwield weapontype rangedweapon damageflags weaponsize numdice dietoroll critthreat crithitmult maxattackrange stacking modeltype baseac dexbonus ac_enchant itemtype reqfeat0 reqfeat1 reqfeat2 reqfeat3 reqfeat4 focfeat specfeat droidorhuman denysubrace chargesstarting
0 Sword   0x00030 2    1    **** 4    3    1    8    2    2    **** 1  0 0 -1 0 2  1    **** **** **** **** 2    3    1 0x0 0
1 Armor   0x00002 **** **** **** **** **** **** **** **** **** **** 1  1 5 3  0 32 1    **** **** **** **** **** **** 1 0x2 0
2 Plating 0x00002 **** **** **** **** **** **** **** **** **** **** 1  0 4 3  0 15 **** **** **** **** **** **** **** 2 0x0 0
3 Robe    0x00002 **** **** **** **** **** **** **** **** **** **** 1  1 0 8  0 38 **** **** **** **** **** **** **** 1 0x2 0
4 Pistol  0x00030 4    4    1    4096 2    1    6    1    2    28   1  0 0 -1 0 3  1    **** **** **** **** 2    3    0 0x0 0
5 Staff   0x00010 3    1    **** 1    4    2    6    1    2    **** 1  0 0 -1 0 0  1    **** **** **** **** 2    3    1 0x0 0
6 Gloves  0x00008 **** **** **** **** **** **** **** **** **** **** 1  0 0 -1 0 19 **** **** **** **** **** **** **** 1 0x0 0
7 Medpac  ****    **** **** **** **** **** **** **** **** **** **** 99 0 0 -1 0 45 **** **** **** **** **** **** **** 1 0x0 0"
        }
        "forceadjust" => {
            "goodcost evilcost\n0 1.75 0.5\n1 1.5 0.7\n2 1.5 0.8\n3 1.25 0.85\n4 1.25 0.9\n5 1 1\n6 0.9 1.25\n7 0.85 1.25\n8 0.8 1.5\n9 0.7 1.5\n10 0.5 1.75"
        }
        "exptable" => "level xp\n0 1 0\n1 2 1000\n2 3 3000\n3 4 0xFFFFFFFF",
        _ => return None,
    })
}
