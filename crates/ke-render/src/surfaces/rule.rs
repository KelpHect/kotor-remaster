//! The kinds of textures that are in no list: those of mods, and those that no model of the games shows.

use std::collections::BTreeMap;

use ke_formats::{Blending, ProcedureKind, Txi};

use super::SurfaceKind;
use SurfaceKind::*;

/// Parts of names and what they say, the surer ones first.
const WORDS: &[(SurfaceKind, &[&str])] = &[
    (Water, &["water", "ocean", "wave", "acid", "puddle"]),
    (Sky, &["sky", "cloud", "stars", "nebula", "planet"]),
    (Glass, &["glass", "window", "crystal"]),
    (Wood, &["wood", "bark", "trunk", "plank", "branch"]),
    (
        Leaves,
        &[
            "leaf", "leav", "grass", "ivy", "fern", "tree", "bush", "plant", "moss", "vine", "palm", "frond", "shrub",
            "flower", "weed", "foliage",
        ],
    ),
    (Screen, &["screen", "scrn", "monitor", "display", "sign", "kiosk"]),
    (LightPanel, &["light", "lite", "lamp", "neon", "bulb"]),
    (Hologram, &["holo", "forcef", "shield"]),
    (
        Cloth,
        &[
            "cloth", "carpet", "fabric", "sack", "tapest", "banner", "curtain", "flag", "tent", "cushion", "pillow",
            "blanket", "robe",
        ],
    ),
    (Skin, &["head", "face", "skin"]),
    (Metal, &["steel", "iron", "pipe", "grate", "vent", "duct", "engine", "chrome"]),
    (
        PaintedMetal,
        &[
            "metal", "panel", "panl", "hull", "fighter", "hawk", "machine", "console", "comp", "door", "dor0",
            "locker", "crate", "barrel", "droid", "drd",
        ],
    ),
    (PolishedStone, &["marble"]),
    (Sand, &["sand", "dune", "beach", "snow"]),
    (Earth, &["dirt", "mud", "gravel", "ground", "earth", "soil"]),
    (Stone, &["rock", "stone", "brick", "cliff", "cobble", "boulder", "cave", "statue", "concrete", "plaster"]),
    (Shade, &["shad", "blast", "blst"]),
];

/// The kind of a texture that is in no list.
///
/// The games number their variants, so a texture is like one in the lists whose name differs only in the number at its end.
/// Then what its settings do with it counts, then the words in its name, and at last what most of its set are made of.
pub(super) fn guess(name: &str, settings: &Txi, listed: &BTreeMap<String, SurfaceKind>) -> SurfaceKind {
    let stem = name.trim_end_matches(|letter: char| letter.is_ascii_digit());
    if stem.len() > 3 {
        let same_stem = listed.range(stem.to_owned()..).take_while(|(other, _)| other.starts_with(stem));
        let mut variants =
            same_stem.filter(|(other, _)| other[stem.len()..].bytes().all(|letter| letter.is_ascii_digit()));
        if let Some((_, kind)) = variants.next() {
            return *kind;
        }
    }
    if settings.procedure.as_ref().is_some_and(|procedure| matches!(procedure.kind, ProcedureKind::Water { .. })) {
        return Water;
    }
    if settings.blending == Blending::Additive {
        return Hologram;
    }
    // The first letters name the set and not the thing: `lda_rock` is a rock of Dantooine.
    let (set, thing) = name.split_once('_').filter(|(set, _)| set.len() <= 3).unwrap_or(("", name));
    if let Some((kind, _)) = WORDS.iter().find(|(_, words)| words.iter().any(|word| thing.contains(word))) {
        return *kind;
    }
    if let Some(kind) = character(name) {
        return kind;
    }
    if settings.environment.or(settings.bumpy_shiny).is_some() {
        return PaintedMetal;
    }
    most_common(set, listed).unwrap_or(Stone)
}

/// What the names of people, animals, weapons and items say.
fn character(name: &str) -> Option<SurfaceKind> {
    let without_number = name.trim_end_matches(|letter: char| letter.is_ascii_digit());
    let is_person = name.starts_with("n_") || name.starts_with("p_");
    match name.as_bytes() {
        [b'p', b'm' | b'f', b'h', ..] => Some(Skin),
        [b'p', b'm' | b'f', b'b', ..] => Some(Cloth),
        _ if is_person && without_number.ends_with('h') => Some(Skin),
        _ if is_person => Some(Cloth),
        [b'c', b'_', ..] => Some(Hide),
        [b'w', b'_', ..] => Some(Metal),
        [b'i' | b'v', b'_', ..] => Some(PaintedMetal),
        _ => None,
    }
}

/// What walls and floors of a set are made of, for the most part.
fn most_common(set: &str, listed: &BTreeMap<String, SurfaceKind>) -> Option<SurfaceKind> {
    if set.is_empty() {
        return None;
    }
    let set = format!("{set}_");
    let same_set = listed.range(set.clone()..).take_while(|(name, _)| name.starts_with(&set));
    let mut counts = BTreeMap::new();
    for (_, kind) in same_set.filter(|(_, kind)| matches!(kind, Metal | PaintedMetal | Stone | Wood | Earth | Sand)) {
        *counts.entry(*kind).or_insert(0) += 1;
    }
    counts.into_iter().max_by_key(|(_, count)| *count).map(|(kind, _)| kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guess_of(name: &str, settings: &str) -> SurfaceKind {
        let listed = [("c_wraid01", Hide), ("lxx_wall01", Stone), ("lxx_wall02", Stone), ("lxx_trim01", PaintedMetal)];
        let listed = listed.map(|(name, kind)| (name.to_owned(), kind)).into();
        guess(name, &Txi::read(settings.as_bytes()), &listed)
    }

    #[test]
    fn a_variant_is_like_the_texture_it_varies() {
        assert_eq!(guess_of("c_wraid04", ""), Hide);
        assert_eq!(guess_of("lxx_trim07", ""), PaintedMetal, "though most of the set is stone");
    }

    #[test]
    fn settings_count_before_names_and_names_before_the_set() {
        assert_eq!(guess_of("lxx_metalglow", "blending additive"), Hologram);
        assert_eq!(guess_of("lxx_bark02", ""), Wood);
        assert_eq!(guess_of("lxx_thing", "envmaptexture cm_baremetal"), PaintedMetal);
        assert_eq!(guess_of("lxx_thing", ""), Stone, "as most of the set");
        assert_eq!(guess_of("pmha12", ""), Skin);
        assert_eq!(guess_of("n_somebodyh01", ""), Skin);
        assert_eq!(guess_of("w_axe_001", ""), Metal);
    }
}
