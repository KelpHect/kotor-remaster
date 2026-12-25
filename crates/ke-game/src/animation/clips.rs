//! What the files say about clips: how each one is played, and how long it is in a model.

use std::collections::BTreeMap;

use ke_formats::model::{ClipList, Event};
use ke_formats::{ResRef, TwoDa};

use super::Animation;

/// How the clip in a row of `animations.2da` is played.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Traits {
    /// The name in the models.
    pub name: ResRef,
    /// Whether the body stays where it is meanwhile.
    pub stationary: bool,
    /// Whether it is a way to stand about.
    pub pause: bool,
    pub walking: bool,
    pub running: bool,
    /// Whether it goes on until something else is asked for.
    pub looping: bool,
    /// Whether it is played once and then forgotten.
    pub once: bool,
    /// Whether it plays on top of what the body does.
    pub overlay: bool,
    pub hides_items: bool,
    /// Whether it belongs to a conversation.
    pub in_conversation: bool,
}

/// `animations.2da`, by row, and what `dialoganimations.2da` says.
#[derive(Clone, Debug, Default)]
pub(crate) struct Rows {
    rows: Vec<Traits>,
    /// For the numbers from 10000 on: whether they belong to a conversation.
    in_conversation: Vec<bool>,
}

impl Rows {
    pub fn read(animations: Option<&TwoDa>, conversations: Option<&TwoDa>) -> Self {
        Self {
            rows: animations.map(Self::rows).unwrap_or_default(),
            in_conversation: conversations.map(Self::in_conversation).unwrap_or_default(),
        }
    }

    fn rows(table: &TwoDa) -> Vec<Traits> {
        let name = table.column("name");
        let columns = [
            "stationary",
            "pause",
            "walking",
            "running",
            "looping",
            "fireforget",
            "overlay",
            "hideequippeditems",
            "dialog",
        ];
        let columns = columns.map(|column| table.column(column));
        let row = |row: usize| {
            let [stationary, pause, walking, running, looping, once, overlay, hides_items, in_conversation] =
                columns.map(|column| table.int(row, column).unwrap_or(0) != 0);
            let name = table.text(row, name).and_then(ResRef::new).unwrap_or_default();
            Traits { name, stationary, pause, walking, running, looping, once, overlay, hides_items, in_conversation }
        };
        (0..table.rows()).map(row).collect()
    }

    fn in_conversation(table: &TwoDa) -> Vec<bool> {
        let columns = ["dialog", "looping", "fireforget"].map(|column| table.column(column));
        let row = |row: usize| {
            let [in_conversation, looping, once] = columns.map(|column| table.int(row, column).unwrap_or(0) != 0);
            in_conversation && (looping || once)
        };
        (0..table.rows()).map(row).collect()
    }

    pub fn get(&self, row: u16) -> Option<&Traits> {
        self.rows.get(usize::from(row))
    }

    /// Whether an animation belongs to a conversation (K1 0x0063c4a0).
    pub fn is_in_conversation(&self, animation: Animation) -> bool {
        let number = animation.0;
        let named = number.checked_sub(10000).and_then(|row| self.in_conversation.get(usize::from(row)));
        named.copied().unwrap_or_else(|| {
            let traits = self.get(number).copied().unwrap_or_default();
            traits.in_conversation && (traits.looping || traits.once) || matches!(number, 1000..=1327 | 1400..=1727)
        })
    }
}

/// A clip of a model, as far as rules need to know it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    /// Its length in seconds.
    pub length: f32,
    /// How many seconds it takes to blend into it.
    pub transition: f32,
    /// What happens in it, in the order of the file.
    pub events: Vec<Event>,
}

/// The clips of all models that somebody in the module can have.
#[derive(Clone, Debug, Default)]
pub(crate) struct Models(BTreeMap<ResRef, Model>);

#[derive(Clone, Debug, Default)]
struct Model {
    supermodel: Option<ResRef>,
    clips: BTreeMap<ResRef, Clip>,
}

/// More than any model has. A damaged file could name itself.
const LONGEST_CHAIN: usize = 16;

impl Models {
    /// Takes in what a model file says about its clips.
    pub fn insert(&mut self, model: ResRef, list: ClipList) {
        let mut clips = BTreeMap::new();
        for clip in list.clips {
            // The first of several with the same name is played (K1 0x004822a0).
            if let Some(name) = ResRef::new(&clip.name) {
                let entry = Clip { length: clip.length, transition: clip.transition, events: clip.events };
                clips.entry(name).or_insert(entry);
            }
        }
        self.0.insert(model, Model { supermodel: list.supermodel, clips });
    }

    pub fn contains(&self, model: ResRef) -> bool {
        self.0.contains_key(&model)
    }

    /// The clip that plays on a model under this name: its own, or else that of the nearest model it builds on. When none
    /// has it, it is the clip `default` of the last one (K1 0x004822a0, K2 0x004dcf50).
    pub fn find(&self, model: ResRef, name: ResRef) -> Option<&Clip> {
        let mut last = self.0.get(&model)?;
        for _ in 0..LONGEST_CHAIN {
            if let Some(clip) = last.clips.get(&name) {
                return Some(clip);
            }
            let Some(next) = last.supermodel.and_then(|name| self.0.get(&name)) else { break };
            last = next;
        }
        last.clips.get(&ResRef::new("default")?)
    }
}

#[cfg(test)]
mod tests {
    use ke_formats::model;

    use super::*;

    fn name(text: &str) -> ResRef {
        ResRef::new(text).expect("short")
    }

    fn list(supermodel: Option<&str>, clips: &[(&str, f32)]) -> ClipList {
        let clips = clips.iter().map(|(name, length)| model::Clip {
            name: (*name).into(),
            length: *length,
            transition: 0.25,
            events: Vec::new(),
        });
        ClipList { supermodel: supermodel.map(name), clips: clips.collect() }
    }

    #[test]
    fn clips_come_from_the_nearest_model_that_has_them() {
        let mut models = Models::default();
        models.insert(name("body"), list(Some("base"), &[("Walk", 1.0), ("walk", 2.0)]));
        models.insert(name("base"), list(Some("last"), &[("walk", 3.0), ("run", 4.0)]));
        models.insert(name("last"), list(None, &[("default", 5.0)]));
        models.insert(name("ring"), list(Some("ring"), &[]));
        let length = |model, clip| models.find(name(model), name(clip)).map(|clip| clip.length);
        assert_eq!([length("body", "WALK"), length("body", "run"), length("body", "fly")], [1.0, 4.0, 5.0].map(Some));
        assert_eq!(length("base", "walk"), Some(3.0));
        assert_eq!((length("ring", "walk"), length("nobody", "walk")), (None, None));
    }
}
