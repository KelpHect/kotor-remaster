use ke_formats::gff::{Field, Label, LocString, Struct, Value};
use ke_formats::{Game, ResRef};
use ke_math::Vec3;

use super::layout::{Entry, Kind, Layout, Presence};

/// What is known about a struct before the world has its say.
#[derive(Clone, Copy, Debug)]
pub(super) enum Base<'a> {
    /// Nothing.
    Nothing,
    /// The template of the object. Fields that saves don't have stay out of the save.
    Template(&'a Struct),
    /// The struct in the save from which the object came. Fields that nobody knows go back in their places.
    Saved(&'a Struct),
}

impl<'a> Base<'a> {
    fn structure(self) -> Option<&'a Struct> {
        match self {
            Self::Nothing => None,
            Self::Template(structure) | Self::Saved(structure) => Some(structure),
        }
    }
}

/// A struct for a save while it is filled in.
///
/// The layout decides which fields there are, their order and their types. A field that nobody fills in has the value of the
/// base, or else the one of a new object.
#[derive(Debug)]
pub(super) struct Draft<'a> {
    entries: Vec<(&'static Entry, Label)>,
    values: Vec<Option<Value>>,
    base: Base<'a>,
}

impl<'a> Draft<'a> {
    /// A draft with the fields of these layouts, one after the other.
    pub(super) fn new(game: Game, layouts: &[Layout], base: Base<'a>) -> Self {
        let entries = layouts.iter().copied().flatten().filter(|entry| entry.is_in(game));
        let entries: Vec<_> = entries.map(|entry| (entry, entry.label())).collect();
        let kept = |(entry, label): &(&Entry, Label)| {
            let field = base.structure()?.fields.iter().find(|field| field.label == *label)?;
            (std::mem::discriminant(&field.value) == std::mem::discriminant(&entry.kind.value()))
                .then(|| field.value.clone())
        };
        let values = entries.iter().map(kept).collect();
        Self { entries, values, base }
    }

    /// Fills in a whole number, cut off to the size of the field.
    pub(super) fn int(&mut self, label: &str, number: impl Into<i64>) {
        let number = number.into();
        self.fill(label, |entry, _| entry.kind.number(number));
    }

    pub(super) fn float(&mut self, label: &str, number: f32) {
        self.fill(label, |entry, _| matches!(entry.kind, Kind::Float(_)).then_some(Value::F32(number)));
    }

    /// Fills in three fields with the parts of a vector.
    pub(super) fn floats(&mut self, labels: [&str; 3], vector: Vec3) {
        labels.into_iter().zip(vector.to_array()).for_each(|(label, part)| self.float(label, part));
    }

    pub(super) fn text(&mut self, label: &str, text: &[u8]) {
        self.fill(label, |entry, _| (entry.kind == Kind::Text).then(|| Value::String(text.to_vec())));
    }

    /// Fills in the name of a resource. The base may write the same name with capitals.
    pub(super) fn name(&mut self, label: &str, name: ResRef) {
        self.fill(label, |entry, old| match old {
            Some(Value::ResRef(old)) if old.eq_ignore_ascii_case(name.as_str().as_bytes()) => {
                Some(Value::ResRef(old.clone()))
            }
            _ => (entry.kind == Kind::Name).then(|| Value::ResRef(name.as_str().into())),
        });
    }

    pub(super) fn words(&mut self, label: &str, words: LocString) {
        self.fill(label, |entry, _| (entry.kind == Kind::Words).then(|| Value::LocString(words.clone())));
    }

    pub(super) fn bytes(&mut self, label: &str, bytes: Vec<u8>) {
        self.fill(label, |entry, _| (entry.kind == Kind::Bytes).then(|| Value::Binary(bytes.clone())));
    }

    pub(super) fn list(&mut self, label: &str, list: Vec<Struct>) {
        self.fill(label, |entry, _| (entry.kind == Kind::List).then(|| Value::List(list.clone())));
    }

    pub(super) fn structure(&mut self, label: &str, structure: Struct) {
        self.fill(label, |entry, _| matches!(entry.kind, Kind::Struct(_)).then(|| Value::Struct(structure.clone())));
    }

    /// The value that a field has so far, when somebody has filled it in or the base has it.
    pub(super) fn get(&self, label: &str) -> Option<&Value> {
        let label = Label::new(label);
        let at = self.entries.iter().position(|(_, known)| *known == label)?;
        self.values[at].as_ref()
    }

    /// Two fields of a creature are there twice in K2 (K2 0x006b3d10 and 0x00574500), so every field with the label is filled.
    /// A label that isn't in the layout is one that only the other game has.
    ///
    /// # Panics
    ///
    /// Panics when the field has another type, which is a mistake in the code that calls this.
    fn fill(&mut self, label: &str, value: impl Fn(&Entry, Option<&Value>) -> Option<Value>) {
        let wanted = Label::new(label);
        for ((entry, known), slot) in self.entries.iter().zip(&mut self.values) {
            if *known == wanted {
                let value = value(entry, slot.as_ref());
                assert!(value.is_some(), "{label} is a {:?}", entry.kind);
                *slot = value;
            }
        }
    }

    /// The finished struct.
    pub(super) fn finish(self, id: u32) -> Struct {
        let mut fields = Vec::with_capacity(self.entries.len());
        // Unknown fields of a save, with the number of the known field that they follow.
        let mut unknown: Vec<(usize, &Field)> = Vec::new();
        if let Base::Saved(base) = self.base {
            let mut after = 0;
            for field in &base.fields {
                match self.entries.iter().rposition(|(_, label)| *label == field.label) {
                    Some(at) => after = at + 1,
                    None => unknown.push((after, field)),
                }
            }
            unknown.sort_by_key(|(after, _)| *after);
        }
        let mut unknown = unknown.into_iter().peekable();
        for (number, ((entry, label), value)) in self.entries.into_iter().zip(self.values).enumerate() {
            while let Some((_, field)) = unknown.next_if(|(after, _)| *after <= number) {
                fields.push(field.clone());
            }
            // What isn't always there is left out rather than empty.
            let value = match (value, entry.presence) {
                (Some(Value::List(list)), Presence::Maybe) if list.is_empty() => None,
                (None, Presence::Always | Presence::K2) => Some(entry.kind.value()),
                (value, _) => value,
            };
            fields.extend(value.map(|value| Field { label, value }));
        }
        fields.extend(unknown.map(|(_, field)| field.clone()));
        Struct { id, fields }
    }
}

/// A list whose structs have one field each.
pub(in crate::save) fn list_of<T>(
    id: u32,
    label: &str,
    values: impl IntoIterator<Item = T>,
    value: impl Fn(T) -> Value,
) -> Vec<Struct> {
    let label = Label::new(label);
    let item = |item| Struct { id, fields: vec![Field { label, value: value(item) }] };
    values.into_iter().map(item).collect()
}

#[cfg(test)]
mod tests {
    use super::super::layout::{CREATURE, DOOR, WAYPOINT};
    use super::*;

    fn labels(structure: &Struct) -> Vec<String> {
        structure.fields.iter().map(|field| field.label.to_string()).collect()
    }

    #[test]
    fn a_new_object_has_every_field_that_is_always_there() {
        let waypoint = Draft::new(Game::K1, &[WAYPOINT], Base::Nothing).finish(5);
        assert_eq!(waypoint.id, 5);
        let places = ["XPosition", "YPosition", "ZPosition", "XOrientation", "YOrientation", "ZOrientation"];
        assert_eq!(labels(&waypoint), [&["Tag", "LocalizedName"][..], &places, &["HasMapNote"]].concat());
    }

    #[test]
    fn a_field_comes_from_the_world_then_from_the_base_then_from_a_new_object() {
        let mut template = Struct::new(0);
        template.set("Volume", Value::U8(3));
        template.set("HP", Value::I16(40));
        template.set("Locked", Value::U8(1));
        template.set("OpenLockDC", Value::I32(12));
        let mut door = Draft::new(Game::K1, &[DOOR], Base::Template(&template));
        door.int("Locked", 0);
        door.int("CurrentHP", -1);
        let door = door.finish(8);
        assert_eq!((door.u8("Locked"), door.i16("CurrentHP"), door.i16("HP")), (Some(0), Some(-1), Some(40)));
        assert_eq!((door.u8("OpenLockDC"), door.u8("TrapType")), (Some(0), Some(255)), "another type doesn't count");
        assert_eq!(door.get("Volume"), None, "templates have fields that saves don't");
        assert_eq!(door.get("Portrait"), None);
    }

    #[test]
    fn unknown_fields_of_a_save_go_back_into_their_places() {
        let mut saved = Struct::new(5);
        saved.set("First", Value::U8(1));
        saved.set("Tag", Value::String(b"here".to_vec()));
        saved.set("Editor", Value::U32(7));
        saved.set("LocalizedName", Value::LocString(LocString::default()));
        saved.set("HasMapNote", Value::U8(0));
        saved.set("Last", Value::U8(9));
        let mut waypoint = Draft::new(Game::K1, &[WAYPOINT], Base::Saved(&saved));
        waypoint.text("Tag", b"there");
        let waypoint = waypoint.finish(5);
        let names = labels(&waypoint);
        assert_eq!(names[..4], ["First", "Tag", "Editor", "LocalizedName"]);
        assert_eq!(names.last().map(String::as_str), Some("Last"));
        assert_eq!((waypoint.string("Tag"), waypoint.u32("Editor")), (Some(&b"there"[..]), Some(7)));
    }

    #[test]
    fn names_keep_their_capitals_while_they_are_the_same() {
        let mut saved = Struct::new(8);
        saved.set("OnOpen", Value::ResRef(b"K_Open".to_vec()));
        saved.set("OnClosed", Value::ResRef(b"K_Close".to_vec()));
        let mut door = Draft::new(Game::K1, &[DOOR], Base::Saved(&saved));
        door.name("OnOpen", ResRef::new("k_open").expect("short"));
        door.name("OnClosed", ResRef::new("k_other").expect("short"));
        let door = door.finish(8);
        assert_eq!(door.get("OnOpen"), Some(&Value::ResRef(b"K_Open".to_vec())));
        assert_eq!(door.get("OnClosed"), Some(&Value::ResRef(b"k_other".to_vec())));
    }

    #[test]
    fn k2_has_more_fields_and_some_of_them_twice() {
        let mut creature = Draft::new(Game::K2, &[CREATURE], Base::Nothing);
        creature.int("AssignedPup", 2);
        let creature = creature.finish(4);
        let names = labels(&creature);
        assert_eq!(names.iter().filter(|name| *name == "AssignedPup").count(), 2);
        assert!(
            creature
                .fields
                .iter()
                .filter(|field| field.label == Label::new("AssignedPup"))
                .all(|field| field.value == Value::I32(2))
        );
        assert_eq!(creature.f32("BlindSpot"), Some(120.0));
        let creature = Draft::new(Game::K1, &[CREATURE], Base::Nothing).finish(4);
        assert_eq!((creature.get("AssignedPup"), creature.get("BlindSpot")), (None, None));
    }
}
