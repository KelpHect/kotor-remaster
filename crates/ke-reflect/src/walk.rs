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
