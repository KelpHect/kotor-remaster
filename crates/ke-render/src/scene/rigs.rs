use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use ke_anim::Skeleton;
use ke_assets::{Assets, Handle, Rig};

/// The skeletons of the models in the scene. Models that stand there more than once share theirs.
#[derive(Debug, Default)]
pub(crate) struct Rigs(HashMap<Handle<Rig>, Known>);

#[derive(Debug)]
struct Known {
    skeleton: Arc<Skeleton>,
    /// The rigs that it was made from.
    from: Vec<Handle<Rig>>,
}

impl Rigs {
    /// The skeleton with the clips of all models that it builds on, once all of them are loaded.
    pub(crate) fn get(&mut self, handle: Handle<Rig>, assets: &Assets) -> Option<Arc<Skeleton>> {
        let known = match self.0.entry(handle) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(free) => {
                let models = assets.rigs(handle)?;
                let above = models.iter().filter_map(|model| model.supermodel).map(|name| assets.handle(name.as_str()));
                let from = std::iter::once(handle).chain(above).collect();
                let (own, others) = models.split_first()?;
                free.insert(Known { skeleton: Arc::new(Skeleton::new(own.clone(), others)), from })
            }
        };
        Some(known.skeleton.clone())
    }

    /// Forgets the skeletons that are made from a rig, because it has changed.
    pub(crate) fn changed(&mut self, rig: Handle<Rig>) {
        self.0.retain(|_, known| !known.from.contains(&rig));
    }
}
