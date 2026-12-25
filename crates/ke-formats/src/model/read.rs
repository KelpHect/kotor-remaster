use ke_math::{Affine3, Quat, Vec2, Vec3};

use super::track::{KeyBytes, floats};
use super::{
    Animation, AnimationNode, Blend, Clip, ClipList, Dangly, Dirt, Emitter, EmitterFlags, EmitterUpdate, Event, Face,
    FaceBox, FaceBoxContent, Flare, Light, Mesh, MeshKind, Model, ModelClass, Node, NodeKind, ParticleShape, Property,
    Reference, Skin, SkinBone, TangentFrame, TrackSpan, Tracks, UvScroll,
};
use crate::{FormatError, Game, Reader, ResRef, Result};

/// Pointers count from the end of the file's first header.
const FIRST_HEADER: usize = 12;
const MODEL_HEADER: usize = 196;
const ANIMATION_HEADER: usize = 136;
const NODE_HEADER: usize = 80;
/// "No such thing" where the file has a pointer or offset.
const NONE: u32 = u32::MAX;

impl Model {
    /// Reads a model from the content of its MDL and MDX file.
    ///
    /// # Errors
    ///
    /// Fails when a file is cut off or damaged, or has parts that neither game ships.
    pub fn read(mdl: &[u8], mdx: &[u8]) -> Result<Self> {
        Source::open(mdl, mdx)?.model()
    }
}

impl ClipList {
    /// Reads what an MDL file says about its clips, and passes over everything else.
    ///
    /// # Errors
    ///
    /// Fails when the file is cut off or damaged in a place that this reads.
    pub fn read(mdl: &[u8]) -> Result<Self> {
        let mut source = Source::open(mdl, &[])?;
        let header = source.header(0, MODEL_HEADER)?;
        let clips = source.pointers(header.u32(88), header.u32(92))?.into_iter();
        let clips = clips.map(|pointer| source.clip(pointer).map(|(_, clip)| clip)).collect::<Result<_>>()?;
        Ok(Self { supermodel: header.name(136, 32)?, clips })
    }
}

/// Where the first node with this name is at rest, in the space of the model, without regard to case. It reads the names and
/// the tree of an MDL file, and passes over everything else.
///
/// # Errors
///
/// Fails when the file is cut off or damaged in a place that this reads.
pub fn place_at_rest(mdl: &[u8], name: &str) -> Result<Option<Vec3>> {
    let mut source = Source::open(mdl, &[])?;
    let header = source.header(0, MODEL_HEADER)?;
    let mut number = None;
    for (index, pointer) in source.pointers(header.u32(184), header.u32(188))?.into_iter().enumerate() {
        if number.is_none() && until_zero(source.string(pointer, 64)?).eq_ignore_ascii_case(name.as_bytes()) {
            number = u16::try_from(index).ok();
        }
    }
    let Some(number) = number else { return Ok(None) };
    let mut open = vec![(header.u32(40), Affine3::IDENTITY)];
    while let Some((pointer, parent)) = open.pop() {
        let node = source.header(pointer, NODE_HEADER)?;
        let place = parent * Affine3::from_rotation_translation(node.quat(28), node.vec3(16));
        if node.u16(4) == number {
            return Ok(Some(place.translation));
        }
        let children = source.pointers(node.u32(44), node.u32(48))?;
        open.extend(children.into_iter().rev().map(|child| (child, place)));
    }
    Ok(None)
}

struct Source<'a> {
    mdl: Reader<'a>,
    mdx: Reader<'a>,
    /// How much may still be read. No shipped file uses a byte twice, so when this runs out, nodes of a damaged file
    /// lead back to each other.
    unread: usize,
    names: Vec<Box<str>>,
}

impl<'a> Source<'a> {
    fn open(mdl: &'a [u8], mdx: &'a [u8]) -> Result<Self> {
        let unread = mdl.len() + mdx.len();
        let (mdl, mdx) = (Reader::new("MDL", mdl), Reader::new("MDX", mdx));
        if mdl.at(0)?.u32()? != 0 {
            return Err(mdl.error("a compiled model starts with 0"));
        }
        Ok(Self { mdl, mdx, unread, names: Vec::new() })
    }

    fn model(&mut self) -> Result<Model> {
        let header = self.header(0, MODEL_HEADER)?;
        // The first number is an address inside the program that wrote the file.
        let game = match header.u32(0) {
            0x0041_3670 => Game::K1,
            0x0041_6310 => Game::K2,
            other => return Err(self.mdl.error(format!("the mark {other:#x} belongs to neither game"))),
        };
        self.names = self.read_names(header.u32(184), header.u32(188))?;
        let mut rest = Tracks::default();
        let (nodes, places) = self.nodes(game, header.u32(40), &mut rest)?;
        let animation_root = header.u32(168);
        let animations = self
            .pointers(header.u32(88), header.u32(92))?
            .into_iter()
            .map(|pointer| self.animation(pointer))
            .collect::<Result<_>>()?;
        Ok(Model {
            game,
            name: header.text(8, 32),
            supermodel: header.name(136, 32)?,
            animation_scale: header.f32(132),
            class: match header.u8(80) {
                0x01 => ModelClass::Effect,
                0x02 => ModelClass::Tile,
                0x04 => ModelClass::Character,
                0x08 => ModelClass::Door,
                0x10 => ModelClass::Lightsaber,
                0x20 => ModelClass::Placeable,
                0x40 => ModelClass::Flyer,
                _ => ModelClass::Other,
            },
            subclass: header.u8(81),
            fog: header.u8(83) != 0,
            animation_root: places
                .iter()
                .position(|place| *place == animation_root)
                .ok_or_else(|| self.mdl.error("the root of the clips isn't one of the nodes"))?,
            nodes,
            animations,
            rest,
        })
    }

    /// The nodes in depth-first order, and where each lies in the file.
    fn nodes(&mut self, game: Game, root: u32, rest: &mut Tracks) -> Result<(Vec<Node>, Vec<u32>)> {
        let mut nodes = Vec::new();
        let mut places = Vec::new();
        let mut open = vec![(root, None)];
        while let Some((pointer, parent)) = open.pop() {
            let header = self.header(pointer, NODE_HEADER)?;
            let children = self.pointers(header.u32(44), header.u32(48))?;
            open.extend(children.into_iter().rev().map(|child| (child, Some(nodes.len()))));
            let own = pointer.saturating_add(NODE_HEADER as u32);
            let kind = match header.u16(0) {
                0x001 => NodeKind::Dummy,
                0x003 => NodeKind::Light(Box::new(self.light(own)?)),
                0x005 => NodeKind::Emitter(Box::new(self.emitter(own)?)),
                0x009 => NodeKind::Camera,
                0x011 => {
                    let own = self.header(own, 36)?;
                    NodeKind::Reference(Reference { model: own.name(0, 32)?, reattachable: own.u32(32) != 0 })
                }
                kind @ (0x021 | 0x061 | 0x121 | 0x221 | 0x821) => NodeKind::Mesh(Box::new(self.mesh(game, own, kind)?)),
                other => return Err(header.error(format!("a node of type {other:#x}, which neither game ships"))),
            };
            let name = usize::from(header.u16(4));
            nodes.push(Node {
                name: self.names.get(name).cloned().ok_or_else(|| header.error(format!("no name {name}")))?,
                part: header.i16(2),
                parent,
                position: header.vec3(16),
                orientation: header.quat(28),
                kind,
                tracks: self.tracks(&header, rest)?,
            });
            places.push(pointer);
        }
        for mesh in nodes.iter().filter_map(Node::mesh) {
            if let MeshKind::Skin(skin) = &mesh.kind
                && let Some(bone) = skin.bones.iter().find(|bone| bone.node >= nodes.len())
            {
                return Err(self.mdl.error(format!("a skin hangs on node {} of {}", bone.node, nodes.len())));
            }
        }
        Ok((nodes, places))
    }

    fn animation(&mut self, pointer: u32) -> Result<Animation> {
        let (header, clip) = self.clip(pointer)?;
        let mut nodes = Vec::new();
        let mut tracks = Tracks::default();
        let mut open = vec![(header.u32(40), None)];
        while let Some((pointer, parent)) = open.pop() {
            let header = self.header(pointer, NODE_HEADER)?;
            let children = self.pointers(header.u32(44), header.u32(48))?;
            open.extend(children.into_iter().rev().map(|child| (child, Some(nodes.len()))));
            nodes.push(AnimationNode { part: header.i16(2), parent, tracks: self.tracks(&header, &mut tracks)? });
        }
        let Clip { name, length, transition, events } = clip;
        Ok(Animation { name, length, transition, nodes, tracks, events })
    }

    /// What a clip says before its nodes.
    fn clip(&mut self, pointer: u32) -> Result<(Header<'a>, Clip)> {
        let header = self.header(pointer, ANIMATION_HEADER)?;
        let events = self.items(header.u32(120), header.u32(124), 36)?;
        let clip = Clip {
            name: header.text(8, 32),
            length: header.f32(80),
            transition: header.f32(84),
            events: events.map(|event| Event { time: event.f32(0), name: event.text(4, 32) }).collect(),
        };
        Ok((header, clip))
    }

    /// The controllers of a node, which become tracks.
    fn tracks(&mut self, node: &Header<'a>, into: &mut Tracks) -> Result<TrackSpan> {
        let first = into.next();
        let controllers = self.items(node.u32(56), node.u32(60), 16)?;
        let count = node.u32(60);
        into.reserve(controllers.len());
        let data = node.u32(68);
        for controller in controllers {
            let property = u16::try_from(controller.u32(0))
                .map(Property)
                .map_err(|_| controller.error(format!("no property has the number {}", controller.u32(0))))?;
            let rows = u32::from(controller.u16(6));
            if rows == 0 {
                return Err(controller.error("a controller without keys"));
            }
            let mut floats = |first: u16, count: u32| {
                let pointer = u64::from(data) + 4 * u64::from(first);
                let pointer = u32::try_from(pointer).map_err(|_| controller.error("keys past the end"))?;
                self.block(pointer, 4 * count as usize)
            };
            let times = floats(controller.u16(8), rows)?;
            let mut values = |columns: u32| floats(controller.u16(10), rows * columns);
            let keys = match (property, controller.u8(12)) {
                (_, 1) => KeyBytes::Scalars(values(1)?),
                (Property::ORIENTATION, 2) => KeyBytes::PackedRotations(values(1)?),
                (Property::ORIENTATION, 4) => KeyBytes::Rotations(values(4)?),
                (_, 3) => KeyBytes::Vectors(values(3)?),
                (_, 0x13) => KeyBytes::Curves(values(9)?),
                (_, other) => {
                    return Err(controller.error(format!("{property:?} has keys of kind {other:#x}")));
                }
            };
            // The number of the field in the node's header that is added to the keys. Rotations have one too, but the
            // original doesn't use it (K1 0x00483330).
            let additive = match (controller.i16(4), property) {
                (-1, _) | (_, Property::ORIENTATION) => false,
                (16, Property::POSITION) => true,
                (other, _) => return Err(controller.error(format!("{property:?} is added to field {other}"))),
            };
            into.push(property, additive, times, keys);
        }
        Ok(TrackSpan { first, count })
    }

    fn light(&mut self, pointer: u32) -> Result<Light> {
        let header = self.header(pointer, 92)?;
        let count = header.u32(20);
        let mut sizes = self.items(header.u32(16), count, 4)?;
        let mut positions = self.items(header.u32(28), count, 4)?;
        let mut shifts = self.items(header.u32(40), count, 12)?;
        let mut flares = Vec::new();
        for name in self.pointers(header.u32(52), count)? {
            let (Some(size), Some(position), Some(shift)) = (sizes.next(), positions.next(), shifts.next()) else {
                break;
            };
            let texture = self.string(name, 32)?;
            flares.push(Flare {
                texture: resource_name(texture).map_err(|problem| header.error(problem))?,
                size: size.f32(0),
                position: position.f32(0),
                color_shift: shift.vec3(0),
            });
        }
        Ok(Light {
            flare_radius: header.f32(0),
            priority: header.u32(64),
            ambient_only: header.u32(68) != 0,
            dynamic: header.u32(72),
            affect_dynamic: header.u32(76) != 0,
            shadow: header.u32(80) != 0,
            fading: header.u32(88) != 0,
            flares,
        })
    }

    fn emitter(&mut self, pointer: u32) -> Result<Emitter> {
        let header = self.header(pointer, 224)?;
        Ok(Emitter {
            dead_space: header.f32(0),
            blast_radius: header.f32(4),
            blast_length: header.f32(8),
            branch_count: header.u32(12),
            control_point_smoothing: header.u32(16),
            grid: [header.u32(20), header.u32(24)],
            spawn_along_path: header.u32(28) != 0,
            update: match header.string(32, 32) {
                b"Fountain" => EmitterUpdate::Fountain,
                b"Single" => EmitterUpdate::Single,
                b"Explosion" => EmitterUpdate::Explosion,
                b"Lightning" => EmitterUpdate::Lightning,
                other => return Err(header.unknown_word("update", other)),
            },
            shape: match header.string(64, 32) {
                b"Normal" => ParticleShape::Normal,
                b"Linked" => ParticleShape::Linked,
                b"Billboard_to_Local_Z" => ParticleShape::BillboardToLocalZ,
                b"Billboard_to_World_Z" => ParticleShape::BillboardToWorldZ,
                b"Aligned_to_World_Z" => ParticleShape::AlignedToWorldZ,
                b"Aligned_to_Particle_Dir" => ParticleShape::AlignedToParticleDirection,
                b"Motion_Blur" => ParticleShape::MotionBlur,
                other => return Err(header.unknown_word("render", other)),
            },
            // Any other word adds light (K1 0x0049caa0).
            blend: match header.string(96, 32).to_ascii_lowercase().as_slice() {
                b"normal" => Blend::Normal,
                b"punch-through" | b"punchthrough" => Blend::PunchThrough,
                _ => Blend::Lighten,
            },
            texture: header.name(128, 32)?,
            chunk: header.name(160, 16)?,
            two_sided: header.u32(176) != 0,
            looping: header.u32(180) != 0,
            render_order: header.u16(184),
            frame_blending: header.u8(186) != 0,
            depth_texture: header.name(187, 32)?,
            flags: EmitterFlags(header.u32(220)),
        })
    }

    fn mesh(&mut self, game: Game, pointer: u32, node_type: u16) -> Result<Mesh> {
        let (length, vertices_at) = match game {
            Game::K1 => (332, 324),
            Game::K2 => (340, 332),
        };
        let header = self.header(pointer, length)?;
        let own = pointer.saturating_add(length as u32);
        let count = usize::from(header.u16(304));
        let faces = self.items(header.u32(8), header.u32(12), 32)?;
        let mut mesh = Mesh {
            kind: MeshKind::Rigid,
            positions: Vec::new(),
            normals: Vec::new(),
            texture_coordinates: Vec::new(),
            lightmap_coordinates: Vec::new(),
            tangents: Vec::new(),
            triangles: Vec::with_capacity(faces.len()),
            faces: Vec::with_capacity(faces.len()),
            min: header.vec3(20),
            max: header.vec3(32),
            diffuse: header.vec3(60),
            ambient: header.vec3(72),
            transparency_hint: header.u32(84),
            texture: header.name(88, 32)?,
            lightmap: if header.u8(308) != 0 { header.name(120, 32)? } else { None },
            scroll: (header.u32(232) != 0).then(|| UvScroll {
                direction: Vec2::new(header.f32(236), header.f32(240)),
                jitter: header.f32(244),
                jitter_speed: header.f32(248),
            }),
            rotate_texture: header.u8(309) != 0,
            background: header.u8(310) != 0,
            shadow: header.u8(311) != 0,
            beaming: header.u8(312) != 0,
            render: header.u8(313) != 0,
            dirt: (game == Game::K2 && header.u8(314) != 0)
                .then(|| Dirt { texture: header.u16(316), coordinates: header.u16(318) }),
            hidden_in_holograms: game == Game::K2 && header.u8(320) != 0,
        };
        if node_type == 0x821 {
            self.blade(own, count, &mut mesh)?;
            return Ok(mesh);
        }
        for face in faces {
            let triangle = [face.u16(26), face.u16(28), face.u16(30)];
            if triangle.iter().any(|vertex| usize::from(*vertex) >= count) {
                return Err(face.error(format!("a triangle uses the vertices {triangle:?} of {count}")));
            }
            mesh.triangles.push(triangle);
            mesh.faces.push(Face {
                normal: face.vec3(0),
                distance: face.f32(12),
                surface: face.u32(16),
                neighbours: [20, 22, 24].map(|at| Some(face.u16(at)).filter(|face| *face != u16::MAX)),
            });
        }
        let stride = header.u32(252) as usize;
        let vertices = Vertices { bytes: self.vertices(header.u32(vertices_at), count, stride)?, stride };
        if count > 0 {
            let column = |at, length| vertices.column(&header, header.u32(at), length);
            mesh.positions = column(260, 12)?.map(|v| Vec3::from_array(floats(v))).collect();
            mesh.normals = column(264, 12)?.map(|v| Vec3::from_array(floats(v))).collect();
            mesh.texture_coordinates = column(272, 8)?.map(|v| Vec2::from_array(floats(v))).collect();
            mesh.lightmap_coordinates = column(276, 8)?.map(|v| Vec2::from_array(floats(v))).collect();
            mesh.tangents = column(288, 36)?
                .map(|v| TangentFrame {
                    along_v: Vec3::from_array(floats(v)),
                    against_u: Vec3::from_array(floats(&v[12..])),
                    normal: Vec3::from_array(floats(&v[24..])),
                })
                .collect();
            if mesh.positions.is_empty() || mesh.normals.is_empty() {
                return Err(header.error("vertices without a position or normal"));
            }
        }
        mesh.kind = match node_type {
            0x061 => MeshKind::Skin(self.skin(own, &vertices)?),
            0x121 => MeshKind::Dangly(self.dangly(own, count)?),
            0x221 => MeshKind::Walkmesh(self.face_boxes(own, mesh.triangles.len())?),
            _ => MeshKind::Rigid,
        };
        Ok(mesh)
    }

    fn skin(&mut self, pointer: u32, vertices: &Vertices<'a>) -> Result<Skin> {
        let header = self.header(pointer, 100)?;
        // For every node, which number the vertices use for it, or -1.
        let numbers = self.items(header.u32(20), header.u32(24), 4)?;
        let rotations = self.items(header.u32(28), header.u32(32), 16)?;
        let translations = self.items(header.u32(40), header.u32(44), 12)?;
        let mut bones: Vec<Option<SkinBone>> = Vec::new();
        for (node, ((number, rotation), translation)) in numbers.zip(rotations).zip(translations).enumerate() {
            let number = number.f32(0);
            if number < 0.0 {
                continue;
            }
            let number = Some(number as usize)
                .filter(|index| *index < 256 && *index as f32 == number)
                .ok_or_else(|| header.error(format!("a bone with the number {number}")))?;
            if bones.len() <= number {
                bones.resize(number + 1, None);
            }
            bones[number] = Some(SkinBone { node, rotation: rotation.quat(0), translation: translation.vec3(0) });
        }
        let bones =
            bones.into_iter().collect::<Option<Vec<_>>>().ok_or_else(|| header.error("a bone's number is left out"))?;
        let weights = vertices.column(&header, header.u32(12), 16)?;
        let joints = vertices.column(&header, header.u32(16), 16)?;
        let mut skin = Skin { joints: Vec::new(), weights: Vec::new(), bones };
        for (weights, joints) in weights.zip(joints) {
            let mut weights = floats::<4>(weights);
            let joints = floats::<4>(joints)
                .map(|joint| Some(joint as usize).filter(|index| *index < skin.bones.len() && *index as f32 == joint));
            for (weight, joint) in weights.iter_mut().zip(joints) {
                if joint.is_none() {
                    *weight = 0.0;
                }
            }
            skin.weights.push(weights);
            skin.joints.push(joints.map(|joint| joint.map_or(0, |index| index as u8)));
        }
        Ok(skin)
    }

    fn dangly(&mut self, pointer: u32, count: usize) -> Result<Dangly> {
        let header = self.header(pointer, 28)?;
        let constraints: Vec<_> = self.items(header.u32(0), header.u32(4), 4)?.map(|item| item.f32(0)).collect();
        if constraints.len() != count {
            return Err(header.error(format!("{} constraints for {count} vertices", constraints.len())));
        }
        Ok(Dangly { constraints, displacement: header.f32(12), tightness: header.f32(16), period: header.f32(20) })
    }

    fn face_boxes(&mut self, pointer: u32, triangles: usize) -> Result<Vec<FaceBox>> {
        let root = self.header(pointer, 4)?.u32(0);
        let mut boxes: Vec<FaceBox> = Vec::new();
        // Each box is written before its children, which then enter their places into it.
        let mut open = vec![(root, None)];
        while let Some((pointer, parent)) = open.pop() {
            let header = self.header(pointer, 40)?;
            let index = boxes.len() as u32;
            if let Some((parent, side)) = parent
                && let FaceBoxContent::Boxes(children) = &mut boxes[parent as usize].content
            {
                children[side as usize] = index;
            }
            let content = match (header.u32(24), header.u32(28), header.u32(32)) {
                (0, 0, triangle) if (triangle as usize) < triangles => FaceBoxContent::Triangle(triangle),
                (left, right, _) if left != 0 && right != 0 => {
                    open.push((right, Some((index, 1))));
                    open.push((left, Some((index, 0))));
                    FaceBoxContent::Boxes([0; 2])
                }
                other => return Err(header.error(format!("a box of a walkmesh holds {other:?}"))),
            };
            boxes.push(FaceBox { min: header.vec3(0), max: header.vec3(12), content });
        }
        Ok(boxes)
    }

    /// The blade of a lightsaber has its vertices in the MDL file.
    fn blade(&mut self, pointer: u32, count: usize, mesh: &mut Mesh) -> Result<()> {
        // Two crossed planes of two rows with four vertices each: the first 8, and the 8 after the 20 rows of the trail.
        const ROW: u16 = 4;
        const SECOND: u16 = 88;
        const COUNT: usize = 176;
        let header = self.header(pointer, 20)?;
        if count != COUNT {
            return Err(header.error(format!("the blade has {count} vertices instead of {COUNT}")));
        }
        mesh.kind = MeshKind::LightsaberBlade;
        mesh.positions = self.items(header.u32(0), count as u32, 12)?.map(|v| v.vec3(0)).collect();
        mesh.texture_coordinates =
            self.items(header.u32(4), count as u32, 8)?.map(|v| Vec2::new(v.f32(0), v.f32(4))).collect();
        mesh.normals = self.items(header.u32(8), count as u32, 12)?.map(|v| v.vec3(0)).collect();
        let strips = [(0, ROW), (SECOND + ROW, SECOND)];
        mesh.triangles = strips
            .into_iter()
            .flat_map(|(one, other)| (0..ROW - 1).map(move |k| (one + k, other + k)))
            .flat_map(|(a, b)| [[a, b, a + 1], [a + 1, b, b + 1]])
            .collect();
        Ok(())
    }

    /// The names nodes use, by number.
    fn read_names(&mut self, pointer: u32, count: u32) -> Result<Vec<Box<str>>> {
        self.pointers(pointer, count)?.into_iter().map(|name| self.string(name, 64).map(text)).collect()
    }

    /// The bytes up to a zero, `longest` at most.
    fn string(&mut self, pointer: u32, longest: usize) -> Result<&'a [u8]> {
        let mut rest = self.place(pointer)?;
        let bytes = rest.bytes(rest.remaining().min(longest))?;
        Ok(until_zero(bytes))
    }

    fn pointers(&mut self, pointer: u32, count: u32) -> Result<Vec<u32>> {
        Ok(self.items(pointer, count, 4)?.map(|item| item.u32(0)).collect())
    }

    /// `count` items of `size` bytes each.
    fn items(
        &mut self,
        pointer: u32,
        count: u32,
        size: usize,
    ) -> Result<impl ExactSizeIterator<Item = Header<'a>> + use<'a>> {
        let place = if count == 0 { self.mdl.clone() } else { self.place(pointer)? };
        let start = place.offset();
        let length = (count as usize).checked_mul(size).ok_or_else(|| place.error("a count beyond all measure"))?;
        let bytes = if count == 0 { &[] } else { self.block(pointer, length)? };
        Ok(bytes.chunks_exact(size).enumerate().map(move |(i, bytes)| Header { bytes, offset: start + i * size }))
    }

    fn header(&mut self, pointer: u32, length: usize) -> Result<Header<'a>> {
        let offset = self.place(pointer)?.offset();
        Ok(Header { bytes: self.block(pointer, length)?, offset })
    }

    fn block(&mut self, pointer: u32, length: usize) -> Result<&'a [u8]> {
        let mut place = self.place(pointer)?;
        self.count(length, &place)?;
        place.bytes(length)
    }

    fn vertices(&mut self, offset: u32, count: usize, stride: usize) -> Result<&'a [u8]> {
        let mut place = if count == 0 { self.mdx.clone() } else { self.mdx.at(offset as usize)? };
        let length = count.checked_mul(stride).ok_or_else(|| place.error("a size beyond all measure"))?;
        self.count(length, &place)?;
        place.bytes(length)
    }

    fn place(&self, pointer: u32) -> Result<Reader<'a>> {
        self.mdl.at(FIRST_HEADER + pointer as usize)
    }

    fn count(&mut self, length: usize, place: &Reader<'_>) -> Result<()> {
        self.unread =
            self.unread.checked_sub(length).ok_or_else(|| place.error("parts of the file lead back to each other"))?;
        Ok(())
    }
}

/// The vertices of a mesh, one after the other with all their values.
struct Vertices<'a> {
    bytes: &'a [u8],
    stride: usize,
}

impl<'a> Vertices<'a> {
    /// One value of every vertex. Nothing when the file says that the mesh doesn't have it.
    fn column(
        &self,
        header: &Header<'_>,
        offset: u32,
        length: usize,
    ) -> Result<impl ExactSizeIterator<Item = &'a [u8]> + use<'a>> {
        let present = offset != NONE;
        let start = if present { offset as usize } else { 0 };
        if present && start.checked_add(length).is_none_or(|end| end > self.stride) {
            return Err(header.error(format!("a value at {start} of vertices with {} bytes", self.stride)));
        }
        let bytes = if present { self.bytes } else { &[] };
        Ok(bytes.chunks_exact(self.stride.max(1)).map(move |vertex| &vertex[start..start + length]))
    }
}

/// A part of the file whose length is known, read by the place of its fields.
#[derive(Clone, Copy)]
struct Header<'a> {
    bytes: &'a [u8],
    /// Where it lies in the file, for errors.
    offset: usize,
}

impl<'a> Header<'a> {
    fn array<const N: usize>(&self, at: usize) -> [u8; N] {
        std::array::from_fn(|i| self.bytes[at + i])
    }

    fn u8(&self, at: usize) -> u8 {
        self.bytes[at]
    }

    fn u16(&self, at: usize) -> u16 {
        u16::from_le_bytes(self.array(at))
    }

    fn i16(&self, at: usize) -> i16 {
        i16::from_le_bytes(self.array(at))
    }

    fn u32(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.array(at))
    }

    fn f32(&self, at: usize) -> f32 {
        f32::from_le_bytes(self.array(at))
    }

    fn vec3(&self, at: usize) -> Vec3 {
        Vec3::from_array(floats(&self.bytes[at..]))
    }

    /// A rotation with `w` first.
    fn quat(&self, at: usize) -> Quat {
        let [w, x, y, z] = floats(&self.bytes[at..]);
        Quat::from_xyzw(x, y, z, w)
    }

    fn string(&self, at: usize, length: usize) -> &'a [u8] {
        until_zero(&self.bytes[at..at + length])
    }

    fn text(&self, at: usize, length: usize) -> Box<str> {
        text(self.string(at, length))
    }

    /// The name of a resource. Empty and "NULL" stand for none.
    fn name(&self, at: usize, length: usize) -> Result<Option<ResRef>> {
        resource_name(self.string(at, length)).map_err(|problem| self.error(problem))
    }

    fn error(&self, problem: impl Into<std::borrow::Cow<'static, str>>) -> FormatError {
        FormatError { format: "MDL", offset: self.offset, problem: problem.into() }
    }

    fn unknown_word(&self, field: &str, word: &[u8]) -> FormatError {
        self.error(format!("the {field} field of an emitter says {:?}", String::from_utf8_lossy(word)))
    }
}

fn until_zero(bytes: &[u8]) -> &[u8] {
    &bytes[..bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len())]
}

fn text(bytes: &[u8]) -> Box<str> {
    String::from_utf8_lossy(bytes).into()
}

fn resource_name(bytes: &[u8]) -> std::result::Result<Option<ResRef>, String> {
    if bytes.is_empty() || bytes.eq_ignore_ascii_case(b"NULL") {
        return Ok(None);
    }
    ResRef::from_bytes(bytes)
        .map(Some)
        .ok_or_else(|| format!("no resource can be named {:?}", String::from_utf8_lossy(bytes)))
}
