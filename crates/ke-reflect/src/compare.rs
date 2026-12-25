use std::collections::BTreeMap;

use crate::json::key_name;
use crate::path::Step;
use crate::walk::skip;
use crate::{Change, DecodeError, Decoder, Fields, Kind, Reflect, Type, Value};

/// The changes that turn one value into another, in the order of the fields.
///
/// They go down to single numbers and texts. Lists are compared position by position, maps and sets key by key. Values are
/// equal when their stored form is, as for [`hash`](crate::hash()), so `0.0` and `-0.0` differ.
pub fn compare<T: Reflect>(before: &T, after: &T) -> Vec<Change> {
    Value::of(before).changes_to(&Value::of(after))
}

impl Value {
    /// The changes that turn this value into another one of the same type. See [`compare`].
    ///
    /// # Panics
    ///
    /// Panics when the other value has another type.
    pub fn changes_to(&self, after: &Self) -> Vec<Change> {
        if self == after {
            return Vec::new();
        }
        let mut comparison = Comparison { path: Vec::new(), found: Vec::new() };
        let (mut left, mut right) = (Decoder::new(self.bytes()), Decoder::new(after.bytes()));
        if let Err(error) = comparison.value(self.ty(), &mut left, &mut right) {
            panic!("a `{}` can't be compared: {error}", self.ty().name);
        }
        comparison.found
    }
}

struct Comparison {
    path: Vec<Step>,
    found: Vec<Change>,
}

impl Comparison {
    /// Compares the next value of both sides and moves behind it.
    fn value(&mut self, ty: &'static Type, a: &mut Decoder<'_>, b: &mut Decoder<'_>) -> Result<(), DecodeError> {
        let start = (a.clone(), b.clone());
        // Options and types that only wrap another one have no step of their own. So a path to what is in them is one to
        // them, and a change there has to hold the whole value.
        let mut inside = ty;
        loop {
            match &inside.kind {
                Kind::Option(item) if (a.byte()?, b.byte()?) == (1, 1) => inside = item(),
                Kind::Struct(fields) if let Some(field) = fields.transparent() => inside = (field.describe)(),
                _ => break,
            }
        }
        match &inside.kind {
            // Bytes are one thing, such as a script. Nobody wants to read how each of them has changed.
            Kind::List(item) if !matches!(item().kind, Kind::Unsigned { bits: 8 }) => {
                let (left, right) = (a.count()?, b.count()?);
                return self.items(item(), left, right, a, b);
            }
            Kind::Array { item, length } => return self.items(item(), *length, *length, a, b),
            Kind::Map { key, value } => return self.map(key(), Some(value()), a, b),
            Kind::Set(key) => return self.map(key(), None, a, b),
            Kind::Struct(fields) => return self.fields(fields, a, b),
            Kind::Enum(variants) => {
                let (left, right) = (a.unsigned()?, b.unsigned()?);
                if left == right
                    && let Some(variant) = usize::try_from(left).ok().and_then(|number| variants.get(number))
                {
                    self.path.push(Step::Field(variant.name));
                    self.fields(&variant.fields, a, b)?;
                    self.path.pop();
                    return Ok(());
                }
            }
            _ => {}
        }
        (*a, *b) = start.clone();
        skip(ty, a)?;
        skip(ty, b)?;
        if start.0.until(a) != start.1.until(b) {
            self.report(ty, Some(start.0), Some(start.1));
        }
        Ok(())
    }

    fn fields(&mut self, fields: &Fields, a: &mut Decoder<'_>, b: &mut Decoder<'_>) -> Result<(), DecodeError> {
        for (index, field) in fields.stored.iter().enumerate() {
            let step = match fields.transparent() {
                Some(_) => None,
                None if fields.named => Some(Step::Field(field.name)),
                None => Some(Step::Position(index)),
            };
            let depth = self.path.len();
            self.path.extend(step);
            self.value((field.describe)(), a, b)?;
            self.path.truncate(depth);
        }
        Ok(())
    }

    fn items(
        &mut self,
        ty: &'static Type,
        left: usize,
        right: usize,
        a: &mut Decoder<'_>,
        b: &mut Decoder<'_>,
    ) -> Result<(), DecodeError> {
        for position in 0..left.max(right) {
            self.path.push(Step::Position(position));
            match (position < left, position < right) {
                (true, true) => self.value(ty, a, b)?,
                (true, false) => self.only_one(ty, a, true)?,
                (false, _) => self.only_one(ty, b, false)?,
            }
            self.path.pop();
        }
        // The last item goes first, so that the others keep their positions until it is their turn.
        let removed = self.found.len() - left.saturating_sub(right);
        self.found[removed..].reverse();
        Ok(())
    }

    /// Compares two maps, or two sets when there is no type for values.
    fn map(
        &mut self,
        key: &'static Type,
        value: Option<&'static Type>,
        a: &mut Decoder<'_>,
        b: &mut Decoder<'_>,
    ) -> Result<(), DecodeError> {
        let ty = value.unwrap_or(key);
        let (left, right) = (a.count()?, b.count()?);
        let mut others = BTreeMap::new();
        for _ in 0..right {
            let (name, start) = entry(key, value, b)?;
            others.insert(name, start);
            value.map_or(Ok(()), |value| skip(value, b))?;
        }
        for _ in 0..left {
            let (name, mut start) = entry(key, value, a)?;
            self.path.push(Step::Key(key_name(key, &mut Decoder::new(name))));
            match others.remove(name) {
                Some(mut other) => self.value(ty, &mut start, &mut other)?,
                None => self.only_one(ty, &mut start, true)?,
            }
            self.path.pop();
            value.map_or(Ok(()), |value| skip(value, a))?;
        }
        for (name, mut start) in others {
            self.path.push(Step::Key(key_name(key, &mut Decoder::new(name))));
            self.only_one(ty, &mut start, false)?;
            self.path.pop();
        }
        Ok(())
    }

    /// Reports a value that only one side has.
    fn only_one(&mut self, ty: &'static Type, side: &mut Decoder<'_>, is_first: bool) -> Result<(), DecodeError> {
        let start = side.clone();
        skip(ty, side)?;
        let (first, second) = if is_first { (Some(start), None) } else { (None, Some(start)) };
        self.report(ty, first, second);
        Ok(())
    }

    fn report(&mut self, ty: &'static Type, before: Option<Decoder<'_>>, after: Option<Decoder<'_>>) {
        let value = |side: Option<Decoder<'_>>| {
            side.map(|start| {
                let mut end = start.clone();
                skip(ty, &mut end).expect("the value was read before");
                Value::new(ty, start.until(&end).to_vec())
            })
        };
        self.found.push(Change { path: Step::join(&self.path), before: value(before), after: value(after) });
    }
}

/// Moves behind a key, and gives it and where its value starts. The member of a set is both.
fn entry<'a>(
    key: &'static Type,
    value: Option<&'static Type>,
    input: &mut Decoder<'a>,
) -> Result<(&'a [u8], Decoder<'a>), DecodeError> {
    let start = input.clone();
    skip(key, input)?;
    Ok((start.until(input), if value.is_some() { input.clone() } else { start }))
}
