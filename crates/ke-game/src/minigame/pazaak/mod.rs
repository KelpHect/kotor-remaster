//! Pazaak: the wager, the side deck, the game at the table and the result for scripts.
//!
//! While a game goes on, the time of the world stands still. The player's moves come as [`PazaakMove`]s. One that isn't
//! possible at the moment does nothing.

mod card;
mod help;
mod opponent;
mod table;

use ke_formats::gff::Gender;
use ke_formats::{Game, ResRef};
use ke_frame::{
    Gain, Notice, ObjectId, PazaakCard, PazaakMove, PazaakSideDeck, PazaakSpot, PazaakStage, PazaakView, SoundEvent,
    SoundMode, Words,
};
use ke_reflect::Reflect;
use ke_script::{Action, Text};

use self::card::{Held, SIDE_CARDS, SideDeck};
use self::help::Help;
use self::table::Table;
use crate::content::Content;
use crate::item::{self, Coin};
use crate::random::Random;
use crate::script::{self, Ctx};
use crate::world::World;

/// What the party keeps from game to game, and the game that goes on.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Pazaak {
    /// The side deck of the last game. Its cards lie ready for the next one.
    pub side_deck: SideDeck,
    /// Whether the player won the last game.
    pub has_won: bool,
    game: Option<Box<Match>>,
}

/// A game, from the wager to the end.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "PazaakMatch")]
struct Match {
    opponent: ObjectId,
    /// The script that runs at the end.
    end_script: ResRef,
    /// What the player wins or loses.
    wager: i32,
    help: Help,
    /// The opponent's hand. It is dealt before the player chooses.
    hand: [Option<Held>; 4],
    /// The cards that the player has chosen, by place.
    chosen: SideDeck,
    stage: Stage,
}

#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "PazaakMatchStage")]
enum Stage {
    /// The player says how much to play for, up to this much.
    Wager(i32),
    /// The player chooses the side deck.
    SideDeck,
    /// They play.
    Table(Table),
}

impl Pazaak {
    /// Whether a game goes on.
    pub fn is_open(&self) -> bool {
        self.game.is_some()
    }
}

/// How many of each side card a new party has, by their numbers. They are ten cards, but others in each game
/// (K1 0x00563200, K2 0x005f76a0).
pub(crate) fn first_cards(game: Game) -> [i32; 23] {
    std::array::from_fn(|number| match game {
        Game::K1 if number < 5 => 2,
        Game::K2 if number < 10 => 1,
        _ => 0,
    })
}

/// How many of a side card the player can still choose. `None` when there never was one.
fn left(owned: &[i32], chosen: &SideDeck, card: PazaakCard) -> Option<i32> {
    let owned = owned.get(card::number(card)?).copied().filter(|owned| *owned != 0)?;
    Some(owned - chosen.iter().filter(|other| **other == Some(card)).count() as i32)
}

pub(super) fn register(table: &mut script::Table) {
    table.add(Action::PlayPazaak, play_pazaak);
    table.add(Action::GetLastPazaakResult, |ctx: &mut Ctx<'_>| ctx.world.minigame.pazaak.has_won);
}

/// Opens a game against a deck of `pazaakdecks.2da` (K1 0x005f3810, 0x00681a90). Nothing happens while another one goes on.
fn play_pazaak(ctx: &mut Ctx<'_>, deck: i32, end_script: Text, most: i32, tutorial: bool, opponent: ObjectId) {
    if ctx.world.minigame.pazaak.is_open() {
        return;
    }
    // Nobody plays for more than they have. Whoever has nothing plays for nothing.
    let most = if most > 0 { most.min(credits(ctx.world)) } else { most };
    let World { minigame, random, supplies, .. } = &mut *ctx.world;
    let pazaak = &mut minigame.pazaak;
    let hand = card::deal(deck_of(ctx.content, deck, &mut random.minigames), &mut random.minigames);
    let mut help = Help::new(tutorial);
    help.show_pages(&[0x96e3, 0x96e4, 0x96e5], PazaakSpot::Middle);
    // A card of the last deck that the player no longer has leaves its place empty (K1 0x0067f750).
    let mut chosen = SideDeck::default();
    for (place, card) in pazaak.side_deck.into_iter().enumerate() {
        chosen[place] = card.filter(|card| left(&supplies.cards, &chosen, *card).is_some_and(|left| left > 0));
    }
    pazaak.has_won = false;
    pazaak.game = Some(Box::new(Match {
        opponent,
        end_script: ResRef::from_bytes(end_script.as_bytes()).unwrap_or_default(),
        wager: if most > 0 { 1 } else { most },
        help,
        hand,
        chosen,
        stage: if most > 0 { Stage::Wager(most) } else { Stage::SideDeck },
    }));
    ctx.world.clock.set_paused(true);
    ctx.output.sounds.extend([SoundEvent::Mode(SoundMode::Screen), SoundEvent::Interface(4)]);
}

/// The money of the player.
fn credits(world: &World) -> i32 {
    item::purse(world, world.party.player).map_or(0, |purse| purse.credits)
}

/// The side deck in a row of `pazaakdecks.2da`. A number below 0 takes any row (K1 0x006e4a40, K2 0x008ffaf0).
fn deck_of(content: &Content, row: i32, random: &mut Random) -> SideDeck {
    let Some(table) = content.table("pazaakdecks") else { return SideDeck::default() };
    let row = usize::try_from(row).unwrap_or_else(|_| random.below(table.rows() as i32) as usize);
    std::array::from_fn(|place| named(table.text(row, table.column(&format!("card{place}")))?))
}

/// The card that the table writes as `+3`, `-3` or `*3`, and in K2 also as `TT`, `$$`, `F1`, `F2` or `VV`.
fn named(name: &str) -> Option<PazaakCard> {
    let (kind, value) = (name.chars().next()?, name.chars().nth(1)?);
    let number = value.to_digit(10).filter(|value| (1..=6).contains(value)).map(|value| value as u8);
    Some(match kind.to_ascii_uppercase() {
        'T' => PazaakCard::TieBreaker,
        '$' => PazaakCard::Double,
        'F' if value == '1' => PazaakCard::TwosAndFours,
        'F' => PazaakCard::ThreesAndSixes,
        'V' => PazaakCard::OneOrTwo,
        '*' => PazaakCard::Either(number?),
        '-' => PazaakCard::Minus(number?),
        _ => PazaakCard::Plus(number?),
    })
}

/// Makes a move of the player.
pub(crate) fn obey(ctx: &mut Ctx<'_>, play: PazaakMove) {
    let game = ctx.content.game();
    let World { minigame, random, supplies, .. } = &mut *ctx.world;
    let Pazaak { side_deck, game: open, .. } = &mut minigame.pazaak;
    let Some(now) = open.as_deref_mut() else { return };
    if now.help.is_open() {
        let closed = match play {
            PazaakMove::HelpOn => now.help.go_on(),
            PazaakMove::HelpBack => now.help.go_back(),
            _ => None,
        };
        if let (Some(closed), Stage::Table(table)) = (closed, &mut now.stage) {
            table.help_closed(closed, &mut now.help, ctx.output);
        }
        return;
    }
    match (&mut now.stage, play) {
        (Stage::Wager(most), PazaakMove::Wager(credits)) if (1..=*most).contains(&credits) => {
            now.wager = credits;
            now.stage = Stage::SideDeck;
        }
        (Stage::SideDeck, PazaakMove::Choose(card)) => {
            let is_there = left(&supplies.cards, &now.chosen, card).is_some_and(|left| left > 0);
            if let Some(place) = now.chosen.iter_mut().find(|place| is_there && place.is_none()) {
                *place = Some(card);
            }
        }
        (Stage::SideDeck, PazaakMove::Return(place)) => {
            if let Some(place) = now.chosen.get_mut(usize::from(place)) {
                *place = None;
            }
        }
        // K1 0x00681890.
        (Stage::SideDeck, PazaakMove::Begin) if now.chosen.iter().all(Option::is_some) => {
            let hand = card::deal(now.chosen, &mut random.minigames);
            now.stage = Stage::Table(Table::new(hand, now.hand, &mut now.help));
            *side_deck = now.chosen;
        }
        // The games differ here: K2 takes the wager that was agreed on, and one credit when none was yet (K1 0x0067d3d0,
        // K2 0x0088a5c0).
        (Stage::Wager(_) | Stage::SideDeck, PazaakMove::Leave) => {
            let lost = if game == Game::K2 { now.wager } else { 0 };
            end(ctx, false, lost);
        }
        (Stage::Table(table), PazaakMove::Play(place)) => table.play(game, place, &mut now.help, ctx.output),
        (Stage::Table(table), PazaakMove::Flip(place)) => table.flip(place),
        (Stage::Table(table), PazaakMove::Change(place)) => table.change(place),
        (Stage::Table(table), PazaakMove::EndTurn) => table.end_turn(&mut now.help),
        (Stage::Table(table), PazaakMove::Stand) => table.stand(&mut now.help),
        (Stage::Table(table), PazaakMove::GoOn) => table.close_message(&mut now.help),
        // K1 0x0067db50.
        (Stage::Table(table), PazaakMove::Leave) if !table.shows_message() => {
            let lost = now.wager;
            end(ctx, false, lost);
        }
        _ => {}
    }
}

/// Lets a step go by at the table.
pub(crate) fn step(ctx: &mut Ctx<'_>) {
    let World { minigame, random, .. } = &mut *ctx.world;
    let Some(now) = minigame.pazaak.game.as_deref_mut() else { return };
    let Stage::Table(table) = &mut now.stage else { return };
    if table.step(ctx.content.game(), &mut now.help, &mut random.minigames, ctx.output) {
        let (has_won, wager) = (table.is_won(), now.wager);
        end(ctx, has_won, wager);
    }
}

/// Ends the game: the money changes hands, then the script for the end runs, without an object (K1 0x005f3950).
fn end(ctx: &mut Ctx<'_>, has_won: bool, wager: i32) {
    let pazaak = &mut ctx.world.minigame.pazaak;
    let Some(game) = pazaak.game.take() else { return };
    pazaak.has_won = has_won;
    let player = ctx.world.party.player;
    if let Some(purse) = item::purse_mut(ctx.world, player).filter(|_| wager > 0) {
        let before = purse.credits;
        if has_won {
            purse.add(Coin::Credits, wager);
        } else {
            purse.take(Coin::Credits, wager);
        }
        if purse.credits != before {
            ctx.output.notices.push(Notice::Gain(Gain::Credits(purse.credits - before)));
        }
    }
    ctx.world.clock.set_paused(false);
    ctx.run(game.end_script, ObjectId::INVALID);
    ctx.output.sounds.extend([SoundEvent::Interface(5), SoundEvent::Mode(SoundMode::Playing)]);
}

/// What the screens show.
pub(crate) fn view(world: &World, content: &Content) -> Option<PazaakView> {
    let now = world.minigame.pazaak.game.as_deref()?;
    let stage = match &now.stage {
        Stage::Wager(most) => PazaakStage::Wager { most: *most, credits: credits(world) },
        Stage::SideDeck => PazaakStage::SideDeck,
        Stage::Table(table) => PazaakStage::Table(table.view()),
    };
    let name = world.objects.get(now.opponent).map(|opponent| opponent.full_name(content, Gender::Male));
    let collection = SIDE_CARDS.map(|card| (card, left(&world.supplies.cards, &now.chosen, card)));
    Some(PazaakView {
        opponent: now.opponent,
        name: Words::Own(content.code_page().decode(name.unwrap_or_default().as_bytes())),
        side_deck: PazaakSideDeck { collection, chosen: now.chosen },
        stage,
        help: now.help.view(),
    })
}
