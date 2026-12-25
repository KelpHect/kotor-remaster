//! Opening modules made in code, and going from one to another.

mod common;

use common::{Code, Play, resref};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{Game, ResId, ResType, TwoDa};
use ke_frame::{Command, ObjectId, StepInput};
use ke_game::animation::{self, Ambient, Animation};
use ke_game::area::Destination;
use ke_game::object::{Creature, Hook, Kind, Object, ObjectType};
use ke_game::trigger::walk;
use ke_game::{World, module, step};
use ke_math::Vec3;
use ke_script::Action;

fn fields(id: u32, fields: &[(&str, Value)]) -> Struct {
    let mut structure = Struct::new(id);
    for (label, value) in fields {
        structure.set(label, value.clone());
    }
    structure
}

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn name(name: &str) -> Value {
    Value::ResRef(name.as_bytes().to_vec())
}

/// Something in an area file that comes from a template or stands on its own.
fn placed(id: u32, tag: &str, template: &str, x: f32) -> Struct {
    let place =
        [("XPosition", x), ("YPosition", 0.0), ("ZPosition", 0.0), ("XOrientation", 0.0), ("YOrientation", 1.0)];
    let mut structure = fields(id, &place.map(|(label, value)| (label, Value::F32(value))));
    structure.set("Tag", text(tag));
    structure.set("TemplateResRef", name(template));
    // Doors have shorter names for the same.
    [("X", x), ("Y", 0.0), ("Z", 0.0)].iter().for_each(|(label, value)| structure.set(label, Value::F32(*value)));
    structure
}

/// A module with one area, which runs the script `enter` for everybody who comes in and `leave` when the player goes. Its
/// entry is at x = 100. It has a door and a waypoint that are both called `arrival`, and a trigger from x = 110 to 120 that
/// leads to the waypoint of the module `second`.
fn add_module(play: &mut Play) {
    let area = Value::List(vec![fields(6, &[("Area_Name", name("area"))])]);
    let entry = [("Mod_Area_list", area), ("Mod_Entry_X", Value::F32(100.0)), ("Mod_Tag", text("module"))];
    let door = fields(u32::MAX, &[("Tag", text("arrival")), ("HP", Value::I16(20)), ("CurrentHP", Value::I16(60))]);
    let mut way = placed(1, "way", "way", 110.0);
    let corners = [(0.0, -10.0), (10.0, -10.0), (10.0, 10.0), (0.0, 10.0)];
    let corner =
        |(x, y)| fields(3, &[("PointX", Value::F32(x)), ("PointY", Value::F32(y)), ("PointZ", Value::F32(0.0))]);
    way.set("Geometry", Value::List(corners.map(corner).to_vec()));
    way.set("LinkedToModule", name("second"));
    way.set("LinkedTo", text("arrival"));
    way.set("LinkedToFlags", Value::U8(2));
    let lists = [
        ("UseTemplates", Value::U8(1)),
        ("TriggerList", Value::List(vec![way])),
        ("Creature List", Value::List(vec![placed(4, "guard", "guard", 1.0)])),
        ("Door List", Value::List(vec![placed(8, "arrival", "door", 30.0)])),
        // The number of the struct has to be right, or the original passes over it.
        ("WaypointList", Value::List(vec![placed(9, "arrival", "", 40.0), placed(5, "Arrival", "", 50.0)])),
    ];
    for (file, kind, structure) in [
        ("module", ResType::IFO, fields(u32::MAX, &entry)),
        ("area", ResType::ARE, fields(u32::MAX, &[("OnEnter", name("enter")), ("OnExit", name("leave"))])),
        ("way", ResType::UTT, fields(u32::MAX, &[("Tag", text("way")), ("Type", Value::I32(1))])),
        ("area", ResType::GIT, fields(u32::MAX, &lists)),
        ("guard", ResType::UTC, fields(u32::MAX, &[("Tag", text("guard")), ("CurrentHitPoints", Value::I16(8))])),
        ("door", ResType::UTD, door),
    ] {
        play.content.add(ResId::new(resref(file), kind), Gff::new(*b"GFF ", structure).write());
    }
    let entered = Code::new().call(Action::GetEnteringObject).call(Action::GetTag).call(Action::PrintString);
    play.script("enter", entered.end());
    let left = Code::new().call(Action::GetExitingObject).call(Action::GetTag).call(Action::PrintString);
    play.script("leave", left.end());
}

/// Opens the module and lets the party arrive. Gives back who came in, in that order.
fn arrive(play: &mut Play, destination: &Destination) -> Vec<String> {
    module::open(&mut play.world, &play.content, destination).expect("the module opens");
    let mut entered = Vec::new();
    for _ in 0..10 {
        play.step();
        entered.append(&mut play.output.printed);
    }
    assert!(play.output.failed.is_empty());
    entered
}

fn play_with_player() -> (Play, ObjectId) {
    let mut play = Play::new(Game::K1);
    add_module(&mut play);
    let player = Object::new(Kind::Creature(Box::<Creature>::default()), "player");
    let player = module::add_player(&mut play.world, player);
    (play, player)
}

fn x_of(play: &Play, id: ObjectId) -> f32 {
    play.world.objects.get(id).expect("it is there").position().x
}

#[test]
fn the_party_arrives_after_everybody_has_come_to_life() {
    let (mut play, player) = play_with_player();
    let entered = arrive(&mut play, &Destination::entry(resref("first")));
    assert_eq!(entered, ["guard", "player"]);
    assert_eq!(x_of(&play, player), 100.0, "the entry");
    let door = play.world.objects.of_type(ObjectType::Door).next().expect("a door");
    assert_eq!((door.hit_points, door.max_hit_points), (20, 20), "never more than when it is whole");
}

#[test]
fn a_script_leads_the_party_to_another_module() {
    let (mut play, player) = play_with_player();
    arrive(&mut play, &Destination::entry(resref("first")));
    let guard = play.world.objects.by_tag(b"guard")[0];

    let movies = (0..5).fold(Code::new(), |code, _| code.string("")).string("fly");
    play.printed(guard, movies.string("arrival").string("Second").call(Action::StartNewModule));
    let destination = play.world.destination.clone().expect("a script asked for it");
    assert_eq!((destination.module, destination.movies.as_slice()), (resref("second"), &[resref("fly")][..]));

    assert_eq!(arrive(&mut play, &destination), ["guard", "player"]);
    assert_eq!(x_of(&play, player), 50.0, "the waypoint, not the door");
    assert_eq!(play.world.objects.get(player).expect("it is there").orientation, Vec3::Y);
    assert!(!play.world.objects.contains(guard), "the first module is gone");
    assert_eq!((play.world.module.name, play.world.destination.clone()), (resref("second"), None));
}

#[test]
fn a_command_leads_to_the_entry_when_the_waypoint_does_not_exist() {
    let (mut play, player) = play_with_player();
    let command = Command::GoToModule { module: resref("second"), waypoint: "nowhere".to_owned() };
    let input = StepInput { commands: vec![command], ..StepInput::default() };
    step(&mut play.world, &play.content, &input, &mut play.output);
    let destination = play.world.destination.clone().expect("a command asked for it");
    arrive(&mut play, &destination);
    assert_eq!(x_of(&play, player), 100.0);
}

#[test]
fn a_module_without_its_files_changes_nothing() {
    let (mut play, _) = play_with_player();
    arrive(&mut play, &Destination::entry(resref("first")));
    let before = play.world.clone();
    let empty = ke_game::Content::new(Game::K1);
    let result = module::open(&mut play.world, &empty, &Destination::entry(resref("second")));
    assert_eq!(result, Err(module::OpenError::NoModule));
    assert_eq!(play.world, before);
}

/// Makes steps until the party leaves, and gives back how many there were and what was printed.
fn until_the_party_leaves(play: &mut Play) -> (u32, Vec<String>) {
    let mut printed = Vec::new();
    for steps in 1..=60 {
        play.step();
        printed.append(&mut play.output.printed);
        if play.world.destination.is_some() {
            return (steps, printed);
        }
    }
    panic!("nobody leaves");
}

fn first_module() -> (Play, ObjectId) {
    let (mut play, player) = play_with_player();
    arrive(&mut play, &Destination::entry(resref("first")));
    (play, player)
}

#[test]
fn walking_into_a_way_out_leads_to_the_next_module_half_a_second_later() {
    let (mut play, player) = first_module();
    walk(&mut play.world, player, Vec3::X * 115.0);
    play.step();
    assert!(play.world.area.crossing.is_some() && play.world.destination.is_none(), "the picture turns dark");
    let (steps, printed) = until_the_party_leaves(&mut play);
    assert_eq!((steps, printed.as_slice()), (30, &["player".to_owned()][..]), "the area hears of it");
    let destination = play.world.destination.clone().expect("somewhere to go");
    assert_eq!((destination.module, destination.waypoint), (resref("second"), "arrival".into()));
    play.step();
    assert_eq!(play.output.printed, Vec::<String>::new(), "only once");
}

#[test]
fn only_the_leader_takes_the_party_away_and_only_all_of_it() {
    let (mut play, player) = first_module();
    play.script("k_trg_transfail", Code::new().string("gather").call(Action::PrintString).end());
    let companion = play.creature("companion", 100.0);
    play.world.party.join(companion);
    walk(&mut play.world, companion, Vec3::X * 115.0);
    play.step();
    assert_eq!(play.world.area.crossing, None, "a companion takes nobody with it");

    walk(&mut play.world, companion, Vec3::X * 80.0);
    walk(&mut play.world, player, Vec3::X * 115.0);
    play.step();
    assert_eq!((play.world.area.crossing, play.output.printed.as_slice()), (None, &["gather".to_owned()][..]));

    // Exactly 30 metres are near enough. The leader has to come back into the way out.
    walk(&mut play.world, companion, Vec3::X * 85.0);
    walk(&mut play.world, player, Vec3::X * 100.0);
    walk(&mut play.world, player, Vec3::X * 115.0);
    play.step();
    assert!(play.world.area.crossing.is_some());
}

#[test]
fn nobody_leaves_when_the_leader_falls_on_the_way() {
    let (mut play, player) = first_module();
    walk(&mut play.world, player, Vec3::X * 115.0);
    play.step();
    play.world.objects.get_mut(player).expect("it is there").hit_points = 0;
    for _ in 0..60 {
        play.step();
    }
    assert_eq!((play.world.area.crossing, play.world.destination.clone()), (None, None));
}

#[test]
fn a_target_is_found_in_the_module_only() {
    let (mut play, _) = first_module();
    let way = play.world.objects.by_tag(b"way")[0];
    let target = Code::new().object(0).call(Action::GetTransitionTarget).call(Action::PrintObject);
    let waypoint = play.world.objects.of_type(ObjectType::Waypoint).next().expect("a waypoint").id();
    assert_eq!(play.printed(way, target), [format!("{:x}", waypoint.raw())], "the waypoint, not the door");
}

/// Goes to a module and gives back who came in there.
fn go(play: &mut Play, name: &str) -> Vec<String> {
    let input = StepInput {
        commands: vec![Command::GoToModule { module: resref(name), waypoint: String::new() }],
        ..StepInput::default()
    };
    step(&mut play.world, &play.content, &input, &mut play.output);
    let destination = play.world.destination.clone().expect("the command asks for it");
    arrive(play, &destination)
}

fn guard(world: &World) -> &Object {
    world.objects.get(world.objects.by_tag(b"guard")[0]).expect("it is there")
}

#[test]
fn a_module_is_as_the_party_left_it() {
    let (mut play, player) = first_module();
    play.script("spawn", Code::new().string("spawned").call(Action::PrintString).end());
    play.script("later", Code::new().string("later").call(Action::PrintString).end());
    let guard_id = guard(&play.world).id();
    play.hook(guard_id, Hook::Spawn, "spawn");
    play.hook(player, Hook::Spawn, "spawn");
    let door = play.world.objects.of_type(ObjectType::Door).next().expect("a door").id();
    let delayed = Code::new().piece(Code::new().string("late").call(Action::PrintString)).float(5.0);
    play.printed(guard_id, delayed.call(Action::DelayCommand));
    walk(&mut play.world, guard_id, Vec3::X * 7.0);
    let guard_there = play.world.objects.get_mut(guard_id).expect("it is there");
    guard_there.hit_points = 3;
    guard_there.locals.set_number(2, 9);
    ke_game::area::leave(&mut play.world, door);
    play.world.objects.remove(door);
    let (module, area) = (play.world.module.object, play.world.area.object);
    let before = play.world.clock.now();

    assert_eq!(go(&mut play, "second"), ["guard", "spawned", "player"], "the player comes to life in every module");
    assert_ne!(guard(&play.world).id(), guard_id, "somebody else");
    assert_eq!(play.world.visits.modules.keys().copied().collect::<Vec<_>>(), [resref("first")]);
    for _ in 0..600 {
        play.step();
    }

    assert_eq!(go(&mut play, "first"), ["late", "spawned", "player"], "what was due meanwhile comes first");
    let guard_there = guard(&play.world);
    assert_eq!((guard_there.id(), guard_there.hit_points, guard_there.locals.number(2)), (guard_id, 3, 9));
    assert_eq!(guard_there.position(), Vec3::X * 7.0);
    assert_eq!(play.world.objects.of_type(ObjectType::Door).count(), 0, "what is gone stays away");
    assert_eq!((play.world.module.object, play.world.area.object), (module, area));
    assert!(play.world.clock.now().since(before) > 10_000, "the clock went on");
    let regions: Vec<_> = play.world.area.regions.iter().map(|region| region.object).collect();
    assert_eq!(regions, play.world.objects.by_tag(b"way"));
}

#[test]
fn bodies_start_anew_when_the_party_comes_back() {
    let (mut play, _) = first_module();
    let id = guard(&play.world).id();
    animation::set_ambient(&mut play.world, &play.content, id, Ambient::Paralyzed);
    play.step();
    let state = |play: &Play| (guard(&play.world).animation.now(), guard(&play.world).animation.wanted());
    assert_eq!(state(&play), (Animation::PARALYZED, Animation::PARALYZED));
    go(&mut play, "second");
    module::open(&mut play.world, &play.content, &Destination::entry(resref("first"))).expect("it is there");
    assert_eq!(state(&play), (Animation::PAUSE, Animation::PARALYZED));
}

#[test]
fn companions_come_in_without_the_area_hearing_of_it() {
    let (mut play, player) = first_module();
    let [companion, other] = ["companion", "other"].map(|tag| play.creature(tag, 100.0));
    let ask = |action: Action, number: i32| Code::new().object(0).int(number).call(action);
    let join = ask(Action::AddAvailableNPCByObject, 3).with_call(ask(Action::AddPartyMember, 3));
    play.printed(companion, join);
    play.printed(other, ask(Action::AddAvailableNPCByObject, 4).with_call(ask(Action::SetAvailableNPCId, 4)));
    play.world.objects.get_mut(companion).expect("it is there").locals.set_number(0, 5);

    assert_eq!(go(&mut play, "second"), ["guard", "player"]);
    let party = play.world.party.members().to_vec();
    assert!(party[0] == player && party.len() == 2 && party[1] != companion, "it is made anew");
    let object = play.world.objects.get(party[1]).expect("it is there");
    assert_eq!((object.tag(), object.locals.number(0), object.position()), (&"companion".into(), 5, Vec3::X * 100.0));
    assert!(play.world.objects.placed().contains(&party[1]) && !play.world.objects.contains(companion));

    assert_eq!(go(&mut play, "first"), ["player"]);
    assert!(play.world.objects.contains(other), "who only stood there stays with the area");
    assert_eq!(play.world.party.companions[4].object, ObjectId::INVALID, "and is no companion any more");
}

#[test]
fn the_game_forgets_modules_that_the_story_has_left_behind() {
    let (mut play, _) = play_with_player();
    let table = "2DA V2.0\n\nmodulename includeinsave savegroup deletesavegrouponenter\n\
        first first 1 1 ****\nsecond second 1 2 ****\nrace race 0 2 ****\nthird third 1 3 1\n";
    let table = TwoDa::read(table.as_bytes()).expect("a table");
    play.content.insert(ResId::new(resref("modulesave"), ResType::TWO_DA), table);
    let mut visited = Vec::new();
    for name in ["first", "second", "race", "third", "unlisted", "first"] {
        go(&mut play, name);
        visited.push(play.world.visits.modules.keys().map(ToString::to_string).collect::<Vec<_>>().join(" "));
    }
    let expected = ["", "first", "first second", "second", "second third", "second third unlisted"];
    assert_eq!(visited, expected, "a race isn't kept, and the third module makes the game forget the first");
}
