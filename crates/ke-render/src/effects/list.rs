use std::ops::Range;

use ke_formats::ResRef;

use super::Quad;

/// Quads in the order in which they are drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuadList {
    quads: Vec<Quad>,
    runs: Vec<QuadRun>,
}

/// Quads that follow each other and are drawn in the same way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuadRun {
    /// How they are drawn.
    pub style: QuadStyle,
    /// Which ones they are.
    pub quads: Range<usize>,
}

/// How quads are drawn. They hide nothing and take no light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuadStyle {
    /// The texture. Its colours and those of the corners are multiplied. Without a name there are only the corners.
    pub texture: ResRef,
    /// What happens with that colour.
    pub mixing: Mixing,
    /// Whether fog hides them.
    pub has_fog: bool,
}

/// How a colour gets into the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mixing {
    /// Over what is there, by its alpha.
    #[default]
    Over,
    /// Added to what is there, by its alpha.
    Add,
    /// In place of what is there, where its alpha is over the limit of the texture.
    Replace,
    /// Added as it is, whatever its alpha, and nothing hides it.
    Flare,
}

impl QuadList {
    /// Takes everything out.
    pub fn clear(&mut self) {
        self.quads.clear();
        self.runs.clear();
    }

    /// All quads.
    pub fn quads(&self) -> &[Quad] {
        &self.quads
    }

    /// How they are drawn, in this order.
    pub fn runs(&self) -> &[QuadRun] {
        &self.runs
    }

    /// Adds the quads that `fill` makes at the end.
    pub(crate) fn add(&mut self, style: QuadStyle, fill: impl FnOnce(&mut Vec<Quad>)) {
        let start = self.quads.len();
        fill(&mut self.quads);
        let end = self.quads.len();
        match self.runs.last_mut() {
            _ if start == end => {}
            Some(last) if last.style == style => last.quads.end = end,
            _ => self.runs.push(QuadRun { style, quads: start..end }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::Corner;

    #[test]
    fn neighbours_that_look_alike_are_drawn_together() {
        let mut list = QuadList::default();
        let add = QuadStyle { mixing: Mixing::Add, ..QuadStyle::default() };
        for (style, count) in [(add, 2), (add, 1), (QuadStyle::default(), 0), (add, 1), (QuadStyle::default(), 3)] {
            list.add(style, |quads| quads.extend(std::iter::repeat_n([Corner::default(); 4], count)));
        }
        let runs: Vec<_> = list.runs().iter().map(|run| (run.style.mixing, run.quads.clone())).collect();
        assert_eq!(runs, [(Mixing::Add, 0..4), (Mixing::Over, 4..7)]);
        list.clear();
        assert_eq!(list, QuadList::default());
    }
}
