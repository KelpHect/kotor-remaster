use crate::{DecodeError, Decoder, Encoder, Type};

/// What happens to the part of a value that a path leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// It becomes the next value of the input.
    Replace,
    /// A new item of a list takes its position, or a new entry joins a map or set. The input holds the item, or the key
    /// and the value.
    Insert,
    /// The item or entry goes. For a map or set the input holds the key.
    Remove,
}

/// A type with a description, from which its files, comparisons and tools are made.
///
/// Derive it on a struct or an enum. Every field needs a type that implements `Reflect` too, or the mark `rebuilt`; the
/// build fails when it has neither. Documentation comments become part of the description.
///
/// Options of a field, as in `#[reflect(unit = "m", range = 0.0..=50.0)]`:
///
/// - `unit = "m"`: what its numbers count.
/// - `range = 0.0..=50.0`, `0.0..` or `..=50.0`: the numbers that people and tools may give it. It holds for every number
///   in the field, so for each part of a vector or list. The program itself may go beyond it.
/// - `default` or `default = value`: what a file may leave out.
/// - `since = 2`: the version of the type that introduced it. Older files get the default.
/// - `rebuilt`: not stored. After loading it has its `Default`, and its owner makes it again.
///
/// Options of a type:
///
/// - `default`: a file may leave out every field; the type's own `Default` says what it means.
/// - `version = 3`: counts up when the stored form changes.
/// - `from = LightV2`: the type that reads the versions before. `Light` implements `From<LightV2>`.
/// - `name = "Light"`: the name in files, for a type that was renamed or that only reads older versions.
///
/// A variant of an enum takes `since` as well. New variants go to the end.
///
/// A type with a rule of its own, such as a name of at most 16 letters, implements the trait by hand: it describes and
/// stores itself as a text or a number and refuses the wrong ones in `decode`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no description, so files and tools can't hold it",
    label = "this type doesn't implement `Reflect`",
    note = "derive `Reflect` for it, or mark the field `#[reflect(rebuilt)]` when its owner makes it again after loading",
    note = "for a `HashMap` use a `BTreeMap`, whose order is always the same, and for a `usize` a number of fixed size"
)]
pub trait Reflect: Sized + 'static {
    /// Whether the value is a number or made of numbers, so that a unit and a range mean something for it.
    const NUMBERS: bool = false;

    /// What files and tools know about the type.
    fn describe() -> &'static Type;

    /// Adds the value in the compact binary form.
    fn encode(&self, out: &mut Encoder);

    /// Reads the next value in the form that `encode` writes.
    ///
    /// # Errors
    ///
    /// Fails when the bytes are damaged or cut off.
    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError>;

    /// Changes a part of the value. An empty path is the value itself, which can only be replaced.
    ///
    /// Each number of the path is the position of a stored field, an item or an entry of a map. Options and boxes have no
    /// number of their own. A type without parts keeps this implementation.
    ///
    /// # Errors
    ///
    /// Fails when there is no such part, or when `input` can't be read. The value is unchanged then.
    fn edit(&mut self, path: &[usize], edit: Edit, input: &mut Decoder<'_>) -> Result<(), DecodeError> {
        if !path.is_empty() || edit != Edit::Replace {
            return Err(input.no_part());
        }
        *self = Self::decode(input)?;
        Ok(())
    }
}
