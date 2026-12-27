use ke_anim::{Moment, Pose, STEPS_PER_SECOND};
use ke_formats::ResRef;
use ke_frame::{Camera, Motion, RaiseAxis, StageClip, StageModel};
use ke_math::{Affine3, Mat3, Quat, Vec3};

use super::figure::{Dress, Figure, Piece, Stance};
use super::{Stock, in_order};

/// A stage of the interface with its models. There is no area around it: only the lights of the models shine (K1
/// 0x00458790).
#[derive(Debug, Default)]
pub(crate) struct Stage {
    figures: Vec<Figure>,
    camera: Option<Camera>,
    /// The moment that it shows, in the steps of its clock.
    moment: Moment,
}

/// The time on a stage. Its clips say for how long they have been playing, so it begins with the oldest of them.
#[derive(Clone, Copy, Debug)]
struct Clock {
    /// How many steps of the game have gone by since then.
    steps: f32,
}

impl Clock {
    /// The number of the step with which it begins.
    const START: u64 = 1 << 32;

    fn new(stage: &ke_frame::Stage) -> Self {
        let clips = stage.models.iter().flat_map(|model| &model.clips);
        Self { steps: clips.map(|clip| clip.seconds).fold(0.0, f32::max) * f32::from(STEPS_PER_SECOND) }
    }

    fn moment(self) -> Moment {
        Moment { step: Self::START + self.steps as u64, fraction: self.steps.fract() }
    }

    /// The step in which something began that has been going on for so many seconds, and what is missing at its start, in
    /// seconds.
    fn since(self, seconds: f32) -> (u64, f32) {
        let start = self.steps - seconds * f32::from(STEPS_PER_SECOND);
        (Self::START + start as u64, -start.fract() / f32::from(STEPS_PER_SECOND))
    }
}

impl Stage {
    /// Puts the models on the stage, and takes others off.
    pub(super) fn cast(&mut self, stage: &ke_frame::Stage, stock: &mut Stock) {
        let dress = |model: &StageModel| Dress {
            model: ResRef::new(&model.model).unwrap_or_default(),
            texture: model.texture,
            ..Dress::default()
        };
        self.figures.drain(stage.models.len().min(self.figures.len())..).for_each(|mut figure| figure.leave(stock));
        for (place, model) in stage.models.iter().enumerate() {
            let dress = dress(model);
            match self.figures.get_mut(place) {
                Some(figure) if *figure.dress() == dress => {}
                Some(figure) => std::mem::replace(figure, Figure::new(dress, stock)).leave(stock),
                None => self.figures.push(Figure::new(dress, stock)),
            }
            self.figures[place].wear(&model.attachments, stock);
        }
    }

    pub(super) fn update(&mut self, stock: &mut Stock) {
        self.figures.iter_mut().for_each(|figure| figure.update(stock));
    }

    /// Brings the models to the moment that the stage shows, with their lights.
    pub(super) fn pose(&mut self, stage: &ke_frame::Stage, stock: &mut Stock) {
        stock.lamps.clear();
        let clock = Clock::new(stage);
        self.moment = clock.moment();
        for (place, model) in stage.models.iter().enumerate() {
            let turn = Affine3::from_rotation_translation(Quat::from_rotation_z(model.turn.to_radians()), Vec3::ZERO);
            let hook = model.stands_on.as_ref();
            let hook = hook.and_then(|hook| self.figures.get(hook.model)?.node_place(&hook.node));
            let stands_at = hook.map_or(Affine3::IDENTITY, |hook| ke_anim::attach(&hook)) * turn;
            let figure = &mut self.figures[place];
            let motions = motions(&model.clips, clock, figure);
            figure.pose(&Stance { motions: &motions, ..Stance::at(stands_at, clock.moment()) }, stock);
        }
        let lamps = std::mem::take(&mut stock.lamps);
        // The lamps have had their time to come up.
        self.figures.iter_mut().for_each(|figure| figure.light(&lamps, Vec3::ZERO, 1.0, stock));
        stock.lamps = lamps;
        self.camera = self.look(&stage.camera);
    }

    /// The camera, once the model with its node is loaded.
    fn look(&self, camera: &ke_frame::StageCamera) -> Option<Camera> {
        let node = self.figures.get(camera.model)?.node_place(&camera.node)?;
        // It looks against the third axis of its node, and the second is up.
        let [_, up, back] = node.matrix3.to_cols().map(Vec3::normalize_or_zero);
        let raise = camera.raise.map_or(Vec3::ZERO, |raise| {
            let way = if raise.along == RaiseAxis::Stage { Vec3::Z } else { up };
            way * self.figures.get(raise.by).map_or(0.0, height)
        });
        Some(Camera {
            eye: node.translation + raise,
            forward: -back,
            up,
            field_of_view: camera.field_of_view,
            ..Camera::default()
        })
    }

    pub(crate) fn camera(&self) -> Option<Camera> {
        self.camera
    }

    /// The moment that it shows. Its steps go on with the clips, and begin anew with others.
    pub(crate) fn moment(&self) -> Moment {
        self.moment
    }

    /// Everything on it.
    pub(crate) fn figures(&self) -> Vec<&Figure> {
        let mut figures = Vec::new();
        self.figures.iter().for_each(|figure| figure.each_placed(&mut |figure| figures.push(figure)));
        figures
    }

    /// Everything on it, and where that is in a whole step.
    pub(crate) fn figures_in(&self, step: u64) -> Vec<(&Figure, Affine3)> {
        let mut figures = Vec::new();
        let mut add = |figure, place| figures.push((figure, place));
        self.figures.iter().for_each(|figure| figure.each_in(step, figure.place(), &mut add));
        figures
    }

    /// What is seen of the models, in the order in which it is drawn.
    pub(super) fn pieces(&self, stock: &Stock) -> Vec<Piece> {
        let eye = self.camera.map_or(Vec3::ZERO, |camera| camera.eye);
        let mut figures = Vec::new();
        let mut add = |figure| figures.push(figure);
        self.figures.iter().for_each(|figure| figure.each(&mut add));
        in_order(figures, eye).into_iter().flat_map(|figure| figure.moving_pieces(stock)).collect()
    }

    pub(super) fn leave(self, stock: &mut Stock) {
        self.figures.into_iter().for_each(|mut figure| figure.leave(stock));
    }
}

/// The clips of a stage as those of the game. Each takes the place of the one before it.
fn motions(clips: &[StageClip], clock: Clock, figure: &Figure) -> Vec<Motion> {
    let Some(skeleton) = figure.skeleton() else { return Vec::new() };
    let find = |name: &str| {
        // A model without the clip plays nothing, not even its clip `default`.
        let known = skeleton.find_clip(name).map(|id| skeleton.clip(id));
        known.filter(|known| known.name.eq_ignore_ascii_case(name))
    };
    let mut motions: Vec<Motion> = Vec::with_capacity(clips.len());
    for (clip, seconds) in begun(clips, |name| Some(find(name)?.length)) {
        let (since, from) = clock.since(seconds);
        if let Some(last) = motions.last_mut() {
            last.cut = Some(since);
        }
        motions.push(Motion {
            clip: ResRef::new(&clip.name).unwrap_or_default(),
            since,
            from,
            speed: 1.0,
            looping: clip.looping,
            overlay: false,
            blend: find(&clip.name).map_or(0.0, |known| known.transition),
            weight: 0.0,
            fade: None,
            cut: None,
        });
    }
    motions
}

/// The clips that have begun, and for how many seconds each has been playing. `length` knows the clips of the model.
fn begun(clips: &[StageClip], length: impl Fn(&str) -> Option<f32>) -> impl Iterator<Item = (&StageClip, f32)> {
    let mut before = 0.0;
    clips.iter().filter_map(move |clip| {
        let length = length(&clip.name)?;
        let seconds = if clip.follows { clip.seconds - before } else { clip.seconds };
        before = length;
        (seconds >= 0.0).then_some((clip, seconds))
    })
}

/// How high the eyes of a character are when it rests (K1 0x006974d0, 0x006973b0).
fn height(figure: &Figure) -> f32 {
    let Some(skeleton) = figure.skeleton() else { return 0.0 };
    let node = skeleton.find_node("camerahook").or_else(|| skeleton.find_node("head_g"));
    let mut nodes = vec![Affine3 { matrix3: Mat3::IDENTITY, translation: Vec3::ZERO }; skeleton.model().nodes.len()];
    Pose::new(skeleton, &[], None, Moment::default()).places(&mut nodes);
    node.map_or(0.0, |node| nodes[node].translation.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_begins_in_the_same_step_at_every_moment() {
        let clip = |seconds| StageClip { name: "rotate".into(), seconds, ..StageClip::default() };
        for step in 0..600 {
            // The second clip is a second and a half younger than the first.
            let now = 1.5 + step as f32 / 144.0;
            let models =
                [now, now - 1.5].map(|seconds| StageModel { clips: vec![clip(seconds)], ..StageModel::default() });
            let clock = Clock::new(&ke_frame::Stage { models: models.into(), ..ke_frame::Stage::default() });
            let Moment { step, fraction } = clock.moment();
            let (since, from) = clock.since(now - 1.5);
            assert!((Clock::START + 89..=Clock::START + 90).contains(&since));
            let age = ((step - since) as f32 + fraction) / 60.0 + from;
            assert!((age - (now - 1.5)).abs() < 1e-4, "{age} and not {}", now - 1.5);
        }
    }

    #[test]
    fn a_clip_that_follows_begins_when_the_one_before_has_ended() {
        let clip = |name: &str, seconds, follows| StageClip { name: name.into(), seconds, follows, looping: follows };
        let playing = |seconds| {
            let clips = [clip("zoomin", seconds, false), clip("unknown", 9.0, true), clip("rotate", seconds, true)];
            let length =
                |name: &str| [("zoomin", 1.5), ("rotate", 20.0)].into_iter().find(|it| it.0 == name).map(|it| it.1);
            let begun = begun(&clips, length);
            begun.map(|(clip, seconds)| (clip.name.to_string(), seconds)).collect::<Vec<_>>()
        };
        assert_eq!(playing(1.0), [("zoomin".into(), 1.0)]);
        assert_eq!(playing(2.0), [("zoomin".into(), 2.0), ("rotate".into(), 0.5)]);
    }
}
