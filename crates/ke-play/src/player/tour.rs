//! A walk through a whole area, to see what goes wrong there.

use ke_frame::StepInput;
use ke_game::module::Stage;
use ke_math::{Vec2, Vec3};

use super::walk::{Stride, Walk, describe, hindrance};
use super::{Hands, Sight};

/// Walks to every point of the area's paths, always to the nearest one that is left.
#[derive(Debug, Default)]
pub(crate) struct Tour {
    /// The points that nobody has been to, unless the area hasn't been looked at yet.
    left: Option<Vec<Vec3>>,
    walk: Option<(Vec3, Walk)>,
    /// How many points the area has, and how many the leader came to.
    pub points: u32,
    pub reached: u32,
    /// Where the leader didn't get to, and why.
    pub missed: Vec<String>,
}

impl Tour {
    /// What the player does in the next step.
    pub fn act(&mut self, sight: Sight<'_>) -> StepInput {
        let mut hands = Hands::default();
        if sight.world.module.stage != Stage::Open || hindrance(sight).is_some() {
            self.walk = None;
            return hands.input;
        }
        let left = self.left.get_or_insert_with(|| {
            let points = sight.content.paths().map(|paths| paths.points.as_slice()).unwrap_or_default();
            points.iter().map(|point| point.position.extend(sight.place().z)).collect()
        });
        self.points = self.points.max(left.len() as u32);
        if self.walk.is_none() {
            let place = sight.place().truncate();
            let distance = |point: &Vec3| (point.truncate() - place).length();
            let nearest = (0..left.len()).min_by(|a, b| distance(&left[*a]).total_cmp(&distance(&left[*b])));
            let Some(nearest) = nearest else { return hands.input };
            let point = left.swap_remove(nearest);
            match Walk::to(point, 0.5, sight) {
                Ok(walk) => self.walk = Some((point, walk)),
                Err(obstacle) => self.missed.push(note(point, &describe(obstacle, sight))),
            }
        }
        if let Some((point, walk)) = &mut self.walk {
            match walk.go_on(sight, &mut hands) {
                Stride::Going => return hands.input,
                Stride::Arrived => self.reached += 1,
                Stride::Stuck => self.missed.push(note(*point, "the leader doesn't get on")),
            }
            self.walk = None;
        }
        hands.input
    }
}

fn note(point: Vec3, problem: &str) -> String {
    let Vec2 { x, y } = point.truncate();
    format!("{x:.1},{y:.1}: {problem}")
}
