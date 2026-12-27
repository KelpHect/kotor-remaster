//! A walk through a whole area, to see what goes wrong there.

use ke_frame::StepInput;
use ke_game::module::Stage;
use ke_math::{Vec2, Vec3};

use super::habits::Habits;
use super::talk::Answers;
use super::walk::{Stride, Walk, hindrance};
use super::{Hands, Sight, seconds};
use crate::route::{Choice, Policy};

/// Walks to every point of the area's paths, always to the nearest one that is left, and takes the first reply in every
/// conversation on the way.
#[derive(Debug)]
pub(crate) struct Tour {
    answers: Answers,
    habits: Habits,
    steps: u32,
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
    pub fn new() -> Self {
        let answers = Answers::new(Policy { choice: Choice::First, patient: false });
        Self {
            answers,
            habits: Habits::default(),
            steps: 0,
            left: None,
            walk: None,
            points: 0,
            reached: 0,
            missed: Vec::new(),
        }
    }

    /// What the player does in the next step.
    pub fn act(&mut self, sight: Sight<'_>) -> StepInput {
        let mut hands = Hands::default();
        self.steps += 1;
        self.habits.go_on(false, sight, &mut hands);
        self.habits.choose_company(&[], sight, &mut hands);
        if let Err(problem) = self.answers.go_on(sight.world.dialogue.talk(), &mut hands)
            && !self.missed.contains(&problem)
        {
            self.missed.push(problem);
        }
        if sight.world.module.stage != Stage::Open || hindrance(sight).is_some() {
            if let Some((_, walk)) = &mut self.walk {
                walk.halt();
            }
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
            self.walk = Some((point, Walk::to(point, 0.5)));
        }
        if let Some((point, walk)) = &mut self.walk {
            match walk.go_on(sight, &mut hands, seconds(self.steps)) {
                Stride::Going => return hands.input,
                Stride::Arrived => self.reached += 1,
                Stride::Stuck(problem) => self.missed.push(note(*point, &problem)),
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
