use ke_formats::model::{Blend, EmitterFlags, ParticleShape};
use ke_math::{Affine3, Quat, Vec2, Vec3};

use super::look::{Kind, Look};
use super::{Emitter, EmitterValues, Particle, ParticleState, Stage};
use crate::effects::place::{sin_cos, x_axis, y_axis, z_axis};
use crate::effects::quad::{color, faces, picture_borders};
use crate::effects::{Corner, Mixing, Quad, QuadList, QuadStyle, STEP, STEPS_PER_SECOND, View};

/// How an emitter is drawn at a moment.
#[derive(Clone, Copy, Debug)]
pub struct EmitterShow<'a> {
    /// Its numbers at that moment.
    pub values: &'a EmitterValues,
    /// How far the moment is on the way from the step before to the last one, from 0 to 1.
    pub share: f32,
    /// How large the model is drawn that it is a part of.
    pub scale: f32,
    /// How much of that model can be seen, from 0 to 1.
    pub opacity: f32,
}

/// The ends of one piece of a strip.
#[derive(Clone, Copy)]
struct Link {
    position: Vec3,
    look: Look,
    picture: i32,
}

impl Emitter {
    /// Adds what shows the emitter to a list.
    ///
    /// Models that an emitter throws are [`pieces`](Self::pieces) instead.
    pub fn draw(&self, show: &EmitterShow<'_>, view: &View, list: &mut QuadList) {
        if self.node.chunk.is_some() || self.is_idle() {
            return;
        }
        let texture = self.node.texture.unwrap_or_default();
        let mixing = match self.node.blend {
            Blend::Normal => Mixing::Over,
            Blend::Lighten => Mixing::Add,
            Blend::PunchThrough => Mixing::Replace,
        };
        list.add(QuadStyle { texture, mixing, has_fog: mixing != Mixing::Add }, |quads| self.fill(show, view, quads));
        if self.node.frame_blending {
            let style = QuadStyle { texture, mixing: Mixing::Add, has_fog: false };
            list.add(style, |quads| self.fill_blending(show, view, quads));
        }
    }

    fn fill(&self, show: &EmitterShow<'_>, view: &View, quads: &mut Vec<Quad>) {
        if let Some(bolt) = &self.bolt {
            for strand in bolt.strands() {
                let count = strand.points.len() as f32;
                let links = strand.points.iter().enumerate().map(|(index, point)| {
                    let mut look = show.values.look(index as f32 / count, Kind::Band);
                    look.half = look.half.map(|half| half * strand.size);
                    let position = point.before.lerp(point.position(), show.share);
                    Link { position, look, picture: point.picture.number }
                });
                self.draw_strip(links, show, view, quads);
            }
            return;
        }
        let seen = self.particles.iter().filter(|particle| particle.is_seen(show.share));
        match self.node.shape {
            ParticleShape::Linked => {
                let links = seen.map(|particle| {
                    let state = particle.at(show.share);
                    let look = show.values.look(show.values.share_of_life(state.age), Kind::Band);
                    Link { position: state.position, look, picture: state.picture }
                });
                self.draw_strip(links, show, view, quads);
            }
            ParticleShape::MotionBlur => quads.extend(seen.map(|particle| self.streak(particle, show, view))),
            // The newest first, so that the old ones are on top.
            _ => {
                let sprites = seen.rev().map(|particle| self.sprite(particle, show, view));
                quads.extend(sprites.filter(|sprite| self.node.two_sided || faces(sprite, view.eye)));
            }
        }
    }

    /// What is drawn on top of an emitter whose pictures blend into each other. Only the breath that KOTOR 2 shows in the
    /// cold has this.
    fn fill_blending(&self, show: &EmitterShow<'_>, view: &View, quads: &mut Vec<Quad>) {
        let values = show.values;
        let (first, last) = (values.first_picture, values.last_picture);
        if values.pictures_per_second <= 0.0 || first == last {
            return;
        }
        let step = if last > first { 1 } else { -1 };
        let borders = [first.min(last) as i32, first.max(last) as i32];
        let is_there = |number: i32| (borders[0]..=borders[1]).contains(&number);
        for particle in self.particles.iter().filter(|particle| particle.is_seen(show.share)).rev() {
            let state = particle.at(show.share);
            let over = particle.picture.progress(state.age, values).clamp(0.0, 1.0);
            let number = state.picture;
            // The next picture, the one before, the one after the next, and once more this one.
            let parts = [
                (number + step, over * 0.5),
                (number - step, (1.0 - over) * 0.5),
                (number + 2 * step, over * 0.25),
                (number, (1.0 - over) * 0.25),
            ];
            for (picture, opacity) in parts.into_iter().filter(|(picture, _)| is_there(*picture)) {
                let part = EmitterShow { opacity: show.opacity * opacity, ..*show };
                quads.push(self.sprite_of(particle, &ParticleState { picture, ..state }, &part, view));
            }
        }
    }

    fn sprite(&self, particle: &Particle, show: &EmitterShow<'_>, view: &View) -> Quad {
        // The pictures around this one add the other half.
        let opacity = if self.node.frame_blending { 0.5 } else { 1.0 };
        let show = EmitterShow { opacity: show.opacity * opacity, ..*show };
        self.sprite_of(particle, &particle.at(show.share), &show, view)
    }

    /// A flat picture (K1 0x0048f040).
    fn sprite_of(&self, particle: &Particle, state: &ParticleState, show: &EmitterShow<'_>, view: &View) -> Quad {
        let mut look = show.values.look(show.values.share_of_life(state.age), Kind::Sprite);
        let is_splat = self.has(EmitterFlags::SPLAT);
        if is_splat {
            // Drops have one size while they fly and another where they have landed.
            let size = &show.values.size;
            let [width, height] = if particle.rests { size.end } else { size.start };
            look.half = [width, if height != 0.0 { height } else { width }];
        }
        let (x, y) = self.axes(particle, state.angle, is_splat, show.share, view);
        let (x, y) = (x * (look.half[0] * show.scale), y * (look.half[1] * show.scale));
        let [left, lower, right, upper] = picture_borders(state.picture, self.node.grid);
        let color = color(look.color, look.alpha * show.opacity, f32::round_ties_even);
        let corner = |position, u, v| Corner { position, color, uv: Vec2::new(u, v) };
        let at = state.position;
        [
            corner(at - x - y, left, lower),
            corner(at + x - y, right, lower),
            corner(at + x + y, right, upper),
            corner(at - x + y, left, upper),
        ]
    }

    /// The directions of a sprite's width and height.
    fn axes(&self, particle: &Particle, angle: f32, is_splat: bool, share: f32, view: &View) -> (Vec3, Vec3) {
        let shape = self.node.shape;
        if shape == ParticleShape::AlignedToParticleDirection {
            return (x_axis(particle.turn), z_axis(particle.turn));
        }
        let (across, along, facing) = match shape {
            ParticleShape::BillboardToWorldZ => (Vec3::X, Vec3::Y, Vec3::Z),
            ParticleShape::BillboardToLocalZ => {
                let now = self.place.map_or(Quat::IDENTITY, |place| place.turn);
                let turn = self.previous.turn.lerp(now, share);
                (x_axis(turn), y_axis(turn), z_axis(turn))
            }
            _ => (view.right, view.up, view.back),
        };
        let (sine, cosine) = sin_cos(angle);
        let x = if particle.rests {
            x_axis(particle.turn) * cosine + y_axis(particle.turn) * sine
        } else {
            across * cosine + along * sine
        };
        let y = if shape == ParticleShape::AlignedToWorldZ {
            if view.up.z < 0.0 { Vec3::NEG_Z } else { Vec3::Z }
        } else if is_splat {
            particle.facing.cross(x)
        } else {
            facing.cross(x)
        };
        (x, y)
    }

    /// A picture that is drawn out from where a particle is to where it was (K1 0x00490820).
    fn streak(&self, particle: &Particle, show: &EmitterShow<'_>, view: &View) -> Quad {
        let state = particle.at(show.share);
        let look = show.values.look(show.values.share_of_life(state.age), Kind::Band);
        let way = state.position - state.tail;
        let (length, across, along) = directions(way, view);
        // One that is shorter than wide doesn't fade. Without a length it counts as a metre long.
        let fade = (2.0 * look.half[0] / if length > 0.0 { length } else { 1.0 }).min(1.0);
        let side = across * (2.0 * look.half[0] * show.scale);
        let end = along * (0.5 * look.half[1] * show.scale);
        let [left, lower, right, upper] = picture_borders(state.picture, self.node.grid);
        let [front, back] = [1.0, fade].map(|fade| color(look.color, look.alpha * show.opacity * fade, f32::trunc));
        let corner = |position, color, u, v| Corner { position, color, uv: Vec2::new(u, v) };
        [
            corner(state.position + side + end, front, right, upper),
            corner(state.position - side + end, front, left, upper),
            corner(state.tail - side - end, back, left, lower),
            corner(state.tail + side - end, back, right, lower),
        ]
    }

    /// A band through some points (K1 0x00495b20). Every piece has the look of its first point, and shows a whole picture.
    fn draw_strip(
        &self,
        links: impl Iterator<Item = Link>,
        show: &EmitterShow<'_>,
        view: &View,
        quads: &mut Vec<Quad>,
    ) {
        let mut links = links.peekable();
        let mut start: Option<[Vec3; 2]> = None;
        while let (Some(link), Some(next)) = (links.next(), links.peek()) {
            let (_, across, along) = directions(next.position - link.position, view);
            let side = across * (2.0 * link.look.half[0] * show.scale);
            let end = along * (0.5 * link.look.half[1] * show.scale);
            let color = color(link.look.color, link.look.alpha * show.opacity, f32::trunc);
            let [left, lower, right, upper] = picture_borders(link.picture, self.node.grid);
            let corner = |position, u, v| Corner { position, color, uv: Vec2::new(u, v) };
            // A piece goes on where the one before it ends.
            let [from_right, from_left] = start.unwrap_or([link.position + side - end, link.position - side - end]);
            let [to_right, to_left] = [next.position + side + end, next.position - side + end];
            quads.push([
                corner(from_right, right, lower),
                corner(to_right, right, upper),
                corner(to_left, left, upper),
                corner(from_left, left, lower),
            ]);
            start = Some([to_right, to_left]);
        }
    }

    /// The models that the emitter throws. Each plays its clip `impact` from its birth on, and is gone with its particle
    /// (K1 0x00490700).
    ///
    /// `share` is 0 for the step before and 1 for the last one. Up to 2 the pieces go on to where the next step will bring
    /// them.
    pub fn pieces(&self, share: f32) -> impl Iterator<Item = Piece> {
        let is_chunk = self.node.chunk.is_some();
        self.particles.iter().filter(move |particle| is_chunk && particle.is_seen(share)).map(move |particle| {
            let place = |share: f32| {
                let state = particle.at(share);
                let ahead = if particle.rests { 0.0 } else { (share - 1.0).max(0.0) * STEP };
                let turn = Quat::from_axis_angle(particle.facing, state.angle);
                Affine3::from_rotation_translation(turn, state.position + particle.velocity * ahead)
            };
            let step = share.floor();
            let places = [share, step, step + 1.0].map(place);
            let steps = (particle.now.age * f32::from(STEPS_PER_SECOND)).round() as u64;
            Piece { number: particle.number, places, steps }
        })
    }
}

/// A model that an emitter has thrown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// Which of all that the emitter has thrown.
    pub number: u32,
    /// Where it is at the moment, and in the steps before and after it.
    pub places: [Affine3; 3],
    /// How many steps before the emitter's last one it was thrown.
    pub steps: u64,
}

impl Particle {
    /// Whether it is there at a moment between the last two steps.
    fn is_seen(&self, share: f32) -> bool {
        self.stage != if share < 1.0 { Stage::New } else { Stage::Gone }
    }

    fn at(&self, share: f32) -> ParticleState {
        use std::f32::consts::{PI, TAU};
        let (before, now) = (&self.before, &self.now);
        if share >= 1.0 {
            return *now;
        }
        // Both can start again from 0 in between.
        let older = (now.age - before.age).max(0.0);
        let spun = now.angle - before.angle;
        let spun = if spun.abs() > PI { spun - TAU.copysign(spun) } else { spun };
        ParticleState {
            position: before.position.lerp(now.position, share),
            tail: before.tail.lerp(now.tail, share),
            age: before.age + older * share,
            angle: before.angle + spun * share,
            picture: before.picture,
        }
    }
}

/// How long a way looks in the picture, and the directions across and along it there. One that points at the camera goes up.
fn directions(way: Vec3, view: &View) -> (f32, Vec3, Vec3) {
    let (x, y) = (way.dot(view.right), way.dot(view.up));
    let length = (x * x + y * y).sqrt();
    if length <= 1e-5 {
        return (length, view.right, view.up);
    }
    let (x, y) = (x / length, y / length);
    (length, view.right * y - view.up * x, view.right * x + view.up * y)
}

#[cfg(test)]
mod tests {
    use ke_formats::model::EmitterUpdate;
    use ke_formats::model::{self};

    use super::*;
    use crate::effects::emitter::tests::{input, node, values};
    use crate::effects::{Phases, Placement, Surfaces, Surroundings, Wind};

    /// A camera 5 m in front of the origin that looks along Y.
    fn view() -> View {
        View::new(Vec3::new(0.0, -5.0, 0.0), Vec3::Y, Vec3::Z)
    }

    /// Runs an emitter that moves from place to place, one in each step.
    fn run(node: &model::Emitter, values: &EmitterValues, places: &[Placement]) -> Emitter {
        let (wind, surfaces) = (Wind::new(0, 1), Surfaces::default());
        let around = Surroundings { eye: view().eye, sight: &[], wind: &wind, surfaces: &surfaces };
        let mut emitter = Emitter::new(node, 1);
        for place in places {
            emitter.step(&crate::effects::EmitterInput { place: *place, ..input(values) }, &around);
        }
        emitter
    }

    fn quads(emitter: &Emitter, values: &EmitterValues, share: f32, view: &View) -> Vec<Quad> {
        let mut list = QuadList::default();
        emitter.draw(&EmitterShow { values, share, scale: 1.0, opacity: 1.0 }, view, &mut list);
        list.quads().to_vec()
    }

    #[track_caller]
    fn assert_corners(quad: &Quad, corners: [[f32; 3]; 4]) {
        for (corner, expected) in quad.iter().zip(corners) {
            assert!(
                corner.position.distance(expected.into()) < 1e-5,
                "{:?} is not {corners:?}",
                quad.map(|c| c.position)
            );
        }
    }

    fn still() -> EmitterValues {
        EmitterValues { velocity: 0.0, life: -1.0, ..values() }
    }

    const HERE: Placement = Placement::ORIGIN;

    #[test]
    fn a_sprite_faces_the_camera_and_spins_against_the_clock() {
        let node = node(EmitterUpdate::Single, ParticleShape::Normal, EmitterFlags::default());
        let node = model::Emitter { grid: [2, 2], ..node };
        let picture = EmitterValues { first_picture: 1.0, last_picture: 1.0, ..still() };
        let quad = quads(&run(&node, &picture, &[HERE]), &picture, 1.0, &view())[0];
        assert_corners(&quad, [[-0.1, 0.0, -0.1], [0.1, 0.0, -0.1], [0.1, 0.0, 0.1], [-0.1, 0.0, 0.1]]);
        assert_eq!(quad.map(|corner| corner.uv.to_array()), [[0.5, 0.5], [1.0, 0.5], [1.0, 1.0], [0.5, 1.0]]);
        assert!(quad.iter().all(|corner| corner.color == [255; 4]));
        // A quarter of a turn in one step.
        let spinning = EmitterValues { rotation: 60.0 * std::f32::consts::FRAC_PI_2, ..still() };
        let quad = quads(&run(&node, &spinning, &[HERE; 2]), &spinning, 1.0, &view())[0];
        assert_corners(&quad, [[0.1, 0.0, -0.1], [0.1, 0.0, 0.1], [-0.1, 0.0, 0.1], [-0.1, 0.0, -0.1]]);
    }

    #[test]
    fn shapes_lie_as_their_names_say() {
        let turned = Placement { turn: Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), ..HERE };
        let values = EmitterValues { size: Phases { start: [2.0, 4.0], ..still().size }, ..still() };
        let above = View::new(Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Z, Vec3::Y);
        let quads = |shape, view: &View| {
            let node = node(EmitterUpdate::Single, shape, EmitterFlags::default());
            quads(&run(&node, &values, &[turned]), &values, 1.0, view)
        };
        let flat = [[-1.0, -2.0, 0.0], [1.0, -2.0, 0.0], [1.0, 2.0, 0.0], [-1.0, 2.0, 0.0]];
        assert_corners(&quads(ParticleShape::BillboardToWorldZ, &above)[0], flat);
        let below = View { eye: Vec3::NEG_Z, ..above };
        assert!(quads(ParticleShape::BillboardToWorldZ, &below).is_empty(), "only one side is drawn");
        // The Z axis of the emitter goes along -Y, and its Y axis goes up.
        let upright = [[-1.0, 0.0, -2.0], [1.0, 0.0, -2.0], [1.0, 0.0, 2.0], [-1.0, 0.0, 2.0]];
        assert_corners(&quads(ParticleShape::BillboardToLocalZ, &view())[0], upright);
        // One that is aligned with the way of its particles stands along it: its height goes where they fly.
        let along = quads(ParticleShape::AlignedToParticleDirection, &below);
        assert_corners(&along[0], [[-1.0, 2.0, 0.0], [1.0, 2.0, 0.0], [1.0, -2.0, 0.0], [-1.0, -2.0, 0.0]]);
    }

    #[test]
    fn a_streak_goes_from_where_a_particle_is_to_where_it_was_and_fades() {
        let node = node(EmitterUpdate::Fountain, ParticleShape::MotionBlur, EmitterFlags::default());
        // 6 m/s to the right, with an end that never follows. A quarter has the brightness of a third.
        let color = Phases { start: Vec3::splat(0.334), ..values().color };
        let values = EmitterValues { velocity: 6.0, blur_length: 1e9, color, life: -1.0, birth_rate: 1.0, ..values() };
        let right = Placement { turn: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2), ..HERE };
        // The first one is born when a second is over.
        let emitter = run(&node, &values, &[right; 61 + 10]);
        let quad = quads(&emitter, &values, 1.0, &view())[0];
        // It is 1 m long and twice as wide as its size, and sticks out by a quarter of its height at each end.
        assert_corners(&quad, [[1.05, 0.0, -0.2], [1.05, 0.0, 0.2], [-0.05, 0.0, 0.2], [-0.05, 0.0, -0.2]]);
        assert_eq!(
            quad.map(|corner| corner.color[3]),
            [255, 255, 51, 51],
            "a fifth, as it is five times as long as wide"
        );
        assert_eq!(quad[0].color[0], 85, "cut off and not rounded");
        assert_eq!(quad.map(|corner| corner.uv.to_array()), [[1.0, 1.0], [0.0, 1.0], [0.0, 0.0], [1.0, 0.0]]);
    }

    #[test]
    fn a_strip_joins_its_points() {
        let node = node(EmitterUpdate::Fountain, ParticleShape::Linked, EmitterFlags::default());
        let at = |x: f32| Placement { position: Vec3::new(x, 0.0, 0.0), ..HERE };
        let values = still();
        let quads = quads(&run(&node, &values, &[at(0.0), at(1.0), at(3.0)]), &values, 1.0, &view());
        assert_eq!(quads.len(), 2, "three points");
        assert_corners(&quads[0], [[-0.05, 0.0, -0.2], [1.05, 0.0, -0.2], [1.05, 0.0, 0.2], [-0.05, 0.0, 0.2]]);
        assert_corners(&quads[1], [[1.05, 0.0, -0.2], [3.05, 0.0, -0.2], [3.05, 0.0, 0.2], [1.05, 0.0, 0.2]]);
        assert_eq!(quads[1].map(|corner| corner.uv.to_array()), [[1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0]]);
    }

    #[test]
    fn between_two_steps_things_are_on_their_way() {
        let node = node(EmitterUpdate::Fountain, ParticleShape::Normal, EmitterFlags::default());
        // One in every step, which lives for two.
        let values = EmitterValues { life: 0.02, velocity: 6.0, birth_rate: 60.0, ..values() };
        let emitter = run(&node, &values, &[HERE; 6]);
        let heights = |share| {
            let quads = quads(&emitter, &values, share, &view());
            quads.iter().map(|quad| ((quad[0].position.z + quad[2].position.z) * 50.0).round()).collect::<Vec<f32>>()
        };
        let after_last = heights(1.0);
        assert_eq!(after_last, [0.0, 10.0, 20.0], "the newest is drawn first");
        // The one born in the last step isn't there before its end, and the one that died is on its place of before.
        assert_eq!(heights(0.0), after_last);
        assert_eq!(heights(0.5), [5.0, 15.0, 20.0]);
    }

    #[test]
    fn drops_have_another_size_on_the_ground() {
        let flags = EmitterFlags::SPLAT | EmitterFlags::BOUNCE;
        let node = node(EmitterUpdate::Fountain, ParticleShape::Normal, flags);
        let size = Phases { start: [0.5, 1.0], middle: [9.0, 9.0], end: [3.0, 0.0] };
        let values = EmitterValues { size, ..still() };
        let mut emitter = run(&node, &values, &[HERE]);
        let above = View::new(Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Z, Vec3::Y);
        let corners =
            |emitter: &Emitter| quads(emitter, &values, 1.0, &above)[0].map(|corner| corner.position.to_array());
        // They lie across the way they fly, here upwards.
        assert_eq!(corners(&emitter), [[-0.5, -1.0, 0.0], [0.5, -1.0, 0.0], [0.5, 1.0, 0.0], [-0.5, 1.0, 0.0]]);
        emitter.particles[0].rests = true;
        assert_eq!(corners(&emitter), [[-3.0, -3.0, 0.0], [3.0, -3.0, 0.0], [3.0, 3.0, 0.0], [-3.0, 3.0, 0.0]]);
    }

    #[test]
    fn pictures_that_blend_add_the_ones_around_them() {
        let node = node(EmitterUpdate::Single, ParticleShape::Normal, EmitterFlags::default());
        let node = model::Emitter { frame_blending: true, grid: [4, 4], ..node };
        let values = EmitterValues { last_picture: 15.0, pictures_per_second: 6.0, life: 9.0, ..values() };
        let values = EmitterValues { velocity: 0.0, ..values };
        // 10 steps for a picture: picture 1 is half over.
        let emitter = run(&node, &values, &[HERE; 16]);
        let mut list = QuadList::default();
        emitter.draw(&EmitterShow { values: &values, share: 1.0, scale: 1.0, opacity: 1.0 }, &view(), &mut list);
        let looks: Vec<(f32, u8)> = list.quads().iter().map(|quad| (quad[0].uv.x * 4.0, quad[0].color[3])).collect();
        assert_eq!(looks, [(1.0, 128), (2.0, 64), (0.0, 64), (3.0, 32), (1.0, 32)]);
        let runs: Vec<_> =
            list.runs().iter().map(|run| (run.style.mixing, run.style.has_fog, run.quads.len())).collect();
        assert_eq!(runs, [(Mixing::Over, true, 1), (Mixing::Add, false, 4)]);
    }

    #[test]
    fn thrown_models_fly_like_particles() {
        let node = node(EmitterUpdate::Fountain, ParticleShape::Normal, EmitterFlags::default());
        let node = model::Emitter { chunk: ke_formats::ResRef::new("rubble"), ..node };
        let values = EmitterValues { velocity: 6.0, rotation: 6.0, ..values() };
        let emitter = run(&node, &values, &[HERE; 3]);
        assert!(quads(&emitter, &values, 1.0, &view()).is_empty());
        // In a step they rise by 10 cm.
        for (share, heights) in [(0.25, [0.125, 0.1, 0.2]), (1.0, [0.2, 0.2, 0.3]), (1.5, [0.25, 0.2, 0.3])] {
            let first = emitter.pieces(share).next().expect("there are some");
            assert_eq!((first.number, first.steps), (1, 2));
            for (place, height) in first.places.iter().zip(heights) {
                assert!(place.translation.distance(Vec3::Z * height) < 1e-6, "{share}: {:?}", place.translation);
            }
        }
        let numbers: Vec<u32> = emitter.pieces(1.0).map(|piece| piece.number).collect();
        assert_eq!(numbers, [1, 2, 3]);
        let [now, ..] = emitter.pieces(1.0).next().expect("there are some").places;
        assert!(now.transform_vector3(Vec3::X).distance(Vec3::new(0.2_f32.cos(), 0.2_f32.sin(), 0.0)) < 1e-6);
    }
}
