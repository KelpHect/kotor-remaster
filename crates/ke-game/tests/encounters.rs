//! Encounters: who makes them start, who comes, and what happens when all of those are dead.

mod common;

use common::{Code, Play, begin, install, load, nothing, ran, resref};
use ke_formats::gff::Struct;
use ke_formats::objects::{CreatureClass, Utc};
use ke_formats::{CodePage, Game, Install, ResId, ResType, TwoDa};
use ke_frame::{ObjectId, StepInput};
use ke_game::encounter::{Encounter, Guest, Spot};
use ke_game::faction::{ENEMY, Factions, reputation};
use ke_game::object::{Hook, Kind, Object, ObjectType};
use ke_game::{Output, World, combat, step, trigger};
use ke_math::Vec3;
use ke_rules::{Candidate, ClassId, ClassLevels};
use ke_script::Action;

/// The faction that is an enemy of the player's.
const HOSTILE: i32 = 1;

/// An area with the player's character at the origin and an encounter between 10 and 15 metres east of it.
struct Ambush {
    play: Play,
    leader: ObjectId,
    encounter: ObjectId,
}

impl Ambush {
    /// The guests are given by the names of their templates and their challenge ratings.
    fn new(game: Game, guests: &[(&str, f32)], least: i32, most: i32) -> Self {
        let mut play = Play::new(game);
        play.add_rules();
        let factions = TwoDa::read(b"2DA V2.0\n\nlabel hostile\n0 Player 0\n1 Hostile 100\n").expect("a table");
        play.world.factions = Factions::read(&factions);
        for (name, _) in guests {
            play.content.insert(ResId::new(resref(name), ResType::UTC), soldier(name));
        }
        let guest = |(name, rating): &(&str, f32)| Guest {
            template: resref(name),
            candidate: Candidate { rating: *rating, is_single: false, guaranteed: 0 },
        };
        let spot = |x: f32| Spot { position: Vec3::new(x, 0.0, 0.0), orientation: Vec3::Y };
        let part = Encounter {
            active: true,
            least,
            most,
            guests: guests.iter().map(guest).collect(),
            spots: vec![spot(20.0), spot(30.0), spot(-5.0)],
            ..Encounter::default()
        };
        let corners = [(10.0, -5.0), (15.0, -5.0), (15.0, 5.0), (10.0, 5.0)];
        let encounter = play.ground(Kind::Encounter(Box::new(part)), "encounter", &corners);
        play.world.objects.get_mut(encounter).expect("it is there").faction = HOSTILE;
        let leader = play.player(0.0);
        set_level(&mut play.world, leader, 6);
        play.step();
        Self { play, leader, encounter }
    }

    fn part(&mut self) -> &mut Encounter {
        self.play.world.objects.get_mut(self.encounter).and_then(Object::encounter_mut).expect("it is there")
    }

    fn enter(&mut self) {
        trigger::walk(&mut self.play.world, self.leader, Vec3::new(12.0, 0.0, 0.0));
    }

    fn leave(&mut self) {
        trigger::walk(&mut self.play.world, self.leader, Vec3::ZERO);
    }

    /// The living creatures that it brought in, in the order of their arrival.
    fn arrived(&self) -> Vec<&Object> {
        let creatures = self.play.world.objects.of_type(ObjectType::Creature);
        let is_guest = |creature: &&Object| creature.creature().is_some_and(|part| part.encounter == self.encounter);
        creatures.filter(is_guest).filter(|creature| !self.play.world.is_dead(creature.id())).collect()
    }

    fn templates(&self) -> Vec<String> {
        self.arrived().iter().map(|creature| creature.template.to_string()).collect()
    }

    fn kill_all(&mut self) {
        let guests: Vec<ObjectId> = self.arrived().iter().map(|creature| creature.id()).collect();
        let leader = self.leader;
        self.play.act(|ctx| guests.iter().for_each(|guest| combat::kill(ctx, *guest, leader)));
    }

    fn steps(&mut self, count: usize) {
        (0..count).for_each(|_| drop(self.play.step()));
    }
}

/// A template of the enemies' side.
fn soldier(tag: &str) -> Utc {
    let nothing = Struct { id: u32::MAX, fields: Vec::new() };
    let class = CreatureClass { class: 0, level: 3, ..CreatureClass::read(&nothing, CodePage::Western) };
    Utc {
        tag: tag.to_owned(),
        is_player: false,
        classes: vec![class],
        abilities: [10; 6],
        faction: Some(HOSTILE as u16),
        hit_points: 5,
        current_hit_points: 5,
        ..Utc::read(&nothing, CodePage::Western)
    }
}

fn set_level(world: &mut World, id: ObjectId, level: u8) {
    let creature = world.objects.get_mut(id).and_then(Object::creature_mut).expect("a creature");
    creature.sheet.classes = vec![ClassLevels { class: ClassId(0), level, drained: 0, powers: Vec::new() }];
}

#[test]
fn an_enemy_makes_creatures_come_one_in_each_step_at_the_farthest_place() {
    let mut ambush = Ambush::new(Game::K1, &[("strong", 9.0), ("weak", 1.0)], 3, 6);
    ambush.play.script("entered", nothing());
    ambush.play.script("spawned", nothing());
    ambush.play.hook(ambush.encounter, Hook::Enter, "entered");
    assert_eq!(ambush.arrived().len(), 0, "nobody is there before");
    ambush.enter();
    assert_eq!(ambush.play.step(), [ran("entered", ambush.encounter)]);
    // Alone at level 6 the leader counts as somebody of level 3, which makes a budget of 2.25. The weak ones cost 1.5
    // each, and the one that is there to fill up costs nothing.
    assert_eq!(ambush.templates(), ["weak"], "the first one comes in the same step");
    let first = ambush.arrived()[0];
    assert_eq!((first.position().x, first.orientation), (30.0, Vec3::Y), "farthest from who came in");
    assert_eq!((first.faction, first.hit_points), (HOSTILE, 5));
    let first = first.id();
    ambush.steps(1);
    assert_eq!(ambush.templates().len(), 2);
    ambush.steps(20);
    assert_eq!(ambush.templates(), ["weak"; 3]);
    assert_eq!((ambush.part().alive, ambush.part().started), (3, true));
    let is_encounter_creature = Code::new().object(0).call(Action::GetIsEncounterCreature).call(Action::PrintInteger);
    assert_eq!(ambush.play.printed(first, is_encounter_creature), ["1"]);
}

#[test]
fn companions_count_half_and_enemies_far_away_not_at_all() {
    let start = |others: &[(f32, bool)]| {
        let mut ambush = Ambush::new(Game::K1, &[("strong", 6.0), ("weak", 1.0)], 1, 6);
        ambush.part().difficulty = 1;
        for (x, joins) in others {
            let other = ambush.play.creature("other", *x);
            set_level(&mut ambush.play.world, other, 12);
            if *joins {
                ambush.play.world.party.join(other);
            } else {
                ambush.play.world.objects.get_mut(other).expect("it is there").faction = HOSTILE;
            }
        }
        ambush.enter();
        ambush.steps(10);
        ambush.templates()
    };
    // Four of level 6 would be worth a strong one. Alone the leader is worth 1.5 to the third.
    assert_eq!(start(&[]), ["weak", "weak"]);
    assert_eq!(start(&[(0.0, true), (0.0, true), (0.0, true)])[0], "strong", "twelve levels count as six");
    assert_eq!(start(&[(43.0, true), (-19.0, true), (0.0, true)]), start(&[(0.0, true)]), "30 metres is the limit");
    assert_eq!(start(&[(0.0, false), (0.0, false), (0.0, false)]), ["weak", "weak"], "they are no enemies");
}

#[test]
fn an_encounter_that_is_turned_off_only_runs_its_script_which_can_turn_it_on() {
    let mut ambush = Ambush::new(Game::K1, &[("weak", 1.0)], 1, 1);
    ambush.part().active = false;
    ambush.play.script("entered", nothing());
    ambush.play.hook(ambush.encounter, Hook::Enter, "entered");
    ambush.enter();
    assert_eq!(ambush.play.step(), [ran("entered", ambush.encounter)]);
    ambush.steps(5);
    assert_eq!(ambush.templates().len(), 0);
    ambush.leave();
    ambush.steps(1);
    ambush.play.script("entered", Code::new().object(0).int(1).call(Action::SetEncounterActive).end());
    ambush.enter();
    ambush.steps(1);
    assert_eq!(ambush.templates(), ["weak"], "who is in it already makes it start");
}

#[test]
fn some_encounters_wait_for_the_party() {
    let mut ambush = Ambush::new(Game::K1, &[("weak", 1.0)], 1, 1);
    ambush.part().party_only = true;
    let stranger = ambush.play.creature("stranger", 0.0);
    // The player's own faction, but nobody of the party.
    ambush.play.world.objects.get_mut(stranger).expect("it is there").faction = 0;
    set_level(&mut ambush.play.world, stranger, 6);
    let mut other = Ambush { play: Play { world: ambush.play.world.clone(), ..ambush.play }, ..ambush };
    trigger::walk(&mut other.play.world, stranger, Vec3::new(12.0, 1.0, 0.0));
    other.steps(5);
    assert_eq!(other.templates().len(), 0);
    trigger::walk(&mut other.play.world, stranger, Vec3::ZERO);
    other.steps(1);
    other.part().party_only = false;
    trigger::walk(&mut other.play.world, stranger, Vec3::new(12.0, 1.0, 0.0));
    other.steps(5);
    assert_eq!(other.templates(), ["weak"]);
}

#[test]
fn it_is_over_when_all_are_dead() {
    let mut ambush = Ambush::new(Game::K1, &[("weak", 1.0)], 2, 2);
    ambush.play.script("exhausted", nothing());
    ambush.play.hook(ambush.encounter, Hook::Exhausted, "exhausted");
    ambush.enter();
    ambush.steps(5);
    let first = ambush.arrived()[0].id();
    let leader = ambush.leader;
    ambush.play.act(|ctx| combat::kill(ctx, first, leader));
    assert_eq!(ambush.play.step(), [], "one is left");
    ambush.kill_all();
    assert_eq!(ambush.play.step(), [ran("exhausted", ambush.encounter)]);
    assert_eq!((ambush.part().active, ambush.part().started), (false, false));
    ambush.leave();
    ambush.steps(1);
    ambush.enter();
    ambush.steps(60);
    assert_eq!(ambush.templates().len(), 0, "it doesn't start again");
}

#[test]
fn it_becomes_active_again_after_its_time_and_only_so_often() {
    let mut ambush = Ambush::new(Game::K1, &[("weak", 1.0)], 2, 2);
    ambush.part().reset_after = Some(30);
    ambush.part().most_resets = 1;
    ambush.enter();
    ambush.steps(5);
    ambush.kill_all();
    ambush.steps(60 * 30 - 1);
    assert_eq!(ambush.templates().len(), 0);
    ambush.steps(3);
    assert_eq!(ambush.templates(), ["weak"; 2], "the leader is still there");
    assert_eq!(ambush.part().resets, 1);
    ambush.kill_all();
    ambush.steps(60 * 40);
    assert_eq!(ambush.templates().len(), 0, "once was enough");
    let ask = |action| Code::new().object(0).call(action).call(Action::PrintInteger);
    let set = |action, value| Code::new().object(0).int(value).call(action);
    let code = set(Action::SetEncounterSpawnsMax, -1).with_call(ask(Action::GetEncounterSpawnsMax));
    assert_eq!(ambush.play.printed(ambush.encounter, code), ["-1"]);
    ambush.steps(3);
    assert_eq!(ambush.templates(), ["weak"; 2], "now it may do so for ever");
    assert_eq!(ambush.play.printed(ambush.encounter, ask(Action::GetEncounterSpawnsCurrent)), ["2"]);
}

#[test]
fn scripts_ask_for_the_difficulty_by_row_and_get_its_value() {
    let ask = || Code::new().object(0).call(Action::GetEncounterDifficulty).call(Action::PrintInteger);
    let set = |row| Code::new().object(0).int(row).call(Action::SetEncounterDifficulty).with_call(ask());
    for (game, nothing) in [(Game::K1, "1"), (Game::K2, "0")] {
        let mut ambush = Ambush::new(game, &[], 0, 0);
        assert_eq!(ambush.play.printed(ambush.encounter, set(3)), ["5"]);
        assert_eq!(ambush.play.printed(ambush.encounter, set(7)), ["5"], "there is no such row");
        assert_eq!(ambush.play.printed(ambush.leader, ask()), [nothing]);
    }
}

#[test]
fn k2_spreads_its_creatures_over_all_places_and_misses_those_that_scripts_take_away() {
    let mut ambush = Ambush::new(Game::K2, &[("one", 1.0)], 6, 6);
    ambush.enter();
    ambush.steps(20);
    // Those who find their place taken stand beside it.
    let nearest = |x: f32| [20, 30, -5].into_iter().find(|place| (*place as f32 - x).abs() < 3.0).expect("a place");
    let places = |ambush: &Ambush| ambush.arrived().iter().map(|it| nearest(it.position().x)).collect::<Vec<_>>();
    assert_eq!(places(&ambush), [20, 20, 30, 30, -5, -5]);
    let guests: Vec<ObjectId> = ambush.arrived().iter().map(|guest| guest.id()).collect();
    for guest in guests {
        let vanish = Code::new().float(0.0).int(0).float(0.0).object(0).call(Action::DestroyObject);
        ambush.play.printed(guest, vanish);
    }
    assert_eq!((ambush.part().alive, ambush.part().active), (0, false));

    let mut ambush = Ambush::new(Game::K2, &[("one", 1.0)], 2, 2);
    ambush.enter();
    ambush.steps(20);
    assert_eq!(places(&ambush), [30, 30], "too few for all places: everybody appears at the second one");
}

/// Leads a character of level 8 into every encounter of a module that is active, and expects creatures. Gives back what
/// the character thinks of them.
fn walk_into_all(install: &Install, module: &str) -> Vec<i32> {
    let content = load(install, module);
    let mut world = begin(&content, module);
    let mut output = Output::default();
    let mut go = |world: &mut World, steps: usize| {
        (0..steps).for_each(|_| step(world, &content, &StepInput::default(), &mut output));
    };
    // Long enough for the scripts that turn encounters on and off by what has happened in the story.
    go(&mut world, 180);
    let leader = world.party.leader();
    set_level(&mut world, leader, 8);
    let encounters: Vec<ObjectId> = world.objects.of_type(ObjectType::Encounter).map(Object::id).collect();
    let mut started = 0;
    for encounter in encounters {
        let find = |world: &World| world.objects.get(encounter).and_then(Object::encounter).expect("it stays").clone();
        let part = find(&world);
        let outline = world.area.region(encounter).expect("it has ground").outline.clone();
        // Some have started already, because the entry of the module or another encounter lies in them. Those of the
        // player's own side never do.
        let opinion = reputation(&world.objects, &world.party, &world.factions, leader, encounter);
        let is_empty = part.guests.is_empty() || outline.len() < 3;
        if part.started || !part.active || is_empty || opinion > ENEMY {
            continue;
        }
        trigger::jump(&mut world, leader, outline.iter().copied().sum::<Vec3>() / outline.len() as f32);
        go(&mut world, 1);
        let first = find(&world);
        assert_eq!((first.alive, first.started), (1, true), "{module}: {part:?}");
        go(&mut world, 30);
        let done = find(&world);
        assert!(done.waiting.is_empty() && (1..=part.most.max(part.least)).contains(&done.alive), "{module}: {done:?}");
        let has_single = part.guests.iter().any(|guest| guest.candidate.is_single);
        assert!(has_single || done.alive >= part.least, "{module}: {done:?}");
        started += 1;
    }
    assert!(started > 0, "{module} has none that is active");
    let guests = world
        .objects
        .of_type(ObjectType::Creature)
        .filter(|creature| creature.creature().is_some_and(|part| part.encounter.is_valid()));
    let opinion = |guest: &Object| reputation(&world.objects, &world.party, &world.factions, guest.id(), leader);
    let opinions: Vec<i32> = guests
        .map(|guest| {
            assert!(guest.hit_points > 0, "{module}: {} is dead", guest.tag());
            opinion(guest)
        })
        .collect();
    println!("{module}: {started} encounters brought in {} creatures", opinions.len());
    opinions
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn all_encounters_of_modules_of_the_first_game_bring_in_enemies() {
    let install = install("KOTOR_INSTALL");
    for module in ["tar_m03aa", "tar_m03ab", "tar_m05aa", "korr_m34aa", "sta_m45ab"] {
        let opinions = walk_into_all(&install, module);
        assert!(opinions.iter().all(|opinion| *opinion <= ENEMY), "{module}: {opinions:?}");
    }
}

/// Some bring in soldiers who fight on the player's side.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn all_encounters_of_modules_of_the_second_game_bring_in_creatures() {
    let install = install("KOTOR2_INSTALL");
    for module in ["504ond", "506ond"] {
        assert!(!walk_into_all(&install, module).is_empty());
    }
}
