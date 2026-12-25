use crate::{Describe, Encoder, Fields, Kind, Type};

/// The types of a document that don't have their current version in it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Versions {
    pub(crate) older: Vec<(&'static str, u32)>,
}

impl Versions {
    /// Checks that every type of a document can be read. `listed` names its types and their versions.
    pub(crate) fn check<'a>(
        root: &'static Type,
        listed: impl IntoIterator<Item = (&'a str, u32)>,
    ) -> Result<Vec<(&'static Type, u32)>, String> {
        let known = definitions(root, Reach::AllVersions);
        let find = |(name, version)| {
            let Some(ty) = known.iter().find(|ty| ty.name == name) else {
                return Err(format!("the file holds the type `{name}`, which a `{}` doesn't contain", root.name));
            };
            if version > ty.version {
                let newest = ty.version;
                return Err(format!(
                    "the file holds version {version} of `{name}`; this program knows it up to {newest}"
                ));
            }
            if reader(ty, version).is_none() {
                return Err(format!("version {version} of `{name}` is too old for this program"));
            }
            Ok((*ty, version))
        };
        listed.into_iter().map(find).collect()
    }

    pub(crate) fn from_checked(types: &[(&'static Type, u32)]) -> Self {
        let older = types.iter().filter(|(ty, version)| *version < ty.version);
        Self { older: older.map(|(ty, version)| (ty.name, *version)).collect() }
    }

    /// The description that a type had in the document, and the version.
    pub(crate) fn reader(&self, ty: &'static Type) -> (&'static Type, u32) {
        let version = self.older.iter().find(|(name, _)| *name == ty.name).map_or(ty.version, |(_, version)| *version);
        (reader(ty, version).expect("the versions of a document are checked before it is read"), version)
    }
}

/// The description that reads a version of a type: its own, or that of the type it came from.
pub(crate) fn reader(ty: &'static Type, version: u32) -> Option<&'static Type> {
    if let Some(previous) = ty.previous.map(|previous| previous())
        && version <= previous.version
    {
        return reader(previous, version);
    }
    let additions: Vec<u32> = match &ty.kind {
        Kind::Struct(fields) => fields.stored.iter().map(|field| field.since).collect(),
        Kind::Enum(variants) => variants.iter().map(|variant| variant.since).collect(),
        _ => Vec::new(),
    };
    let readable =
        version >= 1 && version <= ty.version && (version + 1..=ty.version).all(|step| additions.contains(&step));
    readable.then_some(ty)
}

/// Which types to look for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Those that a value consists of now.
    Current,
    /// Also those that only older versions contained.
    AllVersions,
}

/// The structs and enums that a type consists of, each once, itself first.
///
/// # Panics
///
/// Panics when two of them share a name, because files couldn't tell them apart.
pub(crate) fn definitions(root: &'static Type, reach: Reach) -> Vec<&'static Type> {
    let mut found = Vec::new();
    visit(root, &mut found);
    let mut next = 0;
    while reach == Reach::AllVersions && next < found.len() {
        let mut ty: &'static Type = found[next];
        while let Some(previous) = ty.previous.map(|previous| previous()) {
            assert!(
                previous.name == ty.name && previous.version < ty.version,
                "version {} of `{}` comes from version {} of `{}`; the older one needs the same name and a lower version",
                ty.version,
                ty.name,
                previous.version,
                previous.name
            );
            visit_parts(previous, &mut found);
            ty = previous;
        }
        next += 1;
    }
    found
}

/// A number that changes with the stored form of a type or of any type in it. Documentation and limits don't count.
///
/// Whoever stores values with [`binary::to_bytes`](crate::binary::to_bytes) can tell by it whether they can still be read.
pub fn layout_hash(ty: &'static Type) -> u64 {
    let mut out = Encoder::new();
    for ty in definitions(ty, Reach::Current) {
        out.text(ty.name);
        out.bytes(&layout(ty, ty.version).to_le_bytes());
    }
    out.hash()
}

fn visit(ty: &'static Type, found: &mut Vec<&'static Type>) {
    if is_definition(ty) {
        if let Some(same) = found.iter().find(|other| other.name == ty.name) {
            let equal = std::ptr::eq(*same, ty) || layout(same, same.version) == layout(ty, ty.version);
            assert!(equal, "two types are called `{0}`; give one another name with `#[reflect(name = ...)]`", ty.name);
            return;
        }
        found.push(ty);
    }
    visit_parts(ty, found);
}

fn visit_parts(ty: &'static Type, found: &mut Vec<&'static Type>) {
    let mut visit_fields = |fields: &Fields| {
        for field in fields.stored {
            visit((field.describe)(), found);
        }
    };
    match &ty.kind {
        Kind::Struct(fields) => visit_fields(fields),
        Kind::Enum(variants) => variants.iter().for_each(|variant| visit_fields(&variant.fields)),
        Kind::Option(item) | Kind::List(item) | Kind::Set(item) | Kind::Array { item, .. } => visit(item(), found),
        Kind::Map { key, value } => {
            visit(key(), found);
            visit(value(), found);
        }
        Kind::Bool | Kind::Unsigned { .. } | Kind::Signed { .. } | Kind::F32 | Kind::F64 | Kind::Text | Kind::Json => {}
    }
}

/// Whether the type is a struct or enum with a name.
pub(crate) fn is_definition(ty: &Type) -> bool {
    !ty.name.is_empty() && matches!(ty.kind, Kind::Struct(_) | Kind::Enum(_))
}

/// A number that changes with the stored form of a definition. It finds a type that changed without a new version.
pub(crate) fn layout(ty: &'static Type, version: u32) -> u32 {
    let mut out = Encoder::new();
    let ty = reader(ty, version).unwrap_or(ty);
    match &ty.kind {
        Kind::Struct(fields) => add_fields(fields, version, &mut out),
        Kind::Enum(variants) => {
            for variant in variants.iter().filter(|variant| variant.since <= version) {
                out.text(variant.name);
                add_fields(&variant.fields, version, &mut out);
            }
        }
        _ => add_reference(ty, &mut out),
    }
    out.hash() as u32
}

fn add_fields(fields: &Fields, version: u32, out: &mut Encoder) {
    for field in fields.stored.iter().filter(|field| field.since <= version) {
        out.text(field.name);
        add_reference((field.describe)(), out);
    }
    out.byte(0);
}

/// What a field says about its type: the name of a definition, or how the type is put together.
fn add_reference(ty: &'static Type, out: &mut Encoder) {
    if is_definition(ty) {
        return out.text(ty.name);
    }
    let mut add = |kind: u8, detail: usize, parts: &[Describe]| {
        // No name of a definition starts with a zero byte.
        out.bytes(&[1, 0, kind]);
        out.count(detail);
        for part in parts {
            add_reference(part(), out);
        }
    };
    match &ty.kind {
        Kind::Bool => add(1, 0, &[]),
        Kind::Unsigned { bits } => add(2, *bits as usize, &[]),
        Kind::Signed { bits } => add(3, *bits as usize, &[]),
        Kind::F32 => add(4, 32, &[]),
        Kind::F64 => add(4, 64, &[]),
        Kind::Text => add(5, 0, &[]),
        Kind::Option(item) => add(6, 0, &[*item]),
        Kind::List(item) => add(7, 0, &[*item]),
        Kind::Array { item, length } => add(8, *length, &[*item]),
        Kind::Map { key, value } => add(9, 0, &[*key, *value]),
        Kind::Set(item) => add(10, 0, &[*item]),
        Kind::Json => add(11, 0, &[]),
        // Tuples are the only structs without a name.
        Kind::Struct(fields) => add_fields(fields, u32::MAX, out),
        Kind::Enum(_) => unreachable!("every enum has a name"),
    }
}
