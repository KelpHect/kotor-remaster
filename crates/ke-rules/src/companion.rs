/// The companions of K2 with rules of their own for levels: they learn some feats by themselves, or can't learn some.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Companion {
    Handmaiden,
    BaoDur,
    Hanharr,
    Hk47,
    G0t0,
    Atton,
    Kreia,
}

impl Companion {
    pub(crate) const ALL: [Self; 7] =
        [Self::Handmaiden, Self::BaoDur, Self::Hanharr, Self::Hk47, Self::G0t0, Self::Atton, Self::Kreia];

    /// The companion with this tag.
    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|companion| companion.tag().eq_ignore_ascii_case(tag))
    }

    /// The tag, which is also the name of a column in `feat.2da`.
    pub(crate) fn tag(self) -> &'static str {
        match self {
            Self::Handmaiden => "handmaiden",
            Self::BaoDur => "baodur",
            Self::Hanharr => "hanharr",
            Self::Hk47 => "hk47",
            Self::G0t0 => "g0t0",
            Self::Atton => "atton",
            Self::Kreia => "kreia",
        }
    }
}
