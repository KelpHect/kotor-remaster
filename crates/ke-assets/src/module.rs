use std::collections::BTreeSet;

use ke_formats::area::{Are, Follower, Git, MiniGame};
use ke_formats::gff::{Gff, Struct};
use ke_formats::ifo::Ifo;
use ke_formats::objects::{Source, Utc, Utd, Ute, Uti, Utp};
use ke_formats::{CodePage, FormatError, Lyt, ReadError, ResId, ResRef, ResType, Resources, TwoDa};

use crate::asset::AssetKind;

/// Names the models and textures that the files of the mounted module ask for, so that they can be loaded before anybody
/// is there: rooms, doors, placeables, items on the ground, creatures with their heads, clothes and weapons, those that
/// encounters bring, minigames, grass and what the area is reflected in.
///
/// What an asset needs itself isn't among them, and neither is what only scripts and conversations bring along. A template
/// that is missing or broken is left out; the game reports it.
///
/// # Errors
///
/// Fails when the module, or an area of it, is missing or broken.
pub fn module_assets(game: &Resources) -> Result<BTreeSet<(AssetKind, Box<str>)>, ReadError> {
    let table = |name| Table::read(game, name);
    let mut found = Collector {
        game,
        appearance: table("appearance"),
        heads: table("heads"),
        base_items: table("baseitems"),
        placeables: table("placeables"),
        doors: table("genericdoors"),
        assets: BTreeSet::new(),
    };
    let module = ResId::new(ResRef::new("module").expect("a short name"), ResType::IFO);
    for area in Ifo::read(&gff(game, module)?.root, PAGE).areas {
        found.add_area(area.name)?;
    }
    Ok(found.assets)
}

/// Names of resources have no letters that differ from page to page.
const PAGE: CodePage = CodePage::Western;

/// Bits of the slots in which a creature wears something that can be seen.
const HEAD: u32 = 1;
const BODY: u32 = 2;
const HANDS: u32 = 16 | 32;

struct Collector<'a> {
    game: &'a Resources,
    appearance: Table,
    heads: Table,
    base_items: Table,
    placeables: Table,
    doors: Table,
    assets: BTreeSet<(AssetKind, Box<str>)>,
}

impl Collector<'_> {
    fn add_area(&mut self, area: ResRef) -> Result<(), ReadError> {
        let id = |kind| ResId::new(area, kind);
        let layout = Lyt::read(&self.game.read(id(ResType::LYT))?).map_err(|cause| damaged(id(ResType::LYT), cause))?;
        for part in layout.rooms.iter().chain(&layout.tracks).chain(&layout.obstacles) {
            // Layouts of cutscenes name rooms that the games don't have.
            if self.has(part.model.as_str(), ResType::MDL) {
                self.add(AssetKind::Model, part.model.as_str());
            }
        }
        let settings = Are::read(&gff(self.game, id(ResType::ARE))?.root, PAGE);
        self.add(AssetKind::Texture, settings.environment_map.as_str());
        if settings.grass.density > 0.0 {
            self.add(AssetKind::Texture, settings.grass.texture.as_str());
        }
        settings.minigame.iter().for_each(|game| self.add_minigame(game));

        let content = Git::read(&gff(self.game, id(ResType::GIT))?.root, PAGE);
        let brought = content.encounters.iter().filter_map(|place| self.object(&place.source, ResType::UTE, Ute::read));
        let brought: Vec<Source<Utc>> =
            brought.flat_map(|one| one.creatures).map(|creature| Source::Template(creature.template)).collect();
        for source in content.creatures.iter().map(|creature| &creature.source).chain(&brought) {
            if let Some(creature) = self.object(source, ResType::UTC, Utc::read) {
                self.add_creature(&creature);
            }
        }
        for door in &content.doors {
            if let Some(door) = self.object(&door.source, ResType::UTD, Utd::read) {
                self.add_model(self.doors.text(door.generic_type.into(), "modelname"));
            }
        }
        for placeable in &content.placeables {
            if let Some(placeable) = self.object(&placeable.source, ResType::UTP, Utp::read) {
                self.add_model(self.placeables.text(placeable.appearance as usize, "modelname"));
            }
        }
        for item in &content.items {
            if let Some(item) = self.object(&item.source, ResType::UTI, Uti::read) {
                self.add_item(&item);
            }
        }
        Ok(())
    }

    fn add_minigame(&mut self, game: &MiniGame) {
        let player = game.player.iter().map(|player| &player.follower);
        for Follower { models, guns, .. } in player.chain(game.enemies.iter().map(|enemy| &enemy.follower)) {
            let bullets = guns.iter().filter_map(|gun| Some(gun.bullet.as_ref()?.model));
            let models = models.iter().map(|part| part.model).chain(guns.iter().map(|gun| gun.model)).chain(bullets);
            models.for_each(|model| self.add(AssetKind::Model, model.as_str()));
        }
    }

    fn add_creature(&mut self, creature: &Utc) {
        let row = usize::from(creature.appearance);
        let worn = |slots: u32| -> Vec<Uti> {
            let items = creature.equipment.iter().filter(|item| item.slot & slots != 0);
            items.filter_map(|item| self.object(&item.item, ResType::UTI, Uti::read)).collect()
        };
        let (clothes, held) = (worn(BODY), worn(HEAD | HANDS));
        let kind = self.appearance.text(row, "modeltype").unwrap_or_default();
        // The original looks for letters, and for the S of those in one piece first (K1 0x00696d40).
        if kind.contains('B') && !kind.contains('S') {
            // The clothes choose the body and its texture (K1 0x00697610).
            let clothes = clothes.first();
            let body = clothes.and_then(|item| self.base_items.text(usize::try_from(item.base_item).ok()?, "bodyvar"));
            let body = body.and_then(|body| body.chars().next()).unwrap_or('a').to_ascii_lowercase();
            let number = clothes.map_or(1, |item| item.texture_variation.max(1));
            self.add_model(self.appearance.text(row, &format!("model{body}")));
            if let Some(texture) = self.appearance.text(row, &format!("tex{body}")) {
                let names = [number, 1].map(|number| format!("{texture}{number:02}"));
                self.add_first_texture(&names);
            }
            let own = if creature.use_backup_head { "backuphead" } else { "normalhead" };
            let own = self.appearance.text(row, own).and_then(|head| head.parse().ok());
            if let Some(head) = creature.duplicating_head.map(usize::from).or(own) {
                self.add_model(self.heads.text(head, "head"));
            }
        } else {
            self.add_model(self.appearance.text(row, "race"));
            self.add_first_texture(self.appearance.text(row, "racetex"));
        }
        held.iter().for_each(|item| self.add_item(item));
    }

    /// An item has a model by number, or that of its kind.
    fn add_item(&mut self, item: &Uti) {
        let Ok(row) = usize::try_from(item.base_item) else { return };
        let class = self.base_items.text(row, "itemclass").unwrap_or_default();
        // Some kinds have one for men and one for women.
        let own = ["", "m_", "f_"].map(|gender| format!("{class}_{gender}{:03}", item.model_variation));
        let own: Vec<String> = own.into_iter().filter(|model| self.has(model, ResType::MDL)).collect();
        if own.is_empty() {
            self.add_model(self.base_items.text(row, "defaultmodel"));
        }
        own.iter().for_each(|model| self.add(AssetKind::Model, model));
    }

    /// Adds the model that a table names.
    fn add_model(&mut self, name: Option<Box<str>>) {
        // The empty model stands for none.
        if let Some(name) = name.filter(|name| !name.eq_ignore_ascii_case("i_null")) {
            self.add(AssetKind::Model, &name);
        }
    }

    /// Adds the first of these textures that there is. The tables name many that the games don't have.
    fn add_first_texture(&mut self, names: impl IntoIterator<Item = impl AsRef<str>>) {
        let exists = |name: &str| ResRef::new(name).is_some_and(|name| self.game.find_texture(name).is_some());
        if let Some(name) = names.into_iter().find(|name| exists(name.as_ref())) {
            self.add(AssetKind::Texture, name.as_ref());
        }
    }

    fn add(&mut self, kind: AssetKind, name: &str) {
        if !name.is_empty() {
            self.assets.insert((kind, name.to_ascii_lowercase().into()));
        }
    }

    fn has(&self, name: &str, kind: ResType) -> bool {
        ResRef::new(name).is_some_and(|name| self.game.find(ResId::new(name, kind)).is_some())
    }

    /// An object from its template, or from the saved game that holds it as a whole.
    fn object<T: Clone>(&self, from: &Source<T>, kind: ResType, read: fn(&Struct, CodePage) -> T) -> Option<T> {
        match from {
            Source::Here(object) => Some((**object).clone()),
            Source::Template(name) => Some(read(&gff(self.game, ResId::new(*name, kind)).ok()?.root, PAGE)),
        }
    }
}

/// A table that says what something looks like. One that is missing has no rows.
struct Table(Option<TwoDa>);

impl Table {
    fn read(game: &Resources, name: &str) -> Self {
        let bytes = ResRef::new(name).and_then(|name| game.read(ResId::new(name, ResType::TWO_DA)).ok());
        Self(bytes.and_then(|bytes| TwoDa::read(&bytes).ok()))
    }

    fn text(&self, row: usize, column: &str) -> Option<Box<str>> {
        let table = self.0.as_ref()?;
        table.text(row, table.column(column)).map(Into::into)
    }
}

fn gff(game: &Resources, id: ResId) -> Result<Gff, ReadError> {
    Gff::read(&game.read(id)?).map_err(|cause| damaged(id, cause))
}

fn damaged(id: ResId, cause: FormatError) -> ReadError {
    ReadError::Format { path: id.to_string().into(), cause }
}
