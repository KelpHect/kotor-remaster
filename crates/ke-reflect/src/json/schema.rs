use super::JsonWriter;
use super::read::{can_be_null, has_text_form};
use super::write::{head_versions, is_simple};
use crate::versions::{Reach, definitions, is_definition};
use crate::{Decoder, Encoder, Field, Fields, Kind, Limits, Type, Variant};

/// The JSON Schema of the values of a type, on one line.
///
/// It holds what the definition says: documentation, ranges, defaults and, as `x-unit`, what the numbers count.
pub fn schema(ty: &'static Type) -> String {
    let mut writer = JsonWriter::one_line();
    writer.schema(ty);
    writer.finish()
}

/// The same without the definitions of the types inside, for a look at one type of many.
pub fn schema_alone(ty: &'static Type) -> String {
    let mut writer = JsonWriter::one_line();
    writer.object();
    writer.title(ty, "");
    writer.body(ty, ty, Place::default());
    writer.end();
    writer.finish()
}

/// The JSON Schema of a document that holds the type, for editors that check a file while it is written.
///
/// # Panics
///
/// Panics when the type isn't a struct with named fields, because no document holds it.
pub fn document_schema(ty: &'static Type) -> String {
    let Kind::Struct(fields) = &ty.kind else { panic!("a document needs a struct, and `{}` is none", ty.name) };
    let mut writer = JsonWriter::in_lines();
    writer.object();
    writer.name("$schema");
    writer.text("https://json-schema.org/draft/2020-12/schema");
    writer.title(ty, "");
    writer.fields(ty, fields, true);
    writer.definitions(ty);
    writer.end();
    let mut text = writer.finish();
    text.push('\n');
    text
}

/// What the field around a value says about it.
#[derive(Clone, Copy, Default)]
struct Place {
    docs: &'static str,
    unit: &'static str,
    limits: Limits,
}

impl JsonWriter {
    /// Adds the JSON Schema of a type as an object of its own.
    pub fn schema(&mut self, ty: &'static Type) {
        self.object();
        self.title(ty, "");
        self.body(ty, ty, Place::default());
        self.definitions(ty);
        self.end();
    }

    /// The definitions that others refer to. Types that wrap a number or a text stand where they are used instead.
    fn definitions(&mut self, root: &'static Type) {
        let types = definitions(root, Reach::Current).into_iter();
        let mut types = types.filter(|ty| ty.name != root.name && !is_simple(ty)).peekable();
        if types.peek().is_none() {
            return;
        }
        self.name("$defs");
        self.object();
        for ty in types {
            self.name(ty.name);
            self.object();
            self.title(ty, "");
            self.body(root, ty, Place::default());
            self.end();
        }
        self.end();
    }

    fn title(&mut self, ty: &'static Type, docs: &str) {
        if !ty.name.is_empty() {
            self.name("title");
            self.text(ty.name);
        }
        let docs = if docs.is_empty() { ty.docs } else { docs };
        if !docs.is_empty() {
            self.name("description");
            self.text(docs);
        }
    }

    /// A schema for a value inside of another one.
    fn part(&mut self, root: &'static Type, ty: &'static Type, place: Place, default: Option<fn(&mut Encoder)>) {
        self.object();
        if is_definition(ty) && !is_simple(ty) {
            self.name("$ref");
            self.text(&if ty.name == root.name { "#".to_owned() } else { format!("#/$defs/{}", ty.name) });
            if !place.docs.is_empty() {
                self.name("description");
                self.text(place.docs);
            }
        } else {
            self.title(ty, place.docs);
            self.body(root, ty, place);
        }
        if let Some(default) = default {
            let mut out = Encoder::new();
            default(&mut out);
            self.name("default");
            self.encoded(ty, &mut Decoder::new(out.as_bytes()));
        }
        self.end();
    }

    /// What the schema of a type says apart from its name and documentation.
    fn body(&mut self, root: &'static Type, ty: &'static Type, place: Place) {
        // The documentation belongs to the whole value, the unit and the limits to each number in it.
        let inner = Place { docs: "", ..place };
        match &ty.kind {
            Kind::Bool => self.kind("boolean"),
            Kind::Text => self.kind("string"),
            Kind::Unsigned { bits } => {
                self.number("integer", place, Some(0.0), Some((u64::MAX >> (u64::BITS - bits)) as f64));
            }
            Kind::Signed { bits } => {
                let largest = (i64::MAX >> (i64::BITS - bits)) as f64;
                self.number("integer", place, Some(-largest - 1.0), Some(largest));
            }
            Kind::F32 | Kind::F64 => self.number("number", place, None, None),
            Kind::Option(item) => {
                self.name("anyOf");
                self.list();
                if can_be_null(item()) {
                    self.object();
                    self.kind("array");
                    self.name("items");
                    self.part(root, item(), inner, None);
                    self.length(1);
                    self.end();
                } else {
                    self.part(root, item(), inner, None);
                }
                self.short_object();
                self.kind("null");
                self.end();
                self.end();
            }
            Kind::List(item) => {
                self.kind("array");
                self.name("items");
                self.part(root, item(), inner, None);
            }
            Kind::Set(item) => {
                self.kind("array");
                self.name("items");
                self.part(root, item(), inner, None);
                self.name("uniqueItems");
                self.raw("true");
            }
            // An empty schema allows everything.
            Kind::Json => {}
            Kind::Array { item, length } => {
                self.kind("array");
                self.name("items");
                self.part(root, item(), inner, None);
                self.length(*length);
            }
            Kind::Map { key, value } if has_text_form(key()) => {
                self.kind("object");
                self.name("additionalProperties");
                self.part(root, value(), Place::default(), None);
            }
            Kind::Map { key, value } => {
                self.kind("array");
                self.name("items");
                self.object();
                self.kind("array");
                self.name("prefixItems");
                self.list();
                self.part(root, key(), Place::default(), None);
                self.part(root, value(), Place::default(), None);
                self.end();
                self.length(2);
                self.end();
            }
            Kind::Struct(fields) => match fields.transparent() {
                Some(field) => self.body(root, (field.describe)(), place.around(field)),
                None => self.fields(root, fields, false),
            },
            Kind::Enum(variants) if variants.iter().all(|it| it.docs.is_empty() && it.fields.stored.is_empty()) => {
                self.name("enum");
                self.short_list();
                variants.iter().for_each(|variant| self.text(variant.name));
                self.end();
            }
            Kind::Enum(variants) => {
                if variants.iter().all(|variant| !variant.fields.stored.is_empty()) {
                    self.kind("object");
                }
                self.name("oneOf");
                self.list();
                variants.iter().for_each(|variant| self.variant(root, variant));
                self.end();
            }
        }
    }

    /// The fields of a struct, or of a variant after its name.
    fn fields(&mut self, root: &'static Type, fields: &'static Fields, is_document: bool) {
        if !fields.named {
            self.kind("array");
            self.name("prefixItems");
            self.list();
            fields.stored.iter().for_each(|field| self.field(root, field));
            self.end();
            return self.length(fields.stored.len());
        }
        self.kind("object");
        self.name("properties");
        self.object();
        if is_document {
            self.head_schema(root);
        }
        for field in fields.stored {
            self.name(field.name);
            self.field(root, field);
        }
        self.end();
        self.name("required");
        self.short_list();
        if is_document {
            self.text("$type");
            self.text("$versions");
        }
        fields.stored.iter().filter(|field| field.default.is_none()).for_each(|field| self.text(field.name));
        self.end();
        self.name("additionalProperties");
        self.raw("false");
    }

    fn head_schema(&mut self, root: &'static Type) {
        self.name("$type");
        self.constant(|writer| writer.text(root.name));
        self.name("$versions");
        self.object();
        self.kind("object");
        self.name("properties");
        self.object();
        for (name, version) in head_versions(root) {
            self.name(name);
            self.constant(|writer| writer.raw(&version.to_string()));
        }
        self.end();
        self.name("required");
        self.short_list();
        head_versions(root).for_each(|(name, _)| self.text(name));
        self.end();
        self.end();
    }

    fn field(&mut self, root: &'static Type, field: &'static Field) {
        let place = Place { docs: field.docs, ..Place::default().around(field) };
        self.part(root, (field.describe)(), place, field.default);
    }

    fn variant(&mut self, root: &'static Type, variant: &'static Variant) {
        self.object();
        if !variant.docs.is_empty() {
            self.name("description");
            self.text(variant.docs);
        }
        if variant.fields.stored.is_empty() {
            self.name("const");
            self.text(variant.name);
            return self.end();
        }
        self.kind("object");
        self.name("properties");
        self.object();
        self.name(variant.name);
        match variant.fields.transparent() {
            Some(field) => self.field(root, field),
            None => {
                self.object();
                self.fields(root, &variant.fields, false);
                self.end();
            }
        }
        self.end();
        self.name("required");
        self.short_list();
        self.text(variant.name);
        self.end();
        self.name("additionalProperties");
        self.raw("false");
        self.end();
    }

    fn kind(&mut self, kind: &str) {
        self.name("type");
        self.text(kind);
    }

    fn constant(&mut self, value: impl FnOnce(&mut Self)) {
        self.short_object();
        self.name("const");
        value(self);
        self.end();
    }

    fn number(&mut self, kind: &str, place: Place, min: Option<f64>, max: Option<f64>) {
        self.kind(kind);
        let limits = place.limits.and(Limits { min, max });
        for (name, limit) in [("minimum", limits.min), ("maximum", limits.max)] {
            if let Some(limit) = limit {
                self.name(name);
                self.raw(&limit.to_string());
            }
        }
        if !place.unit.is_empty() {
            self.name("x-unit");
            self.text(place.unit);
        }
    }

    fn length(&mut self, length: usize) {
        for name in ["minItems", "maxItems"] {
            self.name(name);
            self.raw(&length.to_string());
        }
    }
}

impl Place {
    /// What the inside of a type that wraps another one gets to know.
    fn around(self, field: &Field) -> Self {
        let unit = if field.unit.is_empty() { self.unit } else { field.unit };
        Self { docs: self.docs, unit, limits: self.limits.and(field.limits) }
    }
}
