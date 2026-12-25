//! The rules of the installed games. These tests need the games, which are only read.

use ke_formats::gff::Gff;
use ke_formats::objects::{Source, Utc, Uti};
use ke_formats::{CodePage, Install, ResId, ResRef, ResType, TwoDa};
use ke_rules::{
    Abilities, Ability, AbilityPurchase, Alignment, Attack, AttackResult, BaseItemId, Bench, Bodies, Certainty,
    ClassId, Companion, Creature, Deflection, Effect, Equipment, FeatId, FeatOffer, Fitting, Growth, Hand, Hit,
    ItemKey, LevelUp, PartyAid, PowerId, PowerKind, Recipe, Rules, Save, Sheet, Sight, Skill, Slot, SpeedFactor,
    Strike, Weighting, Wield, modifier,
};

fn open(variable: &str) -> Install {
    let root = std::env::var(variable).expect("the folder of the game");
    Install::open(root).expect("an installed game")
}

fn table(install: &Install, name: &str) -> Option<TwoDa> {
    let bytes = install.read(ResId { name: ResRef::new(name)?, kind: ResType::TWO_DA }).ok()?;
    Some(TwoDa::read(&bytes).expect("a whole table"))
}

fn load(install: &Install) -> Rules {
    Rules::load(install.game(), |name| table(install, name)).expect("rules that make sense")
}

fn k1() -> Rules {
    load(&open("KOTOR_INSTALL"))
}

fn k2() -> Rules {
    load(&open("KOTOR2_INSTALL"))
}

/// Reads every creature and every item of a game, also those of its modules. Gives how many there are, and what was wrong
/// with the creatures that the rules refuse.
fn read_templates(install: &Install) -> ([usize; 2], Vec<String>) {
    let rules = load(install);
    let mut count = [0; 2];
    let mut refused = Vec::new();
    for resource in install.every_resource().expect("whole archives") {
        let kind = resource.id().kind;
        if ![ResType::UTC, ResType::UTI].contains(&kind) {
            continue;
        }
        let template = Gff::read(&resource.read().expect("a readable file")).expect("a whole template").root;
        if kind == ResType::UTI {
            count[1] += 1;
            let item = rules.read_item(ItemKey(0), &Uti::read(&template, CodePage::Western));
            assert!(rules.base_item(item.base).is_some(), "{}: there is no {:?}", resource.id(), item.base);
            continue;
        }
        count[0] += 1;
        match rules.read_sheet(&Utc::read(&template, CodePage::Western)) {
            Ok(sheet) => {
                let life = bare(&rules, &sheet, |it| it.max_hit_points());
                assert!(life >= sheet.level().into(), "{} has {life} hit points", resource.id());
            }
            Err(error) => refused.push(format!("{}: {error}", resource.id())),
        }
    }
    (count, refused)
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_template_of_k1_makes_sense() {
    let (count, refused) = read_templates(&open("KOTOR_INSTALL"));
    assert_eq!(refused, ["partymember.utc: there is no race 8"], "the original refuses it, too");
    assert!(count[0] > 1900 && count[1] > 900, "{count:?}");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_template_of_k2_makes_sense() {
    let (count, refused) = read_templates(&open("KOTOR2_INSTALL"));
    assert_eq!(refused, [] as [String; 0]);
    assert!(count[0] > 1700 && count[1] > 1100, "{count:?}");
}

/// The template of an item, or `None` when the game has none with this name.
fn item(install: &Install, name: ResRef) -> Option<Uti> {
    let bytes = install.read(ResId { name, kind: ResType::UTI }).ok()?;
    Some(Uti::read(&Gff::read(&bytes).expect("a whole template").root, CodePage::Western))
}

/// Checks the workbench of a game: every part has a place, and every crystal makes three lightsabers, which its colour is
/// told from again. Gives how many items open each page, and the crystals that the game doesn't have.
fn check_workbench(install: &Install) -> ([usize; 4], Vec<String>) {
    let rules = load(install);
    let benches = [Bench::Lightsaber, Bench::Ranged, Bench::Melee, Bench::Armor];
    for part in rules.parts() {
        let fits = |bench: &Bench| rules.places(*bench).iter().any(|(_, fitting)| *fitting == Fitting::Part(part.kind));
        assert_eq!(benches.iter().filter(|bench| fits(bench)).count(), 1, "{}", part.template);
    }
    let mut missing = Vec::new();
    for crystal in rules.color_crystals() {
        if item(install, crystal.template).is_none() {
            missing.push(crystal.template.to_string());
            continue;
        }
        for base in [8, 9, 10].map(BaseItemId) {
            let name = crystal.lightsaber(base).expect("a lightsaber");
            let lightsaber = item(install, name).expect("its template");
            assert_eq!(lightsaber.base_item, i32::from(base.0), "{name}");
            let same = rules.crystal_in(base, &lightsaber.tag.to_string()).map(|same| same.template);
            assert_eq!(same, Some(crystal.template), "{name}");
        }
    }
    let mut count = [0; 4];
    for resource in install.every_resource().expect("whole archives") {
        if resource.id().kind == ResType::UTI {
            let template = Gff::read(&resource.read().expect("a readable file")).expect("a whole template").root;
            let item = Uti::read(&template, CodePage::Western);
            let waiting_for = item.properties.iter().filter_map(|property| property.upgrade);
            let base = BaseItemId(item.base_item as u16);
            if let Some(bench) = rules.bench(base, waiting_for, item.upgrade_level) {
                count[bench as usize] += 1;
            }
        }
    }
    (count, missing)
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_workbench_of_k1_knows_its_items() {
    assert_eq!(check_workbench(&open("KOTOR_INSTALL")), ([29, 13, 8, 11], vec![]));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_benches_of_k2_know_their_items() {
    let install = open("KOTOR2_INSTALL");
    let unused = ["u_l_colo_x01", "u_l_colo_x02"].map(str::to_owned).to_vec();
    assert_eq!(check_workbench(&install), ([30, 42, 13, 69], unused), "two crystals were left out");
    for (name, count) in [("itemcreate", 209), ("itemcreatemira", 214), ("tutitemcreate", 5), ("chemicalcreate", 73)] {
        let recipes =
            Recipe::read_all(name, table(&install, name).expect("a table of the game")).expect("whole recipes");
        assert_eq!(recipes.len(), count, "{name}");
        // Page 5 is never shown, and some things on it don't exist.
        for recipe in recipes.iter().filter(|recipe| recipe.page < 5) {
            assert!(item(&install, recipe.item).is_some(), "{name} makes {}", recipe.item);
        }
    }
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
    let power_attack = soldier.feat(FeatId::POWER_ATTACK).map(|feat| feat.offer);
    assert_eq!(power_attack, Some(FeatOffer::Granted(1)), "a soldier knows it from the start");
    assert_eq!(soldier.recommended_skill(1), Some(Skill::TreatInjury));
}

/// A new character with the scores that the game recommends, before the choices of the first level.
fn first_level(rules: &Rules, class: ClassId) -> LevelUp<'_> {
    let mut abilities = AbilityPurchase::default();
    abilities.recommend(rules.class(class).expect("a class of the game").recommended_abilities);
    if class <= ClassId::SCOUNDREL {
        assert_eq!(abilities.points(), 0, "the scores recommended to {class:?} cost all points");
    }
    LevelUp::new(rules, &Sheet::new(class, abilities.scores()), None).expect("a first level")
}

/// What `look` sees in someone who wears nothing.
fn bare<T>(rules: &Rules, sheet: &Sheet, look: impl FnOnce(Creature) -> T) -> T {
    look(Creature::new(rules, sheet, &Equipment::default(), &[]))
}

/// Values that the C++ engine's `kotor_rules`, `kotor_chargen` and `kotor_chargen_gui` check. The last one leaves out the
/// 40 Force points of every Jedi, which come with the feat Force Sensitive (0x004fd490).
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_new_characters_start_like_those_of_the_original() {
    let rules = k1();
    let soldier = first_level(&rules, ClassId::SOLDIER);
    assert_eq!((soldier.sheet().skill_points, soldier.feat_gain().normal), (4, 1));
    assert!(!soldier.can_choose_feat(FeatId::ADVANCED_JEDI_DEFENSE));
    let feats = [FeatId(4), FeatId(44), FeatId::JEDI_DEFENSE].map(|feat| soldier.sheet().feats.contains(&feat));
    assert_eq!(feats, [true, true, false]);
    let numbers = bare(&rules, soldier.sheet(), |it| {
        (it.max_hit_points(), it.defence().total(), it.attack_bonus(Strike::Unarmed, None).total())
    });
    assert_eq!(numbers, (12, 12, 4));
    for class in (0..6).map(ClassId) {
        let mut level = first_level(&rules, class);
        level.recommend_skills();
        level.recommend_feats();
        level.recommend_powers();
        assert!(level.sheet().skill_points <= 1, "{class:?} has {} points left", level.sheet().skill_points);
        assert_eq!(level.feats().len(), usize::from(level.feat_gain().normal), "the feats of {class:?}");
        assert_eq!(level.powers().len(), usize::from(level.power_gain()), "the powers of {class:?}");
        assert!(!rules.feats().any(|(feat, _)| level.can_choose_feat(feat)), "nothing is left to choose");
        assert!(rules.feats().any(|(feat, _)| level.is_feat_in_reach(feat)), "but the screens show what could be");
        let sheet = level.finish();
        let rule = rules.class(class).expect("a class of the game");
        let score = |ability| modifier(sheet.abilities[ability].into());
        let (hit_points, force_points) = bare(&rules, &sheet, |it| (it.max_hit_points(), it.max_force_points()));
        assert_eq!(hit_points, i32::from(rule.hit_die) + score(Ability::Constitution), "{class:?}");
        let force = i32::from(rule.force_die) + score(Ability::Wisdom) + score(Ability::Charisma) + 40;
        assert_eq!(force_points, if rule.uses_force { force } else { 0 }, "{class:?}");
    }
    let guardian = first_level(&rules, ClassId::JEDI_GUARDIAN);
    assert!([FeatId(43), FeatId::JEDI_DEFENSE].iter().all(|feat| guardian.sheet().feats.contains(feat)));
}

/// The rows of the screens for feats and powers. Every power needs the one before it in its chain.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_feats_and_powers_stand_in_chains() {
    let rules = k1();
    let chains = rules.power_chains(|_| true);
    assert_eq!((chains.len(), chains.iter().flatten().count()), (17, 44), "every power has a place");
    for pair in chains.iter().flat_map(|chain| chain.windows(2)) {
        let needed = &rules.power(pair[1]).expect("a power").prerequisites;
        assert!(needed.contains(&pair[0]), "{pair:?}");
    }
    let firsts: Vec<u16> = chains.iter().map(|chain| chain[0].0).collect();
    assert_eq!(firsts, [10, 18, 8, 22, 41, 42, 6, 46, 47, 50, 45, 16, 43, 23, 15, 48, 49]);

    let feats: Vec<Vec<u16>> = first_level(&rules, ClassId::SOLDIER)
        .feat_chains()
        .into_iter()
        .map(|chain| chain.into_iter().map(|feat| feat.0).collect())
        .collect();
    assert_eq!(feats[0], [3, 9, 85], "two weapons come first");
    assert_eq!(feats[1], [5, 6, 4], "light, medium and heavy armor");
    assert_eq!(feats.len(), 19);
    assert!(feats.iter().all(|chain| chain.len() == 3));
    let scoundrel = first_level(&rules, ClassId::SCOUNDREL).feat_chains();
    assert!(scoundrel.contains(&vec![FeatId(39), FeatId(32)]), "scoundrels never master a weapon");
}

/// The screens have no way to show a chain with a gap in it.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_companions_of_k1_know_their_powers_in_order() {
    let install = open("KOTOR_INSTALL");
    let rules = load(&install);
    let names = ["bastilla", "cand", "carth", "hk47", "jolee", "juhani", "mission", "t3m4", "zaalbar"];
    let mut jedi = 0;
    for name in names.map(|name| ResRef::new(&format!("p_{name}")).expect("a name")) {
        let bytes = install.read(ResId { name, kind: ResType::UTC }).expect("a companion");
        let template = Utc::read(&Gff::read(&bytes).expect("a whole template").root, CodePage::Western);
        let sheet = rules.read_sheet(&template).expect("a sheet");
        let shown = rules.power_chains(|power| sheet.knows(power));
        let known = sheet.classes.iter().map(|class| class.powers.len()).sum::<usize>();
        assert_eq!(shown.iter().flatten().count(), known, "{name} shows all powers");
        jedi += u8::from(known > 0);
        for chain in rules.power_chains(|_| true) {
            let steps: Vec<bool> = chain.iter().map(|power| sheet.knows(*power)).collect();
            assert!(steps.is_sorted_by(|before, after| before >= after), "{name}: {chain:?} {steps:?}");
        }
        for chain in rules.feat_chains(|_| true) {
            let steps: Vec<bool> = chain.iter().map(|feat| sheet.feats.contains(feat)).collect();
            assert!(steps.is_sorted_by(|before, after| before >= after), "{name}: {chain:?} {steps:?}");
        }
    }
    assert_eq!(jedi, 3);
}

/// The player of K2 is a Jedi from the start. He has the feats that others of his class don't get, and 25 hit points more.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_new_characters_have_been_to_war() {
    let rules = k2();
    for class in [ClassId::JEDI_GUARDIAN, ClassId::JEDI_CONSULAR, ClassId::JEDI_SENTINEL] {
        let mut level = first_level(&rules, class);
        let sheet = level.sheet().clone();
        level.recommend_feats();
        level.recommend_powers();
        assert_eq!(level.feats().len(), usize::from(level.feat_gain().normal), "the feats of {class:?}");
        assert_eq!(level.powers().len(), usize::from(level.power_gain()), "the powers of {class:?}");
        for feat in [FeatId::WAR_VETERAN, FeatId::FLURRY, FeatId::RAPID_SHOT, FeatId::JEDI_DEFENSE] {
            assert!(sheet.feats.contains(&feat), "{class:?} has {feat:?}");
        }
        let rule = rules.class(class).expect("a class of the game");
        let score = |ability| modifier(sheet.abilities[ability].into());
        let points = bare(&rules, &sheet, |it| (it.max_hit_points(), it.max_force_points()));
        let hit_points = i32::from(rule.hit_die) + score(Ability::Constitution) + 25;
        assert_eq!(points, (hit_points, i32::from(rule.force_die) + score(Ability::Wisdom)), "{class:?}");
    }
}

/// Every companion of K2 with a column of his own reaches the last level, and learns what the column says.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_companions_learn_their_own_feats() {
    let rules = k2();
    let grown = |class, who| {
        let experience = rules.experience_after(29);
        let sheet = Sheet {
            experience,
            growth: Growth::Total { hit_points: 0, force_points: 0 },
            ..Sheet::new(class, Abilities::new([14; 6]))
        };
        bare(&rules, &sheet, |it| it.level_up_by_itself(0, who))
    };
    let handmaiden = grown(ClassId::SOLDIER, Some(Companion::Handmaiden));
    assert_eq!(handmaiden.level(), 30);
    let has = |sheet: &Sheet, feats: std::ops::RangeInclusive<u16>| {
        feats.into_iter().all(|feat| sheet.feats.contains(&FeatId(feat)))
    };
    assert!(has(&handmaiden, 209..=219), "the strikes of her people and all ranks of fighting unarmed");
    let bao_dur = grown(ClassId(9), Some(Companion::BaoDur));
    assert!(has(&bao_dur, 212..=219) && has(&bao_dur, 221..=223) && !has(&bao_dur, 4..=4), "but no heavy armor");
    assert!(has(&grown(ClassId::SCOUT, Some(Companion::Hanharr)), 224..=225));
    let consular = grown(ClassId::JEDI_CONSULAR, Some(Companion::Kreia));
    assert!(!has(&consular, 3..=3) && !has(&consular, 5..=5));
    let powers = &consular.classes[0].powers;
    assert!([258, 259, 260, 265].map(PowerId).iter().all(|form| powers.contains(form)));
    let learned = (1..=30)
        .map(|level| usize::from(rules.class(ClassId::JEDI_CONSULAR).map_or(0, |it| it.power_gain(level))))
        .sum::<usize>();
    assert_eq!(powers.len(), learned + 4, "every power of every level, and the four forms");
}

/// Someone with a weapon.
struct Fighter {
    sheet: Sheet,
    equipment: Equipment,
    effects: Vec<Effect>,
}

impl Fighter {
    fn new(rules: &Rules, sheet: Sheet, slot: Slot, thing: &Uti) -> Self {
        let mut this = Self { sheet, equipment: Equipment::default(), effects: Vec::new() };
        let thing = rules.read_item(ItemKey(0), thing);
        this.effects.extend(rules.worn_effects(&thing, slot));
        assert!(rules.put_on(&mut this.equipment, thing, slot).is_empty());
        this
    }

    fn as_creature<'a>(&'a self, rules: &'a Rules) -> Creature<'a> {
        Creature::new(rules, &self.sheet, &self.equipment, &self.effects)
    }
}

/// Lets the two hit each other in turn until one has no hit points left. Gives who that is, and every roll.
fn fight(rules: &Rules, fighters: [&Fighter; 2], seed: u32) -> (usize, Vec<i32>) {
    let mut state = seed;
    // The generator of the original's C runtime.
    let mut random = move || {
        state = state.wrapping_mul(214_013).wrapping_add(2_531_011);
        (state >> 16) as u16 & 0x7fff
    };
    let creatures = fighters.map(|fighter| fighter.as_creature(rules));
    let mut lives = creatures.map(|creature| creature.max_hit_points());
    let mut rolls = Vec::new();
    for turn in 0..1000 {
        let (attacker, target) = (turn % 2, 1 - turn % 2);
        let (me, them) = (creatures[attacker], creatures[target]);
        let strike = me.strike(Hand::Main, false);
        let attack = Attack {
            strike,
            combat_move: None,
            distance: 1.0,
            sight: Sight::Seen,
            certainty: Certainty::None,
            deflection: Deflection::Impossible,
            is_answered: true,
            aid: PartyAid::default(),
        };
        let roll = me.roll_attack(&attack, Some(&them), &mut random);
        rolls.push(roll.total());
        if roll.result.is_hit() {
            let hit = Hit {
                strike,
                is_critical: roll.result == AttackResult::Critical,
                is_sneak_attack: false,
                combat_move: None,
                weighting: Weighting::None,
                opponent: Some(them.as_opponent()),
            };
            let damage = me.roll_damage(&hit, &mut them.protection(), &mut random).damage.total;
            rolls.push(damage);
            lives[target] -= damage;
            if lives[target] <= 0 {
                return (target, rolls);
            }
        }
    }
    panic!("nobody wins with the seed {seed}");
}

/// The C++ engine's `kotor_combat`: a new soldier fights the first enemies of the game to the end. The same seeds give the
/// same fights.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_fight_on_the_endar_spire_ends() {
    let install = open("KOTOR_INSTALL");
    let rules = load(&install);
    let resources = install.every_resource().expect("whole archives");
    // The enemy and his sword are in the archives of the first module.
    let read = |name: &str, kind| {
        let id = ResId { name: ResRef::new(name).expect("a name"), kind };
        let resource = resources.iter().find(|resource| resource.id() == id).expect("a template of the game");
        Gff::read(&resource.read().expect("a readable file")).expect("a whole template").root
    };
    let sword = |name| Uti::read(&read(name, ResType::UTI), CodePage::Western);
    let trooper = Utc::read(&read("n_sithsoldier003", ResType::UTC), CodePage::Western);
    let held = trooper.equipment.iter().map(|held| (Slot::from_mask(held.slot), held.item.clone())).collect::<Vec<_>>();
    let theirs = "g_w_vbroshort002";
    assert_eq!(held, [(Some(Slot::RightWeapon), Source::Template(ResRef::new(theirs).expect("a name")))]);
    let trooper = rules.read_sheet(&trooper).expect("a sheet");
    let enemy = Fighter::new(&rules, trooper, Slot::RightWeapon, &sword(theirs));
    let soldier = first_level(&rules, ClassId::SOLDIER).finish();
    let soldier = Fighter::new(&rules, soldier, Slot::RightWeapon, &sword("g_w_shortswrd01"));
    let fights =
        |seeds: std::ops::Range<u32>| seeds.map(|seed| fight(&rules, [&soldier, &enemy], seed)).collect::<Vec<_>>();
    let first = fights(0..50);
    assert_eq!(first, fights(0..50));
    assert!(first.iter().all(|(loser, _)| *loser == 1), "every player gets past the first enemies");
    let different = first.iter().map(|(_, rolls)| rolls).collect::<std::collections::BTreeSet<_>>();
    assert!(different.len() > 45, "only {} of 50 seeds give a fight of their own", different.len());
}

/// The rows of the screens for skills: a scout with 8 in intelligence, whose awareness is a class skill and whose
/// persuasion isn't.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_skills_cost_what_the_screens_of_the_original_say() {
    let rules = k1();
    let mut level =
        LevelUp::new(&rules, &Sheet::new(ClassId::SCOUT, AbilityPurchase::default().scores()), None).expect("a level");
    assert_eq!(level.sheet().skill_points, 8, "four times 6 / 2 - 1");
    assert_eq!([level.skill_cost(Skill::Awareness), level.skill_cost(Skill::Persuade)], [1, 2]);
    while level.raise_skill(Skill::Awareness) {}
    while level.raise_skill(Skill::Persuade) {}
    let ranks = [Skill::Awareness, Skill::Persuade].map(|skill| level.sheet().skills.get(skill));
    assert_eq!((ranks, level.sheet().skill_points), ([4, 2], 0));
    let sword = rules.base_item(BaseItemId(2)).expect("a long sword");
    assert_eq!(sword.slots, Slot::RightWeapon.mask() | Slot::LeftWeapon.mask());
}

/// No whole number of Force points may depend on how a compiler rounds: only the factors 0.9 and 0.7 lose a point.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_powers_cost_what_the_original_asks() {
    let rules = k1();
    for (power, info) in rules.powers().filter(|(_, power)| power.kind == PowerKind::Force) {
        let cost = |alignment| {
            let sheet = Sheet { alignment: Alignment::new(alignment), ..Sheet::default() };
            bare(&rules, &sheet, |it| Creature { is_in_party: true, ..it }.power_cost(info))
        };
        assert_eq!(cost(50), i32::from(info.cost), "{power:?} costs the neutral what the table says");
        let extremes = (cost(0), cost(100));
        match info.side {
            None => assert_eq!(extremes, (cost(50), cost(50)), "{power:?} belongs to no side"),
            Some(ke_rules::Side::Light) => assert!(extremes.0 > extremes.1, "{power:?} {extremes:?}"),
            Some(ke_rules::Side::Dark) => assert!(extremes.0 < extremes.1, "{power:?} {extremes:?}"),
        }
    }
}

/// The human player, a bantha, and a turret that stands still. Both games have them in the same rows; K2 changed the walk
/// of the player's character.
fn check_bodies(variable: &str, player_walk: f32) {
    let install = open(variable);
    let bodies = Bodies::load(|name| table(&install, name)).expect("whole tables");
    let player = bodies.body(91);
    assert_eq!((player.radius, player.space, player.height), (0.35, 0.4, 1.6));
    assert_eq!((player.drive.acceleration, player.drive.top_speed), (50.0, 5.4));
    let normal = SpeedFactor::default();
    let speeds = |number: i32, appearance: i32| {
        let speed = bodies.speed(bodies.speed_row(number, appearance));
        (speed.walk(normal), speed.run(normal))
    };
    assert_eq!(speeds(0, 91), (player_walk, 5.4), "the row of the player's character");
    assert_eq!(speeds(7, 91), (1.7, 5.4));
    assert_eq!((bodies.body(53).radius, bodies.body(53).space, speeds(7, 53)), (1.0, 2.2, (1.25, 2.5)));
    assert_eq!(speeds(7, 182), (0.0, 1.0));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_bodies_have_their_sizes_and_speeds() {
    check_bodies("KOTOR_INSTALL", 3.2);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_bodies_have_their_sizes_and_speeds() {
    check_bodies("KOTOR2_INSTALL", 1.7);
}
