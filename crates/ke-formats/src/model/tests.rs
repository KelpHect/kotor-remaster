use ke_math::{Quat, Vec2, Vec3};

use super::made_up::{self, ModelFiles};
use super::{
    Blend, Clip, ClipList, Dirt, EmitterFlags, EmitterUpdate, Event, FaceBoxContent, Keys, Mesh, MeshKind, Model,
    ModelClass, NodeKind, ParticleShape, Property, Track, place_at_rest,
};
use crate::damage::damage;
use crate::{Game, ResRef};

fn read(game: Game) -> Model {
    let files = made_up::model(game);
    Model::read(&files.mdl, &files.mdx).expect("a whole model")
}

fn kind<'a>(model: &'a Model, node: &str) -> &'a NodeKind {
    &model.nodes[model.find_node(node).expect("the node exists")].kind
}

fn mesh<'a>(model: &'a Model, node: &str) -> &'a Mesh {
    match kind(model, node) {
        NodeKind::Mesh(mesh) => mesh,
        other => panic!("{node} is {other:?}"),
    }
}

fn name(text: &str) -> Option<ResRef> {
    ResRef::new(text)
}

#[test]
fn keeps_the_tree_in_the_order_of_the_file() {
    let model = read(Game::K1);
    assert_eq!((&*model.name, model.supermodel, model.animation_scale), ("Test_Model", name("s_female02"), 1.06));
    assert_eq!((model.class, model.subclass, model.fog), (ModelClass::Character, 2, true));
    let tree: Vec<_> = model.nodes.iter().map(|node| (&*node.name, node.parent, node.part)).collect();
    let root = Some(0);
    assert_eq!(
        tree[..5],
        [("Test_Model", None, 0), ("Hip_g", root, 1), ("Knee_g", Some(1), 2), ("wall", root, 3), ("body", root, 4),]
    );
    assert_eq!(
        tree[8..],
        [("lamp", root, 8), ("sparks", root, 9), ("target", Some(9), 10), ("hook", root, 11), ("camera", root, 12),]
    );
    assert_eq!(model.animation_root, 1);
    assert_eq!((model.nodes[2].position, model.nodes[2].orientation), (Vec3::new(2.0, 0.5, -1.0), Quat::IDENTITY));
    assert_eq!(model.find_node("HIP_G"), Some(1), "names have no case");
}

#[test]
fn reads_vertices_faces_and_material() {
    for game in [Game::K1, Game::K2] {
        let model = read(game);
        assert_eq!(model.game, game);
        let wall = mesh(&model, "wall");
        assert_eq!(wall.kind, MeshKind::Rigid);
        assert_eq!(wall.positions[2], Vec3::new(1.0, 1.0, 2.0));
        assert_eq!(wall.normals, [Vec3::Z; 4]);
        assert_eq!(wall.texture_coordinates[1], Vec2::new(1.0, 1.0));
        assert_eq!(wall.lightmap_coordinates[2], Vec2::new(0.5, 0.5));
        let frame = wall.tangents[3];
        assert_eq!((frame.along_v, frame.against_u, frame.normal), (Vec3::Y, Vec3::NEG_X, Vec3::Z));
        assert_eq!(wall.triangles, [[0, 1, 2], [0, 2, 3]]);
        assert_eq!((wall.faces[1].normal, wall.faces[1].distance, wall.faces[1].surface), (Vec3::Z, -2.0, 7));
        assert_eq!(wall.faces[1].neighbours, [None, None, Some(0)]);
        assert_eq!((wall.texture, wall.lightmap), (name("tar_wall01"), name("m01aa_01a_lm0")));
        assert_eq!((wall.diffuse, wall.ambient), (Vec3::new(0.5, 0.6, 0.7), Vec3::new(0.1, 0.2, 0.3)));
        assert_eq!((wall.transparency_hint, wall.shadow, wall.beaming, wall.render), (3, true, false, true));
        let scroll = wall.scroll.expect("the texture moves");
        assert_eq!((scroll.direction, scroll.jitter, scroll.jitter_speed), (Vec2::new(0.25, -0.5), 0.1, 2.0));
        let dirt = (game == Game::K2).then_some(Dirt { texture: 3, coordinates: 2 });
        assert_eq!((wall.dirt, wall.hidden_in_holograms), (dirt, game == Game::K2));

        let cape = mesh(&model, "cape");
        assert_eq!((cape.lightmap, cape.scroll, cape.tangents.len()), (None, None, 0));
        let MeshKind::Dangly(dangly) = &cape.kind else { panic!("the cape swings") };
        assert_eq!(dangly.constraints, [0.0, 10.0, 200.0, 255.0]);
        assert_eq!((dangly.displacement, dangly.tightness, dangly.period), (0.5, 2.0, 3.0));

        let MeshKind::Walkmesh(boxes) = &mesh(&model, "floor").kind else { panic!("the floor is walked on") };
        let contents: Vec<_> = boxes.iter().map(|part| part.content).collect();
        use FaceBoxContent::{Boxes, Triangle};
        assert_eq!(contents, [Boxes([1, 2]), Triangle(0), Triangle(1)]);
        assert_eq!(boxes[0].max, Vec3::new(1.0, 1.0, 2.0));
    }
}

#[test]
fn gives_every_joint_its_bone() {
    let model = read(Game::K2);
    let body = mesh(&model, "body");
    let MeshKind::Skin(skin) = &body.kind else { panic!("the body has bones") };
    let nodes: Vec<_> = skin.bones.iter().map(|bone| bone.node).collect();
    assert_eq!(nodes, [2, 1], "joint 0 is the knee, joint 1 the hip");
    assert_eq!(
        (skin.bones[0].rotation, skin.bones[0].translation),
        (Quat::from_xyzw(0.0, 0.0, 0.002, 1.0), Vec3::splat(2.0))
    );
    assert_eq!(skin.weights[0], [0.75, 0.25, 0.0, 0.0]);
    assert_eq!(skin.joints[0], [1, 0, 0, 0], "a joint without a bone counts as the first");
}

#[test]
fn draws_a_blade_as_two_crossed_planes() {
    let model = read(Game::K1);
    let blade = mesh(&model, "blade");
    assert_eq!(blade.kind, MeshKind::LightsaberBlade);
    assert_eq!((blade.positions.len(), blade.normals.len(), blade.texture_coordinates.len()), (176, 176, 176));
    assert_eq!(blade.positions[1], Vec3::new(3.0, 4.0, 5.0));
    assert_eq!(blade.triangles[..2], [[0, 4, 1], [1, 4, 5]]);
    assert_eq!(blade.triangles[6..8], [[92, 88, 93], [93, 88, 89]]);
    assert_eq!(blade.triangles.len(), 12);
}

#[test]
fn reads_lights_emitters_references_and_cameras() {
    let model = read(Game::K1);
    let NodeKind::Light(lamp) = kind(&model, "lamp") else { panic!("the lamp is a light") };
    assert_eq!((lamp.priority, lamp.ambient_only, lamp.dynamic, lamp.affect_dynamic), (2, false, 1, true));
    assert_eq!((lamp.shadow, lamp.fading, lamp.flare_radius), (true, true, 5.0));
    assert_eq!((lamp.flares[0].texture, lamp.flares[0].size, lamp.flares[0].position), (name("lens_flare1"), 0.3, 0.8));
    let node = &model.nodes[model.find_node("lamp").expect("there")];
    let rest: Vec<_> = model.rest_tracks(node).map(|track| (track.property, track.keys)).collect();
    let red = [Vec3::X];
    assert_eq!(rest, [(Property::LIGHT_COLOR, Keys::Vectors(&red)), (Property::LIGHT_RADIUS, Keys::Scalars(&[7.5]))]);

    let NodeKind::Emitter(sparks) = kind(&model, "sparks") else { panic!("sparks come from an emitter") };
    assert_eq!((sparks.update, sparks.shape), (EmitterUpdate::Explosion, ParticleShape::BillboardToLocalZ));
    assert_eq!((sparks.blend, sparks.texture), (Blend::PunchThrough, name("fx_spark")));
    assert_eq!((sparks.chunk, sparks.depth_texture, sparks.grid), (name("v_chunk"), None, [4, 2]));
    let flags = EmitterFlags::POINT_TO_POINT | EmitterFlags::BOUNCE | EmitterFlags::RANDOM_ORDER;
    assert!(sparks.flags.contains(flags) && !sparks.flags.contains(EmitterFlags::TINTED));
    assert_eq!((sparks.spawn_along_path, sparks.two_sided, sparks.looping), (true, true, false));
    assert_eq!((sparks.frame_blending, sparks.render_order, sparks.branch_count), (true, 6, 4));

    let NodeKind::Reference(hook) = kind(&model, "hook") else { panic!("the hook holds a model") };
    assert_eq!((hook.model, hook.reattachable), (name("plc_bench"), true));
    assert_eq!(*kind(&model, "camera"), NodeKind::Camera);
}

#[test]
fn reads_clips_with_every_kind_of_key() {
    let model = read(Game::K1);
    let clip = model.find_animation("walk").expect("names have no case");
    assert_eq!((clip.length, clip.transition), (1.5, 0.25));
    assert_eq!(
        clip.events,
        [Event { time: 0.0, name: "snd_footstep".into() }, Event { time: 0.75, name: "hit".into() },]
    );
    let tree: Vec<_> = clip.nodes.iter().map(|node| (node.part, node.parent)).collect();
    assert_eq!(tree, [(0, None), (1, Some(0)), (2, Some(1))]);
    let hip: Vec<_> = clip.node_tracks(&clip.nodes[1]).collect();
    let line = [Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0)];
    let keys = Keys::Vectors(&line);
    assert_eq!(hip[0], Track { property: Property::POSITION, additive: true, times: &[0.0, 1.5], keys });
    let turn = Keys::Rotations(&[Quat::IDENTITY]);
    assert_eq!(hip[1], Track { property: Property::ORIENTATION, additive: false, times: &[0.0], keys: turn });
    let knee: Vec<_> = clip.node_tracks(&clip.nodes[2]).map(|track| track.keys).collect();
    let curve = [[Vec3::new(0.0, 1.0, 2.0), Vec3::new(3.0, 4.0, 5.0), Vec3::new(6.0, 7.0, 8.0)]];
    assert_eq!(knee, [Keys::Curves(&curve), Keys::PackedRotations(&[0x7fff_fbff]), Keys::Scalars(&[1.0])]);
    assert_eq!(clip.node_tracks(&clip.nodes[0]).count(), 0);
}

#[test]
fn says_where_the_nodes_are_in_a_clip() {
    let model = read(Game::K1);
    let [hip, knee, wall] = ["hip_g", "knee_g", "wall"].map(|name| model.find_node(name).expect("the node exists"));
    let walk = model.join(model.find_animation("walk").expect("it walks"));
    // The steps in a clip are added to the place at rest.
    let half_way = model.nodes[hip].position + Vec3::new(2.5, 3.5, 4.5);
    assert_eq!(walk.value(hip, Property::POSITION, 0.75), Some(half_way));
    assert_eq!(walk.value(hip, Property::ORIENTATION, 0.75), Some(Quat::IDENTITY));
    assert_eq!(walk.value::<f32>(hip, Property::SCALE, 0.75), None, "the clip says nothing of it");
    assert_eq!(walk.value::<Vec3>(wall, Property::POSITION, 0.75), None, "nor of this node");

    // The root isn't at the origin of the model.
    let root = model.nodes[0].position;
    assert_eq!(walk.place(hip, 0.75).translation, root + half_way);
    let bent = root + half_way + model.nodes[knee].position + Vec3::new(0.0, 1.0, 2.0);
    assert_eq!(walk.place(knee, 0.75).translation, bent);
    assert_eq!(walk.place(wall, 0.75).translation, root + model.nodes[wall].position, "it stands as it was made");
}

#[test]
fn finds_a_node_at_rest_without_reading_the_model() {
    for game in [Game::K1, Game::K2] {
        let files = made_up::model(game);
        let model = Model::read(&files.mdl, &files.mdx).expect("a whole model");
        let [root, hip, knee] = [0, 1, 2].map(|node| model.nodes[node].position);
        assert_eq!(place_at_rest(&files.mdl, "KNEE_G").expect("a whole model"), Some(root + hip + knee));
        assert_eq!(place_at_rest(&files.mdl, "toe_g").expect("a whole model"), None);
        damage(&files.mdl, |bytes| place_at_rest(bytes, "Knee_g").ok().map(|_| size_of::<Vec3>()));
    }
}

#[test]
fn reads_only_what_a_model_says_about_its_clips() {
    for game in [Game::K1, Game::K2] {
        let files = made_up::model(game);
        let list = ClipList::read(&files.mdl).expect("a whole model");
        let model = Model::read(&files.mdl, &files.mdx).expect("a whole model");
        let clips = model.animations.into_iter().map(|clip| Clip {
            name: clip.name,
            length: clip.length,
            transition: clip.transition,
            events: clip.events,
        });
        assert_eq!(list, ClipList { supermodel: model.supermodel, clips: clips.collect() });
        assert_eq!((list.clips.len(), list.clips[0].events.len()), (1, 2));
        damage(&files.mdl, |bytes| {
            let clips = ClipList::read(bytes).ok()?.clips;
            Some(clips.iter().map(|clip| 60 + clip.name.len() + clip.events.len() * 40).sum())
        });
    }
    assert!(ClipList::read(b"text of a model").is_err());
}

/// Changes the files of a model and says why it is refused then.
fn refusal(change: impl Fn(&mut ModelFiles)) -> String {
    let mut files = made_up::model(Game::K1);
    change(&mut files);
    Model::read(&files.mdl, &files.mdx).expect_err("a damaged model").to_string()
}

#[test]
fn refuses_what_would_break_the_engine() {
    let files = made_up::model(Game::K1);
    let model = Model::read(&files.mdl, &files.mdx).expect("a whole model");
    // The faces of the wall and the children of the root, by what is in them.
    let find = |bytes: &[u8]| files.mdl.windows(bytes.len()).position(|part| part == bytes).expect("it is in the file");
    let face = find(&[0, 0, 0, 0, 2, 0, 3, 0]) + 2;
    let message = refusal(|files| files.mdl[face + 4] = 4);
    assert!(message.contains("vertices [0, 2, 4] of 4"), "{message}");
    let pointer = |at: usize| u32::from_le_bytes(files.mdl[at..at + 4].try_into().expect("four bytes"));
    let root = pointer(12 + 40);
    let first_child = 12 + pointer(12 + root as usize + 44) as usize;
    let message = refusal(|files| files.mdl[first_child..first_child + 4].copy_from_slice(&root.to_le_bytes()));
    assert!(message.contains("lead back to each other"), "{message}");
    let message = refusal(|files| files.mdl[12 + root as usize] = 0xa1);
    assert!(message.contains("a node of type 0xa1"), "{message}");
    let bones = find(&[0, 0, 0x80, 0xbf, 0, 0, 0x80, 0x3f, 0, 0, 0, 0, 0, 0, 0x80, 0xbf]);
    let skin = find(&[40, 0, 0, 0, 56, 0, 0, 0, (bones - 12) as u8, ((bones - 12) >> 8) as u8]);
    let message = refusal(|files| {
        // A list of 14 bones for 13 nodes, all in one place of the file.
        let place = files.mdl.len();
        files.mdl.extend([[0, 0, 0x80, 0xbf]; 13].concat());
        files.mdl.extend([0; 4 + 14 * 28]);
        for (field, start) in [(8, 0), (16, 14 * 4), (28, 14 * 20)] {
            let pointer = (place - 12 + start) as u32;
            files.mdl[skin + field..][..8].copy_from_slice(&[pointer, 14].map(u32::to_le_bytes).concat());
        }
    });
    assert!(message.contains("hangs on node 13 of 13"), "{message}");
    let message = refusal(|files| files.mdx.truncate(100));
    assert!(message.starts_with("MDX, byte"), "{message}");
    assert_eq!(model.nodes.len(), 13);
}

/// Reads the files of a model that lie behind each other, and says about how large the result is.
fn read_both(bytes: &[u8], split: usize) -> Option<usize> {
    let (mdl, mdx) = bytes.split_at(split.min(bytes.len()));
    let model = Model::read(mdl, mdx).ok()?;
    let mut size = 0;
    for node in &model.nodes {
        assert!(node.parent.is_none_or(|parent| parent < model.nodes.len()));
        size += size_of_val(node) + node.name.len() + model.rest_tracks(node).count() * 40;
        if let Some(mesh) = node.mesh() {
            size += size_of_val(mesh) + mesh.positions.len() * 100 + mesh.triangles.len() * 40;
            assert!(mesh.triangles.iter().flatten().all(|vertex| usize::from(*vertex) < mesh.positions.len()));
        }
    }
    for animation in &model.animations {
        let tracks = animation.nodes.iter().flat_map(|node| animation.node_tracks(node));
        size += tracks.map(|track| 40 + track.times.len() * 40).sum::<usize>();
    }
    Some(size)
}

#[test]
fn survives_damage() {
    for game in [Game::K1, Game::K2] {
        let files = made_up::model(game);
        let split = files.mdl.len();
        damage(&[files.mdl, files.mdx].concat(), |bytes| read_both(bytes, split));
    }
}
