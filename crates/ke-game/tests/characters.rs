//! A new character from the six figures to the first module, and a new level of somebody, one command after the other.

mod common;

use std::sync::Arc;

use common::{Code, Play, install, resref};
use ke_formats::gff::Gender;
use ke_formats::objects::Utc;
use ke_formats::{Game, Ltr, ResId, ResRef, ResType};
use ke_frame::CreationCommand::{
    self as Do, Accept, Choose, Drop, Forget, GoBack, Lower, MakeByHand, MakeQuickly, Raise, Recommend, StartOver,
    SuggestName, TakeCandidate, TakeName, TakePortrait,
};
use ke_frame::{
    Command, CreationView, DraftNumbers, DraftView, Lesson, ObjectId, Progress, Refusal, Step, StepView, Way, Words,
};
use ke_game::object::{Creature, Kind};
use ke_game::{Content, NewCharacter, Output, World, view};
use ke_rules::testing::sheet;
use ke_rules::{AbilityPurchase, ClassId, FeatId, Growth, PowerId, Race, Sheet, Skill};
use ke_script::Action;

/// The figures of soldiers, scouts and scoundrels in the made-up rules: men first, women the other way round.
const FIGHTER: u8 = 2;
const ROGUE: u8 = 5;

/// A world with faces, bodies, names and the made-up rules.
fn world() -> Play {
    let mut play = Play::with_rules(Game::K1);
    let face = |row: usize| {
        let (sex, own) = (usize::from(row < 5), 10 * row);
        format!("{row} po_{row} {sex} {own} {} {} 1 po_{row}d1 po_{row}d2 po_{row}d3 po_{row}d\n", own + 1, own + 2)
    };
    let faces: String = (1..=8).map(face).collect();
    let columns = "baseresref sex appearancenumber appearance_s appearance_l forpc \
                   baseresrefe baseresrefve baseresrefvve baseresrefvvve";
    let others = "0 **** 4 **** **** **** 0 **** **** **** ****\n9 po_droid 0 99 **** **** 0 **** **** **** ****\n";
    let (nobody, droid) = others.split_at(others.find('9').expect("the droid's row"));
    play.table("portraits", &format!("2DA V2.0\n\n{columns}\n{nobody}{faces}{droid}"));
    let bodies: String = (0..100).map(|row| format!("{row} B p_a{row} p_b{row} 0\n")).collect();
    play.table("appearance", &format!("2DA V2.0\n\nmodeltype modela modelb normalhead\n{bodies}"));
    play.table("heads", "2DA V2.0\n\nhead\n0 p_head\n");
    for name in ["humanm", "humanf", "humanl"] {
        play.content.insert(ResId::new(resref(name), ResType::LTR), Ltr::read(&letters()).expect("a table"));
    }
    play
}

/// A table with which every name begins with three letters from a to d and ends with an e.
fn letters() -> Vec<u8> {
    let row = |chances: [f32; 5]| -> Vec<u8> {
        let all = chances.into_iter().chain([0.0; 23]);
        all.flat_map(f32::to_le_bytes).collect()
    };
    let (any, last) = (row([0.25, 0.5, 0.75, 1.1, 0.0]), row([0.0, 0.0, 0.0, 0.0, 1.1]));
    let mut bytes = b"LTR V1.0\x1c".to_vec();
    for _ in 0..1 + 28 + 28 * 28 {
        bytes.extend([&any[..], &any, &last].concat());
    }
    bytes
}

/// Gives commands one after the other, each in a step of its own, and looks at the pages in the end.
fn after(play: &mut Play, commands: &[Do]) -> CreationView {
    for command in commands {
        play.step_with(vec![Command::Creation(command.clone())]);
    }
    let shown = view(&play.world, &play.content, &play.output).creation.expect("the pages are open");
    CreationView::clone(&shown)
}

fn draft(play: &mut Play, commands: &[Do]) -> DraftView {
    after(play, commands).draft.expect("the player works on somebody")
}

fn begin() -> Play {
    let mut play = world();
    play.step_with(vec![Command::NewCharacter]);
    play
}

/// The sheet of the character with which the game began.
fn born(play: &Play) -> &Sheet {
    let player = play.world.objects.get(play.world.party.player).expect("the game has begun");
    &player.creature().expect("a creature").sheet
}

fn scores(draft: &DraftView) -> ([u8; 6], u8) {
    let StepView::Abilities(scores, points) = &draft.choice else { panic!("not the abilities: {draft:?}") };
    (scores.map(|score| score.score), *points)
}

fn ranks(draft: &DraftView) -> (Vec<i8>, u16) {
    let StepView::Skills(ranks, points) = &draft.choice else { panic!("not the skills: {draft:?}") };
    (ranks.iter().map(|rank| rank.rank).collect(), *points)
}

fn progress(draft: &DraftView) -> (Vec<Vec<(u16, Progress)>>, u8) {
    let (StepView::Feats(learning) | StepView::Powers(learning)) = &draft.choice else { panic!("{draft:?}") };
    let chain = |chain: &Vec<ke_frame::LearnableView>| chain.iter().map(|it| (it.number, it.progress)).collect();
    (learning.chains.iter().map(chain).collect(), learning.left)
}

#[test]
fn six_figures_have_six_faces() {
    let mut play = begin();
    let CreationView { candidates, draft } = after(&mut play, &[]);
    assert_eq!(draft, None);
    let who: Vec<_> = candidates.iter().map(|candidate| (candidate.class, candidate.gender)).collect();
    let (man, woman) = (Gender::Male, Gender::Female);
    assert_eq!(who, [(2, man), (1, man), (0, man), (0, woman), (1, woman), (2, woman)]);
    let models: Vec<String> = candidates.iter().map(|candidate| candidate.figure.model.to_string()).collect();
    let numbers: Vec<usize> = models.iter().map(|model| model[3..].parse().expect("p_b and a number")).collect();
    let bodies: Vec<usize> = numbers.iter().map(|number| number % 10).collect();
    assert_eq!(bodies, [1, 0, 2, 2, 0, 1], "a small, a medium and a large body");
    let mut faces: Vec<usize> = numbers.iter().map(|number| number / 10).collect();
    assert!(faces[..3].iter().all(|face| (5..9).contains(face)) && faces[3..].iter().all(|face| (1..5).contains(face)));
    faces.sort_unstable();
    faces.dedup();
    assert_eq!(faces.len(), 6, "nobody looks like somebody else");
}

#[test]
fn a_quick_character_only_gets_a_face_and_a_name() {
    let mut play = begin();
    let undecided = draft(&mut play, &[TakeCandidate(FIGHTER)]);
    assert_eq!((undecided.way, undecided.steps.as_slice(), undecided.numbers), (Way::Undecided, &[][..], None));
    let quick = draft(&mut play, &[MakeQuickly]);
    assert_eq!((quick.steps.as_slice(), quick.next), (&[Step::Portrait, Step::Name, Step::Finish][..], 0));
    // 16 in dexterity adds 3 to 10, and the class nothing.
    let numbers =
        DraftNumbers { abilities: [16, 14, 14, 10, 12, 10], hit_points: 12, defence: 12, saves: [2 + 1, 2, 1] };
    assert_eq!(quick.numbers.map(|numbers| (numbers.hit_points, numbers.defence)), Some((12, 12)), "{numbers:?}");
    let StepView::Portrait(faces, face) = &quick.choice else { panic!("the face comes first") };
    assert_eq!((faces.len(), faces[*face].picture), (4, quick.portrait));
    let other = &faces[(face + 1) % 4];
    let named = draft(&mut play, &[Accept, TakePortrait(other.portrait)]);
    assert_eq!(
        (named.next, named.portrait, &named.figure),
        (1, other.picture, &other.figure),
        "an accept is too little"
    );
    let StepView::Name(suggestion) = &named.choice else { panic!("the name comes second") };
    assert_eq!(suggestion.split(' ').count(), 2, "{suggestion}");

    let last = draft(&mut play, &[TakeName(String::new()), TakeName("Somebody".to_owned())]);
    assert_eq!((last.next, &last.name, &last.choice), (2, &Words::Own("Somebody".to_owned()), &StepView::Nothing));
    play.step_with(vec![Command::Creation(Accept)]);
    assert_eq!(play.world.creation, None);
    assert_eq!(play.world.destination.as_ref().map(|way| way.module), Some(resref("end_m01aa")));
    let player = play.world.objects.get(play.world.party.player).expect("the game has begun");
    assert_eq!(player.full_name(&play.content, Gender::Male).to_string(), "Somebody");
    assert_eq!((player.hit_points, player.max_hit_points), (12, 12));
    let creature = player.creature().expect("a creature");
    assert_eq!((creature.gender, creature.appearance % 10), (0, 2));
    assert_eq!((creature.sound_set, creature.membership.made_by_player), (Some(85), true));
    assert_eq!(creature.sheet.feats, [FeatId(1), FeatId(2)], "one of the class and the recommended one");
    let quick = NewCharacter::quick(&play.content, ClassId::SOLDIER, Gender::Male).expect("a character");
    assert_eq!((quick.sheet, quick.portrait), (creature.sheet.clone(), 5));
}

#[test]
fn a_custom_character_is_what_the_player_chooses() {
    let mut play = begin();
    let made = draft(&mut play, &[TakeCandidate(FIGHTER), MakeByHand]);
    assert_eq!(made.steps, [Step::Portrait, Step::Abilities, Step::Skills, Step::Feats, Step::Name, Step::Finish]);
    assert_eq!(made.numbers, None, "nothing is decided");

    let abilities = draft(&mut play, &[TakePortrait(6)]);
    assert_eq!(scores(&abilities), ([8; 6], 30));
    let StepView::Abilities(shown, _) = &abilities.choice else { panic!("the abilities come second") };
    assert_eq!((shown[0].modifier, shown[0].cost, shown[0].is_lowest, shown[0].is_highest), (-1, 1, true, false));
    let strong = [vec![Raise(0); 11], vec![Raise(1), Lower(1), Lower(1), Raise(9), Accept]].concat();
    let strong = draft(&mut play, &strong);
    assert_eq!((scores(&strong), strong.next), (([18, 8, 8, 8, 8, 8], 14), 1), "14 points are still there");
    let StepView::Abilities(shown, _) = &strong.choice else { panic!("still the abilities") };
    assert_eq!((shown[0].modifier, shown[0].cost, shown[0].is_lowest, shown[0].is_highest), (4, 3, false, true));
    let wise = [vec![Raise(3); 6], vec![Raise(2); 6], vec![Raise(5), Raise(5)]].concat();
    assert_eq!(scores(&draft(&mut play, &wise)), ([18, 8, 14, 14, 8, 10], 0));

    let skills = draft(&mut play, &[Accept]);
    let numbers = DraftNumbers { abilities: [18, 8, 14, 14, 8, 10], hit_points: 12, defence: 9, saves: [4, -1, -1] };
    assert_eq!(skills.numbers, Some(numbers));
    assert_eq!(ranks(&skills), (vec![0; 8], 12), "four times half of two and two of the intelligence");
    let StepView::Skills(shown, _) = &skills.choice else { panic!("the skills come third") };
    let awareness = &shown[Skill::Awareness as usize];
    let persuade = &shown[Skill::Persuade as usize];
    assert_eq!((awareness.cost, awareness.limit, awareness.is_class_skill, awareness.is_lowest), (1, 4, true, true));
    assert_eq!((persuade.cost, persuade.limit, persuade.is_class_skill, persuade.refusal), (2, 2, false, None));
    let trained = [vec![Raise(3); 5], vec![Raise(4); 3], vec![Raise(1), Lower(1), Lower(1)]].concat();
    assert_eq!(ranks(&draft(&mut play, &trained)), (vec![0, 0, 0, 4, 2, 0, 0, 0], 4));

    let feats = draft(&mut play, &[Accept]);
    assert_eq!(feats.granted, [1]);
    let open = vec![(1, Progress::Granted), (2, Progress::Available), (3, Progress::OutOfReach)];
    assert_eq!(progress(&feats), (vec![open], 1));
    let chosen = draft(&mut play, &[Accept, Choose(3), Choose(2)]);
    let taken = vec![(1, Progress::Granted), (2, Progress::Chosen), (3, Progress::OutOfReach)];
    assert_eq!((chosen.next, progress(&chosen)), (3, (vec![taken], 0)));

    let named = draft(&mut play, &[Accept, TakeName("Somebody".to_owned())]);
    assert_eq!(named.next, 5);
    play.step_with(vec![Command::Creation(Accept)]);
    let sheet = born(&play);
    assert_eq!((sheet.skill_points, sheet.skills.get(Skill::Awareness)), (4, 4));
    assert_eq!((sheet.level(), &sheet.feats), (1, &vec![FeatId(1), FeatId(2)]));
}

#[test]
fn every_step_starts_anew_when_the_player_goes_back() {
    let mut play = begin();
    let to_the_feats = [TakeCandidate(FIGHTER), MakeByHand, TakePortrait(6), Recommend, Accept, Recommend, Accept];
    let first = draft(&mut play, &to_the_feats);
    let again = draft(&mut play, &[Choose(2), Accept, GoBack]);
    assert_eq!(first, again, "the feat is given back");
    let skills = draft(&mut play, &[Choose(2), GoBack]);
    assert_eq!((skills.next, ranks(&skills).0), (2, vec![0; 8]));
    assert!(skills.numbers.is_some(), "the abilities stay");
    let abilities = draft(&mut play, &[GoBack]);
    assert_eq!((scores(&abilities), abilities.numbers), (([8; 6], 30), None));
    assert_eq!(draft(&mut play, &[Recommend, Accept, Recommend, Accept]), first, "nothing is won or lost");

    let undecided = draft(&mut play, &[StartOver]);
    assert_eq!((undecided.way, undecided.portrait), (Way::Undecided, resref("po_6")), "the face stays");
    let quick = draft(&mut play, &[MakeQuickly, TakePortrait(7), TakeName("Somebody".to_owned())]);
    let same = draft(&mut play, &[GoBack, GoBack, GoBack, MakeQuickly, TakePortrait(7)]);
    assert_eq!((quick.numbers, &quick.name), (same.numbers, &same.name));
    assert_eq!(after(&mut play, &[StartOver, GoBack]).draft, None);
    let figures = after(&mut play, &[]).candidates;
    assert_eq!(figures[usize::from(FIGHTER)].figure.model, resref("p_b72"), "the figure keeps the face");
    assert_eq!(draft(&mut play, &[TakeCandidate(FIGHTER)]).name, Words::Own(String::new()), "but not the name");
}

#[test]
fn leaving_a_page_forgets_what_was_chosen_on_it() {
    let mut play = begin();
    let abilities = draft(&mut play, &[TakeCandidate(ROGUE), MakeByHand, TakePortrait(1)]);
    assert_eq!(draft(&mut play, &[Raise(0), Raise(3), Forget]), abilities);
    let skills = draft(&mut play, &[Recommend, Accept]);
    assert_eq!(draft(&mut play, &[Raise(3), Recommend, Forget]), skills);
    let feats = draft(&mut play, &[Accept]);
    assert_eq!(progress(&feats).0[0][1], (2, Progress::OutOfReach), "it needs a better attack");
    let named = draft(&mut play, &[Accept]);
    assert_eq!(named.next, 4, "nothing can be chosen, so nothing has to be");
    let suggested = |draft: &DraftView| match &draft.choice {
        StepView::Name(name) => name.clone(),
        other => panic!("not the name: {other:?}"),
    };
    let names = [named, draft(&mut play, &[SuggestName]), draft(&mut play, &[Forget])].map(|draft| suggested(&draft));
    assert!(names[0] != names[1] && names[1] != names[2], "{names:?}");
}

/// Goes through the pages at random until the game begins. `None` when that takes too long.
fn wander<'a>(play: &'a mut Play, pick: &mut dyn FnMut(i32) -> u16) -> Option<&'a Sheet> {
    play.world.destination = None;
    play.step_with(vec![Command::NewCharacter]);
    for _ in 0..600 {
        let (number, feat) = (pick(9), pick(130));
        let shown = view(&play.world, &play.content, &play.output).creation;
        let choice = shown.as_ref().and_then(|shown| Some(&shown.draft.as_ref()?.choice));
        let face = if let Some(StepView::Portrait(faces, _)) = choice {
            faces[usize::from(feat) % faces.len()].portrait
        } else {
            0
        };
        let command = match pick(100) {
            0..3 => GoBack,
            3 => Forget,
            4 => Recommend,
            5..10 => TakeCandidate(number as u8),
            10..15 => MakeByHand,
            15..20 => TakePortrait(face),
            20..25 => TakeName("Somebody".to_owned()),
            25..40 => Accept,
            40..45 => Choose(number),
            45..50 => Choose(feat),
            50..55 => Drop(feat),
            55..60 => Lower(number as u8),
            _ => Raise(number as u8),
        };
        play.step_with(vec![Command::Creation(command)]);
        if play.world.destination.is_some() {
            return Some(born(play));
        }
    }
    None
}

/// Whatever the player does, in whatever order: the character is one that the rules allow.
fn check(play: &Play, sheet: &Sheet) {
    let class = sheet.classes[0].class;
    let mut purchase = AbilityPurchase::default();
    for ability in ke_rules::Ability::ALL {
        while purchase.scores()[ability] < sheet.abilities[ability] {
            assert!(purchase.raise(ability), "more than 30 points: {sheet:?}");
        }
    }
    assert_eq!(purchase.points(), 0, "{sheet:?}");
    let rules = play.content.rules().expect("the rules");
    let level = ke_rules::LevelUp::new(rules, &Sheet::new(class, sheet.abilities), None).expect("a level");
    let spent: u16 = Skill::ALL.map(|skill| level.skill_cost(skill) * sheet.skills.get(skill) as u16).iter().sum();
    assert_eq!(spent + sheet.skill_points, level.sheet().skill_points, "{sheet:?}");
    assert!(Skill::ALL.iter().all(|skill| sheet.skills.get(*skill) <= level.skill_limit(*skill)), "{sheet:?}");
    let chosen = sheet.feats.len() - level.granted_feats().len();
    assert!(chosen <= usize::from(level.feat_gain().normal), "{sheet:?}");
}

#[test]
fn no_way_through_the_pages_leads_to_a_character_that_is_too_good() {
    let mut random = ke_script::Random::new(7);
    let mut play = world();
    let ways: Vec<_> = (0..40)
        .filter_map(|_| {
            let sheet = wander(&mut play, &mut |count| random.below(count) as u16)?.clone();
            check(&play, &sheet);
            Some(sheet.classes[0].class)
        })
        .collect();
    assert!(ways.len() > 5 && (0..3).all(|class| ways.contains(&ClassId(class))), "{ways:?}");
}

/// A companion or the player's character, who has the experience for one more level.
fn somebody(play: &mut Play, sheet: Sheet) -> ObjectId {
    let experience = play.content.rules().expect("the made-up rules").experience_after(sheet.level());
    let creature = Creature { sheet: Sheet { experience, ..sheet }, ..Creature::default() };
    play.place(Kind::Creature(Box::new(creature)), "somebody", 0.0)
}

fn sheet_of(play: &Play, id: ObjectId) -> &Sheet {
    &play.world.objects.get(id).expect("it is there").creature().expect("a creature").sheet
}

#[test]
fn a_new_level_has_the_steps_in_which_there_is_something_to_choose() {
    let mut play = world();
    let fourth = somebody(&mut play, sheet(0, 3));
    play.step_with(vec![Command::LevelUp(fourth)]);
    let first = draft(&mut play, &[]);
    assert_eq!((first.way, first.level, first.class), (Way::Level, 4, 0));
    assert_eq!(first.steps, [Step::Abilities, Step::Skills, Step::Finish], "the tables give no feat at this level");
    assert_eq!(scores(&first), ([10; 6], 1));
    let before = first.numbers.expect("it has numbers from the start");
    assert_eq!(draft(&mut play, &[GoBack, StartOver, Accept]), first, "a level can't be left, nor the point kept");

    let raised = draft(&mut play, &[Raise(1), Raise(2)]);
    assert_eq!((scores(&raised), raised.numbers), (([10, 11, 10, 10, 10, 10], 0), Some(before)));
    let raised = draft(&mut play, &[Lower(2), Lower(1), Raise(2), Lower(2), Recommend, Recommend]);
    assert_eq!(scores(&raised), ([11, 10, 10, 10, 10, 10], 0), "strength is the ability of the class");
    let skills = draft(&mut play, &[Accept]);
    assert_eq!(skills.numbers, Some(DraftNumbers { abilities: [11, 10, 10, 10, 10, 10], ..before }));
    assert_eq!(ranks(&skills), (vec![0; 8], 1));
    let back = draft(&mut play, &[Raise(3), GoBack]);
    assert_eq!((scores(&back), back.numbers), (([10; 6], 1), skills.numbers), "the page is not counted again");

    let last = draft(&mut play, &[Raise(0), Accept, Raise(3), Accept]);
    assert_eq!(last.next, 2);
    play.step_with(vec![Command::Creation(Accept)]);
    assert_eq!(play.world.creation, None);
    let sheet = sheet_of(&play, fourth);
    assert_eq!((sheet.level(), sheet.skills.get(Skill::Awareness), sheet.skill_points), (4, 1, 0));
    assert_eq!(play.world.destination, None);

    play.step_with(vec![Command::LevelUp(fourth)]);
    assert_eq!(play.world.creation, None, "another level needs more experience");
}

#[test]
fn a_script_can_let_the_leader_take_a_level() {
    let mut play = world();
    let leader = somebody(&mut play, sheet(0, 1));
    play.world.party.join(leader);
    let ask = || Code::new().call(Action::ShowLevelUpGUI).call(Action::PrintInteger);
    assert_eq!(play.printed(leader, ask()), ["1"]);
    assert_eq!(draft(&mut play, &[]).way, Way::Level);
    let chosen = draft(&mut play, &[Raise(3)]);
    assert_eq!(play.printed(leader, ask()), ["0"]);
    assert_eq!(draft(&mut play, &[]), chosen, "he is at it already");
}

#[test]
fn a_companion_has_its_own_limits() {
    let mut play = world();
    let droid = Sheet { race: Race::DROID, growth: Growth::Total { hit_points: 10, force_points: 0 }, ..sheet(1, 1) };
    let droid = somebody(&mut play, droid);
    play.step_with(vec![Command::LevelUp(droid)]);
    let skills = draft(&mut play, &[Raise(2), Raise(4), Raise(3)]);
    assert_eq!(ranks(&skills).0, [0, 0, 0, 1, 0, 0, 0, 0]);
    let StepView::Skills(shown, _) = &skills.choice else { panic!("the skills come first") };
    let refusals: Vec<_> = shown.iter().map(|rank| rank.refusal).collect();
    let (droid, other) = (Some(Refusal::Droid), Some(Refusal::Companion));
    assert_eq!(refusals, [None, None, droid, None, other, None, None, droid]);
}

#[test]
fn a_jedi_learns_powers() {
    let mut play = world();
    let jedi = Sheet { feats: vec![FeatId(1)], ..sheet(3, 1) };
    let jedi = somebody(&mut play, jedi);
    play.step_with(vec![Command::LevelUp(jedi)]);
    let start = draft(&mut play, &[Accept]);
    assert_eq!(start.steps, [Step::Skills, Step::Powers, Step::Finish]);
    assert_eq!(start.granted, [4], "the table gives it with the second level");
    let open = |power| (power, Progress::Available);
    let chains = vec![vec![open(1), (2, Progress::OutOfReach)], vec![open(5)], vec![open(3)]];
    assert_eq!(progress(&start), (chains, 1));
    let StepView::Powers(learning) = &start.choice else { panic!("the powers come second") };
    assert_eq!(learning.recommended, [1]);
    let chosen = draft(&mut play, &[Accept, Choose(1), Choose(3)]);
    let chains = vec![vec![(1, Progress::Chosen), (2, Progress::OutOfReach)], vec![open(5)], vec![open(3)]];
    assert_eq!((chosen.next, progress(&chosen)), (1, (chains, 0)), "the others stay open to the eye");
    let changed = draft(&mut play, &[Drop(1), Choose(3)]);
    assert_eq!(progress(&changed).0[2], [(3, Progress::Chosen)]);
    draft(&mut play, &[Recommend, Accept]);
    play.step_with(vec![Command::Creation(Accept)]);
    assert_eq!(sheet_of(&play, jedi).classes[0].powers, [PowerId(1)]);
}

#[test]
fn the_choices_are_part_of_the_world() {
    let mut play = begin();
    draft(&mut play, &[TakeCandidate(FIGHTER), MakeByHand, TakePortrait(6), Recommend, Accept, Raise(3)]);
    let restored = World::restore(&play.world.store()).expect("a world");
    assert_eq!(restored, play.world);
    play.step_with(vec![Command::EndLesson(Lesson(17)), Command::EndLesson(Lesson(200))]);
    assert_eq!(view(&play.world, &play.content, &play.output).playing.lessons, 1 << 17);
}

/// A world before the first module, as the main menu has it.
fn before_the_game(variable: &str) -> Play {
    let install = install(variable);
    let texts = Arc::new(install.talk_table().expect("the texts"));
    let content = Content::read(install.game(), texts, install.resources()).expect("readable files");
    Play { world: World::new(1), content, output: Output::recording() }
}

fn check_the_figures(play: &mut Play, classes: [u8; 3], [men, women]: [usize; 2]) {
    play.step_with(vec![Command::NewCharacter]);
    let figures = after(play, &[]).candidates;
    let [first, second, third] = classes;
    let shown: Vec<u8> = figures.iter().map(|figure| figure.class).collect();
    assert_eq!(shown, [first, second, third, third, second, first]);
    for (position, figure) in (0..).zip(&figures) {
        assert_ne!(figure.figure.model, ResRef::default());
        assert_eq!(figure.figure.attachments.len(), 1, "a head");
        let quick = draft(play, &[TakeCandidate(position), MakeQuickly]);
        let StepView::Portrait(choices, _) = &quick.choice else { panic!("the face comes first") };
        assert_eq!(choices.len(), if figure.gender == Gender::Male { men } else { women });
        let class = ClassId(figure.class);
        let rule = play.content.rules().and_then(|rules| rules.class(class)).expect("a class").clone();
        let numbers = quick.numbers.expect("everything is decided");
        assert_eq!(numbers.abilities, ke_rules::Ability::ALL.map(|ability| rule.recommended_abilities[ability]));
        assert_eq!(numbers.hit_points, i32::from(rule.hit_die) + i32::from(numbers.abilities[2]) / 2 - 5);
        after(play, &[StartOver, GoBack]);
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_offers_what_the_original_does() {
    let mut play = before_the_game("KOTOR_INSTALL");
    check_the_figures(&mut play, [2, 1, 0], [15, 15]);
    draft(&mut play, &[TakeCandidate(3), MakeQuickly, TakePortrait(7)]);
    let mut names = Vec::new();
    for _ in 0..500 {
        let named = draft(&mut play, &[SuggestName]);
        let StepView::Name(name) = named.choice else { panic!("the name comes second") };
        names.push(name);
    }
    for name in &names {
        let (first, last) = name.split_once(' ').expect("two names");
        for name in [first, last] {
            assert!(name.starts_with(|letter: char| !letter.is_ascii_lowercase()) && name.len() > 2, "{name}");
        }
        assert!(name.len() <= 18, "the box for the name takes {name} as a whole");
    }
    names.sort_unstable();
    names.dedup();
    assert!(names.len() > 490, "only {} different names", names.len());

    let mut random = ke_script::Random::new(3);
    let mut finished = 0;
    for _ in 0..60 {
        if let Some(sheet) = wander(&mut play, &mut |count| random.below(count) as u16) {
            let sheet = sheet.clone();
            check(&play, &sheet);
            finished += 1;
        }
    }
    assert!(finished > 5, "only {finished} characters were finished");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_offers_jedi() {
    let mut play = before_the_game("KOTOR2_INSTALL");
    check_the_figures(&mut play, [4, 5, 3], [16, 17]);
}

/// Every companion takes all levels that there are, with what the game recommends in every step.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_companions_of_k1_can_be_led_to_the_last_level() {
    let mut play = before_the_game("KOTOR_INSTALL");
    for name in ["bastilla", "cand", "carth", "hk47", "jolee", "juhani", "mission", "t3m4", "zaalbar"] {
        let template = ResId::new(resref(&format!("p_{name}")), ResType::UTC);
        let template = play.content.get::<Utc>(template).expect("a companion");
        let sheet = play.content.rules().expect("the rules").read_sheet(template).expect("a sheet");
        let first = sheet.level();
        let companion = somebody(&mut play, Sheet { experience: u32::MAX, ..sheet });
        play.object(companion).creature_mut().expect("a creature").sheet.experience = u32::MAX;
        for level in first + 1..=20 {
            play.step_with(vec![Command::LevelUp(companion)]);
            let shown = draft(&mut play, &[]);
            assert_eq!((shown.level, shown.way), (level, Way::Level), "{name}");
            assert_eq!(shown.steps[0] == Step::Abilities, level % 4 == 0, "{name} at level {level}");
            for step in &shown.steps[..shown.steps.len() - 1] {
                let before = draft(&mut play, &[]);
                assert_eq!(before.steps[before.next], *step);
                let shown = draft(&mut play, &[Recommend, Accept]);
                // For high levels the tables don't recommend enough feats. Then the player has to choose.
                if let (true, StepView::Feats(feats)) = (shown.next == before.next, &shown.choice) {
                    let mut feats = feats.chains.iter().flatten();
                    if let Some(open) = feats.find(|feat| feat.progress == Progress::Available) {
                        draft(&mut play, &[Choose(open.number), Accept]);
                    }
                }
            }
            play.step_with(vec![Command::Creation(Accept)]);
            assert_eq!((sheet_of(&play, companion).level(), &play.world.creation), (level, &None), "{name}");
        }
        play.step_with(vec![Command::LevelUp(companion)]);
        assert_eq!(play.world.creation, None, "there is no level after the last one");
    }
}
