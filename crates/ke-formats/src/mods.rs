use std::collections::BTreeMap;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::{fmt, fs, io, mem};

use crate::folder::Folder;
use crate::install::list;
use crate::resources::{Content, Table};
use crate::{Game, ReadError, ResId, ResRef, ResType, Resource, Resources, TwoDa};

/// The mods a player has switched on, each a folder outside of the game (docs/MODDING_API.md).
///
/// They lie over the resources of the game: [`Mods::mount`] puts their loose files over everything else, and
/// [`Mods::table`] reads a table with the changes they make to it.
#[derive(Clone, Debug, Default)]
pub struct Mods {
    mods: Vec<Mod>,
    /// Why mods were left out.
    pub errors: Vec<ModProblem>,
    /// What looks wrong but keeps no mod from working.
    pub warnings: Vec<ModProblem>,
}

/// A mod that can be used.
#[derive(Clone, Debug)]
pub struct Mod {
    /// Its short name, which is also that of its folder.
    pub id: String,
    /// Its name for the player.
    pub name: String,
    /// Its version.
    pub version: ModVersion,
    /// Who made it.
    pub author: String,
    /// What it does.
    pub description: String,
    game: Option<Game>,
    requires: Vec<(String, ModVersion)>,
    after: Vec<String>,
    conflicts: Vec<String>,
    /// The loose files in `override`.
    files: Option<Arc<Table>>,
    /// The changes in `2da`, by table.
    tables: BTreeMap<ResRef, Arc<TwoDa>>,
}

/// Up to three numbers, compared one after the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModVersion(pub [u32; 3]);

/// Something wrong with a mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModProblem {
    /// The mod or its folder.
    pub name: String,
    /// What is wrong.
    pub problem: String,
}

/// Something that two mods both provide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModOverlap {
    /// A file, such as `appearance.2da`, or the changes to a table, such as `2da:appearance`.
    pub what: String,
    /// The mod that is loaded later. Its file is used, and its changes come on top.
    pub winner: String,
    /// The other mod.
    pub loser: String,
}

/// The version of the rules for mods that this engine follows.
const API: &str = "1";

impl Mods {
    /// Looks for mods in `folder`, where each has a folder of its own, and puts them into their order.
    ///
    /// The file `load_order.txt` switches mods on and orders them; without it all are on, in the order of their names. A mod
    /// that can't be used is left out, with those that need it. When there is no such folder there are no mods.
    pub fn discover(folder: &Path, game: Game) -> Self {
        let mut this = Self::default();
        let mut found = this.read_all(folder, game);
        let mut waiting = match fs::read_to_string(folder.join("load_order.txt")) {
            Ok(order) => this.pick(&order, &mut found),
            Err(_) => found,
        };
        this.drop_unusable(&mut waiting);
        this.sort(waiting);
        this
    }

    /// The mods in their order. A later one wins over an earlier one.
    pub fn iter(&self) -> impl Iterator<Item = &Mod> {
        self.mods.iter()
    }

    /// Name and version of every mod in order, such as `base-fixes@2.1.0;hd-ui@1.4.0`. A save keeps it, so that loading
    /// can tell that the mods have changed.
    pub fn fingerprint(&self) -> String {
        let mods: Vec<String> = self.mods.iter().map(|one| format!("{}@{}", one.id, one.version)).collect();
        mods.join(";")
    }

    /// Mounts the loose files of all mods over `resources`, in place of those of other mods.
    pub fn mount(&self, resources: &mut Resources) {
        resources.mount_over(self.mods.iter().filter_map(|one| one.files.clone()));
    }

    /// Reads a table with the changes that the mods make, each on top of the one before. When nothing else provides the
    /// table, the first change is the table.
    ///
    /// # Errors
    ///
    /// Fails when there is no such table, or it is damaged.
    pub fn table(&self, resources: &Resources, name: ResRef) -> Result<TwoDa, ReadError> {
        let id = ResId::new(name, ResType::TWO_DA);
        let table = match resources.find(id) {
            Some(resource) => {
                let damaged = |cause| ReadError::Format { path: resource.place().into_owned().into(), cause };
                Some(TwoDa::read(&resource.read()?).map_err(damaged)?)
            }
            None => None,
        };
        let changes = self.mods.iter().filter_map(|one| one.tables.get(&name));
        let changed = changes.fold(table, |table, change| match table {
            Some(table) => Some(table.with_changes(change)),
            None => Some(change.as_ref().clone()),
        });
        changed.ok_or(ReadError::Missing(id))
    }

    /// Everything that more than one mod provides. That is worth knowing, but not wrong.
    pub fn overlaps(&self) -> Vec<ModOverlap> {
        let mut owners: BTreeMap<String, &str> = BTreeMap::new();
        let mut overlaps = Vec::new();
        for one in &self.mods {
            let files = one.files.iter().flat_map(Resource::all).map(|file| file.id().to_string());
            for what in files.chain(one.tables.keys().map(|table| format!("2da:{table}"))) {
                if let Some(loser) = owners.insert(what.clone(), &one.id)
                    && loser != one.id
                {
                    overlaps.push(ModOverlap { what, winner: one.id.clone(), loser: loser.into() });
                }
            }
        }
        overlaps
    }

    fn error(&mut self, name: &str, problem: impl Into<String>) {
        self.errors.push(ModProblem { name: name.into(), problem: problem.into() });
    }

    fn warn(&mut self, name: &str, problem: impl Into<String>) {
        self.warnings.push(ModProblem { name: name.into(), problem: problem.into() });
    }

    /// Every mod that is fine on its own, in the order of their names.
    fn read_all(&mut self, folder: &Path, game: Game) -> Vec<Mod> {
        let mut folders = match list(folder) {
            Ok(folders) => folders,
            Err(error) => {
                self.error("", error.to_string());
                return Vec::new();
            }
        };
        folders.sort_unstable();
        let mut mods = Vec::new();
        for path in folders {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            // Such a name parks a mod without deleting it.
            if !path.is_dir() || name.starts_with(['.', '_']) {
                continue;
            }
            let text = match fs::read(path.join("mod.ini")) {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    self.warn(&name, "no mod.ini, so the folder is not a mod");
                    continue;
                }
                Err(error) => {
                    self.error(&name, format!("mod.ini: {error}"));
                    continue;
                }
            };
            match self.read_one(&path, &name, &text, game) {
                Ok(one) => mods.push(one),
                Err(problem) => self.error(&name, problem),
            }
        }
        mods
    }

    fn read_one(&mut self, path: &Path, folder: &str, text: &str, game: Game) -> Result<Mod, String> {
        let mut one = Mod::parse(text)?;
        if one.id != folder {
            return Err(format!("the folder must be named after the mod, `{}`", one.id));
        }
        if one.game.is_some_and(|wanted| wanted != game) {
            return Err("it is for the other game".into());
        }
        let shown = |error: ReadError| error.to_string();
        let files = path.join("override");
        for inner in list(&files).map_err(shown)?.iter().filter(|path| path.is_dir()) {
            let inner = inner.file_name().unwrap_or_default().to_string_lossy();
            self.warn(folder, format!("override/{inner} is a folder; only files directly in override count"));
        }
        let files = Folder::open(&files).map_err(shown)?;
        one.files = files.map(|files| Arc::new(Table::new(format!("mods/{folder}/override"), Content::Folder(files))));
        for file in list(&path.join("2da")).map_err(shown)? {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let table = name.to_lowercase().strip_suffix(".2da").and_then(ResRef::new);
            let Some(table) = table else {
                self.warn(folder, format!("2da/{name} is not a table"));
                continue;
            };
            let bytes = fs::read(&file).map_err(|error| format!("2da/{name}: {error}"))?;
            let changes = TwoDa::read(&bytes).map_err(|error| format!("2da/{name}: {error}"))?;
            one.tables.insert(table, Arc::new(changes));
        }
        Ok(one)
    }

    /// Takes the mods that `order` lists, one in each line, out of those that were found.
    fn pick(&mut self, order: &str, found: &mut Vec<Mod>) -> Vec<Mod> {
        let mut picked: Vec<Mod> = Vec::new();
        for id in order.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')) {
            if let Some(place) = found.iter().position(|one| one.id == id) {
                picked.push(found.remove(place));
            } else if picked.iter().any(|one| one.id == id) {
                self.warn(id, "load_order.txt lists it twice");
            } else {
                self.error(id, "load_order.txt lists it, but it can't be used");
            }
        }
        picked
    }

    /// Leaves out mods until each has what it requires and none that it conflicts with. Those that are sorted already
    /// count as well.
    fn drop_unusable(&mut self, waiting: &mut Vec<Mod>) {
        loop {
            let enabled = |id: &str| self.mods.iter().chain(&*waiting).find(|one| one.id == id);
            let problem = |one: &Mod| {
                let unmet = one.requires.iter().find_map(|(id, minimum)| match enabled(id) {
                    None => Some(format!("requires `{id}`, which isn't there or not switched on")),
                    Some(other) if other.version < *minimum => {
                        Some(format!("requires `{id}` {minimum} or later, not {}", other.version))
                    }
                    Some(_) => None,
                });
                let rival = || one.conflicts.iter().find(|id| **id != one.id && enabled(id).is_some());
                unmet.or_else(|| rival().map(|id| format!("conflicts with `{id}`")))
            };
            let found = waiting.iter().enumerate().find_map(|(place, one)| Some((place, problem(one)?)));
            let Some((place, problem)) = found else { return };
            let one = waiting.remove(place);
            self.error(&one.id, problem);
        }
    }

    /// Puts every mod behind those it requires or wants to come after, moving it only as far as needed.
    fn sort(&mut self, mut waiting: Vec<Mod>) {
        while !waiting.is_empty() {
            let is_waiting = |id: &str| waiting.iter().any(|one| one.id == id);
            if let Some(ready) = waiting.iter().position(|one| !one.earlier().any(is_waiting)) {
                self.mods.push(waiting.remove(ready));
                continue;
            }
            // Mods on a circle wait for each other. The others wait for one of these.
            let on_circle: Vec<bool> = waiting.iter().map(|one| waits_for_itself(one, &waiting)).collect();
            let mut on_circle = on_circle.into_iter();
            for one in mem::take(&mut waiting) {
                if on_circle.next() == Some(true) {
                    self.error(&one.id, "waits for itself through `requires` or `after`");
                } else {
                    waiting.push(one);
                }
            }
            self.drop_unusable(&mut waiting);
        }
    }
}

fn waits_for_itself(one: &Mod, waiting: &[Mod]) -> bool {
    let mut reached: Vec<&str> = one.earlier().collect();
    let mut next = 0;
    while let Some(id) = reached.get(next).copied() {
        if id == one.id {
            return true;
        }
        let further = waiting.iter().filter(|other| other.id == id).flat_map(Mod::earlier);
        let new: Vec<&str> = further.filter(|id| !reached.contains(id)).collect();
        reached.extend(new);
        next += 1;
    }
    false
}

impl Mod {
    /// The mods that have to be loaded before this one.
    fn earlier(&self) -> impl Iterator<Item = &str> {
        self.requires.iter().map(|(id, _)| id).chain(&self.after).map(String::as_str)
    }

    /// Reads a `mod.ini`: lines of the form `key = value`. Keys this engine doesn't know are ignored, so that later
    /// versions can add some.
    fn parse(text: &str) -> Result<Self, String> {
        let mut values: Vec<(usize, String, &str)> = Vec::new();
        for (number, line) in (1..).zip(text.trim_start_matches('\u{feff}').lines()) {
            let line = line.trim();
            if line.is_empty() || line.starts_with(['#', ';']) {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("mod.ini, line {number}: `key = value` expected"));
            };
            let key = key.trim().to_lowercase();
            if values.iter().any(|(_, known, _)| *known == key) {
                return Err(format!("mod.ini, line {number}: `{key}` is set twice"));
            }
            values.push((number, key, value.trim()));
        }
        let optional =
            |wanted: &str| values.iter().find(|(_, key, _)| key == wanted).map(|(line, _, value)| (*line, *value));
        let required = |key| optional(key).ok_or_else(|| format!("mod.ini: `{key}` is missing"));
        let wrong = |line: usize, problem: String| format!("mod.ini, line {line}: {problem}");

        let (line, id) = required("id")?;
        if !is_id(id) {
            return Err(wrong(line, "an id has 1 to 32 letters of a-z, 0-9, `_` and `-`".into()));
        }
        let (line, version) = required("version")?;
        let version = version.parse().map_err(|()| wrong(line, "a version looks like 1, 1.2 or 1.2.3".into()))?;
        let (_, api) = required("api")?;
        if api != API {
            return Err(format!("needs version {api} of the rules for mods; this engine has {API}"));
        }
        let game = match optional("game").map(|(line, game)| (line, game.to_lowercase())) {
            None => None,
            Some((_, game)) if game == "any" => None,
            Some((_, game)) if game == "kotor1" => Some(Game::K1),
            Some((_, game)) if game == "kotor2" => Some(Game::K2),
            Some((line, _)) => return Err(wrong(line, "`game` is any, kotor1 or kotor2".into())),
        };
        let list = |key| {
            let (line, value) = optional(key).unwrap_or_default();
            value.split(',').map(str::trim).filter(|item| !item.is_empty()).map(move |item| (line, item))
        };
        let ids = |key| {
            let id = |(line, id): (usize, &str)| {
                if is_id(id) { Ok(id.into()) } else { Err(wrong(line, format!("bad id `{id}`"))) }
            };
            list(key).map(id).collect::<Result<Vec<String>, String>>()
        };
        let requirement = |(line, item): (usize, &str)| {
            let (id, minimum) = item.split_once(">=").unwrap_or((item, "0"));
            let minimum = minimum.trim().parse().map_err(|()| wrong(line, format!("bad version in `{item}`")))?;
            if is_id(id.trim()) {
                Ok((id.trim().to_owned(), minimum))
            } else {
                Err(wrong(line, format!("bad id in `{item}`")))
            }
        };
        let text = |key| optional(key).map(|(_, value)| value.to_owned());
        Ok(Self {
            name: text("name").unwrap_or_else(|| id.into()),
            id: id.into(),
            version,
            author: text("author").unwrap_or_default(),
            description: text("description").unwrap_or_default(),
            game,
            requires: list("requires").map(requirement).collect::<Result<_, _>>()?,
            after: ids("after")?,
            conflicts: ids("conflicts")?,
            files: None,
            tables: BTreeMap::new(),
        })
    }
}

fn is_id(text: &str) -> bool {
    let fits = |byte: u8| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-');
    (1..=32).contains(&text.len()) && text.bytes().all(fits)
}

impl FromStr for ModVersion {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let mut version = Self::default();
        let mut parts = text.split('.');
        for (place, part) in version.0.iter_mut().zip(&mut parts) {
            // A sign would parse as well.
            *place = part.bytes().all(|byte| byte.is_ascii_digit()).then(|| part.parse().ok()).flatten().ok_or(())?;
        }
        if parts.next().is_none() { Ok(version) } else { Err(()) }
    }
}

impl fmt::Display for ModVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

impl fmt::Display for ModProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.name, self.problem)
    }
}
