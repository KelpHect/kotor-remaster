/// What the player looked at last in the menu. Its pages show that again the next time.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Habits {
    /// The place for equipment, by its number.
    pub slot: Option<u8>,
    /// Which things the inventory shows, by its place in the round (K1 +0xbc1 of the interface).
    pub filter: usize,
    /// Whether skills, powers or feats are shown, by number (+0xbc0).
    pub abilities: usize,
    /// Whether the journal shows the quests that have ended (+0xbc4).
    pub ended_quests: bool,
    /// Which messages are shown: 0 for the conversations and 1 for those of the game (+0xbc8). K2 has more (+0xfc8).
    pub messages: usize,
}
