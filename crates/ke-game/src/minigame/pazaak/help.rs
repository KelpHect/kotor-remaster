use ke_frame::{PazaakHelp, PazaakSpot};
use ke_reflect::Reflect;

/// The numbers of the texts in the talk table.
pub(super) mod text {
    pub const CONTINUE: u32 = 0x96df;
    pub const BACK: u32 = 0x96e0;
    pub const END_TUTORIAL: u32 = 0x96e1;
    pub const CANCEL: u32 = 0x96e2;
}

/// The box that explains the game to a beginner (K1 0x0067def0). Without a tutorial it never opens.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "PazaakHelpBox")]
pub struct Help {
    /// Whether the game was started with a tutorial.
    pub enabled: bool,
    page: Option<Page>,
}

/// What the box shows.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "PazaakHelpPage")]
struct Page {
    /// The texts, one per page.
    texts: Vec<u32>,
    /// The page that is seen.
    number: u32,
    /// The words on the first button.
    on: u32,
    /// The words on the second button.
    back: u32,
    /// Whether the second button is there on the first page.
    asks: bool,
    spot: PazaakSpot,
}

/// How the box was closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Closed {
    /// The text that was seen last.
    pub text: u32,
    /// Whether the player agreed.
    pub agreed: bool,
}

impl Help {
    /// The box of a game with or without a tutorial. It is closed.
    pub(super) fn new(enabled: bool) -> Self {
        Self { enabled, page: None }
    }

    /// Whether the box is open.
    pub(super) fn is_open(&self) -> bool {
        self.page.is_some()
    }

    /// Shows a text with one button (K1 0x0067dfc0).
    pub(super) fn show(&mut self, text: u32) {
        self.show_pages(&[text], PazaakSpot::Middle);
    }

    /// Shows a text that the player agrees to or not.
    pub(super) fn ask(&mut self, text: u32, on: u32, back: u32) {
        self.open(&[text], on, back, PazaakSpot::Middle, true);
    }

    /// Shows texts one after the other. The player can leaf back (K1 0x0067e0b0).
    pub(super) fn show_pages(&mut self, texts: &[u32], spot: PazaakSpot) {
        self.open(texts, text::CONTINUE, text::BACK, spot, false);
    }

    fn open(&mut self, texts: &[u32], on: u32, back: u32, spot: PazaakSpot, asks: bool) {
        self.page = self.enabled.then(|| Page { texts: texts.to_vec(), number: 0, on, back, asks, spot });
    }

    /// The first button (K1 0x0067d260).
    pub(super) fn go_on(&mut self) -> Option<Closed> {
        let page = self.page.as_mut()?;
        if page.number as usize + 1 < page.texts.len() {
            page.number += 1;
            return None;
        }
        self.close(true)
    }

    /// The second button, or the key that closes a screen.
    pub(super) fn go_back(&mut self) -> Option<Closed> {
        let page = self.page.as_mut()?;
        if let Some(number) = page.number.checked_sub(1) {
            page.number = number;
            return None;
        }
        let agreed = !page.asks;
        self.close(agreed)
    }

    fn close(&mut self, agreed: bool) -> Option<Closed> {
        let page = self.page.take()?;
        Some(Closed { text: page.text(), agreed })
    }

    /// What the screen shows.
    pub(super) fn view(&self) -> Option<PazaakHelp> {
        let page = self.page.as_ref()?;
        let back = (page.asks || page.number > 0).then_some(page.back);
        Some(PazaakHelp { text: page.text(), on: page.on, back, spot: page.spot })
    }
}

impl Page {
    fn text(&self) -> u32 {
        self.texts.get(self.number as usize).copied().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn help() -> Help {
        Help::new(true)
    }

    #[test]
    fn it_stays_closed_without_a_tutorial() {
        let mut help = Help::default();
        help.show(1);
        assert!(!help.is_open() && help.go_on().is_none() && help.view().is_none());
    }

    #[test]
    fn pages_can_be_leafed_through() {
        let mut help = help();
        help.show_pages(&[1, 2], PazaakSpot::AboveHand);
        let page = |text, back| Some(PazaakHelp { text, on: text::CONTINUE, back, spot: PazaakSpot::AboveHand });
        assert_eq!(help.view(), page(1, None));
        assert_eq!((help.go_on(), help.view()), (None, page(2, Some(text::BACK))));
        assert_eq!((help.go_back(), help.view()), (None, page(1, None)));
        help.go_on();
        assert_eq!(help.go_on(), Some(Closed { text: 2, agreed: true }));
        assert!(!help.is_open());
    }

    #[test]
    fn only_a_question_can_be_refused() {
        let mut help = help();
        help.show(1);
        assert_eq!(help.go_back(), Some(Closed { text: 1, agreed: true }));
        help.ask(2, 3, 4);
        assert_eq!(help.view().and_then(|page| page.back), Some(4));
        assert_eq!(help.go_back(), Some(Closed { text: 2, agreed: false }));
        help.ask(2, 3, 4);
        assert_eq!(help.go_on(), Some(Closed { text: 2, agreed: true }));
    }
}
