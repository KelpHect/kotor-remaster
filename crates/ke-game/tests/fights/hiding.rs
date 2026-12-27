//! Hiding from others, being noticed all the same, and what staying unseen is worth.

use crate::common::goods::VEIL;
use crate::common::{Code, Play};
use ke_formats::Game;
use ke_frame::{Command, ObjectId};
use ke_game::Clock;
use ke_game::ai::{Reward, Senses};
use ke_game::combat::{self, Assault};
use ke_game::view;
use ke_math::Vec3;
use ke_rules::{FeatId, Skill, SkillRanks};
use ke_script::Action;

/// The number of the belt for scripts.
const BELT: i32 = 10;

/// An area with the player's character, who knows how to hide and wears what it takes, and somebody who looks at it from
/// three metres away.
struct Hideout {
    play: Play,
    hero: ObjectId,
    veil: ObjectId,
    guard: ObjectId,
}

impl Hideout {
    fn new(game: Game) -> Self {
        let mut play = Play::with_rules(game);
        play.world.clock = Clock::starting_at(13, 2);
        play.uti("veil", VEIL, &[]);
        let hero = play.hero();
        let veil = play.give(hero, "veil", 1);
        play.put_on(hero, veil, BELT);
        let guard = play.creature("guard", 3.0);
        let mut this = Self { play, hero, veil, guard };
        this.skill(hero, Skill::Stealth, 50);
        this.play.object(guard).orientation = Vec3::NEG_X;
        this
    }

    fn skill(&mut self, id: ObjectId, skill: Skill, rank: i8) {
        let creature = self.play.object(id).creature_mut().expect("a creature");
        let mut ranks = [0; 8];
        ranks[skill as usize] = rank;
        creature.sheet.skills = SkillRanks::new(ranks);
    }

    /// Lets the guard open its eyes.
    fn look(&mut self) {
        self.play.object(self.guard).creature_mut().expect("a creature").routine.senses = Senses::new(20.0, 20.0);
    }

    /// Makes a step, and says whether the guard sees and hears the hero then.
    fn noticed(&mut self) -> (bool, bool) {
        self.play.step();
        let guard = self.play.world.objects.get(self.guard).and_then(|guard| guard.creature()).expect("a creature");
        guard.routine.senses.of(self.hero).map_or((false, false), |noticed| (noticed.seen, noticed.heard))
    }

    /// Whether the player reads that the leader hides, if it could.
    fn is_hiding(&self) -> Option<bool> {
        view(&self.play.world, &self.play.content, &self.play.output).playing.is_hiding
    }

    fn hide(&mut self, hides: bool) {
        self.play.step_with(vec![Command::SetHiding(hides)]);
    }
}

#[test]
fn it_takes_skill_a_unit_and_a_place_that_allows_it_to_hide() {
    let mut hideout = Hideout::new(Game::K1);
    assert_eq!(hideout.is_hiding(), Some(false));
    hideout.hide(true);
    assert_eq!(hideout.is_hiding(), Some(true));
    hideout.hide(false);
    assert_eq!(hideout.is_hiding(), Some(false));

    // Without the unit nobody hides any more.
    let (hero, veil) = (hideout.hero, hideout.veil);
    hideout.hide(true);
    let code = Code::new().int(0).with_call(hideout.play.the(veil)).call(Action::ActionUnequipItem);
    hideout.play.printed(hero, code);
    hideout.play.finish(hero);
    assert_eq!(
        (hideout.is_hiding(), hideout.play.object(hero).creature().map(|hero| hero.manner.sneaks)),
        (None, Some(false))
    );

    let mut hideout = Hideout::new(Game::K1);
    hideout.play.world.area.restricted = true;
    assert_eq!(hideout.is_hiding(), None);
    hideout.play.world.area.restricted = false;
    hideout.skill(hideout.hero, Skill::Stealth, 0);
    assert_eq!(hideout.is_hiding(), None);
}

#[test]
fn some_in_the_second_game_need_no_unit() {
    let mut hideout = Hideout::new(Game::K2);
    let hero = hideout.hero;
    hideout.play.object(hero).creature_mut().expect("a creature").goods.worn = Default::default();
    assert_eq!(hideout.is_hiding(), None);
    let sheet = &mut hideout.play.object(hero).creature_mut().expect("a creature").sheet;
    sheet.feats.push(FeatId::PERSONAL_CLOAKING_SHIELD);
    assert_eq!(hideout.is_hiding(), Some(false));
}

#[test]
fn whoever_hides_well_is_not_noticed_until_he_shows_himself() {
    let mut hideout = Hideout::new(Game::K1);
    hideout.hide(true);
    hideout.look();
    assert_eq!([hideout.noticed(), hideout.noticed()], [(false, false); 2]);
    hideout.hide(false);
    assert_eq!(hideout.noticed(), (true, true));
    hideout.hide(true);
    assert_eq!(hideout.noticed(), (true, true), "whom it sees it doesn't lose");
}

#[test]
fn whoever_minds_everything_notices_the_hidden() {
    let mut hideout = Hideout::new(Game::K1);
    let guard = hideout.guard;
    hideout.skill(guard, Skill::Awareness, 100);
    hideout.hide(true);
    hideout.look();
    assert_eq!(hideout.noticed(), (true, true));
}

const REWARD: Reward = Reward { is_open: true, most: 100, left: 100, loss: 30 };

#[test]
fn being_seen_costs_experience_after_six_seconds() {
    let mut hideout = Hideout::new(Game::K1);
    hideout.play.world.area.reward = REWARD;
    hideout.look();
    let steps = (1..=600).find(|_| {
        hideout.noticed();
        hideout.play.world.area.reward.left != 100
    });
    assert_eq!((steps, hideout.play.world.area.reward.left), (Some(361), 70));
    for _ in 0..600 {
        assert_eq!(hideout.noticed(), (true, true));
    }
    assert_eq!(hideout.play.world.area.reward.left, 70, "it only counts when it is new");

    // Whoever attacks has no doubts.
    let (hero, guard) = (hideout.hero, hideout.guard);
    hideout.play.world.objects.set_position(hero, Vec3::new(50.0, 0.0, 0.0));
    assert_eq!(hideout.noticed(), (false, false));
    hideout.play.world.objects.set_position(hero, Vec3::new(1.5, 0.0, 0.0));
    assert_eq!(hideout.noticed(), (true, true));
    hideout.play.act(|ctx| combat::order_attack(ctx, guard, Assault::on(hero)));
    for _ in 0..60 {
        hideout.noticed();
    }
    assert_eq!(hideout.play.world.area.reward.left, 40);
}

#[test]
fn what_is_left_goes_to_the_party_once() {
    let mut hideout = Hideout::new(Game::K1);
    hideout.play.world.area.reward = REWARD;
    let hero = hideout.hero;
    let mut ask = |code: Code| hideout.play.printed(hero, code).concat();
    let get = |action: Action| Code::new().call(action).call(Action::PrintInteger);
    ask(Code::new().int(130).call(Action::SetCurrentStealthXP));
    assert_eq!(ask(get(Action::GetCurrentStealthXP)), "100", "there is no more than the most");
    ask(Code::new().int(60).call(Action::SetMaxStealthXP));
    ask(Code::new().int(5).call(Action::SetStealthXPDecrement));
    let numbers = [Action::GetMaxStealthXP, Action::GetCurrentStealthXP, Action::GetStealthXPDecrement];
    assert_eq!(numbers.map(|action| ask(get(action))), ["60", "60", "5"]);
    for _ in 0..2 {
        ask(Code::new().object(0).call(Action::AwardStealthXP));
    }
    assert_eq!([get(Action::GetStealthXPEnabled), get(Action::GetCurrentStealthXP)].map(&mut ask), ["0", "0"]);
    let experience = hideout.play.object(hero).creature().map(|hero| hero.sheet.experience);
    assert_eq!(experience, Some(60));
}
