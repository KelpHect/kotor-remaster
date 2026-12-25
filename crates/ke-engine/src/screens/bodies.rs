use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use ke_anim::{Moment, Pose, Skeleton};
use ke_assets::{Assets, Priority, Rig};
use ke_formats::ResRef;
use ke_math::{Affine3, Vec3};

/// Where the nodes of models are while nothing moves them.
#[derive(Debug, Default)]
pub struct Bodies(RefCell<HashMap<ResRef, Arc<Body>>>);

#[derive(Debug)]
struct Body {
    skeleton: Skeleton,
    places: Vec<Affine3>,
}

impl Bodies {
    /// A node of a model at rest, in the space of the model. `None` when the model has none with this name, or isn't loaded yet.
    pub fn node(&self, assets: &Assets, model: ResRef, name: &str) -> Option<Vec3> {
        let body = self.find(assets, model)?;
        Some(body.places[body.skeleton.find_node(name)?].translation)
    }

    fn find(&self, assets: &Assets, model: ResRef) -> Option<Arc<Body>> {
        if let Some(body) = self.0.borrow().get(&model) {
            return Some(body.clone());
        }
        let handle = assets.handle::<Rig>(model.as_str());
        let Some(rigs) = assets.rigs(handle) else {
            assets.ask(handle, Priority::Now);
            return None;
        };
        let (own, others) = rigs.split_first()?;
        let skeleton = Skeleton::new(own.clone(), others);
        let mut places = vec![Affine3::IDENTITY; own.nodes.len()];
        Pose::new(&skeleton, &[], None, Moment::default()).places(&mut places);
        let body = Arc::new(Body { skeleton, places });
        self.0.borrow_mut().insert(model, body.clone());
        Some(body)
    }
}
