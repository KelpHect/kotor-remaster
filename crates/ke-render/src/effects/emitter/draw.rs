use ke_formats::model::{EmitterFlags, ParticleShape};
use ke_math::{Quat, Vec2, Vec3};

use super::look::{Kind, Look};
use super::{Emitter, EmitterValues, Particle, ParticleState, Stage};
use crate::effects::place::{sin_cos, x_axis, y_axis, z_axis};
use crate::effects::quad::{color, picture_borders};
use crate::effects::{Corner, Quad, View};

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
    /// Adds the quads that show the emitter to a list. They are drawn in this order.
    ///
    /// Models that an emitter throws are [`pieces`](Self::pieces) instead.
    pub fn draw(&self, show: &EmitterShow<'_>, view: &View, quads: &mut Vec<Quad>) {
        if self.node.chunk.is_some() || self.is_idle() {
            return;
        }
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
            _ => quads.extend(seen.rev().map(|particle| self.sprite(particle, show, view))),
        }
    }

    /// Adds what is drawn on top of an emitter whose pictures blend into each other, so as to add light. Only the breath
    /// that KOTOR 2 shows in the cold does this.
    pub fn draw_blending(&self, show: &EmitterShow<'_>, view: &View, quads: &mut Vec<Quad>) {
        let values = show.values;
        let (first, last) = (values.first_picture, values.last_picture);
        if !self.node.frame_blending || values.pictures_per_second <= 0.0 || first == last {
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

    /// The models that the emitter throws, where they are and how they are turned (K1 0x00490700). They play their clip
    /// `impact` from their birth on, and get lost with their particle.
    pub fn pieces(&self, share: f32) -> impl Iterator<Item = Piece> {
        let is_chunk = self.node.chunk.is_some();
        self.particles.iter().filter(move |particle| is_chunk && particle.is_seen(share)).map(move |particle| {
            let state = particle.at(share);
            let turn = Quat::from_axis_angle(particle.facing, state.angle);
            Piece { position: state.position, turn, age: state.age }
        })
    }
}

/// A model that an emitter has thrown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// Where it is.
    pub position: Vec3,
    /// How it is turned.
    pub turn: Quat,
    /// How many seconds ago it was thrown.
    pub age: f32,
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
