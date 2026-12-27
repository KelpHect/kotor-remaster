//! What covers the picture or takes its place: fades, movies, the credits and the end of the game.
//!
//! The lengths come from the files and the rules, so the game goes the same way whether somebody watches or not.

use ke_formats::{Game, ResRef};
use ke_frame::{
    Command, CreditsView, EndingView, FadeView, Lesson, MovieRequest, MusicChange, Notice, ObjectId, SoundEvent,
    SoundMode, VideoEffect, Words,
};
use ke_math::Vec3;
use ke_math::real;
use ke_reflect::Reflect;
use ke_script::{Action, Text};

use crate::clock::Clock;
use crate::content::Content;
use crate::dialogue;
use crate::messages;
use crate::object::Object;
use crate::output::Output;
use crate::script::{Ctx, Table};
use crate::world::World;

/// What covers the picture or takes its place.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Cinema {
    /// The colour over the picture.
    fade: Option<Fade>,
    /// A script of K2 wants it to stay as it is until one gives the picture back.
    is_held: bool,
    /// The picture comes back with the next line of a conversation, or when nobody talks any more.
    owes_picture: bool,
    /// The party is in a new module, and its first scripts still decide how the picture comes back.
    is_arriving: bool,
    /// The row of `videoeffects.2da` through which the player sees the picture.
    video: Option<u8>,
    /// A script of K2 wants the pictures of conversations to leave it there.
    keeps_video: bool,
    /// The movies that are shown one after the other, the present one first.
    movies: Vec<Movie>,
    /// The step in which the present one started.
    since: u64,
    /// The names of movies that wait for `PlayMovieQueue`.
    queue: Vec<ResRef>,
    /// Whether the player may end them, in the order in which scripts named them.
    can_skip: Vec<bool>,
    credits: Option<Credits>,
    ending: Option<Ending>,
    /// How the controller shakes: the rows of `rumble.2da` that run, and for how many seconds each has.
    rumbles: Vec<(u16, f32)>,
}

/// A colour that comes over the picture and stays, or goes away (K1 0x006244e0, 0x006a7620).
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "CinemaFade")]
pub(crate) struct Fade {
    color: Vec3,
    goes_away: bool,
    /// The seconds before anything changes.
    wait: f32,
    /// The seconds of the change.
    length: f32,
    /// The seconds since it was ordered.
    elapsed: f32,
}

impl Fade {
    /// A colour that covers the picture.
    pub fn to(color: Vec3, wait: f32, length: f32) -> Self {
        // The original counts from a tenth of a second on.
        Self { color, goes_away: false, wait, length, elapsed: 0.1 }
    }

    /// A colour that hides the picture and goes away.
    pub fn from(color: Vec3, wait: f32, length: f32) -> Self {
        Self { goes_away: true, ..Self::to(color, wait, length) }
    }

    /// How much of the picture it hides, from 0 to 1.
    fn opacity(&self) -> f32 {
        // A change that takes no time is over at once.
        let share = if self.elapsed > self.wait { (self.elapsed - self.wait) / self.length } else { 0.0 };
        let share = share.clamp(0.0, 1.0);
        if self.goes_away { 1.0 - share } else { share }
    }

    /// Whether nothing changes any more (K1 0x006244b0).
    pub fn is_over(&self) -> bool {
        self.wait + self.length < self.elapsed
    }

    pub fn advance(&mut self, seconds: f32) {
        self.elapsed += seconds;
    }

    /// What the screen shows of it, if anything.
    pub fn view(&self, text: Option<Words>) -> Option<FadeView> {
        let opacity = self.opacity();
        (opacity > 0.0).then_some(FadeView { color: self.color, opacity, text })
    }
}

/// A movie that is shown.
#[derive(Clone, Debug, PartialEq, Reflect)]
struct Movie {
    name: ResRef,
    /// Its length in milliseconds.
    length: u32,
    can_skip: bool,
}

/// The credits: cards that come and go, and then a long text that rolls by (K1 0x0068f790, 0x0068f630).
#[derive(Clone, Debug, PartialEq, Reflect)]
struct Credits {
    /// The row of `credits.2da` with the text.
    row: u32,
    /// Whether the card comes and stays. Otherwise it goes and is gone.
    is_there: bool,
    /// The seconds since that changed.
    elapsed: f32,
    is_transparent: bool,
}

/// How the game ends.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
struct Ending {
    is_defeat: bool,
    /// The seconds until the main menu. Without them it comes when the picture is dark.
    left: Option<f32>,
    /// The seconds since the end began.
    elapsed: f32,
}

/// The seconds of a step.
pub(crate) const STEP: f32 = 1.0 / Clock::STEPS_PER_SECOND as f32;

/// Lets a colour come or go, unless a script of K2 holds the one that is there (K1 0x0062abf0, K2 0x007cbb40).
pub(crate) fn fade(world: &mut World, fade: Fade) {
    if !world.cinema.is_held {
        world.cinema.fade = Some(fade);
    }
}

/// Takes the colour away (K2 0x007cbbf0).
pub(crate) fn uncover(world: &mut World) {
    if !world.cinema.is_held {
        world.cinema.fade = None;
    }
}

/// Whether a colour comes or goes at the moment (K1 0x0062ac60).
pub(crate) fn is_changing(world: &World) -> bool {
    world.cinema.fade.is_some_and(|fade| !fade.is_over())
}

/// Lets the picture come back with the next line of a conversation, or when nobody talks any more.
pub(crate) fn owe_picture(world: &mut World) {
    world.cinema.owes_picture = true;
}

/// Shows the picture through a row of `videoeffects.2da`, or with any other number as it is (K1 0x005f7710).
pub(crate) fn see_through(world: &mut World, row: i32) {
    world.cinema.video = u8::try_from(row).ok();
}

/// Shows the picture as it is, unless a script of K2 wants to keep the effect.
pub(crate) fn see_clearly(world: &mut World) {
    if !world.cinema.keeps_video {
        world.cinema.video = None;
    }
}

/// What the video effect makes of the picture, if there is one (K1 0x005f7710, K2 0x0079e550).
pub(crate) fn video(world: &World, content: &Content) -> Option<VideoEffect> {
    // Whoever looks around with the eyes of a droid sees what it sees (K1 0x00610490).
    let leader = world.objects.get(world.party.leader()).filter(|_| world.control.is_free_look());
    let look = leader.and_then(Object::creature).and_then(|leader| content.looks().creature(leader.appearance));
    let row = usize::from(look.and_then(|look| look.free_look).or(world.cinema.video)?);
    let table = content.table("videoeffects")?;
    let number = |column: &str| table.int(row, table.column(column)).unwrap_or(0);
    // K2 has other colours for television sets in the same table.
    let ending = if content.game() == Game::K2 { "_pc" } else { "" };
    let share = |column: &str| table.float(row, table.column(&format!("{column}{ending}"))).unwrap_or(0.0);
    let effect = VideoEffect {
        colours: (number("enablesaturation") != 0).then(|| {
            let [red, green, blue] = ["modulationred", "modulationgreen", "modulationblue"].map(share);
            (Vec3::new(red, green, blue), share("saturation"))
        }),
        has_scan_lines: number("enablescannoise") != 0,
        is_vision: number("enableclairvoyance") != 0,
        is_full_vision: number("enableclairvoyancefull") != 0,
        is_force_sight: number("enableforcesight") != 0,
        fury: number("enablefury") as u8,
    };
    (effect != VideoEffect::default()).then_some(effect)
}

/// Gives the picture back that a conversation held back.
pub(crate) fn give_back_picture(world: &mut World) {
    if std::mem::take(&mut world.cinema.owes_picture) {
        fade(world, Fade::from(Vec3::ZERO, 0.0, 1.0));
    }
}

/// The party goes to another module. Until it is there, everything is dark (K1 0x005f6e20).
pub(crate) fn leave_module(world: &mut World) {
    world.cinema = Cinema { fade: Some(Fade::to(Vec3::ZERO, 0.0, 0.0)), ..Cinema::default() };
}

/// The party has arrived.
pub(crate) fn arrive(world: &mut World) {
    world.cinema.is_arriving = true;
}

/// Brings everything but movies forward by a step.
pub(crate) fn advance(ctx: &mut Ctx<'_>) {
    if std::mem::take(&mut ctx.world.cinema.is_arriving) {
        // During a conversation the picture waits for the first line (K1 0x00602eb0).
        if ctx.world.dialogue.is_active() || ctx.world.cinema.owes_picture {
            ctx.world.cinema.owes_picture = true;
        } else {
            fade(ctx.world, Fade::from(Vec3::ZERO, 0.5, 1.0));
        }
    }
    let content = ctx.content;
    ctx.world.cinema.rumbles.retain_mut(|(row, seconds)| {
        *seconds += STEP;
        Rumble::of(content, *row).is_some_and(|rumble| !rumble.is_over(*seconds))
    });
    let speed = ctx.world.cinema.ending.as_ref().map_or(1.0, Ending::speed);
    let cinema = &mut ctx.world.cinema;
    if let Some(fade) = &mut cinema.fade {
        // It goes on at the usual speed when the game slows down.
        fade.advance(STEP / speed);
        cinema.fade = cinema.fade.filter(|fade| !(fade.goes_away && fade.is_over()));
    }
    roll(ctx);
    end(ctx.world);
}

/// How a controller shakes: a row of `rumble.2da`. Each of its two motors has points in time with a strength, between which
/// that changes evenly (K1 0x0068fcb0, 0x0068fdd0).
struct Rumble {
    goes_on: bool,
    /// The seconds and the strengths, for the left motor and the right one.
    motors: [Vec<(f32, f32)>; 2],
}

impl Rumble {
    fn of(content: &Content, row: u16) -> Option<Self> {
        let (table, row) = (content.table("rumble")?, usize::from(row));
        let number = |column: &str| table.int(row, table.column(column)).unwrap_or(0);
        let share = |column: String| table.float(row, table.column(&column)).unwrap_or(0.0);
        let motor = |side: char| {
            let points = 1..=number(&format!("{side}samples")).max(0);
            points
                .map(|point| (share(format!("{side}time{point}")), share(format!("{side}magnitude{point}"))))
                .collect()
        };
        (row < table.rows()).then(|| Self { goes_on: number("looping") != 0, motors: ['l', 'r'].map(motor) })
    }

    fn is_over(&self, seconds: f32) -> bool {
        let is_over = |motor: &Vec<(f32, f32)>| motor.last().is_none_or(|(last, _)| *last <= seconds);
        !self.goes_on && self.motors.iter().all(is_over)
    }

    /// How strong both motors are now, from 0 to 1.
    fn strength(&self, seconds: f32) -> [f32; 2] {
        [0, 1].map(|motor| {
            let points = &self.motors[motor];
            let length = points.last().map_or(0.0, |(last, _)| *last);
            let seconds = if self.goes_on && length > 0.0 { seconds % length } else { seconds };
            let mut parts = points.windows(2).map(|part| (part[0], part[1]));
            let part = parts.find(|((from, _), (to, _))| (*from..*to).contains(&seconds));
            part.map_or(0.0, |((from, first), (to, last))| first + (last - first) * (seconds - from) / (to - from))
        })
    }
}

/// How strong the two motors of a controller are now. Nothing shakes while the picture is dark or comes back (K1 0x005f7500).
pub(crate) fn rumble(world: &World, content: &Content) -> [f32; 2] {
    if world.clock.is_paused() || world.cinema.fade.is_some() {
        return [0.0; 2];
    }
    let rumbles = world.cinema.rumbles.iter();
    let strengths = rumbles.filter_map(|(row, seconds)| Some(Rumble::of(content, *row)?.strength(*seconds)));
    strengths.fold([0.0; 2], |[left, right], [more, other]| [left.max(more), right.max(other)])
}

/// K1 0x005fb490. One that goes on for ever runs only once.
fn play_rumble(ctx: &mut Ctx<'_>, row: i32) -> bool {
    let Some((row, rumble)) = u16::try_from(row).ok().and_then(|row| Some((row, Rumble::of(ctx.content, row)?))) else {
        return false;
    };
    let rumbles = &mut ctx.world.cinema.rumbles;
    let runs = rumble.goes_on && rumbles.iter().any(|(other, _)| *other == row);
    if !runs {
        rumbles.push((row, 0.0));
    }
    !runs
}

/// K1 0x005f74b0.
fn stop_rumble(ctx: &mut Ctx<'_>, row: i32) -> bool {
    let rumbles = &mut ctx.world.cinema.rumbles;
    let place = rumbles.iter().position(|(other, _)| i32::from(*other) == row);
    if let Some(place) = place {
        rumbles.remove(place);
    }
    place.is_some()
}

/// Shows the movies that scripts started. The clock has gone ahead by their length already, so everything stands still
/// here, and nothing changes when the player ends one early. Gives back whether there is one.
pub(crate) fn show_movies(world: &mut World, commands: &[Command], output: &mut Output) -> bool {
    let cinema = &mut world.cinema;
    let Some(movie) = cinema.movies.first() else { return false };
    world.clock.stand_still();
    world.campaign.count_step();
    let is_skipped = movie.can_skip && commands.contains(&Command::SkipMovie);
    let shown = (world.clock.step() - cinema.since) * 1000 / Clock::STEPS_PER_SECOND;
    if is_skipped || shown >= u64::from(movie.length) {
        cinema.movies.remove(0);
        cinema.since = world.clock.step();
        if cinema.movies.is_empty() {
            output.sounds.push(SoundEvent::Mode(SoundMode::Playing));
        }
    }
    true
}

/// Starts movies in the middle of a script. The original waits for their end right there, while the clock of the world runs
/// on (K1 0x00602af0). Here the clock jumps to that moment, and the script goes on; the movies are shown before the next
/// step.
fn start_movies(ctx: &mut Ctx<'_>, movies: impl IntoIterator<Item = (ResRef, bool)>) {
    for (name, can_skip) in movies {
        let Some(length) = ctx.content.movie_length(name) else {
            ctx.output.missing(name);
            continue;
        };
        let world = &mut *ctx.world;
        if world.cinema.movies.is_empty() {
            world.cinema.since = world.clock.step();
            ctx.output.sounds.push(SoundEvent::Mode(SoundMode::Movie));
        }
        world.cinema.movies.push(Movie { name, length, can_skip });
        world.clock.skip(length);
        // The voice of a line stands still meanwhile.
        dialogue::prolong_voice(world, length);
    }
}

/// Movies that haven't been shown yet when the party leaves are shown on the way.
pub(crate) fn hand_over(world: &mut World) {
    if let Some(destination) = &mut world.destination {
        let movies = world.cinema.movies.drain(..).map(|movie| movie.name);
        destination.movies.splice(..0, movies);
    }
}

/// How long a card of the credits is there and how long it is gone, in seconds. A second of each is for the change.
const CARD: [f32; 2] = [3.0, 2.0];

/// How long the last text of the credits takes, in seconds.
///
/// It moves by its own height in 305 seconds. That includes as many empty lines before and behind it as the screen has, and
/// it stops when its end is at the lower edge (K1 0x0068f3a0, 0x0068f6f0).
fn rolling_time(content: &Content, row: u32) -> f32 {
    /// The height of a line and of the screen, in the units of the original's layout.
    const LINE: f32 = 19.0;
    const SCREEN: f32 = 400.0;
    const EMPTY_LINES: usize = 42;
    let words = credits_text(content, row).map(|number| content.text(number, ke_formats::gff::Gender::Male));
    let lines = words.map_or(0, |words| words.as_bytes().split(|letter| *letter == b'\n').count());
    305.0 * (1.0 - SCREEN / (LINE * (lines + EMPTY_LINES) as f32))
}

fn credits_text(content: &Content, row: u32) -> Option<u32> {
    let table = content.table("credits")?;
    table.int(row as usize, table.column("name")).map(|number| number as u32)
}

/// Whether the credits have come to their last text, which rolls by.
fn rolls(content: &Content, row: u32) -> bool {
    content.table("credits").is_none_or(|table| row as usize + 1 >= table.rows())
}

fn roll(ctx: &mut Ctx<'_>) {
    let Some(credits) = &mut ctx.world.cinema.credits else { return };
    credits.elapsed += STEP;
    if !rolls(ctx.content, credits.row) {
        let length = CARD[usize::from(!credits.is_there)];
        if credits.elapsed >= length {
            credits.elapsed %= length;
            credits.row += u32::from(!credits.is_there);
            credits.is_there = !credits.is_there;
        }
    } else if credits.elapsed >= rolling_time(ctx.content, credits.row) {
        end_credits(ctx.world, ctx.output);
    }
}

fn end_credits(world: &mut World, output: &mut Output) {
    if world.cinema.credits.take().is_some() {
        output.sounds.push(SoundEvent::Music(MusicChange::Conversation(None)));
    }
}

impl Ending {
    /// How fast the game still goes. After a defeat it slows down for four seconds, to a fifth (K1 0x005f7330).
    fn speed(&self) -> f32 {
        const LEAST: f32 = 0.2;
        const LENGTH: f32 = 4.0;
        if !self.is_defeat || self.elapsed >= LENGTH {
            return if self.is_defeat { LEAST } else { 1.0 };
        }
        // It starts at the full speed, whatever the length of the first step is.
        let fall = |seconds: f32| real::ln(f64::from(seconds / LENGTH));
        (0.8 * fall(self.elapsed.max(STEP)) / fall(STEP)) as f32 + LEAST
    }
}

/// The party has fallen, or a script ends the game.
fn end(world: &mut World) {
    if world.combat.is_lost && world.cinema.ending.is_none() {
        // The player sees it for a while before the picture turns dark (K1 0x005f7200, K2 0x0079c0e0).
        fade(world, Fade::to(Vec3::ZERO, 12.0, 1.0));
        world.cinema.ending = Some(Ending { is_defeat: true, left: None, elapsed: 0.0 });
    }
    if let Some(ending) = &mut world.cinema.ending {
        let seconds = STEP / ending.speed();
        ending.elapsed += seconds;
        ending.left = ending.left.map(|left| left - seconds);
    }
}

/// The player doesn't want to see the credits or the defeat any longer (K1 0x0068f350, 0x005f2f20).
pub(crate) fn skip(ctx: &mut Ctx<'_>) {
    end_credits(ctx.world, ctx.output);
    if ctx.world.cinema.ending.is_some_and(|ending| ending.left.is_none()) {
        fade(ctx.world, Fade::to(Vec3::ZERO, 0.0, 0.5));
    }
}

/// The colour over everything.
pub(crate) fn fade_view(world: &World) -> Option<FadeView> {
    world.cinema.fade.and_then(|fade| fade.view(None))
}

/// The movie that is shown.
pub(crate) fn movie_view(world: &World) -> Option<MovieRequest> {
    let movie = world.cinema.movies.first()?;
    Some(MovieRequest { name: movie.name, since: world.cinema.since, can_skip: movie.can_skip })
}

/// The credits.
pub(crate) fn credits_view(world: &World, content: &Content) -> Option<CreditsView> {
    let credits = world.cinema.credits.as_ref()?;
    let is_last = rolls(content, credits.row);
    let change = credits.elapsed.min(1.0);
    Some(CreditsView {
        text: Words::Number(credits_text(content, credits.row)?),
        opacity: match (is_last, credits.is_there) {
            (true, _) => 1.0,
            (false, true) => change,
            (false, false) => 1.0 - change,
        },
        rolled: is_last.then(|| credits.elapsed / rolling_time(content, credits.row)),
        is_transparent: credits.is_transparent,
    })
}

/// The end of the game.
pub(crate) fn ending_view(world: &World) -> Option<EndingView> {
    let ending = world.cinema.ending.as_ref()?;
    let is_over = match ending.left {
        Some(left) => left <= 0.0,
        None => world.cinema.fade.is_none_or(|fade| fade.is_over()),
    };
    Some(EndingView { is_defeat: ending.is_defeat, speed: ending.speed(), is_over })
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::SetGlobalFadeIn, |ctx: &mut Ctx<'_>, wait: f32, length: f32, red: f32, green: f32, blue: f32| {
        ctx.world.cinema.is_held = false;
        fade(ctx.world, Fade::from(Vec3::new(red, green, blue), wait, length));
    });
    table.add(
        Action::SetGlobalFadeOut,
        |ctx: &mut Ctx<'_>, wait: f32, length: f32, red: f32, green: f32, blue: f32| {
            fade(ctx.world, Fade::to(Vec3::new(red, green, blue), wait, length));
        },
    );
    table.k2(Action::SetFadeUntilScript, |ctx: &mut Ctx<'_>| ctx.world.cinema.is_held = true);
    table.add(Action::HoldWorldFadeInForDialog, |ctx: &mut Ctx<'_>| owe_picture(ctx.world));
    table.add(Action::EnableVideoEffect, |ctx: &mut Ctx<'_>, row: i32| {
        see_through(ctx.world, row);
        ctx.world.cinema.keeps_video = ctx.content.game() == Game::K2;
    });
    table.add(Action::DisableVideoEffect, |ctx: &mut Ctx<'_>| {
        (ctx.world.cinema.video, ctx.world.cinema.keeps_video) = (None, false);
    });
    table.add(Action::ShowTutorialWindow, show_tutorial_window);
    table.k1(Action::PlayMovie, |ctx: &mut Ctx<'_>, name: Text| play_movie(ctx, &name));
    table.k2(Action::PlayMovie, |ctx: &mut Ctx<'_>, name: Text, _keeps_music: i32| play_movie(ctx, &name));
    // A movie never plays while a script runs.
    table.add(Action::IsMoviePlaying, |_: &mut Ctx<'_>| false);
    table.add(Action::QueueMovie, queue_movie);
    table.add(Action::PlayMovieQueue, play_movie_queue);
    table.k1(Action::StartCreditSequence, start_credits);
    // Nothing is left of the credits in K2 but the names of these actions.
    table.k2(Action::StartCreditSequence, |_: &mut Ctx<'_>, _: bool, _: Text| {});
    table.add(Action::IsCreditSequenceInProgress, |ctx: &mut Ctx<'_>| ctx.world.cinema.credits.is_some());
    table.add(Action::EndGame, end_game);
    table.add(Action::DisplayFeedBackText, display_feedback_text);
    table.k2(Action::DisplayMessageBox, |ctx: &mut Ctx<'_>, text: i32, icon: Text| {
        let icon = ResRef::from_bytes(icon.as_bytes()).filter(|icon| !icon.is_empty());
        ctx.output.notices.push(Notice::Message { text: Words::Number(text as u32), icon });
    });
    // The program for the PC does all of it but for the last step, which does nothing there (K1 0x00401590).
    table.add(Action::PlayRumblePattern, play_rumble);
    table.add(Action::StopRumblePattern, stop_rumble);
    // Nothing asks for what the only script that calls it says (K1 0x00546a40).
    table.add(Action::SetButtonMashCheck, |_: &mut Ctx<'_>, _: i32| {});
    // K1 0x00547e90, K2 0x006997b0.
    table.add(Action::GetCheatCode, |_: &mut Ctx<'_>, _: i32| 0);
    // Scripts only give the player back what he can do on foot. Here he can whenever no screen and nobody's talk keeps him
    // from it (K2 0x0069bcf0).
    table.k2(Action::SetInputClass, |_: &mut Ctx<'_>, _: i32| {});
}

/// Lets a line of `feedbacktext.2da` stand in the place of an object's name for a while (K1 0x00530170, K2 0x00670ae0).
fn display_feedback_text(ctx: &mut Ctx<'_>, object: ObjectId, row: i32) {
    let table = ctx.content.table("feedbacktext");
    let text = table.and_then(|table| table.int(usize::try_from(row).ok()?, table.column("strref")));
    if let Some(text) = text.filter(|_| ctx.world.objects.contains(object)) {
        let text = messages::words(ctx.world, ctx.content, text as u32);
        messages::remark(ctx.world, object, text);
    }
}

/// Explains something that comes up for the first time. Scripts of K1 know three lessons, those of K2 all rows of
/// `tutorial.2da` (K1 0x00547340, K2 0x006988e0).
fn show_tutorial_window(ctx: &mut Ctx<'_>, number: i32) {
    let row = match (ctx.content.game(), number) {
        (Game::K1, 0) => 9,
        (Game::K1, 1) => 40,
        (Game::K1, 2) => 42,
        (Game::K1, _) => return,
        (Game::K2, row) => row,
    };
    ctx.output.notices.extend(u8::try_from(row).ok().map(|row| Notice::Lesson(Lesson(row))));
}

fn play_movie(ctx: &mut Ctx<'_>, name: &Text) {
    start_movies(ctx, ResRef::from_bytes(name.as_bytes()).map(|name| (name, true)));
}

/// A movie that isn't there or waits already isn't taken in, but whether it could be skipped is noted, and counts for the
/// next one (K1 0x005fbf50).
fn queue_movie(ctx: &mut Ctx<'_>, name: Text, can_skip: bool) {
    let cinema = &mut ctx.world.cinema;
    cinema.can_skip.push(can_skip);
    let name = ResRef::from_bytes(name.as_bytes()).filter(|name| ctx.content.movie_length(*name).is_some());
    if let Some(name) = name.filter(|name| !cinema.queue.contains(name)) {
        cinema.queue.push(name);
    }
}

/// The player ends one movie at a time, whatever the argument says (K1 0x00405190).
fn play_movie_queue(ctx: &mut Ctx<'_>, _separately: bool) {
    let cinema = &mut ctx.world.cinema;
    let can_skip = std::mem::take(&mut cinema.can_skip).into_iter().chain(std::iter::repeat(true));
    let movies: Vec<(ResRef, bool)> = std::mem::take(&mut cinema.queue).into_iter().zip(can_skip).collect();
    // The last movie of the dark side has its music in a file of its own, which goes on during the credits
    // (K1 0x00602d40, 0x005f6f20).
    let is_dark_ending = ctx.content.game() == Game::K1 && movies.iter().any(|(name, _)| name.as_str() == "55");
    start_movies(ctx, movies);
    if is_dark_ending && !ctx.world.cinema.movies.is_empty() {
        let music = MusicChange::Conversation(ResRef::new("evil_ending"));
        ctx.output.sounds.extend([SoundEvent::Music(music), SoundEvent::Mode(SoundMode::Screen)]);
    }
}

/// K1 0x005473e0.
fn start_credits(ctx: &mut Ctx<'_>, is_transparent: bool, music: Text) {
    if ctx.world.cinema.credits.is_some() {
        return;
    }
    ctx.world.cinema.credits = Some(Credits { row: 0, is_there: true, elapsed: 0.0, is_transparent });
    let music = ResRef::from_bytes(music.as_bytes()).filter(|music| !music.is_empty());
    ctx.output.sounds.extend(music.map(|music| SoundEvent::Music(MusicChange::Conversation(Some(music)))));
}

/// K1 0x00535570, K2 0x00678690.
fn end_game(ctx: &mut Ctx<'_>, shows_defeat: bool) {
    let seconds = match (shows_defeat, ctx.content.game()) {
        (false, _) => 0.0,
        (true, Game::K1) => 5.0,
        (true, Game::K2) => 60.0,
    };
    ctx.world.cinema.ending = Some(Ending { is_defeat: shows_defeat, left: Some(seconds), elapsed: 0.0 });
}
