/// What the pointer looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Cursor {
    /// Nothing special.
    #[default]
    Arrow,
    /// A click makes this the target.
    Select,
    /// A click talks to somebody.
    Talk,
    /// A click attacks somebody.
    Attack,
    /// A click opens a door.
    Open,
    /// A click uses something.
    Use,
    /// A click breaks something open.
    Bash,
    /// A click makes a mine harmless.
    DisableMine,
    /// A click picks a mine up.
    RecoverMine,
    /// A click does something else, or nothing.
    Refused,
    /// There is no pointer.
    Hidden,
}

impl Cursor {
    /// The names of its pictures while the button is up and while it is down (K1 0x0078d240). Its point is the upper left
    /// corner of the picture.
    pub const fn pictures(self) -> Option<[&'static str; 2]> {
        let pictures = match self {
            Self::Arrow => ["gui_mp_defaultu", "gui_mp_defaultd"],
            Self::Select => ["gui_mp_selectu", "gui_mp_selectd"],
            Self::Talk => ["gui_mp_talku", "gui_mp_talkd"],
            Self::Attack => ["gui_mp_killu", "gui_mp_killd"],
            Self::Open => ["gui_mp_dooru", "gui_mp_doord"],
            Self::Use => ["gui_mp_useu", "gui_mp_used"],
            Self::Bash => ["gui_mp_bashu", "gui_mp_bashd"],
            Self::DisableMine => ["gui_mp_dismineu", "gui_mp_dismined"],
            Self::RecoverMine => ["gui_mp_recmineu", "gui_mp_recmined"],
            // The original looks for the second one without its last letter, and finds nothing.
            Self::Refused => ["gui_mp_invalidu", "gui_mp_invalidd"],
            Self::Hidden => return None,
        };
        Some(pictures)
    }
}
