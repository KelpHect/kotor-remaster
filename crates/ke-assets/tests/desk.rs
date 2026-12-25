//! What the files of a module name, and what tools are told about it.

mod common;

use common::{BLUE, module_scene, tga};
use ke_assets::{AssetDesk, AssetKind, module_assets};
use ke_formats::ResRef;
use ke_reflect::json::Json;
use ke_reflect::{Call, CommandError, Commands as _, Deadline};

#[test]
fn a_module_names_its_assets() {
    let install = module_scene("module names");
    let mut game = install.open().resources().clone();
    assert!(module_assets(&game).is_err(), "no module is mounted");
    game.mount_module(ResRef::new("scene").expect("a short name"), None).expect("it is there");
    let names = module_assets(&game).expect("the module is whole");
    let of_kind =
        |kind| -> Vec<&str> { names.iter().filter(|(other, _)| *other == kind).map(|(_, name)| &**name).collect() };
    let models =
        ["beast", "bike", "bolt", "dor_a", "gun", "head_a", "hero", "plc_box", "room_a", "w_blade_002", "w_pouch"];
    assert_eq!(of_kind(AssetKind::Model), models);
    assert_eq!(of_kind(AssetKind::Texture), ["cloth01", "grass", "sky"], "cloth07 and fur are only named by tables");
}

fn ask(desk: &mut AssetDesk, name: &str, arguments: &str) -> Result<String, CommandError> {
    let command = AssetDesk::commands().into_iter().find(|command| command.name == name).expect("there is one");
    let arguments = Json::parse(arguments).expect("valid JSON");
    let call = Call { arguments: &arguments, deadline: Deadline::after_seconds(60.0) };
    (command.run)(desk, &call).map(|answer| answer.to_string())
}

#[test]
fn tools_look_at_the_content_of_a_module() {
    let install = module_scene("desk");
    install.write("Override/cloth01.tga", &tga(8, BLUE));
    let folder = install.path("").display().to_string().replace('\\', "/");
    let mut desk = AssetDesk::new(Some(install.path("store")));
    assert!(ask(&mut desk, "list_assets", "{}").is_err(), "nothing is open");
    let opened = ask(&mut desk, "open_assets", &format!(r#"{{"folder": "{folder}", "module": "scene"}}"#));
    assert_eq!(opened.as_deref(), Ok(r#"{"textures": 1, "models": 3}"#));

    let list = ask(&mut desk, "list_assets", r#"{"kind": "Rig", "limit": 1}"#).expect("a module is open");
    assert!(
        list.starts_with(r#"{"assets": [{"kind": "Rig", "name": "hero", "progress": "Ready", "bytes": "#),
        "{list}"
    );
    assert!(list.contains(r#""origin": {"layer": "Game", "places": ["data/base.bif"]}}], "count": 3, "waiting": 0"#));
    assert!(list.ends_with(r#""next": "1"}"#), "{list}");
    let sources = ask(&mut desk, "asset_sources", r#"{"kind": "Texture", "name": "Cloth01"}"#);
    let sources = sources.expect("there is such a texture");
    let own = r#"{"file": "cloth01.tga", "layer": "Mods", "place": "Override/cloth01.tga", "size": 210, "used": true}"#;
    let covered = r#"{"file": "cloth01.tga", "layer": "Game", "place": "data/base.bif", "size": 66, "used": false}"#;
    assert_eq!(sources, format!(r#"{{"files": [{own}, {covered}]}}"#));
    assert!(ask(&mut desk, "asset_sources", r#"{"kind": "Model", "name": "beast"}"#).is_err());

    let missing = ask(&mut desk, "missing_assets", r#"{"limit": 3}"#).expect("a module is open");
    let beast = r#"{"kind": "Model", "name": "beast", "text": "there is no beast.mdl", "needed_by": []}"#;
    assert!(missing.ends_with(&format!(r#"{beast}], "waiting": 0, "next": "3"}}"#)), "{missing}");

    // Three models are the same file, so there is one of each kind, and the texture.
    let converted = ask(&mut desk, "convert_assets", r#"{"all": true}"#).expect("a module is open");
    assert!(converted.contains(r#""waiting": 0, "converted": 4, "from_store": 4, "to_convert": 0"#), "{converted}");
}
