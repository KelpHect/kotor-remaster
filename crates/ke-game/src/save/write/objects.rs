//! Objects in the form of the original's saves.

use std::collections::BTreeMap;

use ke_formats::gff::{Struct, Value};
use ke_formats::{Game, ResId, ResType};
use ke_frame::ObjectId;
use ke_math::{Vec3, real};
use ke_rules::{Ability, Growth, Save, Skill};

use super::draft::{Base, Draft, list_of};
use super::layout::{self, Layout};
use crate::animation;
use crate::clock::Time;
use crate::content::Content;
use crate::effect;
use crate::item::Item;
use crate::object::{Creature, Hook, Lock, Object, ObjectType, by_rules, template};
use crate::save::numbers::Numbers;
use crate::save::{action, state};
use crate::world::World;

/// The fields for scripts, by the types of objects that have them.
type ScriptFields = &'static [(&'static str, Hook)];

const CREATURE_SCRIPTS: ScriptFields = &[
    ("ScriptHeartbeat", Hook::Heartbeat),
    ("ScriptOnNotice", Hook::Notice),
    ("ScriptSpellAt", Hook::SpellCastAt),
    ("ScriptAttacked", Hook::Attacked),
    ("ScriptDamaged", Hook::Damaged),
    ("ScriptDisturbed", Hook::Disturbed),
    ("ScriptEndRound", Hook::EndRound),
    ("ScriptDialogue", Hook::Dialogue),
    ("ScriptSpawn", Hook::Spawn),
    ("ScriptRested", Hook::Rested),
    ("ScriptDeath", Hook::Death),
    ("ScriptUserDefine", Hook::UserDefined),
    ("ScriptOnBlocked", Hook::Blocked),
    ("ScriptEndDialogue", Hook::EndDialogue),
];
const DOOR_SCRIPTS: ScriptFields = &[
    ("OnClosed", Hook::Close),
    ("OnDamaged", Hook::Damaged),
    ("OnDeath", Hook::Death),
    ("OnDisarm", Hook::Disarm),
    ("OnHeartbeat", Hook::Heartbeat),
    ("OnLock", Hook::Lock),
    ("OnMeleeAttacked", Hook::Attacked),
    ("OnOpen", Hook::Open),
    ("OnSpellCastAt", Hook::SpellCastAt),
    ("OnTrapTriggered", Hook::MineTriggered),
    ("OnUnlock", Hook::Unlock),
    ("OnUserDefined", Hook::UserDefined),
    ("OnClick", Hook::Click),
    ("OnFailToOpen", Hook::FailToOpen),
    ("OnDialog", Hook::Dialogue),
];
const PLACEABLE_SCRIPTS: ScriptFields = &[
    ("OnClosed", Hook::Close),
    ("OnDamaged", Hook::Damaged),
    ("OnDeath", Hook::Death),
    ("OnDisarm", Hook::Disarm),
    ("OnHeartbeat", Hook::Heartbeat),
    ("OnInvDisturbed", Hook::Disturbed),
    ("OnLock", Hook::Lock),
    ("OnMeleeAttacked", Hook::Attacked),
    ("OnOpen", Hook::Open),
    ("OnSpellCastAt", Hook::SpellCastAt),
    ("OnUnlock", Hook::Unlock),
    ("OnUsed", Hook::Used),
    ("OnUserDefined", Hook::UserDefined),
    ("OnDialog", Hook::Dialogue),
    ("OnEndDialogue", Hook::EndDialogue),
    ("OnTrapTriggered", Hook::MineTriggered),
    ("OnFailToOpen", Hook::FailToOpen),
];
const TRIGGER_SCRIPTS: ScriptFields = &[
    ("ScriptHeartbeat", Hook::Heartbeat),
    ("ScriptOnEnter", Hook::Enter),
    ("ScriptOnExit", Hook::Exit),
    ("ScriptUserDefine", Hook::UserDefined),
    ("OnTrapTriggered", Hook::MineTriggered),
    ("OnDisarm", Hook::Disarm),
    ("OnClick", Hook::Click),
];
const ENCOUNTER_SCRIPTS: ScriptFields = &[
    ("OnEntered", Hook::Enter),
    ("OnExit", Hook::Exit),
    ("OnHeartbeat", Hook::Heartbeat),
    ("OnExhausted", Hook::Exhausted),
    ("OnUserDefined", Hook::UserDefined),
];
const STORE_SCRIPTS: ScriptFields = &[("OnOpenStore", Hook::Open)];

/// How the structs of a type of objects look in a save.
struct Form {
    /// The list of the area's file, and the number that its structs have.
    list: &'static str,
    id: u32,
    layout: Layout,
    /// The type of the templates.
    template: ResType,
    scripts: ScriptFields,
    /// The fields with its position.
    place: [&'static str; 3],
}

const POSITION: [&str; 3] = ["XPosition", "YPosition", "ZPosition"];
const ORIENTATION: [&str; 3] = ["XOrientation", "YOrientation", "ZOrientation"];

/// What the types of objects look like. The module and the area have files of their own.
fn form(kind: ObjectType) -> Option<Form> {
    let form = |list, id, layout, template, scripts| Form { list, id, layout, template, scripts, place: POSITION };
    Some(match kind {
        ObjectType::Module | ObjectType::Area => return None,
        ObjectType::Creature => form("Creature List", 4, layout::CREATURE, ResType::UTC, CREATURE_SCRIPTS),
        ObjectType::Item => form("List", 0, layout::ITEM, ResType::UTI, &[]),
        ObjectType::Trigger => form("TriggerList", 1, layout::TRIGGER, ResType::UTT, TRIGGER_SCRIPTS),
        ObjectType::Door => {
            Form { place: ["X", "Y", "Z"], ..form("Door List", 8, layout::DOOR, ResType::UTD, DOOR_SCRIPTS) }
        }
        ObjectType::AreaOfEffect => Form {
            place: ["PositionX", "PositionY", "PositionZ"],
            ..form("AreaEffectList", 13, layout::AREA_OF_EFFECT, ResType::RES, &[])
        },
        ObjectType::Waypoint => form("WaypointList", 5, layout::WAYPOINT, ResType::UTW, &[]),
        ObjectType::Placeable => Form {
            place: ["X", "Y", "Z"],
            ..form("Placeable List", 9, layout::PLACEABLE, ResType::UTP, PLACEABLE_SCRIPTS)
        },
        ObjectType::Store => form("StoreList", 11, layout::STORE, ResType::UTM, STORE_SCRIPTS),
        ObjectType::Encounter => form("Encounter List", 7, layout::ENCOUNTER, ResType::UTE, ENCOUNTER_SCRIPTS),
        ObjectType::Sound => form("SoundList", 6, layout::SOUND, ResType::UTS, &[]),
    })
}

/// The lists of an area's file.
pub(super) const LISTS: [&str; 10] = [
    "Creature List",
    "List",
    "Door List",
    "TriggerList",
    "Encounter List",
    "WaypointList",
    "SoundList",
    "Placeable List",
    "StoreList",
    "AreaEffectList",
];

/// Finds a file of the module that is written, as the game has it.
pub(super) type Find<'a> = &'a dyn Fn(ResId) -> Option<Struct>;

/// Writes objects in the form of the original's saves.
///
/// What the world doesn't know about an object comes from the files that it is from: the save, or its template and what
/// the area said about it.
pub(super) struct Scribe<'a> {
    world: &'a World,
    content: &'a Content,
    numbers: &'a Numbers,
    find: Find<'a>,
    /// The structs of a saved module by the numbers of their objects.
    saved: BTreeMap<u32, &'a Struct>,
    /// The structs in the area file of a module that was new, by the lists.
    placed: Vec<(&'static str, &'a Struct)>,
    templates: BTreeMap<ResId, Option<Struct>>,
}

impl<'a> Scribe<'a> {
    /// `module` and `area` are the files from which the module was opened.
    pub(super) fn new(
        world: &'a World,
        content: &'a Content,
        numbers: &'a Numbers,
        find: Find<'a>,
        [module, area]: [&'a Struct; 2],
    ) -> Self {
        let (saved, placed, templates) = (BTreeMap::new(), Vec::new(), BTreeMap::new());
        let mut scribe = Self { world, content, numbers, find, saved, placed, templates };
        let is_saved = is_saved(module);
        for list in LISTS {
            for object in area.list(list) {
                if is_saved {
                    scribe.remember(object);
                } else {
                    scribe.placed.push((list, object));
                }
            }
        }
        scribe
    }

    /// Notes the struct of an object, and those of the items in it.
    fn remember(&mut self, object: &'a Struct) {
        if let Some(number) = object.u32("ObjectId") {
            self.saved.entry(number).or_insert(object);
        }
        for list in ["Equip_ItemList", "ItemList"] {
            object.list(list).iter().for_each(|item| self.remember(item));
        }
    }

    fn game(&self) -> Game {
        self.content.game()
    }

    fn number(&self, id: ObjectId) -> u32 {
        self.numbers.in_file(id).raw()
    }

    /// All objects of the area by the lists to which they belong. Who is in the party has another place in a save.
    pub(super) fn area(&mut self) -> BTreeMap<&'static str, Vec<Struct>> {
        let mut lists: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for id in self.world.objects.placed() {
            let Some(object) = self.world.objects.get(*id).filter(|_| !self.world.party.contains(*id)) else {
                continue;
            };
            let Some(form) = form(object.object_type()) else { continue };
            let origin = self.origin(object, &form);
            let structure = self.write(object, &form, &[layout::NUMBER, form.layout, layout::STATE], origin.base());
            lists.entry(form.list).or_default().push(structure.finish(form.id));
        }
        lists
    }

    /// The player's character as the module keeps it (K1 0x004c7870).
    pub(super) fn player(&mut self, object: &Object, base: Base<'_>) -> Option<Struct> {
        let form = form(ObjectType::Creature)?;
        let mut draft = self.write(object, &form, &[layout::PLAYER, layout::CREATURE, layout::STATE], base);
        draft.words("Mod_FirstName", object.name.clone());
        draft.words("Mod_LastName", object.creature()?.last_name.clone());
        draft.int("IsPC", 1);
        Some(draft.finish(48_813))
    }

    /// A creature in a file of its own (K1 0x00563e80).
    pub(super) fn creature_file(&mut self, id: ObjectId, base: Base<'_>) -> Option<Struct> {
        let form = form(ObjectType::Creature)?;
        let object = self.world.objects.get(id)?;
        Some(self.write(object, &form, &[layout::CREATURE, layout::STATE], base).finish(super::modules::ROOT))
    }

    /// What the files say about an object.
    fn origin(&mut self, object: &Object, form: &Form) -> Origin<'a> {
        if let Some(saved) = self.saved.get(&self.number(object.id())) {
            return Origin::Saved(saved);
        }
        let name = ResId::new(object.template, form.template);
        let find = self.find;
        let template = if object.template.is_empty() {
            None
        } else {
            self.templates.entry(name).or_insert_with(|| find(name)).clone()
        };
        // Only creatures and items move, and the area says nothing about them but their place.
        let position = |from: &Struct| Vec3::from(form.place.map(|label| from.f32(label).unwrap_or_default()));
        let own = self.placed.iter().find(|(list, own)| *list == form.list && position(own) == object.position());
        match (template, own) {
            (Some(mut template), Some((_, own))) => {
                for field in &own.fields {
                    template.set(&field.label.to_string(), field.value.clone());
                }
                Origin::Template(template)
            }
            (None, Some((_, own))) => Origin::Template((*own).clone()),
            (Some(template), None) => Origin::Template(template),
            (None, None) => Origin::Nothing,
        }
    }

    fn write<'b>(&mut self, object: &Object, form: &Form, layouts: &[Layout], base: Base<'b>) -> Draft<'b> {
        let mut draft = Draft::new(self.game(), layouts, base);
        draft.int("ObjectId", self.number(object.id()));
        draft.text("Tag", object.tag().as_bytes());
        for (label, hook) in form.scripts {
            draft.name(label, object.hooks.get(*hook).unwrap_or_default());
        }
        draft.floats(form.place, object.position());
        match object.object_type() {
            ObjectType::Creature => self.creature(&mut draft, object),
            ObjectType::Item => self.item(&mut draft, object),
            ObjectType::Door => door(&mut draft, object),
            ObjectType::Placeable => self.placeable(&mut draft, object),
            ObjectType::Trigger => self.trigger(&mut draft, object),
            ObjectType::Encounter => self.encounter(&mut draft, object),
            ObjectType::Waypoint => {
                direction(&mut draft, object.orientation);
                draft.words("LocalizedName", object.name.clone());
                let note = object.waypoint().and_then(|waypoint| waypoint.note.as_ref());
                draft.int("HasMapNote", note.is_some());
                if let Some(note) = note {
                    draft.int("MapNoteEnabled", note.is_shown);
                    draft.words("MapNote", note.text.clone());
                }
            }
            ObjectType::Store => self.store(&mut draft, object),
            ObjectType::Module | ObjectType::Area | ObjectType::AreaOfEffect | ObjectType::Sound => {}
        }
        // Without those that belong to items: the original makes them anew (K1 0x004d1be0).
        let effects = object.effects.iter().map(|effect| Struct { id: 2, ..state::write_effect(effect, self.numbers) });
        if effects.len() > 0 || draft.get("EffectList").is_some() {
            draft.list("EffectList", effects.collect());
        }
        draft.structure("SWVarTable", state::write_variables(&object.locals, self.game()));
        draft.list("ActionList", action::write(&object.tasks, self.numbers, self.world.area.object));
        draft.int("Commandable", object.commandable);
        draft
    }

    /// An item that somebody has. `first` is what stands before it in the list where it goes.
    fn possession(&mut self, id: ObjectId, structure: u32, first: Layout) -> Option<Struct> {
        let object = self.world.objects.get(id)?;
        let form = form(ObjectType::Item)?;
        let origin = self.origin(object, &form);
        let mut draft = self.write(object, &form, &[first, layout::ITEM], origin.base());
        draft.int("Infinite", object.item()?.endless);
        Some(draft.finish(structure))
    }

    fn possessions(&mut self, items: &[ObjectId], first: Layout, structure: impl Fn(u32) -> u32) -> Vec<Struct> {
        (0..).zip(items).filter_map(|(place, id)| self.possession(*id, structure(place), first)).collect()
    }

    fn creature(&mut self, draft: &mut Draft<'_>, object: &Object) {
        let Some(creature) = object.creature() else { return };
        if self.content.rules().is_some() {
            self.sheet(draft, object, creature);
        } else {
            draft.int("HitPoints", object.max_hit_points);
            draft.int("CurrentHitPoints", object.hit_points);
        }
        draft.words("FirstName", object.name.clone());
        draft.words("LastName", creature.last_name.clone());
        draft.int("IsPC", 0);
        draft.int("Gender", creature.gender);
        draft.int("Appearance_Type", creature.appearance);
        draft.int("CreatureSize", self.content.bodies().body(creature.appearance).size);
        draft.int("DuplicatingHead", creature.face.head.unwrap_or(255));
        draft.int("UseBackupHead", creature.face.is_second);
        draft.int("SoundSetFile", creature.sound_set.unwrap_or(0xffff));
        draft.int("PM_IsDisguised", creature.own_appearance.is_some());
        if let Some(own) = creature.own_appearance {
            draft.int("PM_Appearance", own);
        }
        draft.float("ChallengeRating", creature.challenge_rating);
        draft.int("MultiplierSet", creature.balance.set);
        draft.int("PCLevelAtSpawn", creature.balance.player_level);
        draft.int("Confused", object.effects.has(effect::Kind::FactionChange));
        draft.int("FactionID", object.faction);
        draft.int("Plot", object.plot);
        draft.int("Min1HP", object.immortal);
        draft.int("IsDestroyable", object.remains.destroyable);
        draft.int("IsRaiseable", object.remains.raiseable);
        draft.int("DeadSelectable", object.remains.selectable);
        draft.int("AIState", creature.membership.style);
        draft.int("JoiningXP", creature.membership.brought_experience);
        draft.int("PlayerCreated", creature.membership.made_by_player);
        let own_alignment = creature.membership.own_alignment;
        let is_drawn = own_alignment != creature.sheet.alignment;
        if is_drawn || matches!(draft.get("BaseCNPCAlignment"), Some(Value::I8(known)) if *known != -1) {
            draft.int("BaseCNPCAlignment", own_alignment.value());
        }
        draft.int("AreaId", self.number(self.world.area.object));
        draft.int("CreatnScrptFird", creature.routine.spawned);
        draft.int("AmbientAnimState", creature.manner.ambient as u8);
        draft.int("Animation", object.animation.wanted().0);
        draft.int("StealthMode", creature.manner.sneaks);
        draft.int("Listening", object.ears.open);
        let patterns = object.ears.patterns.iter().map(|(number, pattern)| {
            let mut expression = Struct::new(5);
            expression.set("ExpressionId", Value::I32(*number));
            expression.set("ExpressionString", Value::String(pattern.as_bytes().to_vec()));
            expression
        });
        draft.list("ExpressionList", patterns.collect());
        let noticed = creature.routine.senses.noticed().iter().map(|noticed| {
            let mut entry = Struct::new(0);
            entry.set("ObjectId", Value::U32(self.number(noticed.creature)));
            entry.set("PerceptionData", Value::U8(u8::from(noticed.seen) | u8::from(noticed.heard) << 1));
            entry
        });
        draft.list("PerceptionList", noticed.collect());
        draft.floats(ORIENTATION, object.orientation);
        draft.int("BodyBag", creature.goods.body_bag);
        draft.int("Gold", creature.goods.purse.credits);
        draft.int("ItemComponent", creature.goods.purse.components);
        draft.int("Chemicals", creature.goods.purse.chemicals);
        let worn: Vec<_> = creature.goods.worn.iter().collect();
        let worn = worn.into_iter().filter_map(|(slot, id)| self.possession(id, slot.mask(), layout::NUMBER));
        draft.list("Equip_ItemList", worn.collect());
        draft.list("ItemList", self.possessions(creature.goods.carried.items(), layout::NUMBER, |_| 0));
    }

    /// What a creature is by itself (K1 0x005b1b90).
    fn sheet(&self, draft: &mut Draft<'_>, object: &Object, creature: &Creature) {
        let sheet = &creature.sheet;
        draft.int("Race", sheet.race.0);
        draft.int("SubraceIndex", sheet.subrace);
        let abilities = ["Str", "Dex", "Con", "Int", "Wis", "Cha"];
        for (label, ability) in abilities.into_iter().zip(Ability::ALL) {
            draft.int(label, sheet.abilities[ability]);
        }
        draft.int("NaturalAC", sheet.natural_defence);
        draft.int("fortbonus", sheet.save_bonuses.fortitude);
        draft.int("refbonus", sheet.save_bonuses.reflex);
        draft.int("willbonus", sheet.save_bonuses.will);
        draft.int("GoodEvil", sheet.alignment.value());
        draft.int("Experience", sheet.experience);
        draft.int("SkillPoints", sheet.skill_points);
        draft.list("SkillList", list_of(0, "Rank", Skill::ALL, |skill| Value::U8(sheet.skills.get(skill) as u8)));
        draft.list("FeatList", list_of(1, "Feat", &sheet.feats, |feat| Value::U16(feat.0)));
        self.classes(draft, creature);
        let (hits, force) = match &sheet.growth {
            // For the main character any number will do, as long as the points now are counted from the same.
            Growth::Levels(levels) => {
                let known = |label: &str| match draft.get(label) {
                    Some(Value::I16(points)) => Some(i32::from(*points)),
                    _ => None,
                };
                let hits = || levels.iter().map(|level| i32::from(level.hit_die)).sum();
                let force = || levels.iter().map(|level| i32::from(level.force_die)).sum();
                (known("HitPoints").unwrap_or_else(hits), known("ForcePoints").unwrap_or_else(force))
            }
            Growth::Total { hit_points, force_points } => (*hit_points, *force_points),
        };
        let numbers = by_rules(self.world, self.content, object.id(), |it| {
            let saves = [Save::Fortitude, Save::Reflex, Save::Will].map(|save| it.save(save, None, None));
            (it.max_force_points(), saves, it.defence().total())
        });
        let most_force = numbers.map_or(force, |(most_force, ..)| most_force);
        draft.int("HitPoints", hits);
        draft.int("CurrentHitPoints", hits + object.hit_points - object.max_hit_points);
        draft.int("MaxHitPoints", object.max_hit_points);
        draft.int("PregameCurrent", object.hit_points);
        draft.int("ForcePoints", force);
        draft.int("CurrentForce", force + creature.force_points - most_force);
        draft.int("MaxForcePoints", most_force);
        if let Some((_, saves, defence)) = numbers {
            for (label, bonus) in ["FortSaveThrow", "RefSaveThrow", "WillSaveThrow"].into_iter().zip(saves) {
                draft.int(label, bonus);
            }
            draft.int("ArmorClass", defence);
        }
    }

    fn classes(&self, draft: &mut Draft<'_>, creature: &Creature) {
        let classes = creature.sheet.classes.iter().map(|entry| {
            let mut class = Struct::new(2);
            class.set("Class", Value::I32(entry.class.0.into()));
            class.set("ClassLevel", Value::I16(entry.level.into()));
            if self.content.rules().and_then(|rules| rules.class(entry.class)).is_some_and(|class| class.uses_force) {
                class.set("SpellsPerDayList", Value::List(list_of(17_767, "NumSpellsLeft", [0], Value::U8)));
            }
            if !entry.powers.is_empty() {
                class.set("KnownList0", Value::List(list_of(3, "Spell", &entry.powers, |power| Value::U16(power.0))));
            }
            class
        });
        draft.list("ClassList", classes.collect());
    }

    /// K1 0x0055ccd0, K2 0x00602dd0.
    fn item(&self, draft: &mut Draft<'_>, object: &Object) {
        let Some(item) = object.item() else { return };
        draft.int("BaseItem", item.base.0);
        draft.int("Identified", item.identified);
        draft.words("Description", item.words.unidentified.clone());
        draft.words("DescIdentified", item.words.identified.clone());
        draft.words("LocalizedName", object.name.clone());
        draft.int("StackSize", item.count);
        draft.int("Stolen", item.stolen);
        draft.int("Upgrades", item.upgrades);
        draft.int("UpgradeLevel", item.upgrade_level);
        for (place, part) in item.parts.iter().enumerate() {
            draft.int(&format!("UpgradeSlot{place}"), part.unwrap_or(-1));
        }
        draft.int("Dropable", item.droppable);
        draft.int("Pickpocketable", item.stealable);
        draft.int("ModelVariation", item.model);
        let base = self.content.rules().and_then(|rules| rules.base_item(item.base));
        if let Some(base) = base.filter(|base| base.is_body) {
            draft.int("BodyVariation", base.body);
            draft.int("TextureVar", item.texture);
        }
        draft.int("Charges", item.charges);
        draft.int("MaxCharges", item.max_charges);
        draft.int("Cost", crate::item::cost(self.world, object));
        draft.int("AddCost", item.cost);
        draft.int("Plot", object.plot);
        draft.list("PropertiesList", self.properties(item));
        draft.int("NonEquippable", item.forbidden);
        draft.int("NewItem", item.is_new);
    }

    /// K1 0x00555790, K2 0x00603390.
    fn properties(&self, item: &Item) -> Vec<Struct> {
        let property = |(place, property): (u32, &crate::item::Property)| {
            let mut draft = Draft::new(self.game(), &[layout::PROPERTY], Base::Nothing);
            draft.int("PropertyName", property.what.name);
            draft.int("Subtype", property.what.subtype);
            draft.int("CostTable", property.what.cost_table);
            draft.int("CostValue", property.what.cost_value);
            draft.int("Param1", property.parameter_table);
            draft.int("Param1Value", property.what.param1_value);
            draft.int("UsesPerDay", property.left_today.unwrap_or(u8::MAX));
            draft.int("Useable", property.ready);
            draft.int("UpgradeType", property.upgrade.unwrap_or(u8::MAX));
            draft.int("PropUpgrade", property.part.unwrap_or(255));
            draft.finish(place)
        };
        (0..).zip(&item.properties).map(property).collect()
    }

    fn placeable(&mut self, draft: &mut Draft<'_>, object: &Object) {
        let Some(placeable) = object.placeable() else { return };
        bearing(draft, object);
        common(draft, object);
        lock(draft, &placeable.lock);
        draft.int("Appearance", placeable.appearance);
        draft.int("Useable", placeable.usable);
        draft.int("LightState", placeable.lit);
        draft.int("Animation", animation::shown(object).map_or(10_000, |shown| shown.0));
        let contents = &placeable.contents;
        draft.int("Open", contents.is_open);
        draft.int("HasInventory", contents.is_container);
        draft.int("DieWhenEmpty", contents.vanishes);
        draft.int("IsCorpse", contents.is_corpse);
        draft.list("ItemList", self.possessions(contents.items.items(), layout::NUMBER, |_| 0));
    }

    fn store(&mut self, draft: &mut Draft<'_>, object: &Object) {
        let Some(store) = object.store() else { return };
        direction(draft, object.orientation);
        draft.words("LocName", object.name.clone());
        draft.int("MarkDown", store.mark_down);
        draft.int("MarkUp", store.mark_up);
        draft.int("BuySellFlag", u8::from(store.sells) | u8::from(store.buys) << 1);
        draft.list("ItemList", self.possessions(store.goods.items(), layout::FOR_SALE, |place| place));
    }

    fn trigger(&self, draft: &mut Draft<'_>, object: &Object) {
        draft.int("Faction", object.faction);
        draft.words("LocalizedName", object.name.clone());
        self.outline(draft, object, ["PointX", "PointY", "PointZ"], |_| 3);
        let Some(trap) = object.trap() else { return };
        // The original reads how hard a mine is from its table again.
        draft.int("Type", 2);
        draft.int("TrapType", trap.kind.unwrap_or(u8::MAX));
        draft.int("TrapOneShot", trap.is_one_shot);
        draft.int("TrapDisarmable", trap.is_disarmable);
        draft.int("TrapDetectable", trap.is_detectable);
        draft.int("CreatorId", self.number(trap.creator));
        draft.int("SetByPlayerParty", trap.is_of_party);
        draft.int("OwnerDemolitionsSkill", trap.creator_skill);
        draft.text("KeyName", trap.key.as_bytes());
        draft.int("AutoRemoveKey", trap.uses_up_key);
    }

    fn encounter(&self, draft: &mut Draft<'_>, object: &Object) {
        let Some(encounter) = object.encounter() else { return };
        draft.int("Faction", object.faction);
        draft.words("LocalizedName", object.name.clone());
        draft.int("Active", encounter.active);
        draft.int("Started", encounter.started);
        draft.int("PlayerOnly", encounter.party_only);
        draft.int("Difficulty", encounter.difficulty);
        draft.int("Respawns", encounter.most_resets);
        draft.int("RecCreatures", encounter.least);
        draft.int("MaxCreatures", encounter.most);
        draft.int("NumberSpawned", encounter.alive);
        draft.int("CurrentSpawns", encounter.resets);
        let [day, time] = encounter.ended.map_or([0, 0], |ended: Time| self.world.clock.day_and_time(ended));
        draft.int("LastSpawnDay", day);
        draft.int("LastSpawnTime", time);
        draft.int("LastEntered", self.number(object.last.entering));
        draft.int("LastLeft", self.number(object.last.exiting));
        self.outline(draft, object, ["X", "Y", "Z"], |place| place);
        let waiting = (0..).zip(&encounter.waiting).map(|(place, template)| {
            let rating = encounter.guests.iter().find(|guest| guest.template == *template);
            let mut entry = Struct::new(place);
            entry.set("SpawnResRef", Value::ResRef(template.as_str().into()));
            entry.set("SpawnCR", Value::F32(rating.map_or(0.0, |guest| guest.candidate.rating)));
            entry
        });
        draft.list("SpawnList", waiting.collect());
    }

    /// Fills in the corners of the ground of an object, which are relative to its place. As long as they are the same, those
    /// of the file stay as they are.
    fn outline(&self, draft: &mut Draft<'_>, object: &Object, labels: [&str; 3], id: impl Fn(u32) -> u32) {
        let Some(region) = self.world.area.region(object.id()) else { return };
        let known: Vec<Vec3> = match draft.get("Geometry") {
            Some(Value::List(corners)) => {
                let corner = |corner: &Struct| Vec3::from(labels.map(|label| corner.f32(label).unwrap_or_default()));
                corners.iter().map(|entry| object.position() + corner(entry)).collect()
            }
            _ => Vec::new(),
        };
        if known != region.outline {
            let corner = |(place, corner): (u32, &Vec3)| {
                let mut entry = Struct::new(id(place));
                let relative = (*corner - object.position()).to_array();
                labels.into_iter().zip(relative).for_each(|(label, part)| entry.set(label, Value::F32(part)));
                entry
            };
            draft.list("Geometry", (0..).zip(&region.outline).map(corner).collect());
        }
    }
}

/// The items that the party has together. They have no numbers (K1 0x00565290).
pub(super) fn supplies(world: &World, content: &Content) -> Vec<Struct> {
    let (numbers, nothing) = (Numbers::new(ObjectId::SELF, 0, None), Struct::default());
    let mut scribe = Scribe::new(world, content, &numbers, &|_| None, [&nothing, &nothing]);
    scribe.possessions(world.supplies.items.items(), &[], |_| 0)
}

/// Whether a module file is from a saved game.
pub(super) fn is_saved(module: &Struct) -> bool {
    module.u8("Mod_IsSaveGame").unwrap_or_default() != 0
}

/// What the files say about an object.
enum Origin<'a> {
    Nothing,
    Template(Struct),
    Saved(&'a Struct),
}

impl Origin<'_> {
    fn base(&self) -> Base<'_> {
        match self {
            Self::Nothing => Base::Nothing,
            Self::Template(template) => Base::Template(template),
            Self::Saved(saved) => Base::Saved(saved),
        }
    }
}

/// Fills in the angle of a door or placeable. An angle that still gives the same direction stays as the file has it.
fn bearing(draft: &mut Draft<'_>, object: &Object) {
    let known = match draft.get("Bearing") {
        Some(Value::F32(angle)) => Some(*angle),
        _ => None,
    };
    if known.is_none_or(|angle| template::bearing(angle) != object.orientation) {
        let angle = real::atan2(object.orientation.y.into(), object.orientation.x.into());
        draft.float("Bearing", (angle - std::f64::consts::FRAC_PI_2) as f32);
    }
}

/// Fills in the direction of an object that gets a length of 1 when it is read.
fn direction(draft: &mut Draft<'_>, direction: Vec3) {
    let known = ORIENTATION.map(|label| match draft.get(label) {
        Some(Value::F32(part)) => *part,
        _ => 0.0,
    });
    if Vec3::from(known).try_normalize() != Some(direction) {
        draft.floats(ORIENTATION, direction);
    }
}

/// What doors and placeables have in common.
fn common(draft: &mut Draft<'_>, object: &Object) {
    draft.words("LocName", object.name.clone());
    draft.int("Faction", object.faction);
    draft.int("Min1HP", object.immortal);
    draft.int("HP", object.max_hit_points);
    draft.int("CurrentHP", object.hit_points);
    // A file can say that a thing is scenery, which nothing can hurt either.
    if !matches!(draft.get("Static"), Some(Value::U8(flag)) if *flag != 0) {
        draft.int("Plot", object.plot);
    }
}

fn lock(draft: &mut Draft<'_>, lock: &Lock) {
    draft.int("Locked", lock.locked);
    draft.int("Lockable", lock.lockable);
    draft.int("KeyRequired", lock.key_required);
    draft.text("KeyName", lock.key.as_bytes());
    draft.int("AutoRemoveKey", lock.uses_up_key);
    draft.int("NotBlastable", lock.is_blast_proof);
    draft.int("OpenLockDC", lock.open_dc);
    draft.int("CloseLockDC", lock.close_dc);
    draft.int("OpenLockDiff", lock.step);
    draft.int("OpenLockDiffMod", lock.step_modifier);
}

fn door(draft: &mut Draft<'_>, object: &Object) {
    let Some(door) = object.door() else { return };
    bearing(draft, object);
    common(draft, object);
    lock(draft, &door.lock);
    draft.int("GenericType", door.appearance);
    draft.int("OpenState", door.goal() as u8);
}
