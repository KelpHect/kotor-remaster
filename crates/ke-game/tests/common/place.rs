//! A whole module made in code, with its files, and ways to go there.

use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{Game, ResId, ResType};
use ke_frame::ObjectId;
use ke_game::area::Destination;
use ke_game::module;
use ke_game::object::{Creature, Kind, Object};
use ke_script::Action;

use super::{Code, Play, resref};

pub fn fields(id: u32, fields: &[(&str, Value)]) -> Struct {
    let mut structure = Struct::new(id);
    for (label, value) in fields {
        structure.set(label, value.clone());
    }
    structure
}

pub fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

pub fn name(name: &str) -> Value {
    Value::ResRef(name.as_bytes().to_vec())
}

/// Something in an area file that comes from a template or stands on its own.
pub fn placed(id: u32, tag: &str, template: &str, x: f32) -> Struct {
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
pub fn add_module(play: &mut Play) {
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
pub fn arrive(play: &mut Play, destination: &Destination) -> Vec<String> {
    module::open(&mut play.world, &play.content, destination).expect("the module opens");
    let mut entered = Vec::new();
    for _ in 0..10 {
        play.step();
        entered.append(&mut play.output.printed);
    }
    assert!(play.output.failed.is_empty());
    entered
}

pub fn play_with_player() -> (Play, ObjectId) {
    let mut play = Play::new(Game::K1);
    add_module(&mut play);
    let player = Object::new(Kind::Creature(Box::<Creature>::default()), "player");
    let player = module::add_player(&mut play.world, player);
    (play, player)
}
