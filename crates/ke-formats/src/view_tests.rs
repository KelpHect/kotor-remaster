//! What the views make of files: of small made-up ones, and of every file of both games and of saved games.

use std::collections::BTreeMap;
use std::{env, fs};

use ke_math::{Vec2, Vec3};

use crate::area::{Are, Git};
use crate::damage::damage;
use crate::dlg::Dlg;
use crate::gff::{Gff, Struct, Value, asked};
use crate::gui::Gui;
use crate::ifo::Ifo;
use crate::objects::{NO_OBJECT, Source, Utc, Utd, Ute, Uti, Utm, Utp, Uts, Utt, Utw};
use crate::save::{GlobalVars, Inventory, PartyTable, SaveInfo, SavedCompanion};
use crate::state::{Cell, EventData, ObjectState, Parameter, events};
use crate::variables::{Variable, Variables};
use crate::{Archive, CodePage, Fac, Install, Jrl, Pth, ResRef, ResType};

const PAGE: CodePage = CodePage::Western;

fn made_up<const N: usize>(id: u32, fields: [(&str, Value); N]) -> Struct {
    let mut made_up = Struct::new(id);
    fields.into_iter().for_each(|(label, value)| made_up.set(label, value));
    made_up
}

fn text(text: &str) -> Value {
    Value::String(text.into())
}

fn name(name: &str) -> Value {
    Value::ResRef(name.into())
}

/// A list whose structs have one field each.
fn column<const N: usize>(label: &str, values: [Value; N]) -> Value {
    Value::List(values.map(|value| made_up(0, [(label, value)])).into())
}

fn resref(name: &str) -> ResRef {
    ResRef::new(name).expect("a short name")
}

#[test]
fn a_field_of_another_type_counts_as_missing() {
    let fields =
        [("Race", Value::I32(3)), ("Tag", name("guard")), ("IsPC", Value::U8(0)), ("HitPoints", Value::I16(12))];
    let creature = Utc::read(&made_up(0, fields), PAGE);
    assert_eq!((creature.race, creature.tag.as_str()), (6, ""), "the defaults of the original");
    assert_eq!((creature.is_player, creature.hit_points, creature.current_hit_points), (false, 12, 12));
}

#[test]
fn a_creature_has_two_classes_at_most() {
    let class = |class, level| made_up(2, [("Class", Value::I32(class)), ("ClassLevel", Value::I16(level))]);
    let creature = made_up(0, [("ClassList", Value::List(vec![class(3, 7), class(-1, 1), class(4, 2)]))]);
    let classes: Vec<_> = Utc::read(&creature, PAGE).classes.iter().map(|class| (class.class, class.level)).collect();
    assert_eq!(classes, [(3, 7)], "the second has no number, and the third is one too many");
}

#[test]
fn an_item_is_named_or_there_as_a_whole() {
    let named = made_up(16, [("EquippedRes", name("sword"))]);
    let whole = made_up(2, [("Tag", text("robe")), ("ObjectId", Value::U32(77)), ("Dropable", Value::U8(1))]);
    let items = Utc::read(&made_up(0, [("Equip_ItemList", Value::List(vec![named, whole]))]), PAGE).equipment;
    assert_eq!((items[0].slot, &items[0].item), (16, &Source::Template(resref("sword"))));
    assert_eq!((items[1].slot, items[1].object, items[1].droppable), (2, 77, true));
    assert!(matches!(&items[1].item, Source::Here(robe) if robe.tag == "robe" && robe.stack_size == 1));
}

#[test]
fn an_area_says_whether_it_names_templates() {
    let fields = [("TemplateResRef", name("guard")), ("Tag", text("gate")), ("YPosition", Value::F32(2.0))];
    let creatures = Value::List(vec![made_up(4, fields.clone()), made_up(5, fields)]);
    let mut area = made_up(u32::MAX, [("Creature List", creatures), ("UseTemplates", Value::U8(1))]);
    let read = |area: &Struct| {
        <[_; 1]>::try_from(Git::read(area, PAGE).creatures).expect("a struct with another number is no creature")
    };

    let [creature] = read(&area);
    assert_eq!(creature.source, Source::Template(resref("guard")));
    assert_eq!((creature.object, creature.place.position), (NO_OBJECT, Vec3::new(0.0, 2.0, 0.0)));
    area.set("UseTemplates", Value::U8(0));
    let [creature] = read(&area);
    assert!(matches!(creature.source, Source::Here(guard) if guard.tag == "gate"));
}

#[test]
fn a_colour_counts_only_where_a_door_uses_it() {
    let door = |used| made_up(8, [("UseTweakColor", Value::U8(used)), ("TweakColor", Value::U32(0x0080_40ff))]);
    let doors = Git::read(&made_up(0, [("Door List", Value::List(vec![door(0), door(1)]))]), PAGE).doors;
    assert_eq!([doors[0].place.tweak_color, doors[1].place.tweak_color], [None, Some(0x0080_40ff)]);
}

#[test]
fn points_on_a_map_are_shares_or_pixels() {
    let map = |x, y| Value::Struct(made_up(0, [("MapPt1X", x), ("MapPt1Y", y)]));
    for map in [map(Value::F32(0.5), Value::F32(0.25)), map(Value::I32(220), Value::I32(64))] {
        let area = Are::read(&made_up(0, [("Map", map)]), PAGE);
        assert_eq!(area.map.map(|map| map.map_points), Some([Vec2::new(0.5, 0.25), Vec2::ZERO]));
    }
}

#[test]
fn a_module_without_a_direction_looks_along_x() {
    assert_eq!(Ifo::read(&Struct::default(), PAGE).entry_direction, Vec2::X);
    let module = made_up(0, [("Mod_Entry_Dir_Y", Value::F32(-1.0))]);
    assert_eq!(Ifo::read(&module, PAGE).entry_direction, Vec2::NEG_Y);
}

#[test]
fn a_conversation_links_only_lines_that_exist() {
    let link = |line| made_up(0, [("Index", Value::U32(line)), ("Active", name("is_day")), ("Not", Value::U8(1))]);
    let reply =
        made_up(0, [("Script", name("open")), ("ActionParam3", Value::I32(5)), ("Delay", Value::U32(u32::MAX))]);
    let entry = made_up(0, [("RepliesList", Value::List(vec![link(1), link(0)])), ("FadeType", Value::U8(4))]);
    let file = [("EntryList", Value::List(vec![entry])), ("ReplyList", Value::List(vec![reply]))];
    let mut conversation = made_up(0, file);
    conversation.set("StartingList", Value::List(vec![link(0), link(7)]));

    let conversation = Dlg::read(&conversation, PAGE);
    assert_eq!(conversation.starts.iter().map(|link| link.node).collect::<Vec<_>>(), [0]);
    let (entry, reply) = (&conversation.entries[0], &conversation.replies[0]);
    let [link] = entry.links.as_slice() else { panic!("one link, not {:?}", entry.links) };
    assert_eq!((link.node, link.condition.action.script, link.condition.is_inverted), (0, resref("is_day"), true));
    assert_eq!((entry.delay, entry.fade.map(|fade| fade.kind)), (Some(0), Some(4)));
    assert_eq!((reply.delay, reply.script.parameters), (None, [0, 0, 5, 0, 0]));
}

#[test]
fn a_variable_has_a_value_of_its_type() {
    let variable = |kind, value| made_up(0, [("Name", text("count")), ("Type", Value::U32(kind)), ("Value", value)]);
    let list = [
        variable(1, Value::I32(-3)),
        variable(2, Value::I32(1)),
        variable(3, text("east")),
        variable(9, Value::I32(1)),
        variable(4, Value::U32(9)),
    ];
    let table = made_up(0, [("BitArray", column("Variable", [Value::U32(5)]))]);
    let object = made_up(0, [("VarTable", Value::List(list.into())), ("SWVarTable", Value::Struct(table))]);
    let variables = <Variables as crate::view::View>::view(&object, PAGE);
    let expected = [Variable::Int(-3), Variable::String("east".into()), Variable::Object(9)];
    assert_eq!(variables.named, expected.map(|value| ("count".to_owned(), value)));
    assert_eq!((variables.flags, variables.numbers), (vec![5], vec![]));
}

#[test]
fn an_action_brings_its_script_and_the_values_on_the_stack() {
    let effect = made_up(0, [("Type", Value::U16(38)), ("IntList", column("Value", [Value::I32(4), Value::I32(6)]))]);
    let cells = [
        made_up(0, [("Type", Value::I8(6)), ("Value", Value::U32(NO_OBJECT))]),
        made_up(0, [("Type", Value::I8(16)), ("GameDefinedStrct", Value::Struct(effect))]),
        made_up(0, [("Type", Value::I8(3)), ("Value", Value::I32(1))]),
    ];
    let stack = made_up(0, [("StackPointer", Value::I32(2)), ("Stack", Value::List(cells.into()))]);
    let code = [("Code", Value::Binary(vec![1, 2, 3])), ("CodeSize", Value::I32(2)), ("Stack", Value::Struct(stack))];
    let parameters = [
        made_up(1, [("Type", Value::U32(5)), ("Value", Value::Struct(made_up(0, code)))]),
        made_up(1, [("Type", Value::U32(2)), ("Value", Value::F32(1.5))]),
        made_up(1, [("Type", Value::U32(1)), ("Value", Value::I32(1))]),
    ];
    let action =
        [("ActionId", Value::U32(37)), ("NumParams", Value::U16(2)), ("Paramaters", Value::List(parameters.into()))];
    let object = made_up(0, [("ActionList", Value::List(vec![made_up(0, action)]))]);

    let state = ObjectState::read(&object, PAGE);
    assert!(state.commandable);
    let [Parameter::Script(script), Parameter::Float(1.5)] = state.actions[0].parameters.as_slice() else {
        panic!("a script and a number, not {:?}", state.actions)
    };
    assert_eq!(script.code, [1, 2]);
    let [Cell::Object(NO_OBJECT), Cell::Effect(effect)] = script.stack.cells.as_slice() else {
        panic!("an object and an effect, not {:?}", script.stack)
    };
    assert_eq!((effect.kind, effect.ints.as_slice()), (38, [4, 6].as_slice()));
}

#[test]
fn an_event_has_the_data_of_its_kind() {
    let data = |value| Value::Struct(made_up(0, [("Value", value)]));
    let event = |kind, data| made_up(0, [("Day", Value::U32(3)), ("EventId", Value::U32(kind)), ("EventData", data)]);
    let queue = [
        event(4, data(Value::U8(7))),
        event(18, data(Value::U8(7))),
        event(9, data(Value::I32(-2))),
        event(20, data(Value::U32(8))),
        event(2, data(Value::U32(8))),
    ];
    let events = events(&made_up(0, [("EventQueue", Value::List(queue.into()))]), PAGE);
    let data: Vec<_> = events.iter().map(|event| event.data.clone()).collect();
    assert_eq!(data, [EventData::Int(7), EventData::Int(-2), EventData::Object(8), EventData::Nothing]);
    assert!(events.iter().all(|event| event.due == [3, 0]));
}

#[test]
fn global_variables_lie_behind_each_other() {
    let names = |names: [&str; 9]| column("Name", names.map(text));
    let places: Vec<u8> = [1.0f32, 2.0, 3.0, 0.0, 1.0, 0.0].iter().flat_map(|number| number.to_le_bytes()).collect();
    let mut file = made_up(0, [("CatBoolean", names(["a", "b", "c", "d", "e", "f", "g", "h", "i"]))]);
    file.set("ValBoolean", Value::Binary(vec![0b1000_0001, 0b1000_0000]));
    file.set("CatNumber", column("Name", ["n", "m"].map(text)));
    file.set("ValNumber", Value::Binary(vec![200]));
    file.set("CatLocation", column("Name", ["here"].map(text)));
    file.set("ValLocation", Value::Binary(places));
    file.set("CatString", column("Name", ["s"].map(text)));
    file.set("ValString", column("String", ["west"].map(text)));

    let variables = GlobalVars::read(&file, PAGE);
    let set: Vec<_> = variables.booleans.iter().filter(|(_, value)| *value).map(|(name, _)| name.as_str()).collect();
    assert_eq!(set, ["a", "h", "i"], "the first variable is the highest bit");
    assert_eq!(variables.numbers, [("n".to_owned(), 200), ("m".to_owned(), 0)]);
    assert_eq!(variables.locations, [("here".to_owned(), [Vec3::new(1.0, 2.0, 3.0), Vec3::Y])]);
    assert_eq!(variables.strings, [("s".to_owned(), "west".to_owned())]);
}

#[test]
fn the_party_is_as_large_as_the_file_says() {
    let members = column("PT_MEMBER_ID", [2, 5, 0].map(Value::I32));
    let cards = column("PT_PAZAAKCOUNT", [Value::I32(2), Value::I32(0), Value::U8(0)]);
    let factor = made_up(0, [("PT_COST_MULT_VALUE", Value::F32(0.5))]);
    let last = made_up(0, [("PT_DISABLEMAP", Value::I32(1)), ("CREDITS", Value::I32(30))]);
    let mut file = made_up(0, [("PT_MEMBERS", members), ("PT_NUM_MEMBERS", Value::U8(2)), ("PT_PAZAAKCARDS", cards)]);
    file.set("PT_COST_MULT_LIST", Value::List(vec![factor, last]));
    file.set("PT_PLAYEDMINUTES", Value::U32(3));

    let party = PartyTable::read(&file, PAGE);
    assert_eq!(party.members.iter().map(|member| member.id).collect::<Vec<_>>(), [2, 5]);
    assert_eq!((party.pazaak_cards, party.cost_multipliers), (vec![2, 0], vec![0.5, 1.0]));
    assert_eq!((party.time_played, party.controlled), (180, -1));
    let settings = party.k2.settings;
    assert_eq!((settings.map_disabled, settings.regeneration_disabled, settings.summary.credits), (true, false, 30));
}

#[test]
fn an_opinion_is_a_share_of_a_hundred() {
    let opinion = |value| made_up(0, [("FactionRep", Value::U32(value))]);
    let file = made_up(0, [("RepList", Value::List([0, 50, 101, u32::MAX].map(opinion).into()))]);
    let opinions: Vec<_> = Fac::read(&file, PAGE).reputations.iter().map(|opinion| opinion.value).collect();
    assert_eq!(opinions, [0, 50, 100, 0], "the original takes the number for one with a sign");
}

/// Reads the view for this type of file. `false` when there is none.
fn read(kind: ResType, root: &Struct) -> bool {
    match kind {
        ResType::ARE => drop(Are::read(root, PAGE)),
        ResType::BIC | ResType::BTC | ResType::UTC => drop(Utc::read(root, PAGE)),
        ResType::DLG => drop(Dlg::read(root, PAGE)),
        ResType::FAC => drop(Fac::read(root, PAGE)),
        ResType::GIT => drop(Git::read(root, PAGE)),
        ResType::GUI => drop(Gui::read(root, PAGE)),
        ResType::IFO => drop(Ifo::read(root, PAGE)),
        ResType::JRL => drop(Jrl::read(root, PAGE)),
        ResType::PTH => drop(Pth::read(root)),
        ResType::BTI | ResType::UTI => drop(Uti::read(root, PAGE)),
        ResType::UTD => drop(Utd::read(root, PAGE)),
        ResType::UTE => drop(Ute::read(root, PAGE)),
        ResType::UTM => drop(Utm::read(root, PAGE)),
        ResType::UTP => drop(Utp::read(root, PAGE)),
        ResType::UTS => drop(Uts::read(root, PAGE)),
        ResType::UTT => drop(Utt::read(root, PAGE)),
        ResType::UTW => drop(Utw::read(root, PAGE)),
        _ => return false,
    }
    true
}

/// The same for the files of a saved game, which say themselves what they are.
fn read_saved(kind: [u8; 4], root: &Struct) -> bool {
    match &kind {
        b"NFO " => drop(SaveInfo::read(root, PAGE)),
        b"PT  " => drop(PartyTable::read(root, PAGE)),
        b"GVT " => drop(GlobalVars::read(root, PAGE)),
        b"INV " => drop(Inventory::read(root, PAGE)),
        b"UTC " => drop(SavedCompanion::read(root, PAGE)),
        _ => {
            return ResType::from_extension(String::from_utf8_lossy(&kind).trim()).is_some_and(|kind| read(kind, root));
        }
    }
    true
}

#[test]
fn survives_damage() {
    let item = made_up(1, [("InventoryRes", name("medpac")), ("ObjectId", Value::U32(5)), ("Infinite", Value::U8(1))]);
    let class = made_up(2, [("Class", Value::I32(1)), ("KnownList0", column("Spell", [Value::U16(3), Value::U16(4)]))]);
    let cell = made_up(0, [("Type", Value::I8(3)), ("Value", Value::I32(1))]);
    let stack = made_up(0, [("StackPointer", Value::I32(2)), ("Stack", Value::List(vec![cell; 2]))]);
    let script = [("Code", Value::Binary(vec![1, 2, 3])), ("CodeSize", Value::I32(3)), ("Stack", Value::Struct(stack))];
    let parameter = made_up(1, [("Type", Value::U32(5)), ("Value", Value::Struct(made_up(0, script)))]);
    let action = [("NumParams", Value::U16(1)), ("Paramaters", Value::List(vec![parameter]))];
    let mut creature = made_up(4, [("Tag", text("guard")), ("XPosition", Value::F32(1.0))]);
    creature.set("ItemList", Value::List(vec![item]));
    creature.set("ClassList", Value::List(vec![class]));
    creature.set("ActionList", Value::List(vec![made_up(0, action)]));
    let link = made_up(0, [("Index", Value::U32(0)), ("Active", name("is_day"))]);
    let line = made_up(
        0,
        [("RepliesList", Value::List(vec![link.clone()])), ("EntriesList", Value::List(vec![link.clone()]))],
    );
    let mut root = made_up(u32::MAX, [("Creature List", Value::List(vec![creature]))]);
    root.set("StartingList", Value::List(vec![link]));
    root.set("EntryList", Value::List(vec![line.clone()]));
    root.set("ReplyList", Value::List(vec![line]));
    root.set("CatBoolean", column("Name", ["a", "b"].map(text)));
    root.set("ValBoolean", Value::Binary(vec![0x80]));
    root.set("PT_MEMBERS", column("PT_MEMBER_ID", [Value::I32(1)]));
    root.set("PT_NUM_MEMBERS", Value::U8(1));

    damage(&Gff::new(*b"GIT ", root).write(), |bytes| {
        let gff = Gff::read(bytes).ok()?;
        for kind in [ResType::ARE, ResType::DLG, ResType::GIT, ResType::GUI, ResType::IFO, ResType::JRL, ResType::FAC] {
            assert!(read(kind, &gff.root));
        }
        for kind in [*b"NFO ", *b"PT  ", *b"GVT ", *b"INV ", *b"UTC ", *b"UTP ", *b"UTT ", *b"UTE ", *b"UTM "] {
            assert!(read_saved(kind, &gff.root));
        }
        Some(1)
    });
}

/// The fields that the views leave out, for each type of file. Neither executable asks for them there, or they are of no use
/// to it: the lengths of lists, leftovers of an older game such as `Mod_Expan_List`, and `CombatInfo`, which the original
/// works out anew (K1 0x005addc0). An entry stands for all fields with this name, or with this name in this list, and one
/// with a star for all names that begin so.
const LEFT_OUT: &[(&[&str], &str)] = &[
    (&["are"], "Comments Creator_ID Expansion_List ID NoHangBack PlayerOnly PlayerVsPlayer Version"),
    (
        &["bic", "btc", "utc"],
        "ArmorPart_RFoot BodyPart_* BodyVariation CRAdjust Comment Deity FortBonus LawfulChaotic MaxHitPoints MemorizedList0 \
         Morale* NoPermDeath PaletteID RefBonus Repos_* SaveFortitude SaveReflex SaveWill SoundSet KnownList0/SpellFlags \
         SpellMetaMagic SubRace Subrace Tail TemplateList TemplateResRef TextureVar WillBonus Wings",
    ),
    (
        &["dlg"],
        "Changed Comment DeletedVOFiles EditorInfo IsChild LinkComment NextNodeID NodeID NumWords PostProc* RecordNoVO* \
         RecordVO VOTextChanged VO_ID",
    ),
    (
        &["git"],
        "AreaProperties/EnvAudio TriggerList/Tag TriggerList/XO* TriggerList/YO* TriggerList/ZO* TweakColor WaypointList/Appearance \
         WaypointList/Description WaypointList/LinkedTo WaypointList/TemplateResRef",
    ),
    (&["gui"], "Obj_Layer Obj_Locked Obj_Parent PARENTID"),
    (
        &["ifo"],
        "Expansion_Pack Mod_Creator_ID Mod_CutSceneList Mod_Expan_List Mod_GVar_List Mod_Hak Mod_ID Mod_VO_ID Mod_Version \
         Mod_XPScale",
    ),
    (&["jrl"], "Comment"),
    (&["utd"], "AnimationState Comment Interruptable PaletteID TemplateResRef"),
    (&["ute"], "Appearance Comment PaletteID TemplateResRef"),
    (&["bti", "uti"], "BodyVariation Comment Cost ModelPart2 ModelPart3 PaletteID TemplateResRef"),
    (&["utm"], "Comment ID Repos_* ResRef"),
    (&["utp"], "Comment Interruptable IsComputer PaletteID Repos_* TemplateResRef Type"),
    (&["uts"], "Comment Elevation LocName PaletteID Priority TemplateResRef"),
    (&["utt"], "Comment PaletteID PartyRequired TemplateResRef"),
    (&["utw"], "Appearance Comment Description LinkedTo LinkedToModule PaletteID TemplateResRef"),
    // Saved games, with whole objects.
    (
        &["git", "ifo", "inv", "utc"],
        "AreaListMaxSize AreaMapDataSize ArmorClass BodyVariation CombatInfo Cost Deity FortSaveThrow GroundPile \
         IsBodyBagVisible Equip_ItemList/X* Equip_ItemList/Y* Equip_ItemList/Z* ItemList/X* ItemList/Y* ItemList/Z* JoiningXP MClassLevUpIn MaxForcePoints MaxHitPoints \
         Mod_IsNWMFile NumIntegers PregameCurrent RefSaveThrow SpellsPerDayList Stack/TotalSize Subrace Tail TransPend* \
         WillSaveThrow Wings",
    ),
];

fn is_left_out(path: &str) -> bool {
    let kind = path.split('/').next().unwrap_or_default();
    let name = path.rsplit('/').next().unwrap_or_default();
    let name_in_list = path.rmatch_indices('/').nth(1).map_or(path, |(slash, _)| &path[slash + 1..]);
    let fits = |entry: &str| {
        let name = if entry.contains('/') { name_in_list } else { name };
        entry.strip_suffix('*').map_or(name == entry, |start| name.starts_with(start))
    };
    LEFT_OUT.iter().filter(|(kinds, _)| kinds.contains(&kind)).any(|(_, entries)| entries.split(' ').any(fits))
}

/// For every type of file how many there are, and for every field that a view asks for as another type than it has, or not
/// at all, how often that is so.
#[derive(Default)]
struct Report {
    files: BTreeMap<String, usize>,
    other_type: BTreeMap<String, usize>,
    not_asked: BTreeMap<String, usize>,
}

impl Report {
    fn add(&mut self, kind: &str, root: &Struct, read: impl FnOnce()) {
        *self.files.entry(kind.to_owned()).or_default() += 1;
        let asked = asked::during(read);
        let mut open = vec![(kind.to_owned(), root)];
        while let Some((path, from)) = open.pop() {
            for field in &from.fields {
                let path = format!("{path}/{}", field.label);
                match (asked.get(&(std::ptr::from_ref(from), field.label)), &field.value) {
                    (None, _) => *self.not_asked.entry(path).or_default() += 1,
                    (Some(true), _) => *self.other_type.entry(path).or_default() += 1,
                    (_, Value::Struct(inner)) => open.push((path, inner)),
                    (_, Value::List(items)) => open.extend(items.iter().map(|item| (path.clone(), item))),
                    _ => {}
                }
            }
        }
    }

    /// Fails when a field isn't asked for that isn't known to be left out.
    fn check(mut self, files: &[(&str, usize)]) {
        self.not_asked.retain(|path, _| !is_left_out(path));
        let files: BTreeMap<_, _> = files.iter().map(|(kind, count)| ((*kind).to_owned(), *count)).collect();
        assert_eq!((self.files, self.other_type, self.not_asked), (files, BTreeMap::new(), BTreeMap::new()));
    }
}

fn views_know_every_field(install: &str, files: &[(&str, usize)]) {
    let install = Install::open(env::var_os(install).expect("the variable names an install")).expect("an install");
    let mut report = Report::default();
    for resource in install.every_resource().expect("whole archives") {
        let id = resource.id();
        if read(id.kind, &Struct::default()) {
            let gff = Gff::read(&resource.read().expect("a readable file")).expect("a whole file");
            report.add(&id.kind.to_string(), &gff.root, || assert!(read(id.kind, &gff.root)));
        }
    }
    // One creature of both games has a third class.
    for field in ["Class", "ClassLevel", "KnownList0"] {
        assert_eq!(report.not_asked.remove(&format!("utc/ClassList/{field}")), Some(1));
    }
    report.check(files);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_views_know_every_field() {
    let files = [
        ("are", 117),
        ("bic", 1),
        ("btc", 3),
        ("bti", 1),
        ("dlg", 1167),
        ("fac", 20),
        ("git", 117),
        ("gui", 91),
        ("ifo", 117),
        ("jrl", 4),
        ("pth", 132),
        ("utc", 1958),
        ("utd", 575),
        ("ute", 133),
        ("uti", 1055),
        ("utm", 38),
        ("utp", 1784),
        ("uts", 635),
        ("utt", 1121),
        ("utw", 2058),
    ];
    views_know_every_field("KOTOR_INSTALL", &files);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_views_know_every_field() {
    let files = [
        ("are", 82),
        ("bic", 1),
        ("btc", 3),
        ("dlg", 1160),
        ("git", 82),
        ("gui", 164),
        ("ifo", 82),
        ("jrl", 1),
        ("pth", 82),
        ("utc", 1741),
        ("utd", 472),
        ("ute", 115),
        ("uti", 1198),
        ("utm", 27),
        ("utp", 1300),
        ("uts", 1366),
        ("utt", 707),
        ("utw", 1017),
    ];
    views_know_every_field("KOTOR2_INSTALL", &files);
}

/// KOTOR_SAVES names a folder with saved games that the original wrote.
#[test]
#[ignore = "needs KOTOR_SAVES"]
fn views_know_every_field_of_saved_games() {
    let mut report = Report::default();
    for slot in
        fs::read_dir(env::var_os("KOTOR_SAVES").expect("the variable names a folder")).expect("a readable folder")
    {
        for file in fs::read_dir(slot.expect("a readable entry").path()).expect("a readable folder") {
            let path = file.expect("a readable entry").path();
            if path.extension().is_some_and(|extension| extension == "sav") {
                add_archive(&Archive::open(&path).expect("a whole archive"), &mut report);
            } else {
                add_saved(&fs::read(&path).expect("a readable file"), &mut report);
            }
        }
    }
    assert!(report.files.len() >= 8, "all files of a saved game are there: {:?}", report.files);
    let files: Vec<_> = report.files.clone().into_iter().collect();
    let files: Vec<_> = files.iter().map(|(kind, count)| (kind.as_str(), *count)).collect();
    // The byte too many behind the pazaak cards.
    assert!(report.other_type.remove("pt/PT_PAZAAKCARDS/PT_PAZAAKCOUNT").is_some());
    report.check(&files);
}

fn add_archive(archive: &Archive, report: &mut Report) {
    for entry in archive.entries() {
        if entry.id.kind == ResType::SAV {
            add_archive(&archive.open_inner(entry).expect("a whole archive"), report);
        } else {
            add_saved(&archive.read(entry).expect("a readable file"), report);
        }
    }
}

fn add_saved(bytes: &[u8], report: &mut Report) {
    // Pictures aren't GFF.
    let Ok(gff) = Gff::read(bytes) else { return };
    let kind = String::from_utf8_lossy(&gff.kind).trim().to_lowercase();
    report.add(&kind, &gff.root, || assert!(read_saved(gff.kind, &gff.root), "no view for {kind}"));
}
