//! Finding the water of an area, and the ground under it. The areas are built here; the last tests read the games.

use ke_formats::{ResRef, Txi};
use ke_math::{Vec2, Vec3};
use ke_render::water::{AreaWater, Body, Ground, GroundFace, Kind, MeshName, Part, Place, Scenery, survey};

fn name(text: &str) -> ResRef {
    ResRef::new(text).expect("a short name")
}

/// A mesh of the room with nothing special about it.
fn part(node: &str, texture: &str, triangles: Vec<[Vec3; 3]>) -> Part {
    Part {
        name: MeshName::new(name("room"), node),
        coordinates: triangles.iter().map(|corners| corners.map(Vec3::truncate)).collect(),
        triangles,
        texture: name(texture),
        settings: Txi::default(),
        color: Vec3::new(0.1, 0.2, 0.3),
        bump: None,
        scroll: Vec2::ZERO,
        alpha: 1.0,
        transparency_hint: 0,
        place: Place::Room,
    }
}

/// A flat sheet from `low` to `high` that faces up.
fn sheet(low: [f32; 2], high: [f32; 2], z: f32) -> Vec<[Vec3; 3]> {
    slope(low, high, z, z)
}

/// A sheet that faces up and is `near` high at the smallest Y and `far` high at the largest.
fn slope(low: [f32; 2], high: [f32; 2], near: f32, far: f32) -> Vec<[Vec3; 3]> {
    let corners = [
        Vec3::new(low[0], low[1], near),
        Vec3::new(high[0], low[1], near),
        Vec3::new(high[0], high[1], far),
        Vec3::new(low[0], high[1], far),
    ];
    vec![[corners[0], corners[1], corners[2]], [corners[0], corners[2], corners[3]]]
}

/// The same sheet facing down.
fn underside(low: [f32; 2], high: [f32; 2], z: f32) -> Vec<[Vec3; 3]> {
    sheet(low, high, z).into_iter().map(|[a, b, c]| [a, c, b]).collect()
}

/// A sheet that stands along X and faces the smaller Y.
fn wall(low: Vec3, high: Vec3) -> Vec<[Vec3; 3]> {
    let corners = [low, Vec3::new(high.x, low.y, low.z), high, Vec3::new(low.x, high.y, high.z)];
    vec![[corners[0], corners[1], corners[2]], [corners[0], corners[2], corners[3]]]
}

/// A mesh like all water of the games: shiny, with a bump map whose pictures follow each other.
fn water(node: &str, triangles: Vec<[Vec3; 3]>) -> Part {
    let settings = Txi::read(b"bumpyshinytexture cm_pool\nbumpmaptexture bumps\nwateralpha 0.4");
    let bump = Txi::read(b"isbumpmap 1\nproceduretype cycle\nnumx 8\nnumy 8\nfps 30");
    Part { settings, bump: Some(bump), ..part(node, "blue01", triangles) }
}

fn area(parts: Vec<Part>) -> Scenery {
    Scenery { parts, ..Scenery::default() }
}

fn only_body(water: &AreaWater) -> &Body {
    let [body] = water.bodies.as_slice() else { panic!("one body expected: {water:?}") };
    body
}

fn close(got: f32, want: f32) -> bool {
    (got - want).abs() < 0.02
}

#[test]
fn a_basin_in_a_room_is_a_pool() {
    let water = survey(&area(vec![
        water("pool", sheet([0.0, 0.0], [6.0, 4.0], 1.0)),
        part("bottom", "stone", sheet([-1.0, -1.0], [7.0, 5.0], -0.5)),
        part("roof", "stone", underside([-1.0, -1.0], [7.0, 5.0], 5.0)),
    ]));
    let body = only_body(&water);
    assert_eq!((body.name.as_str(), body.kind, body.level), ("pool", Kind::Pool, 1.0));
    assert!(close(body.depth, 1.5), "{}", body.depth);
    assert_eq!(body.meshes, [MeshName::new(name("room"), "pool")]);
}

#[test]
fn wide_water_under_the_sky_is_sheltered_and_a_huge_sheet_is_a_sea() {
    let under_sky = |side: f32| survey(&area(vec![water("w", sheet([0.0, 0.0], [side, side], 0.0))]));
    assert_eq!(only_body(&under_sky(40.0)).kind, Kind::Sheltered);
    assert_eq!(only_body(&under_sky(1000.0)).kind, Kind::Sea);
    assert!(under_sky(1000.0).swell.is_some() && under_sky(40.0).swell.is_none());
}

#[test]
fn sheets_of_one_height_that_touch_are_one_body() {
    let water = survey(&area(vec![
        water("a", sheet([0.0, 0.0], [5.0, 5.0], 1.0)),
        water("b", sheet([5.0, 0.0], [9.0, 5.0], 1.0)),
        water("apart", sheet([20.0, 0.0], [25.0, 5.0], 1.0)),
        water("lower", sheet([0.0, 0.0], [5.0, 5.0], 0.5)),
    ]));
    let bodies: Vec<_> = water.bodies.iter().map(|body| (body.name.as_str(), body.meshes.len())).collect();
    assert_eq!(bodies, [("pool", 2), ("pool_2", 1), ("pool_3", 1)]);
}

#[test]
fn glass_and_ice_are_not_water() {
    let window = Txi::read(b"bumpyshinytexture cm_hall\nbumpmaptexture bumps\nwateralpha 0.5");
    let ice = Part {
        settings: window.clone(),
        bump: Some(Txi::read(b"isbumpmap 1")),
        ..part("ice", "acidice", sheet([0.0, 0.0], [9.0, 9.0], 0.0))
    };
    let tank = water("tank", wall(Vec3::ZERO, Vec3::new(2.0, 0.0, 3.0)));
    let found = survey(&area(vec![ice, tank, part("floor", "watersuit", sheet([0.0, 0.0], [9.0, 9.0], 0.0))]));
    let names: Vec<_> = found.bodies.iter().flat_map(|body| &body.meshes).map(|mesh| mesh.node.as_str()).collect();
    assert_eq!(names, ["floor"], "only the texture named after water; a vessel of glass is none");
}

#[test]
fn what_runs_down_a_wall_is_a_fall() {
    let sheet = wall(Vec3::ZERO, Vec3::new(4.0, 0.0, 8.0));
    let scroll = Vec2::new(0.0, 0.1);
    let named = Part { scroll, ..part("named", "lda_waterfall", sheet.clone()) };
    let shiny = Part { scroll, texture: name("mwfl"), ..water("shiny", sheet.clone()) };
    let sign = Part { scroll, ..part("sign", "billboard", sheet) };
    let found = survey(&area(vec![named, shiny, sign]));
    assert!(found.bodies.is_empty());
    let [fall] = found.falls.as_slice() else { panic!("one fall expected: {found:?}") };
    let nodes: Vec<_> = fall.meshes.iter().map(|mesh| mesh.node.as_str()).collect();
    assert_eq!(nodes, ["named", "shiny"], "two sheets in one place are one fall");
}

#[test]
fn a_thin_film_on_wet_ground_is_a_puddle() {
    let film = |node: &str, at: f32| Part {
        settings: Txi::read(b"envmaptexture cm_hall"),
        alpha: 0.4,
        ..part(node, "floor_ds", sheet([at, 0.0], [at + 2.0, 2.0], 0.01))
    };
    let mut scenery = area(vec![film("on_path", 0.0), film("behind_bars", 50.0)]);
    assert!(survey(&scenery).bodies.is_empty(), "a shine on dry ground");
    let corners = sheet([0.0, 0.0], [2.0, 2.0], 0.0)[0];
    scenery.ground.push(GroundFace { corners, surface: 6 });
    let water = survey(&scenery);
    assert_eq!((only_body(&water).kind, only_body(&water).meshes.len()), (Kind::Puddle, 2));
}

#[test]
fn the_sea_stands_where_its_painted_floor_is_seen() {
    let far = |node: &str, texture: &str, z| part(node, texture, sheet([-900.0, -900.0], [900.0, 900.0], z));
    let mut scenery = area(vec![
        Part { place: Place::Sky, ..water("sea", sheet([-900.0, -900.0], [900.0, 900.0], 3.0)) },
        far("floor", "sea01", 4.2),
        part("shadow", "sea01", sheet([0.0, 0.0], [50.0, 50.0], 4.2)),
        part("other_shadow", "dark", sheet([90.0, 0.0], [150.0, 50.0], 4.2)),
        part("surf", "waves", sheet([0.0, 60.0], [50.0, 99.0], 4.8)),
        part("pier", "stone", sheet([0.0, 60.0], [9.0, 70.0], 4.8)),
        // A beach like the ground far below, which nobody sees.
        far("ground", "sand", -20.0),
        part("beach", "sand", sheet([0.0, 100.0], [50.0, 140.0], 4.3)),
    ]);
    scenery.sources.push((Vec3::ZERO, name("waves")));
    let water = survey(&scenery);
    assert_eq!(only_body(&water).level, 4.2);
    let painted: Vec<_> = water.painted.iter().map(|mesh| mesh.node.as_str()).collect();
    assert_eq!(painted, ["floor", "shadow", "other_shadow", "surf"]);
}

#[test]
fn bubbles_rise_where_the_area_is_under_water() {
    let corners = sheet([0.0, 0.0], [2.0, 2.0], -7.0)[0];
    let mut scenery = Scenery { ground: vec![GroundFace { corners, surface: 1 }], ..Scenery::default() };
    assert_eq!(survey(&scenery).below, None);
    scenery.sources = vec![(Vec3::ZERO, name("fx_bubble")); 20];
    assert!(survey(&scenery).below.is_some_and(|below| below.level > 30.0));
}

/// A beach that rises towards larger Y and comes out of the water at Y = 20.
fn beach() -> Scenery {
    let mut parts = vec![
        water("sea", sheet([-500.0, -500.0], [500.0, 500.0], 0.0)),
        part("sand", "sand", slope([0.0, 0.0], [40.0, 40.0], -2.0, 2.0)),
    ];
    parts.push(part("deck", "wood", sheet([0.0, 4.0], [40.0, 6.0], 1.0)));
    parts.push(part("deck_below", "wood", underside([0.0, 4.0], [40.0, 6.0], 0.8)));
    parts.push(part("rock", "stone", sheet([10.0, 12.0], [14.0, 16.0], 0.9)));
    area(parts)
}

fn ground_of(scenery: &Scenery) -> Ground {
    let water = survey(scenery);
    Ground::new(scenery, &water, &water.bodies[0])
}

#[test]
fn the_ground_says_how_deep_it_is_and_how_far_from_the_shore() {
    let ground = ground_of(&beach());
    let at = |x: f32, y: f32| ground.at(Vec2::new(x, y));
    for y in [2.0, 9.0, 18.0, 25.0] {
        let (depth, shore) = ((20.0 - y) * 0.1, 20.0 - y);
        assert!((at(30.0, y).depth - depth).abs() < 0.03, "at {y}: {:?}", at(30.0, y));
        assert!((at(30.0, y).shore - shore).abs() < 0.4, "at {y}: {:?}", at(30.0, y));
    }
    assert!(at(12.0, 14.0).depth < -0.8, "a rock rises out of the water");
    assert!((at(30.0, 5.0).depth - 1.5).abs() < 0.03, "there is water under a bridge");
}

#[test]
fn the_sea_gets_deeper_where_nobody_has_modelled_its_floor() {
    let ground = ground_of(&beach());
    let depths: Vec<f32> = (0..25).map(|step| ground.at(Vec2::new(20.0, -(step as f32))).depth).collect();
    assert!(depths.windows(2).all(|pair| (pair[1] - pair[0]).abs() < 0.25), "without a step: {depths:?}");
    let far = ground.at(Vec2::new(-29.0, -29.0)).depth;
    assert!(far > 2.0 && far < 40.0, "{far}");
}

#[test]
fn a_lake_gets_deeper_where_its_modelled_floor_ends() {
    let floor = part("floor", "mud", slope([-1.0, 0.0], [21.0, 6.0], 0.3, -0.5));
    let scenery = area(vec![water("lake", sheet([0.0, 0.0], [20.0, 20.0], 0.0)), floor]);
    let mut water = survey(&scenery);
    water.bodies[0].depth = 3.0;
    let ground = Ground::new(&scenery, &water, &water.bodies[0]);
    let depths: Vec<f32> = (3..20).map(|step| ground.at(Vec2::new(10.0, step as f32)).depth).collect();
    assert!(depths.windows(2).all(|pair| (pair[1] - pair[0]).abs() < 0.8), "without a step: {depths:?}");
    assert!((depths[16] - 3.0).abs() < 0.02, "{depths:?}");
}

#[test]
fn a_room_below_the_sea_stays_dry() {
    let mut scenery = beach();
    let floor = sheet([20.0, 0.0], [24.0, 3.0], -5.0);
    scenery.ground.extend(floor.iter().map(|corners| GroundFace { corners: *corners, surface: 10 }));
    scenery.parts.push(part("floor", "metal", floor));
    let ground = ground_of(&scenery);
    assert!(ground.at(Vec2::new(22.0, 1.5)).depth < 0.0);
    assert!(ground.at(Vec2::new(30.0, 1.5)).depth > 0.0);
    // On the same floor nobody walks: it lies under the water.
    scenery.ground.iter_mut().for_each(|face| face.surface = 7);
    assert!(ground_of(&scenery).at(Vec2::new(22.0, 1.5)).depth > 0.0);
}

#[test]
fn who_walks_in_a_brook_wades() {
    let mut scenery = brook();
    let bed = slope([0.5, 0.0], [3.5, 40.0], -1.0, 1.0);
    scenery.ground.extend(bed.into_iter().map(|corners| GroundFace { corners, surface: 4 }));
    assert!(ground_of(&scenery).at(Vec2::new(2.0, 8.0)).depth > 0.5);
}

#[test]
fn a_mesh_with_two_basins_has_a_body_for_each() {
    let mut basins = sheet([0.0, 0.0], [4.0, 4.0], 0.0);
    basins.extend(sheet([5.0, 0.0], [6.0, 1.0], 0.5));
    let scenery = area(vec![water("basins", basins), part("floor", "stone", sheet([-1.0, -1.0], [7.0, 5.0], -0.3))]);
    let found = survey(&scenery);
    let at = |level: f32| Body { level, ..only_body(&found).clone() };
    let both = AreaWater { bodies: vec![at(0.0), at(0.5)], ..found.clone() };
    let [low, high] = [0, 1].map(|number| Ground::new(&scenery, &both, &both.bodies[number]));
    assert!(low.end().x < 5.5 && high.origin.x > 3.5, "each reaches as far as its own basin: {low:?} {high:?}");
    assert!(close(low.at(Vec2::new(2.0, 2.0)).level, 0.0) && close(high.at(Vec2::new(5.5, 0.5)).level, 0.5));
}

/// Four metres wide and forty long, with a rock in the middle. The texture runs towards smaller Y.
fn brook() -> Scenery {
    area(vec![
        Part { scroll: Vec2::new(0.0, 0.1), ..water("brook", slope([0.0, 0.0], [4.0, 40.0], 0.0, 2.0)) },
        part("bed", "stone", slope([-3.0, 0.0], [7.0, 40.0], -1.0, 1.0)),
        part("left", "grass", slope([-3.0, 0.0], [0.5, 40.0], 0.5, 2.5)),
        part("right", "grass", slope([3.5, 0.0], [7.0, 40.0], 0.5, 2.5)),
        part("rock", "stone", slope([1.5, 19.0], [2.5, 21.0], 1.2, 1.3)),
    ])
}

#[test]
fn a_stream_flows_down_its_bed_and_around_a_rock() {
    let scenery = brook();
    let water = survey(&scenery);
    assert!(matches!(only_body(&water).kind, Kind::Stream { .. }), "{water:?}");
    let ground = ground_of(&scenery);
    let at = |x: f32, y: f32| ground.at(Vec2::new(x, y));
    let calm = at(2.0, 8.0);
    assert!(calm.flow.y < -0.2 && calm.flow.x.abs() < 0.05, "{calm:?}");
    assert!(close(calm.level, 0.4) || (calm.level - 0.4).abs() < 0.1, "the stream slopes: {calm:?}");
    assert_eq!(at(2.0, 20.0).flow, Vec2::ZERO, "nothing flows through the rock");
    assert!(at(1.0, 20.0).flow.length() > calm.flow.length() * 1.1, "it is faster beside it");
    assert!(at(1.25, 22.0).flow.x < -0.01 && at(2.75, 22.0).flow.x > 0.01, "and parts before it");
    assert_eq!(at(-1.0, 8.0).flow, Vec2::ZERO, "nothing flows on the bank");
}
