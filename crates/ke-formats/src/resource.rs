use std::fmt;

use ke_reflect::{DecodeError, Decoder, Encoder, Kind, Reflect, Type};

/// Which of the two games a file or an install belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
pub enum Game {
    /// Knights of the Old Republic.
    K1,
    /// Knights of the Old Republic II: The Sith Lords.
    K2,
}

/// The name of a resource: up to 16 ASCII characters, without regard to case.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResRef([u8; 16]);

impl ResRef {
    /// The name in `bytes`, which ends at a zero or at the end. `None` when it is longer than 16 bytes or not ASCII.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let length = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
        let name = &bytes[..length];
        let mut this = Self::default();
        this.0.get_mut(..length)?.copy_from_slice(name);
        this.0.make_ascii_lowercase();
        name.is_ascii().then_some(this)
    }

    /// The name `text`. `None` when it is longer than 16 characters or not ASCII.
    pub fn new(text: &str) -> Option<Self> {
        Self::from_bytes(text.as_bytes())
    }

    /// The name in lower case.
    pub fn as_str(&self) -> &str {
        let length = self.0.iter().position(|byte| *byte == 0).unwrap_or(self.0.len());
        std::str::from_utf8(&self.0[..length]).expect("only ASCII gets in")
    }

    /// Whether this names nothing.
    pub fn is_empty(&self) -> bool {
        self.0[0] == 0
    }
}

impl Reflect for ResRef {
    fn describe() -> &'static Type {
        const {
            &Type {
                name: "ResRef",
                docs: "The name of a resource: up to 16 ASCII characters, without regard to case.",
                ..Type::unnamed(Kind::Text)
            }
        }
    }

    fn encode(&self, out: &mut Encoder) {
        out.text(self.as_str());
    }

    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let start = input.offset();
        let text = input.text()?;
        Self::new(text).ok_or_else(|| input.error(start, "a resource name has at most 16 ASCII characters"))
    }
}

impl fmt::Display for Game {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Self::K1 => "Knights of the Old Republic",
            Self::K2 => "Knights of the Old Republic II",
        })
    }
}

impl fmt::Display for ResRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.as_str())
    }
}

impl fmt::Debug for ResRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

/// The name of a resource as a file spells it, capitals included.
///
/// It is for writing a file back as it was. Resources are compared and looked up by the [`ResRef`] in it.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct StoredName([u8; 16]);

impl StoredName {
    /// The name in `bytes`, which ends at a zero or at the end. `None` when it is longer than 16 bytes or not ASCII.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let length = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
        let name = &bytes[..length];
        let mut this = Self::default();
        this.0.get_mut(..length)?.copy_from_slice(name);
        name.is_ascii().then_some(this)
    }

    /// The name `text`. `None` when it is longer than 16 characters or not ASCII.
    pub fn new(text: &str) -> Option<Self> {
        Self::from_bytes(text.as_bytes())
    }

    /// The name with its capitals.
    pub fn as_str(&self) -> &str {
        let length = self.0.iter().position(|byte| *byte == 0).unwrap_or(self.0.len());
        std::str::from_utf8(&self.0[..length]).expect("only ASCII gets in")
    }

    /// The name filled up with zeros, as archives store it.
    pub fn to_bytes(self) -> [u8; 16] {
        self.0
    }

    /// The name without regard to case.
    pub fn resref(self) -> ResRef {
        ResRef(self.0.map(|byte| byte.to_ascii_lowercase()))
    }
}

impl From<ResRef> for StoredName {
    fn from(name: ResRef) -> Self {
        Self(name.0)
    }
}

impl fmt::Display for StoredName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.as_str())
    }
}

impl fmt::Debug for StoredName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

/// The kind of a resource, by the number that archives store.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResType(pub u16);

macro_rules! resource_types {
    ($($(#[$doc:meta])* $name:ident = $number:literal, $extension:literal;)+) => {
        impl ResType {
            $($(#[$doc])* pub const $name: Self = Self($number);)+

            const KNOWN: &[(Self, &str)] = &[$((Self::$name, $extension)),+];
        }
    };
}

resource_types! {
    /// Settings or other data without a format of its own.
    RES = 0, "res";
    /// Targa picture.
    TGA = 3, "tga";
    /// Sound.
    WAV = 4, "wav";
    /// Settings text.
    INI = 7, "ini";
    /// Compressed sound.
    MP3 = 8, "mp3";
    /// Text.
    TXT = 10, "txt";
    /// Model.
    MDL = 2002, "mdl";
    /// Script source.
    NSS = 2009, "nss";
    /// Compiled script.
    NCS = 2010, "ncs";
    /// Module archive.
    MOD = 2011, "mod";
    /// Area.
    ARE = 2012, "are";
    /// Module information.
    IFO = 2014, "ifo";
    /// Player character.
    BIC = 2015, "bic";
    /// Walkmesh of a room.
    WOK = 2016, "wok";
    /// Data table.
    TWO_DA = 2017, "2da";
    /// Table of all texts.
    TLK = 2018, "tlk";
    /// Texture settings.
    TXI = 2022, "txi";
    /// The objects of an area.
    GIT = 2023, "git";
    /// Item template in an older format.
    BTI = 2024, "bti";
    /// Item template.
    UTI = 2025, "uti";
    /// Creature template in an older format.
    BTC = 2026, "btc";
    /// Creature template.
    UTC = 2027, "utc";
    /// Conversation.
    DLG = 2029, "dlg";
    /// Palette of templates for the area editor.
    ITP = 2030, "itp";
    /// Trigger template.
    UTT = 2032, "utt";
    /// DirectDraw texture.
    DDS = 2033, "dds";
    /// Sound emitter template.
    UTS = 2035, "uts";
    /// Letter table for random names.
    LTR = 2036, "ltr";
    /// Structured data without a name of its own.
    GFF = 2037, "gff";
    /// Factions.
    FAC = 2038, "fac";
    /// Encounter template.
    UTE = 2040, "ute";
    /// Door template.
    UTD = 2042, "utd";
    /// Placeable template.
    UTP = 2044, "utp";
    /// Interface layout.
    GUI = 2047, "gui";
    /// Merchant template.
    UTM = 2051, "utm";
    /// Walkmesh of a door.
    DWK = 2052, "dwk";
    /// Walkmesh of a placeable.
    PWK = 2053, "pwk";
    /// Journal.
    JRL = 2056, "jrl";
    /// Saved game or saved module.
    SAV = 2057, "sav";
    /// Waypoint template.
    UTW = 2058, "utw";
    /// Sound set of a creature.
    SSF = 2060, "ssf";
    /// Bink movie.
    BIK = 2063, "bik";
    /// Room layout.
    LYT = 3000, "lyt";
    /// Which rooms see which.
    VIS = 3001, "vis";
    /// Resource archive.
    RIM = 3002, "rim";
    /// Path points.
    PTH = 3003, "pth";
    /// Lip movements.
    LIP = 3004, "lip";
    /// Texture.
    TPC = 3007, "tpc";
    /// Vertices of a model.
    MDX = 3008, "mdx";
    /// Resource archive.
    ERF = 9997, "erf";
    /// Resources listed by the key file.
    BIF = 9998, "bif";
    /// List of the resources in all BIF files.
    KEY = 9999, "key";
    /// Model of the remaster in the glTF format. The games don't know it.
    GLB = 60_000, "glb";
    /// Picture in such a model. The games don't know it.
    PNG = 60_001, "png";
}

impl ResType {
    /// The file extension in lower case, for types that have one.
    pub fn extension(self) -> Option<&'static str> {
        Self::KNOWN.iter().find(|(kind, _)| *kind == self).map(|(_, extension)| *extension)
    }

    /// The type with this file extension, without regard to case.
    pub fn from_extension(extension: &str) -> Option<Self> {
        Self::KNOWN.iter().find(|(_, known)| known.eq_ignore_ascii_case(extension)).map(|(kind, _)| *kind)
    }
}

impl fmt::Display for ResType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.extension() {
            Some(extension) => f.pad(extension),
            None => write!(f, "type{}", self.0),
        }
    }
}

impl fmt::Debug for ResType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Names one resource: its name and its type.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResId {
    /// The name.
    pub name: ResRef,
    /// The type.
    pub kind: ResType,
}

impl ResId {
    /// Joins a name and a type.
    pub fn new(name: ResRef, kind: ResType) -> Self {
        Self { name, kind }
    }
}

impl fmt::Display for ResId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.name, self.kind)
    }
}

impl fmt::Debug for ResId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_ignore_case_and_end_at_a_zero() {
        let name = ResRef::from_bytes(b"END_M01AA\0junk..").expect("ASCII");
        assert_eq!(name.as_str(), "end_m01aa");
        assert_eq!(Some(name), ResRef::new("End_M01aa"));
        assert_eq!(ResRef::new("").map(|name| name.is_empty()), Some(true));
    }

    #[test]
    fn stored_names_keep_their_capitals() {
        let name = StoredName::from_bytes(b"AVAILNPC0\0junk").expect("ASCII");
        assert_eq!(name.as_str(), "AVAILNPC0");
        assert_eq!(name.to_bytes(), *b"AVAILNPC0\0\0\0\0\0\0\0");
        assert_eq!(Some(name.resref()), ResRef::new("availnpc0"));
    }

    #[test]
    fn refuses_names_the_archives_cannot_store() {
        assert!(ResRef::new("sixteen_letters_").is_some() && StoredName::new("sixteen_letters_").is_some());
        assert!(ResRef::new("seventeen_letters").is_none() && StoredName::new("seventeen_letters").is_none());
        assert!(ResRef::new("ação").is_none() && StoredName::new("ação").is_none());
    }

    #[test]
    fn a_stored_name_keeps_to_the_rules() {
        let mut out = Encoder::new();
        "Seventeen_Letters".to_owned().encode(&mut out);
        assert!(ResRef::decode(&mut Decoder::new(out.as_bytes())).is_err());
        out.clear();
        let name = ResRef::new("k_def_spawn01").expect("short");
        name.encode(&mut out);
        assert_eq!(ResRef::decode(&mut Decoder::new(out.as_bytes())), Ok(name));
    }

    #[test]
    fn types_and_extensions_map_both_ways() {
        for (kind, extension) in ResType::KNOWN {
            assert_eq!(ResType::from_extension(&extension.to_uppercase()), Some(*kind));
            assert_eq!(kind.extension(), Some(*extension));
        }
        let id = ResId::new(ResRef::new("appearance").expect("short"), ResType::TWO_DA);
        assert_eq!(id.to_string(), "appearance.2da");
        assert_eq!(ResType(1234).to_string(), "type1234");
    }
}
