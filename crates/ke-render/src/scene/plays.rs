use ke_anim::{Layer, Play, Skeleton};
use ke_frame::Motion;

/// The clips that move a figure.
#[derive(Debug, Default)]
pub(crate) struct Plays {
    /// What the game asked for.
    motions: Vec<Motion>,
    /// The same with the clips that the skeleton has.
    plays: Vec<Play>,
}

impl Plays {
    /// Takes over what the game asks for. The clips are only looked up again when something changed.
    pub(crate) fn set<'a>(&mut self, motions: impl Iterator<Item = &'a Motion> + Clone, skeleton: &Skeleton) {
        if !motions.clone().eq(&self.motions) {
            self.motions.clear();
            self.motions.extend(motions.copied());
            self.look_up(skeleton);
        }
    }

    /// Finds the clips in another skeleton.
    pub(crate) fn look_up(&mut self, skeleton: &Skeleton) {
        let play = |motion: &Motion| {
            Some(Play {
                clip: skeleton.find_clip(motion.clip.as_str())?,
                since: motion.since,
                from: motion.from,
                speed: motion.speed,
                looping: motion.looping,
                blend: motion.blend,
                weight: motion.weight,
                layer: if motion.overlay { Layer::Overlay } else { Layer::Base },
                fade: motion.fade,
                cut: motion.cut,
            })
        };
        self.plays = self.motions.iter().filter_map(play).collect();
    }

    pub(crate) fn as_slice(&self) -> &[Play] {
        &self.plays
    }
}
