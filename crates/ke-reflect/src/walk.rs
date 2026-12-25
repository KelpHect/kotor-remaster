use crate::json::key_name;
use crate::path::Step;
use crate::{DecodeError, Decoder, Fields, Kind, Type};

/// Moves behind the next value.
pub(crate) fn skip(ty: &'static Type, input: &mut Decoder<'_>) -> Result<(), DecodeError> {
    match &ty.kind {
        Kind::Bool | Kind::Unsigned { bits: 8 } | Kind::Signed { bits: 8 } => input.bytes(1).map(drop),
        Kind::Unsigned { .. } | Kind::Signed { .. } => input.unsigned().map(drop),
        Kind::F32 => input.bytes(4).map(drop),
        Kind::F64 => input.bytes(8).map(drop),
        Kind::Text | Kind::Json => {
            let length = input.count()?;
            input.bytes(length).map(drop)
        }
        Kind::Option(item) => {
            if input.byte()? == 0 {
                Ok(())
            } else {
                skip(item(), input)
            }
        }
        Kind::List(item) | Kind::Set(item) => {
            let count = input.count()?;
            (0..count).try_for_each(|_| skip(item(), input))
        }
        Kind::Array { item, length } => (0..*length).try_for_each(|_| skip(item(), input)),
        Kind::Map { key, value } => {
            let count = input.count()?;
            (0..count).try_for_each(|_| skip(key(), input).and_then(|()| skip(value(), input)))
        }
        Kind::Struct(fields) => skip_fields(fields, input),
        Kind::Enum(variants) => {
            let (start, number) = (input.offset(), input.unsigned()?);
            match usize::try_from(number).ok().and_then(|number| variants.get(number)) {
                Some(variant) => skip_fields(&variant.fields, input),
                None => Err(input.no_variant(start, number)),
            }
        }
    }
}

fn skip_fields(fields: &Fields, input: &mut Decoder<'_>) -> Result<(), DecodeError> {
    fields.stored.iter().try_for_each(|field| skip((field.describe)(), input))
}

/// A part of a value: the steps to it, its type and its bytes.
type Found<'a> = (Vec<Step>, &'static Type, &'a [u8]);

/// The parts of the next value, one level down.
pub(crate) fn parts<'a>(ty: &'static Type, input: &mut Decoder<'a>) -> Result<Vec<Found<'a>>, DecodeError> {
    let mut found = Vec::new();
    let mut add = |steps: Vec<Step>, ty: &'static Type, input: &mut Decoder<'a>| {
        let start = input.clone();
        skip(ty, input)?;
        found.push((steps, ty, start.until(input)));
        Ok(())
    };
    match &ty.kind {
        Kind::Option(item) => {
            if input.byte()? == 1 {
                return parts(item(), input);
            }
        }
        Kind::Struct(fields) => match fields.transparent() {
            Some(field) => return parts((field.describe)(), input),
            None => add_fields(&[], fields, input, &mut add)?,
        },
        Kind::Enum(variants) => {
            let (start, number) = (input.offset(), input.unsigned()?);
            let variant = usize::try_from(number).ok().and_then(|number| variants.get(number));
            let Some(variant) = variant else { return Err(input.no_variant(start, number)) };
            let step = Step::Field(variant.name);
            match variant.fields.transparent() {
                Some(field) => add(vec![step], (field.describe)(), input)?,
                None => add_fields(&[step], &variant.fields, input, &mut add)?,
            }
        }
        Kind::List(item) => {
            for position in 0..input.count()? {
                add(vec![Step::Position(position)], item(), input)?;
            }
        }
        Kind::Array { item, length } => {
            for position in 0..*length {
                add(vec![Step::Position(position)], item(), input)?;
            }
        }
        Kind::Map { key, value } => {
            for _ in 0..input.count()? {
                let name = key_name(key(), input);
                add(vec![Step::Key(name)], value(), input)?;
            }
        }
        Kind::Set(item) => {
            for _ in 0..input.count()? {
                let name = key_name(item(), &mut input.clone());
                add(vec![Step::Key(name)], item(), input)?;
            }
        }
        Kind::Bool | Kind::Unsigned { .. } | Kind::Signed { .. } => {}
        Kind::F32 | Kind::F64 | Kind::Text | Kind::Json => {}
    }
    Ok(found)
}

fn add_fields<'a>(
    before: &[Step],
    fields: &Fields,
    input: &mut Decoder<'a>,
    add: &mut impl FnMut(Vec<Step>, &'static Type, &mut Decoder<'a>) -> Result<(), DecodeError>,
) -> Result<(), DecodeError> {
    for (position, field) in fields.stored.iter().enumerate() {
        let step = if fields.named { Step::Field(field.name) } else { Step::Position(position) };
        add([before, &[step]].concat(), (field.describe)(), input)?;
    }
    Ok(())
}
