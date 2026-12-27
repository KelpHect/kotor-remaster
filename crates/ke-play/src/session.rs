mod live;

use std::fmt::Display;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use ke_formats::{Game, ResRef};
use ke_frame::StepInput;
use ke_game::{Output, World};
use ke_reflect::{CommandError, Deadline, Reflect, commands};

use crate::files::{Files, make_step};
use crate::original::{Comparison, OriginalRecording};
use crate::player::{LineReport, Player};
use crate::recording::{Checks, Recorder, Recording, Reload};
use crate::results::Results;
use crate::route::Route;
use crate::start::{Folders, RouteStart, Routes, Start};
use crate::together;
use crate::troubles::{Trouble, Troubles};
use crate::visit::{Visit, visit_all};

pub use live::Journey;

/// A game that is played without hands, and the commands for it.
///
/// Everything that happens in it is recorded, from `open` on. Whoever changes the world from outside gets it from
/// [`Self::world_for_tools`], so that the recording has the change, too.
#[derive(Debug)]
pub struct Session {
    /// The game that was opened last.
    files: Option<Files>,
    /// Its world. There is nothing in it before a game is opened.
    pub world: World,
    output: Output,
    recorder: Recorder,
    /// Who follows a route that isn't over yet.
    player: Option<Player>,
    /// The name of the route.
    name: String,
}

/// The state of the game after some steps.
#[derive(Debug, Reflect)]
struct State {
    /// The module in which the party is.
    module: ResRef,
    /// How many steps of 1/60 s were made. Fewer than asked for when the time of the call was over.
    steps: u32,
    /// Stands for the whole state: two games with the same one have gone the same way.
    hash: String,
    /// What went wrong in scripts and files, the most frequent first. Ten kinds at most.
    troubles: Vec<Trouble>,
}

/// How a route went up to now.
#[derive(Debug, Reflect)]
struct RouteState {
    /// Whether every line worked. Nothing while the time of the call was over before the route was.
    passed: Option<bool>,
    /// How many lines are done.
    done: u32,
    /// How many lines the route has.
    lines: u32,
    /// The line that failed.
    failed: Option<LineReport>,
    /// The last lines.
    last: Vec<LineReport>,
    /// The lines that used a command of the developer's console. No person has them, so a route with them proves less.
    helped: Vec<String>,
    /// How long it took in the game.
    #[reflect(unit = "s")]
    seconds: f32,
    /// What went wrong in scripts and files, the most frequent first.
    troubles: Vec<Trouble>,
    /// The module in which the party is.
    module: ResRef,
    /// Stands for the whole state of the game.
    hash: String,
}

/// A recording in a file.
#[derive(Debug, Reflect)]
struct Recorded {
    file: String,
    /// How many steps are in it.
    steps: u32,
    /// The size of the file.
    bytes: u32,
}

/// How the repetition of a recording went.
#[derive(Debug, Reflect)]
struct Repeated {
    /// Whether the world was the recorded one after every step.
    same: bool,
    /// How many steps were made.
    steps: u32,
    /// How many the recording has.
    recorded: u32,
    /// The first step after which the world was another one.
    first_difference: Option<FirstDifference>,
}

/// Where a repetition left the recorded way.
#[derive(Debug, Reflect)]
struct FirstDifference {
    /// The last step before that after which the world was the recorded one, or 0.
    same_after: u32,
    /// The step, counted from 1.
    step: u32,
    /// The module in that step.
    module: ResRef,
    /// The step after which both worlds were compared: the next one of which the recording has the whole world.
    compared_after: Option<u32>,
    /// What was different then: path, recorded value, value now. The first ones.
    changes: Vec<String>,
    /// How many parts were different.
    count: u32,
}

/// What visits of modules found.
#[derive(Debug, Reflect)]
struct Visits {
    visits: Vec<Visit>,
}

/// How far the games can be played.
#[derive(Debug, Reflect)]
struct Checked {
    /// The file with everything that was found.
    page: String,
    /// How many routes there are.
    routes: u32,
    /// How many of them can be played to their end.
    passed: u32,
    /// How many modules there are.
    modules: u32,
    /// In how many of them nothing went wrong.
    without_trouble: u32,
    /// How many runs of scripts are recorded from the original.
    runs: u32,
    /// How many of them called the same actions as ours.
    same: u32,
    /// How many of these did so when ours played the modules for the first time, without other random numbers.
    at_once: u32,
    /// How many of the others got another random number before they went another way.
    by_chance: u32,
    /// How many of the others found a flag that only a missing saved game can have set.
    by_save: u32,
}

#[commands]
impl Session {
    /// Starts a new campaign in a module of an installed game. The world is then the target `world`.
    fn open(
        &mut self,
        /// The folder of the installed game. It is only read.
        folder: String,
        /// The module, such as `end_m01aa`.
        module: ResRef,
        /// The same seed gives the same campaign.
        #[reflect(default = 1)]
        seed: u32,
        /// After how many steps the recording notes the state of the world, again and again. With 1 a replay finds the very
        /// step that goes another way, but each step takes several times as long.
        #[reflect(default = 60, range = 1..=36_000)]
        check_every: u32,
    ) -> Result<State, CommandError> {
        let files = Files::open(folder).map_err(refused)?;
        self.begin(files, &Start::Campaign(module), Folders::default(), seed, check_every)?;
        Ok(self.state(0, &Troubles::default()))
    }

    /// Lets the game go on for some steps, also into other modules. Nobody touches the controls.
    fn advance(
        &mut self,
        /// How many. Each takes 1/60 s of the game's time.
        #[reflect(range = 1..=1_000_000, default = 60)]
        steps: u32,
        deadline: Deadline,
    ) -> Result<State, CommandError> {
        let files = self.files.as_mut().ok_or(CLOSED)?;
        self.recorder.look(&self.world);
        let mut troubles = Troubles::default();
        let (mut made, input) = (0, StepInput::default());
        while made < steps && !deadline.is_over() {
            make_step(&mut self.world, files, &input, &mut self.output).map_err(refused)?;
            self.recorder.step(&input, &self.world);
            troubles.collect(files.game(), &self.world, &self.output);
            made += 1;
        }
        self.recorder.remember(&self.world);
        Ok(self.state(made, &troubles))
    }

    /// Follows a route file: walks, talks and fights like a person, line by line, up to the first that fails.
    /// `engine/tests/walk/STEPS.md` describes the lines.
    #[expect(clippy::too_many_arguments, reason = "whoever calls it by name leaves most of them out")]
    fn play(
        &mut self,
        /// The route file. Without one the last route goes on, when the time of the call before was over too early.
        #[reflect(default)]
        file: Option<String>,
        /// The folder of the installed game, to begin anew. Without it the route goes on in the open game.
        #[reflect(default)]
        folder: Option<String>,
        /// Where to begin: a route that has left its end in `ends`, a module, or the folder of a save of the original. Without it it is what
        /// `crates/ke-play/routes.json` says for the route.
        #[reflect(default)]
        from: Option<String>,
        /// The folder with the saves that `routes.json` names.
        #[reflect(default)]
        saves: String,
        /// The folder for the ends of routes: a route that passes leaves its game there, and another one goes on from it.
        #[reflect(default)]
        ends: String,
        /// The same seed gives the same campaign. A save and the end of a route keep their own random numbers with 1, and get
        /// others with any other seed.
        #[reflect(default = 1)]
        seed: u32,
        /// How many of the last lines the answer has.
        #[reflect(default = 5, range = 0..=10_000)]
        last: u32,
        /// As for `open`.
        #[reflect(default = 60, range = 1..=36_000)]
        check_every: u32,
        deadline: Deadline,
    ) -> Result<RouteState, CommandError> {
        let folders = Folders { saves: Path::new(&saves), ends: Path::new(&ends) };
        if let Some(file) = &file {
            let text = fs::read_to_string(file).map_err(|error| format!("{file}: {error}"))?;
            let route = Route::read(&text).map_err(|error| format!("{file}, {error}"))?;
            if let Some(folder) = folder {
                let files = Files::open(folder).map_err(refused)?;
                let start = from.map_or_else(|| start_of(file, files.game()), |from| Ok(start_from(from, folders)))?;
                self.begin(files, &start, folders, seed, check_every)?;
            }
            folders.forget_end(&route_name(file)).map_err(refused)?;
            self.name = route_name(file);
            self.player = Some(Player::new(route));
        }
        let files = self.files.as_mut().ok_or(CLOSED)?;
        let mut player = self.player.take().ok_or("no route has begun; give a file")?;
        self.recorder.look(&self.world);
        let is_over = loop {
            if deadline.is_over() {
                break false;
            }
            match player.go_on(&mut self.world, files, &mut self.output).map_err(refused)? {
                Some(input) => self.recorder.step(&input, &self.world),
                None => break true,
            }
        };
        self.recorder.remember(&self.world);
        if is_over && player.has_passed() {
            folders.keep_end(&self.name, &self.world).map_err(refused)?;
        }
        let lines = player.lines();
        let state = RouteState {
            passed: is_over.then(|| player.has_passed()),
            done: lines.len() as u32,
            lines: player.length() as u32,
            failed: lines.last().filter(|line| !line.passed).cloned(),
            last: lines[lines.len().saturating_sub(last as usize)..].to_vec(),
            helped: player.helped().to_vec(),
            seconds: player.seconds(),
            troubles: player.troubles().list(),
            module: self.world.module.name,
            hash: hash(&self.world),
        };
        self.player = (!is_over).then_some(player);
        Ok(state)
    }

    /// Writes everything since `open` to a file that `replay` plays again: the start, the inputs and the commands.
    fn record(
        &mut self,
        /// The file. An existing one is replaced.
        file: String,
    ) -> Result<Recorded, CommandError> {
        self.files.as_ref().ok_or(CLOSED)?;
        let recording = self.recorder.recording(&self.world);
        let bytes = recording.store();
        fs::write(&file, &bytes).map_err(|error| format!("{file}: {error}"))?;
        Ok(Recorded { file, steps: recording.steps(), bytes: bytes.len() as u32 })
    }

    /// Plays a recording again beside the open game, and tells the first step after which the world was another one.
    fn replay(
        &mut self,
        /// The file that `record` has written.
        file: String,
        /// Save the game after this many steps, again and again, and go on from the file. That must change nothing.
        #[reflect(default)]
        reload_every: Option<u32>,
        /// How many of the parts that are different to list.
        #[reflect(default = 20, range = 1..=1000)]
        limit: u32,
        deadline: Deadline,
    ) -> Result<Repeated, CommandError> {
        let bytes = fs::read(&file).map_err(|error| format!("{file}: {error}"))?;
        let recording = Recording::restore(&bytes).map_err(|error| format!("{file}: {error}"))?;
        let files = self.files.as_mut().ok_or(CLOSED)?;
        let reload = reload_every.filter(|steps| *steps > 0).map_or(Reload::Never, Reload::Every);
        let replay = recording.play(files, reload, deadline).map_err(refused)?;
        let difference = replay.difference.map(|difference| FirstDifference {
            same_after: difference.same,
            step: difference.step,
            module: difference.module,
            compared_after: difference.compared,
            count: difference.changes.len() as u32,
            changes: difference.changes.iter().take(limit as usize).map(ToString::to_string).collect(),
        });
        Ok(Repeated {
            same: difference.is_none() && replay.steps == recording.steps(),
            steps: replay.steps,
            recorded: recording.steps(),
            first_difference: difference,
        })
    }

    /// Visits modules of an installed game: each opens in a new campaign, the player arrives, and some time passes.
    fn visit(
        &self,
        /// The folder of the installed game.
        folder: String,
        /// The modules, with commas between them. All of them when none is given.
        #[reflect(default)]
        modules: String,
        /// How many seconds of the game to stay in each.
        #[reflect(default = 60, range = 3..=36_000)]
        seconds: u32,
    ) -> Result<Visits, CommandError> {
        let files = Files::open(folder).map_err(refused)?;
        let named = modules.split(',').filter(|name| !name.is_empty());
        let named = named.map(|name| ResRef::new(name).ok_or_else(|| format!("{name} is no name of a module")));
        let mut modules = named.collect::<Result<Vec<_>, _>>()?;
        if modules.is_empty() {
            modules = files.install().modules().map_err(refused)?;
        }
        Ok(Visits { visits: visit_all(&files, &modules, seconds) })
    }

    /// Compares what the scripts of a module call with recordings of the original.
    fn compare_original(
        &self,
        /// The folder of the installed game that the recordings are from.
        folder: String,
        /// The recording, such as a file of `engine/tests/fixtures/retail_traces`.
        recording: String,
        /// The folder with the saved games that recordings began with. Without it, the one that `KOTOR_SAVES` names.
        #[reflect(default)]
        saves: String,
        /// How many calls before each difference to list, with their arguments and answers.
        #[reflect(default = 5, range = 0..=10_000)]
        calls: u32,
        /// List also the scripts that always call the same.
        #[reflect(default)]
        all: bool,
    ) -> Result<Comparison, CommandError> {
        let text = fs::read_to_string(&recording).map_err(|error| format!("{recording}: {error}"))?;
        let recording = OriginalRecording::read(&text).map_err(|error| format!("{recording}: {error}"))?;
        let mut files = Files::open(folder).and_then(Files::with_lengths).map_err(refused)?;
        let saves = recording_saves(saves);
        let mut comparison =
            recording.compare(&mut files, &saves, calls as usize, OriginalRecording::TRIES).map_err(refused)?;
        comparison.scripts.retain(|script| all || !script.differences.is_empty());
        Ok(comparison)
    }

    /// Plays every route, visits every module, compares with recordings of the original, and writes a page that says how
    /// far the games can be played.
    #[expect(clippy::too_many_arguments, reason = "whoever calls it by name leaves most of them out")]
    fn check(
        &self,
        /// The page to write, a file in Markdown.
        page: String,
        /// The folder of the first game. Without it nothing of it is checked.
        #[reflect(default)]
        k1: Option<String>,
        /// The folder of the second game.
        #[reflect(default)]
        k2: Option<String>,
        /// The folder of the route files.
        #[reflect(default = String::from("engine/tests/walk"))]
        routes: String,
        /// The folder with the saves that `routes.json` names.
        #[reflect(default)]
        saves: String,
        /// The folder for the ends of routes, from which others go on.
        #[reflect(default)]
        ends: String,
        /// The folder with recordings of the first game. Those in the folders in it count, too.
        #[reflect(default = String::from("engine/tests/fixtures/retail_traces"))]
        recordings: String,
        /// The folder with the saved games that recordings began with. Without it, the one that `KOTOR_SAVES` names, and
        /// then `saves`.
        #[reflect(default)]
        recording_saves: String,
        /// How many seconds of the game to stay in each module.
        #[reflect(default = 60, range = 3..=36_000)]
        seconds: u32,
    ) -> Result<Checked, CommandError> {
        let mut results = Results::default();
        let began_with = self::recording_saves(recording_saves);
        let began_with = if began_with.as_os_str().is_empty() { PathBuf::from(&saves) } else { began_with };
        for folder in [k1, k2].into_iter().flatten() {
            let files = Files::open(folder).map_err(refused)?;
            let game = files.game();
            let all = Routes::of_the_repository();
            let groups = all.groups(game);
            let folders = Folders { saves: Path::new(&saves), ends: Path::new(&ends) };
            let played = together::for_each(&files, &groups, |files, group| {
                let play = |start: &&RouteStart| {
                    play_route(files, start, &Path::new(&routes).join(format!("{}.walk", start.route)), folders)
                };
                group.iter().map(play).collect::<Vec<_>>()
            });
            for (start, played) in groups.iter().flatten().zip(played.into_iter().flatten()) {
                match played {
                    Ok(player) => results.add_route(&start.route, &player),
                    Err(problem) => results.add_broken_route(&start.route, problem),
                }
            }
            let modules = files.install().modules().map_err(refused)?;
            results.add_visits(game, visit_all(&files, &modules, seconds));
            if game == Game::K1 {
                let recordings = files_in(Path::new(&recordings), "jsonl").map_err(refused)?;
                let files = files.with_lengths().map_err(refused)?;
                let compared = together::for_each(&files, &recordings, |files, file| {
                    let text = fs::read_to_string(file).map_err(|error| error.to_string())?;
                    let recording = OriginalRecording::read(&text)?;
                    let compare = || {
                        recording
                            .compare(files, &began_with, 3, OriginalRecording::TRIES)
                            .map_err(|error| error.to_string())
                    };
                    recording.has_scripts().then(compare).transpose()
                });
                for compared in compared {
                    results.add_comparisons(compared.map_err(CommandError::from)?);
                }
            }
        }
        fs::write(&page, results.page()).map_err(|error| format!("{page}: {error}"))?;
        let ((passed, routes), (quiet, modules)) = (results.routes(), results.modules());
        let runs = results.runs();
        let count = |number: usize| number as u32;
        Ok(Checked {
            page,
            routes: count(routes),
            passed: count(passed),
            modules: count(modules),
            without_trouble: count(quiet),
            runs: runs.all,
            same: runs.same,
            at_once: runs.at_once,
            by_chance: runs.by_chance,
            by_save: runs.by_save,
        })
    }
}

/// The name of a route that has left its end, the name of a module, or anything else as the folder of a save.
fn start_from(text: String, folders: Folders<'_>) -> Start {
    if folders.has_end(&text) {
        return Start::After(text);
    }
    if let Some(midway) = Start::midway(&text) {
        return midway;
    }
    ResRef::new(&text).filter(|_| !Path::new(&text).is_dir()).map_or(Start::Save(text), Start::Campaign)
}

/// The name of a route: that of its file without the extension.
fn route_name(file: &str) -> String {
    Path::new(file).file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Where a route of the repository begins.
fn start_of(file: &str, game: Game) -> Result<Start, CommandError> {
    let name = route_name(file);
    let routes = Routes::of_the_repository();
    let route = routes.find(&name).ok_or_else(|| format!("nobody says where {name} begins; name a module"))?;
    if route.game == game {
        Ok(route.start.clone())
    } else {
        Err(format!("{name} is a route of {}", route.game).into())
    }
}

/// The files in a folder and those in it that have this extension, in the order of their names.
fn files_in(folder: &Path, extension: &str) -> io::Result<Vec<PathBuf>> {
    let mut entries = fs::read_dir(folder)?.map(|entry| Ok(entry?.path())).collect::<io::Result<Vec<_>>>()?;
    entries.sort();
    let mut files = Vec::new();
    for path in entries {
        if path.is_dir() {
            files.extend(files_in(&path, extension)?);
        } else if path.extension().is_some_and(|other| other == extension) {
            files.push(path);
        }
    }
    Ok(files)
}

/// Plays a route from its start to its end.
fn play_route(files: &mut Files, start: &RouteStart, file: &Path, folders: Folders<'_>) -> Result<Player, String> {
    folders.forget_end(&start.route).map_err(|error| error.to_string())?;
    let text = fs::read_to_string(file).map_err(|error| error.to_string())?;
    let mut player = Player::new(Route::read(&text).map_err(|error| error.to_string())?);
    let mut world = start.start.world(files, folders, 1).map_err(|error| error.to_string())?;
    let mut output = Output::default();
    while player.go_on(&mut world, files, &mut output).map_err(|error| error.to_string())?.is_some() {}
    if player.has_passed() {
        folders.keep_end(&start.route, &world).map_err(|error| error.to_string())?;
    }
    Ok(player)
}

/// The answer to a command that needs a game.
const CLOSED: &str = "no game is open; `open` starts one";

fn refused(error: impl Display) -> CommandError {
    CommandError::Refused(error.to_string())
}

impl Default for Session {
    fn default() -> Self {
        Self {
            files: None,
            world: World::new(1),
            output: Output::default(),
            recorder: Recorder::new(Checks::AtTheEnd),
            player: None,
            name: String::new(),
        }
    }
}

impl Session {
    /// Takes the place of the game that was played before.
    fn begin(
        &mut self,
        mut files: Files,
        start: &Start,
        folders: Folders<'_>,
        seed: u32,
        check_every: u32,
    ) -> Result<(), CommandError> {
        let world = start.world(&mut files, folders, seed).map_err(refused)?;
        let checks = NonZeroU32::new(check_every).map_or(Checks::AtTheEnd, Checks::Every);
        *self = Self { files: Some(files), world, recorder: Recorder::new(checks), ..Self::default() };
        Ok(())
    }

    fn state(&self, steps: u32, troubles: &Troubles) -> State {
        let mut troubles = troubles.list();
        troubles.truncate(10);
        State { module: self.world.module.name, steps, hash: hash(&self.world), troubles }
    }
}

fn hash(world: &World) -> String {
    format!("{:016x}", world.hash())
}

/// The folder with the saved games that recordings began with: the one that is given, or the one that the environment names.
fn recording_saves(given: String) -> PathBuf {
    if given.is_empty() {
        env::var_os("KOTOR_SAVES").map(PathBuf::from).unwrap_or_default()
    } else {
        PathBuf::from(given)
    }
}
