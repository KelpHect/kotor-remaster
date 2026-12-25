//! Opening modules made in code, and going from one to another.

mod common;

use common::{Code, Play, resref};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{Game, ResId, ResType};
use ke_frame::{Command, ObjectId, StepInput};
use ke_game::area::Destination;
use ke_game::object::{Creature, Kind, Object, ObjectType};
use ke_game::{module, step};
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

/// A module with one area, which runs the script `enter` for everybody who comes in. Its entry is at x = 100. It has a door
/// and a waypoint that are both called `arrival`.
fn add_module(play: &mut Play) {
    let area = Value::List(vec![fields(6, &[("Area_Name", name("area"))])]);
    let entry = [("Mod_Area_list", area), ("Mod_Entry_X", Value::F32(100.0)), ("Mod_Tag", text("module"))];
    let door = fields(u32::MAX, &[("Tag", text("arrival")), ("HP", Value::I16(20)), ("CurrentHP", Value::I16(60))]);
    let lists = [
        ("UseTemplates", Value::U8(1)),
        ("Creature List", Value::List(vec![placed(4, "guard", "guard", 1.0)])),
        ("Door List", Value::List(vec![placed(8, "arrival", "door", 30.0)])),
        // The number of the struct has to be right, or the original passes over it.
        ("WaypointList", Value::List(vec![placed(9, "arrival", "", 40.0), placed(5, "Arrival", "", 50.0)])),
    ];
    for (file, kind, structure) in [
        ("module", ResType::IFO, fields(u32::MAX, &entry)),
        ("area", ResType::ARE, fields(u32::MAX, &[("Tag", text("area")), ("OnEnter", name("enter"))])),
        ("area", ResType::GIT, fields(u32::MAX, &lists)),
        ("guard", ResType::UTC, fields(u32::MAX, &[("Tag", text("guard")), ("CurrentHitPoints", Value::I16(8))])),
        ("door", ResType::UTD, door),
    ] {
        play.content.add(ResId::new(resref(file), kind), Gff::new(*b"GFF ", structure).write());
    }
    let entered = Code::new().call(Action::GetEnteringObject).call(Action::GetTag).call(Action::PrintString);
    play.script("enter", entered.end());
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
