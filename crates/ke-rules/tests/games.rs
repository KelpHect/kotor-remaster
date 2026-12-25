//! The rules of the installed games. These tests need the games, which are only read.

use ke_formats::{Install, ResId, ResRef, ResType, TwoDa};
use ke_rules::{Alignment, BaseItemId, ClassId, FeatId, FeatOffer, PowerKind, Rules, Save, Skill, Wield};

fn load(variable: &str) -> Rules {
    let root = std::env::var(variable).expect("the folder of the game");
    let install = Install::open(root).expect("an installed game");
    let find = |name: &str| {
        let bytes = install.read(ResId { name: ResRef::new(name)?, kind: ResType::TWO_DA }).ok()?;
        Some(TwoDa::read(&bytes).expect("a whole table"))
    };
    Rules::load(install.game(), find).expect("rules that make sense")
}

fn k1() -> Rules {
    load("KOTOR_INSTALL")
}

fn k2() -> Rules {
    load("KOTOR2_INSTALL")
}

/// Every feat that a rule names has to be the one it means. The tables say which feat follows which.
fn check_feat_lines(rules: &Rules) {
    let lines: [&[FeatId]; 13] = [
        &[FeatId::TOUGHNESS, FeatId::IMPROVED_TOUGHNESS, FeatId::MASTER_TOUGHNESS],
        &[FeatId::CONDITIONING, FeatId::IMPROVED_CONDITIONING, FeatId::MASTER_CONDITIONING],
        &[FeatId::JEDI_DEFENSE, FeatId::ADVANCED_JEDI_DEFENSE, FeatId::MASTER_JEDI_DEFENSE],
        &[FeatId::TWO_WEAPON_FIGHTING, FeatId::ADVANCED_TWO_WEAPON_FIGHTING, FeatId::MASTER_TWO_WEAPON_FIGHTING],
        &[FeatId::DUELING, FeatId::ADVANCED_DUELING, FeatId::MASTER_DUELING],
        &[FeatId::CAUTION, FeatId::IMPROVED_CAUTION, FeatId::MASTER_CAUTION],
        &[FeatId::EMPATHY, FeatId::IMPROVED_EMPATHY, FeatId::MASTER_EMPATHY],
        &[FeatId::GEAR_HEAD, FeatId::IMPROVED_GEAR_HEAD, FeatId::MASTER_GEAR_HEAD],
        &[FeatId::FORCE_FOCUS, FeatId::ADVANCED_FORCE_FOCUS, FeatId::MASTER_FORCE_FOCUS],
        &[FeatId::CRITICAL_STRIKE, FeatId::IMPROVED_CRITICAL_STRIKE, FeatId::MASTER_CRITICAL_STRIKE],
        &[FeatId::FLURRY, FeatId::IMPROVED_FLURRY, FeatId::MASTER_FLURRY],
        &[FeatId::POWER_ATTACK, FeatId::IMPROVED_POWER_ATTACK, FeatId::MASTER_POWER_ATTACK],
        &[FeatId::RAPID_SHOT, FeatId::IMPROVED_RAPID_SHOT, FeatId::MASTER_RAPID_SHOT],
    ];
    for line in lines {
        for pair in line.windows(2) {
            let [feat, next] = pair else { unreachable!("windows of two") };
            let successor = rules.feat(*feat).and_then(|feat| feat.successor);
            assert_eq!(successor, Some(*next), "what follows {feat:?}");
        }
    }
    for line in [
        [FeatId::POWER_BLAST, FeatId::IMPROVED_POWER_BLAST, FeatId::MASTER_POWER_BLAST],
        [FeatId::SNIPER_SHOT, FeatId::IMPROVED_SNIPER_SHOT, FeatId::MASTER_SNIPER_SHOT],
    ] {
        assert_eq!(rules.feat(line[0]).and_then(|feat| feat.successor), Some(line[1]));
        assert_eq!(rules.feat(line[1]).and_then(|feat| feat.successor), Some(line[2]));
    }
}

/// The level of the class at which the three classes of Jedi gain a feat by themselves.
fn granted_to_jedi(rules: &Rules, feat: FeatId) -> [Option<u8>; 3] {
    [ClassId::JEDI_GUARDIAN, ClassId::JEDI_CONSULAR, ClassId::JEDI_SENTINEL].map(|class| {
        match rules.class(class)?.feat(feat)?.offer {
            FeatOffer::Granted(level) => Some(level),
            _ => None,
        }
    })
}

fn check_lightsabers(rules: &Rules) {
    let wield = [8, 9, 10].map(|item| {
        assert!(BaseItemId(item).is_lightsaber());
        rules.base_item(BaseItemId(item)).and_then(|item| item.wield)
    });
    assert_eq!(wield, [Some(Wield::OneHanded), Some(Wield::TwoHanded), Some(Wield::OneHanded)]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_has_whole_rules() {
    let rules = k1();
    check_feat_lines(&rules);
    check_lightsabers(&rules);
    assert_eq!(rules.max_level(), 20);
    assert_eq!(granted_to_jedi(&rules, FeatId::JEDI_DEFENSE), [Some(1); 3]);
    assert_eq!(granted_to_jedi(&rules, FeatId::FORCE_SENSITIVE), [Some(1); 3]);
    assert_eq!(rules.powers().filter(|(_, power)| power.kind == PowerKind::Force).count(), 44);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_has_whole_rules() {
    let rules = k2();
    check_feat_lines(&rules);
    check_lightsabers(&rules);
    assert_eq!(rules.max_level(), 50);
    assert_eq!(granted_to_jedi(&rules, FeatId::JEDI_DEFENSE), [Some(1); 3]);
    assert_eq!(granted_to_jedi(&rules, FeatId::FORCE_SENSITIVE), [Some(2); 3], "one level later than in K1");
    let master = rules.class(ClassId(12)).expect("a prestige class");
    assert!(master.uses_force && master.force_die > 0);
}

/// Values that the C++ engine's `kotor_rules` and `kotor_systems` check, and the ends of the tables.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_classes_grow_as_they_do_in_the_original() {
    let rules = k1();
    let class = |class| rules.class(class).expect("a class of the game");
    let soldier = class(ClassId::SOLDIER);
    assert_eq!([1, 20, 21].map(|level| soldier.attack_bonus(level)), [1, 20, 0]);
    assert_eq!(class(ClassId::SCOUT).attack_bonus(20), 15);
    assert_eq!((soldier.save_bonus(Save::Fortitude, 1), soldier.save_bonus(Save::Will, 20)), (2, 6));
    assert_eq!([1, 6, 12].map(|level| class(ClassId::SCOUNDREL).defence_bonus(level)), [2, 4, 6]);
    assert_eq!(soldier.defence_bonus(20), 0);
    assert_eq!([soldier.hit_die, class(ClassId::JEDI_CONSULAR).force_die], [10, 8]);
    assert_eq!([1, 5, 6].map(|level| class(ClassId::JEDI_CONSULAR).power_gain(level)), [2, 2, 1]);
    assert!(soldier.granted_feats(1).any(|feat| feat == FeatId::POWER_ATTACK), "a soldier knows it from the start");
    assert_eq!(soldier.recommended_skill(1), Some(Skill::TreatInjury));
}

/// No whole number of Force points may depend on how a compiler rounds: only the factors 0.9 and 0.7 lose a point.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_powers_cost_what_the_original_asks() {
    let rules = k1();
    for (power, info) in rules.powers().filter(|(_, power)| power.kind == PowerKind::Force) {
        let cost = |alignment| info.cost_for(Alignment::new(alignment), rules.force_costs());
        assert_eq!(cost(50), i32::from(info.cost), "{power:?} costs the neutral what the table says");
        let extremes = (cost(0), cost(100));
        match info.side {
            None => assert_eq!(extremes, (cost(50), cost(50)), "{power:?} belongs to no side"),
            Some(ke_rules::Side::Light) => assert!(extremes.0 > extremes.1, "{power:?} {extremes:?}"),
            Some(ke_rules::Side::Dark) => assert!(extremes.0 < extremes.1, "{power:?} {extremes:?}"),
        }
    }
}
