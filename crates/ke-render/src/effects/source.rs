use ke_anim::{Moment, Pose, Skeleton};
use ke_formats::ResRef;
use ke_formats::model::{Blend, NodeKind};
use ke_math::{Affine3, Vec3};

use super::{Emitter, EmitterInput, EmitterShow, EmitterValues, Gust, Piece, Placement, QuadList, Surroundings, View};

/// The emitters of a model that stands in the world.
#[derive(Clone, Debug)]
pub struct Source {
    parts: Vec<Part>,
}

/// An emitter and the nodes that it depends on, by their places in the model.
#[derive(Clone, Debug)]
struct Part {
    emitter: Emitter,
    /// Its numbers in the last step.
    values: EmitterValues,
    /// Those that it has while no clip changes them. Most emitters have no others.
    rest: EmitterValues,
    /// Whether the camera saw anything of it then.
    is_seen: bool,
    node: usize,
    parent: Option<usize>,
    /// The hook that particles fly to, or a bolt ends at: the first one below the emitter (K1 0x0049b240).
    hook: Option<usize>,
}

/// What a [`Source`] has to know about its model in a step.
#[derive(Clone, Copy, Debug)]
pub struct SourceInput<'a> {
    /// The numbers of its nodes.
    pub pose: &'a Pose<'a>,
    /// Where its nodes are in the world.
    pub nodes: &'a [Affine3],
    /// Where the model stands.
    pub place: Affine3,
    /// How large it is drawn. The places have this size too.
    pub scale: f32,
    /// Whether one of its clips reached an event `detonate`.
    pub detonates: bool,
    /// Whether the model is an effect. Those go on when nobody sees them.
    pub is_effect: bool,
    /// Where the beams of this model end, when they were aimed at something.
    pub target: Option<Placement>,
}

/// A [`Source`] at a moment between its last two steps.
#[derive(Clone, Copy, Debug)]
pub struct SourceShow<'a> {
    /// The source.
    pub source: &'a Source,
    /// Where its model stands.
    pub position: Vec3,
    /// How large the model is drawn.
    pub scale: f32,
    /// How much of it can be seen, from 0 to 1.
    pub opacity: f32,
}

impl Source {
    /// The emitters of a model, or nothing when it has none. Models with different seeds look different.
    pub fn new(skeleton: &Skeleton, seed: u32) -> Option<Self> {
        let nodes = &skeleton.model().nodes;
        let hook = |emitter: usize| {
            let is_hook = |node: &ke_formats::model::Node| {
                node.parent == Some(emitter) && matches!(node.kind, NodeKind::Reference(_))
            };
            nodes.iter().position(is_hook)
        };
        let emitters = nodes.iter().enumerate().filter_map(|(index, node)| match &node.kind {
            NodeKind::Emitter(emitter) => Some((index, node.parent, emitter)),
            _ => None,
        });
        let rest = Pose::new(skeleton, &[], None, Moment::default());
        let parts: Vec<Part> = emitters
            .map(|(node, parent, emitter)| Part {
                emitter: Emitter::new(emitter, seed.wrapping_add((node as u32).wrapping_mul(0x9e37_79b9))),
                values: EmitterValues::read(|_, default| default, |_, default| default),
                rest: read(&rest, node),
                is_seen: false,
                node,
                parent,
                hook: hook(node),
            })
            .collect();
        (!parts.is_empty()).then_some(Self { parts })
    }

    /// Its emitters, in the order of the model's nodes.
    pub fn emitters(&self) -> impl Iterator<Item = &Emitter> {
        self.parts.iter().map(|part| &part.emitter)
    }

    /// Keeps all particles near a place, as [`Emitter::keep_around`].
    pub(crate) fn keep_around(&mut self, middle: Vec3, reach: f32) {
        self.parts.iter_mut().for_each(|part| part.emitter.keep_around(middle, reach));
    }

    /// Leaves everything as it is for a step.
    pub fn wait(&mut self) {
        self.parts.iter_mut().for_each(|part| part.emitter.wait());
    }

    /// Lets a step go by. The gusts of its explosions go to `gusts`.
    ///
    /// An emitter waits as long as the camera sees nothing of what it can reach, unless its model is an effect
    /// (K1 0x0046a730, 0x0048e1b0).
    pub fn step(&mut self, input: &SourceInput<'_>, around: &Surroundings<'_>, gusts: &mut Vec<Gust>) {
        let SourceInput { pose, nodes, detonates, .. } = *input;
        let owner = Placement::from(input.place);
        let in_world = |node: usize| Placement::from(nodes[node]);
        for part in &mut self.parts {
            let node = part.node;
            part.values = if pose.moves(node) { read(pose, node) } else { part.rest };
            let place = in_world(node);
            let target = input.target.or_else(|| part.hook.map(in_world));
            let reach = part.emitter.reach(&part.values, around.wind.strength(), place.position, target.as_ref());
            if !input.is_effect && !around.sees(place.position, reach) {
                part.emitter.wait();
                part.is_seen = false;
                continue;
            }
            part.is_seen = true;
            let above = part.parent.map_or(owner, in_world);
            gusts.extend(part.emitter.step(
                &EmitterInput {
                    values: &part.values,
                    place,
                    owner,
                    local_turn: above.turn.inverse() * place.turn,
                    scale: input.scale,
                    target,
                    detonates,
                },
                around,
            ));
        }
    }

    /// The models that its emitters throw, each with its name and the node of its emitter, as [`Emitter::pieces`].
    pub fn pieces(&self, share: f32) -> impl Iterator<Item = (ResRef, usize, Piece)> {
        self.parts.iter().flat_map(move |part| {
            let model = part.emitter.node().chunk.unwrap_or_default();
            part.emitter.pieces(share).map(move |piece| (model, part.node, piece))
        })
    }
}

/// The numbers of an emitter in a pose.
fn read(pose: &Pose<'_>, node: usize) -> EmitterValues {
    EmitterValues::read(
        |property, default| pose.scalar(node, property, default),
        |property, default| pose.vector(node, property, default),
    )
}

/// Adds the particles and bolts of all sources to a list. `share` is how far the moment is on the way from the step before
/// to the last one, from 0 to 1.
///
/// The emitters of one model follow the numbers in its file. Of two models, those that add light come after all others, and
/// then the nearer one comes later (K1 0x0044f5a0).
pub fn draw_sources(sources: &[SourceShow<'_>], share: f32, view: &View, list: &mut QuadList) {
    let mut parts: Vec<Place<'_>> = sources
        .iter()
        .enumerate()
        .flat_map(|(model, show)| {
            let distance = show.position.distance(view.eye);
            let seen = show.source.parts.iter().filter(|part| part.is_seen);
            seen.map(move |part| Place { model, distance, show, part })
        })
        .collect();
    sort(&mut parts, &Place::goes_before);
    for Place { show, part, .. } in parts {
        let show = EmitterShow { values: &part.values, share, scale: show.scale, opacity: show.opacity };
        part.emitter.draw(&show, view, list);
    }
}

/// What decides when an emitter is drawn.
#[derive(Clone, Copy, Debug)]
struct Place<'a> {
    /// The number of its model.
    model: usize,
    /// How far that is from the camera.
    distance: f32,
    show: &'a SourceShow<'a>,
    part: &'a Part,
}

impl Place<'_> {
    fn goes_before(&self, other: &Self) -> bool {
        /// Models whose distances differ by less than this are equally far away.
        const SAME: f32 = 0.01;

        let [a, b] = [self, other].map(|place| place.part.emitter.node());
        if self.model == other.model {
            return a.render_order.cast_signed() < b.render_order.cast_signed();
        }
        let [a_adds, b_adds] = [a, b].map(|node| node.blend == Blend::Lighten);
        if a_adds != b_adds {
            b_adds
        } else if (self.distance - other.distance).abs() < SAME {
            // The original decides by their places in memory. The model that was made last mostly has the higher one.
            self.model > other.model
        } else {
            self.distance > other.distance
        }
    }
}

/// Sorts by a rule that can go round in a circle: an emitter that adds light can come before one of its own model that
/// doesn't. What the standard library has may panic then.
fn sort<T: Copy>(items: &mut [T], goes_before: &impl Fn(&T, &T) -> bool) {
    let middle = items.len() / 2;
    if middle == 0 {
        return;
    }
    sort(&mut items[..middle], goes_before);
    sort(&mut items[middle..], goes_before);
    let left = items[..middle].to_vec();
    let mut left = left.iter().peekable();
    let mut right = middle;
    for place in 0..items.len() {
        let Some(first) = left.peek() else { break };
        if right < items.len() && goes_before(&items[right], first) {
            items[place] = items[right];
            right += 1;
        } else {
            items[place] = **first;
            left.next();
        }
    }
}

#[cfg(test)]
mod tests {
    use ke_formats::ResRef;
    use ke_formats::model::{self, EmitterFlags, EmitterUpdate, ParticleShape, Property, Reference};

    use ke_anim::{Moment, Play};

    use super::*;
    use crate::effects::emitter::tests::node;
    use crate::effects::made_up::{MadeUp, skeleton};
    use crate::effects::{QuadRun, Surfaces, Wind};

    /// An emitter that shows a texture of this name, with single particles of 1 m.
    fn emitter(texture: &str, blend: Blend, render_order: i16) -> MadeUp {
        let node = node(EmitterUpdate::Single, ParticleShape::Normal, EmitterFlags::default());
        let texture = ResRef::new(texture);
        let node = model::Emitter { blend, texture, render_order: render_order.cast_unsigned(), ..node };
        MadeUp {
            numbers: vec![
                (Property::EMITTER_BIRTH_RATE, 1.0),
                (Property::EMITTER_LIFE_EXPECTANCY, -1.0),
                (Property::EMITTER_SIZE_START, 1.0),
                (Property::EMITTER_ALPHA_START, 1.0),
            ],
            ..MadeUp::node("emitter", 0, Vec3::ZERO, NodeKind::Emitter(Box::new(node)))
        }
    }

    fn step(source: &mut Source, skeleton: &Skeleton, plays: &[Play], step: u64) -> Vec<Gust> {
        let (wind, surfaces) = (Wind::new(0, 1), Surfaces::default());
        let around = Surroundings { eye: Vec3::ZERO, sight: &[], wind: &wind, surfaces: &surfaces };
        let place = Affine3::from_translation(Vec3::new(0.0, 5.0, 0.0));
        let pose = Pose::new(skeleton, plays, None, Moment { step, fraction: 0.0 });
        let mut nodes = vec![Affine3::IDENTITY; skeleton.model().nodes.len()];
        pose.places(&mut nodes);
        nodes.iter_mut().for_each(|node| *node = place * *node);
        let detonates =
            plays.iter().flat_map(|play| skeleton.events(play, step)).any(|event| &*event.name == "detonate");
        let input =
            SourceInput { pose: &pose, nodes: &nodes, place, scale: 1.0, detonates, is_effect: false, target: None };
        let mut gusts = Vec::new();
        source.step(&input, &around, &mut gusts);
        gusts
    }

    #[test]
    fn a_model_without_emitters_has_no_source() {
        let skeleton = skeleton(vec![MadeUp::node("bone", 0, Vec3::ZERO, NodeKind::Dummy)], &[]);
        assert!(Source::new(&skeleton, 1).is_none());
    }

    #[test]
    fn a_clip_sets_off_explosions_and_changes_the_numbers() {
        let burst = node(EmitterUpdate::Explosion, ParticleShape::Normal, EmitterFlags::default());
        let burst = model::Emitter { blast_radius: 4.0, blast_length: 0.5, ..burst };
        let kind = NodeKind::Emitter(Box::new(burst));
        let numbers = vec![(Property::EMITTER_BIRTH_RATE, 3.0), (Property::EMITTER_LIFE_EXPECTANCY, 9.0)];
        let burst = MadeUp { numbers, ..MadeUp::node("burst", 0, Vec3::X, kind) };
        let events = [(0.05, "detonate"), (0.1, "snd_footstep")];
        let clip =
            ("impact", 1.0, &events[..], Some((1, Property::EMITTER_BIRTH_RATE, &[(0.0, 8.0), (0.06, 8.0)][..])));
        let skeleton = skeleton(vec![burst], &[clip]);
        let mut source = Source::new(&skeleton, 1).expect("it has an emitter");
        let play = skeleton.play(skeleton.find_clip("impact").expect("it has the clip"), 10);
        let mut counts = Vec::new();
        for number in 9..20 {
            let gusts = step(&mut source, &skeleton, &[play], number);
            counts.push(source.emitters().map(|emitter| emitter.particles().count()).sum::<usize>());
            // The event at 0.05 s is reached with the third step after the start.
            assert_eq!(gusts.len(), usize::from(number == 13), "in step {number}");
            assert!(gusts.iter().all(|gust| gust.position == Vec3::new(1.0, 5.0, 0.0)));
        }
        assert_eq!(counts, [0, 0, 0, 0, 8, 8, 8, 8, 8, 8, 8]);
    }

    #[test]
    fn particles_fly_to_the_first_hook_below_the_emitter() {
        let flying = node(EmitterUpdate::Fountain, ParticleShape::Normal, EmitterFlags::POINT_TO_POINT);
        let flying = NodeKind::Emitter(Box::new(flying));
        let hook = || NodeKind::Reference(Reference { model: None, reattachable: false });
        let numbers = vec![
            (Property::EMITTER_BIRTH_RATE, 60.0),
            (Property::EMITTER_LIFE_EXPECTANCY, 9.0),
            (Property::EMITTER_GRAVITY, 10.0),
            (Property::EMITTER_DRAG, 1.0),
        ];
        let nodes = vec![
            MadeUp::node("far", 0, Vec3::NEG_Y, hook()),
            MadeUp { numbers, ..MadeUp::node("emitter", 0, Vec3::ZERO, flying) },
            MadeUp::node("aim", 2, Vec3::new(3.0, 0.0, 0.0), hook()),
            MadeUp::node("other", 2, Vec3::NEG_X, hook()),
        ];
        let skeleton = skeleton(nodes, &[]);
        let mut source = Source::new(&skeleton, 1).expect("it has an emitter");
        (1..30).for_each(|number| drop(step(&mut source, &skeleton, &[], number)));
        let first = source.emitters().flat_map(Emitter::particles).next().expect("one from the first step");
        assert!(first.now.position.x > 1.0 && first.now.position.y == 5.0, "{:?}", first.now.position);
    }

    /// The textures in the order in which they are drawn, of models at these distances.
    fn order(models: Vec<(Vec<MadeUp>, f32)>) -> Vec<String> {
        let sources = models.into_iter().map(|(nodes, distance)| {
            let skeleton = skeleton(nodes, &[]);
            let mut source = Source::new(&skeleton, 1).expect("it has emitters");
            step(&mut source, &skeleton, &[], 1);
            (source, distance)
        });
        let sources: Vec<(Source, f32)> = sources.collect();
        let shows = sources.iter().map(|(source, distance)| {
            let position = Vec3::new(0.0, *distance, 0.0);
            SourceShow { source, position, scale: 1.0, opacity: 1.0 }
        });
        let mut list = QuadList::default();
        let view = View::new(Vec3::ZERO, Vec3::Y, Vec3::Z);
        draw_sources(&shows.collect::<Vec<_>>(), 1.0, &view, &mut list);
        let names = |run: &QuadRun| std::iter::repeat_n(run.style.texture.to_string(), run.quads.len());
        list.runs().iter().flat_map(names).collect()
    }

    #[test]
    fn emitters_follow_each_other_as_the_original_sorts_them() {
        let models = vec![
            (vec![emitter("near", Blend::Normal, 0), emitter("near_light", Blend::Lighten, 0)], 2.0),
            (vec![emitter("second", Blend::Normal, 5), emitter("first", Blend::Normal, -1)], 30.0),
            (vec![emitter("far_light", Blend::Lighten, 7), emitter("far", Blend::Normal, 0)], 9.0),
            (vec![emitter("same_place", Blend::Normal, 0)], 9.001),
        ];
        let lights_last = ["first", "second", "same_place", "far", "near", "far_light", "near_light"];
        assert_eq!(order(models), lights_last);
    }

    #[test]
    fn an_order_that_goes_round_in_a_circle_still_shows_all() {
        // The light of the first model comes before its smoke, but after that of the second one, which is nearer.
        let circle = |distance| {
            let light_first = vec![emitter("smoke", Blend::Normal, 1), emitter("light", Blend::Lighten, 0)];
            (light_first, distance)
        };
        let mut all = order((1..20).map(|number| circle(number as f32)).collect());
        all.sort_unstable();
        assert!(all.len() == 38 && all[..19].iter().all(|name| name == "light"), "{all:?}");
    }
}
