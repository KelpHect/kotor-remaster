use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use ke_anim::Skeleton;
use ke_assets::{Assets, Handle, Rig};

/// The skeletons of the models in the scene. Models that stand there more than once share theirs.
#[derive(Debug, Default)]
pub(crate) struct Rigs(HashMap<(Handle<Rig>, Option<Handle<Rig>>), Known>);

#[derive(Debug)]
struct Known {
    skeleton: Arc<Skeleton>,
    /// The rigs that it was made from.
    from: Vec<Handle<Rig>>,
}

impl Rigs {
    /// The skeleton of a rig with the clips of all models that it builds on, once all of them are loaded. The clips of
    /// `clips_of` go before them.
    pub(crate) fn get(
        &mut self,
        rig: Handle<Rig>,
        clips_of: Option<Handle<Rig>>,
        assets: &Assets,
    ) -> Option<Arc<Skeleton>> {
        let known = match self.0.entry((rig, clips_of)) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(free) => {
                let mut from = Vec::new();
                let mut load = |handle| {
                    let models = assets.rigs(handle)?;
                    let above = models.iter().filter_map(|model| model.supermodel);
                    from.extend(std::iter::once(handle).chain(above.map(|name| assets.handle(name.as_str()))));
                    Some(models)
                };
                let models = load(rig)?;
                let (own, others) = models.split_first()?;
                let mut skeleton = Skeleton::new(own.clone(), others);
                if let Some(clips_of) = clips_of {
                    let models = load(clips_of)?;
                    let (first, others) = models.split_first()?;
                    skeleton = skeleton.with_clips_of(first, others);
                }
                free.insert(Known { skeleton: Arc::new(skeleton), from })
            }
        };
        Some(known.skeleton.clone())
    }

    /// Forgets the skeletons that are made from a rig, because it has changed.
    pub(crate) fn changed(&mut self, rig: Handle<Rig>) {
        self.0.retain(|_, known| !known.from.contains(&rig));
    }
}
