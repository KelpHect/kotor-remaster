//! What is known about the things in the last picture, for whoever lays something over it or points at it.

use ke_assets::{Priority, Shape, ShapePart};
use ke_formats::model::ModelClass;
use ke_frame::ObjectId;
use ke_math::{Affine3, Segment, Vec3};

use super::{Figure, Hook, Scene};

impl Scene {
    /// Where a node of an object's model is, or one of what hangs on it, such as its head. `None` before the model is loaded.
    pub(crate) fn node(&self, object: ObjectId, name: &str) -> Option<Vec3> {
        let mut found: Option<Affine3> = None;
        self.objects.get(&object)?.figure.each(&mut |figure| found = found.or_else(|| figure.node_place(name)));
        Some(found?.translation)
    }

    /// The same for a part of a body. Things put their own name and `_` before that of the node (K1 0x006d42d0).
    pub(crate) fn body_part(&self, object: ObjectId, name: &str) -> Option<Vec3> {
        let of_thing = || {
            let figure = &self.objects.get(&object)?.figure;
            let nodes = &figure.skeleton()?.model().nodes;
            let is_it = |node: &str| node.to_ascii_lowercase().strip_suffix(name).is_some_and(|own| own.ends_with('_'));
            Some(figure.node(nodes.iter().position(|node| is_it(&node.name))?)?.translation)
        };
        self.node(object, name).or_else(of_thing)
    }

    /// Where the weapon in somebody's left or right hand fires.
    pub(crate) fn muzzle(&self, object: ObjectId, is_left: bool) -> Option<Vec3> {
        Some(self.objects.get(&object)?.figure.own_hook(Hook::muzzle(is_left))?.translation)
    }

    /// The middle of the box around an object's model. `None` before the model is loaded.
    pub(crate) fn middle(&self, object: ObjectId) -> Option<Vec3> {
        let figure = &self.objects.get(&object)?.figure;
        figure.loaded().map(|_| figure.middle())
    }

    /// The object whose model a line meets first.
    pub(crate) fn object_at(&self, line: Segment, except: ObjectId) -> Option<ObjectId> {
        let mut line = line;
        let mut first = None;
        for (id, object) in self.objects.iter().filter(|(id, _)| **id != except) {
            object.figure.each(&mut |figure| {
                if let Some(share) = self.meets(figure, &line) {
                    line.to = line.at(share);
                    first = Some(*id);
                }
            });
        }
        first
    }

    /// Where a line ends at something that keeps the camera of the player out: a door, or a thing whose model is marked for it
    /// (K1 0x0044fe00). `None` when nothing is in its way, or not loaded yet.
    pub(crate) fn end(&self, line: Segment) -> Option<Vec3> {
        /// The mark in the subclass of a model.
        const KEEPS_OUT: u8 = 4;
        let mut end = None;
        for object in self.objects.values() {
            let Some((_, skeleton)) = object.figure.loaded() else { continue };
            let model = skeleton.model();
            let keeps_out = match model.class {
                ModelClass::Effect | ModelClass::Tile | ModelClass::Character | ModelClass::Lightsaber => false,
                ModelClass::Placeable => model.subclass & KEEPS_OUT != 0,
                _ => true,
            };
            let line = Segment { to: end.unwrap_or(line.to), ..line };
            if keeps_out && let Some(share) = self.meets(&object.figure, &line) {
                end = Some(line.at(share));
            }
        }
        end
    }

    /// The share of its way at which a line meets a figure.
    fn meets(&self, figure: &Figure, line: &Segment) -> Option<f32> {
        /// Limbs move out of the box around the model at rest, by this share of its size at most.
        const REACH: f32 = 1.5;
        let (model, _) = figure.loaded()?;
        if line.distance(figure.middle()) > model.asset.bounds.radius * figure.scale() * REACH {
            return None;
        }
        let assets = &self.stock.assets;
        let handle = assets.handle::<Shape>(figure.dress().model.as_str());
        let Some(shape) = assets.get(handle).shown() else {
            assets.ask(handle, Priority::Now);
            return None;
        };
        let part = |part: &ShapePart| {
            // The line goes to the triangles, and not the other way round.
            let place = figure.node(part.node as usize)?.inverse();
            let line = Segment { from: place.transform_point3(line.from), to: place.transform_point3(line.to) };
            let corner = |index: u16| part.positions[usize::from(index)];
            let shares = part.triangles.iter().filter_map(|triangle| line.meets(triangle.map(corner)));
            shares.reduce(f32::min)
        };
        shape.parts.iter().filter_map(part).reduce(f32::min)
    }
}
