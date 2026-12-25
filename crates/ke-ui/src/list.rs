use std::ops::Range;

use ke_math::Vec3;

use crate::canvas::Canvas;
use crate::scroll_bar::{ScrollBar, ScrollPart};
use crate::{Border, Extent, Pulse};

/// A box of rows with a scroll bar.
///
/// This is only the box: how rows are spread over it and scrolled. What a row looks like is up to
/// [`Row`](crate::row::Row).
#[derive(Clone, Debug, Default)]
pub(crate) struct ListBox {
    pub border: Border,
    /// Painted behind the rows.
    pub color: Option<Vec3>,
    pub bar: ScrollBar,
    pub bar_on_left: bool,
    /// Space around and between the rows.
    pub padding: i32,
    /// Moving on from the last row selects the first.
    pub looping: bool,
    /// Whether a row is chosen by a click. In most lists it is enough to point at it.
    pub needs_click: bool,
    /// Whether a row that is too tall is scrolled by pixels instead of lines.
    pub scrolls_by_pixel: bool,
    /// Whether every row is as tall as it wants to be, instead of as tall as the tallest.
    pub is_uneven: bool,
    /// Whether only those rows are drawn that lie in the box as a whole.
    pub whole_rows: bool,
    /// Whether it stays where it is when it gets other rows.
    pub stays: bool,
    /// Whether its bar is only there when some row is out of sight.
    pub hides_idle_bar: bool,
    pub selected: Option<usize>,
    /// The first row that is seen, or the first line when a single row is taller than the box.
    first: i32,
    /// The row at the lower end of an uneven list that was scrolled down to it.
    last: Option<usize>,
    /// Where each row is, seen from the inside of the box.
    rows: Vec<Extent>,
    /// How tall the tallest row wants to be.
    row_height: i32,
    /// How tall a line of text is, for a row that is taller than the box.
    line_height: i32,
    /// Where the box is, and its inside.
    outside: Extent,
    inside: Extent,
}

impl ListBox {
    /// An empty list.
    pub(crate) fn new(border: Border, color: Option<Vec3>, bar: ScrollBar) -> Self {
        Self { border, color, bar, ..Self::default() }
    }

    /// Puts the parts into place with another width for the bar.
    pub(crate) fn place_with_bar(&mut self, extent: Extent, bar_width: i32) {
        self.outside = Extent::default();
        self.bar.extent.width = bar_width;
        self.place(extent);
    }

    /// Puts the parts into place (K1 0x0041bf80, 0x004181f0).
    pub(crate) fn place(&mut self, extent: Extent) {
        if self.outside == extent {
            return;
        }
        self.outside = extent;
        let bar_width = self.bar.extent.width.min(extent.width);
        let mut frame = Extent { width: extent.width - bar_width, ..extent };
        let mut bar = Extent { width: bar_width, ..extent };
        if self.bar_on_left {
            frame.left += bar_width;
        } else {
            bar.left += frame.width;
        }
        self.bar.extent = bar;
        self.inside = self.border.inner(frame);
        self.organize();
    }

    /// The frame around the rows.
    fn frame(&self) -> Extent {
        let (outside, bar_width) = (self.outside, self.bar.extent.width);
        let left = if self.bar_on_left { bar_width } else { 0 };
        Extent { left: outside.left + left, width: outside.width - bar_width, ..outside }
    }

    /// The inside of the box, where the rows are.
    pub(crate) fn inside(&self) -> Extent {
        self.inside
    }

    /// Where each row is, seen from the inside.
    pub(crate) fn rows(&self) -> &[Extent] {
        &self.rows
    }

    /// Shows new rows that want to be this tall, from the first one on. `line_height` is that of their text.
    pub(crate) fn set_rows(&mut self, heights: impl Iterator<Item = i32>, line_height: i32) {
        self.rows.clear();
        self.rows.extend(heights.map(|height| Extent { height, ..Extent::default() }));
        self.row_height = self.rows.iter().map(|row| row.height).max().unwrap_or(0);
        self.line_height = if self.scrolls_by_pixel { 1 } else { line_height };
        self.last = None;
        if self.stays {
            // Where the list has become shorter, its last row is the chosen one (K1 0x006c0be0).
            self.selected = self.selected.map(|row| row.min(self.rows.len().saturating_sub(1)));
        } else {
            self.first = 0;
        }
        self.organize();
        self.select(self.selected);
    }

    fn step(&self) -> i32 {
        self.row_height + self.padding
    }

    /// Whether one row is too tall for the box and is scrolled line by line (K1 0x0041a290).
    pub(crate) fn is_oversized(&self) -> bool {
        self.step() > self.inside.height && !self.rows.is_empty() && !self.is_uneven
    }

    /// How many rows fit.
    fn per_page(&self) -> i32 {
        if self.step() > 0 { self.inside.height / self.step() } else { 0 }
    }

    /// How many lines of a row that is too tall fit.
    fn lines_per_page(&self) -> f32 {
        if self.line_height == 0 { 1.0 } else { (f64::from(self.inside.height) / f64::from(self.line_height)) as f32 }
    }

    /// How many places there are to scroll to.
    fn places(&self) -> i32 {
        if self.is_uneven {
            return (self.rows.len() as i32 - self.bar.visible + 1).max(1);
        }
        if !self.is_oversized() {
            return (self.rows.len() as i32 - self.per_page() + 1).max(1);
        }
        if self.inside.height == 0 {
            return 1;
        }
        // K1 0x004182b0.
        let lines = self.lines_per_page();
        let all = f64::from(self.row_height) * f64::from(lines) / f64::from(self.inside.height) + f64::from(0.9999_f32);
        all as i32 - lines as i32 + 1
    }

    /// Puts the rows where they belong for the place the list is scrolled to (K1 0x0041b140, 0x0041a2d0).
    fn organize(&mut self) {
        if self.is_uneven && !self.rows.is_empty() {
            return self.organize_uneven();
        }
        let (padding, inside) = (self.padding, self.inside);
        let width = inside.width - 2 * padding;
        let row = |top, height| Extent { left: padding, top, width, height };
        self.first = self.first.clamp(0, self.places() - 1);
        if self.row_height == 0 || self.rows.is_empty() {
            (self.bar.max, self.bar.value, self.bar.visible) = (1, 1, 1);
            return;
        }
        if self.is_oversized() {
            let (height, places) = (self.row_height, self.places());
            let (first, last) = (self.first, places - 1);
            self.bar.max = height - inside.height + 1;
            self.bar.visible = inside.height;
            let top;
            if first == last {
                top = inside.height - height - padding;
                self.bar.value = height.min(self.bar.max);
            } else {
                let scrolled = f64::from(inside.height * first) / f64::from(self.lines_per_page());
                top = padding - scrolled as i32;
                let part = f64::from(first) / f64::from(last);
                self.bar.value = (part * f64::from(height - inside.height)) as i32;
            }
            // Only the first row is drawn (K1 0x0041a3e0).
            self.rows.fill(Extent::default());
            self.rows[0] = row(top, height);
            return;
        }
        let per_page = self.per_page();
        self.bar.max = self.places();
        self.bar.visible = per_page.min(self.rows.len() as i32);
        self.bar.value = self.first;
        // What is left over is shared among the rows of a page, and the first ones get one more each.
        let spare = inside.height - self.step() * per_page - padding;
        let (share, mut more) = (spare / per_page, spare % per_page);
        let mut top = padding - self.step() * self.first;
        let page = self.first..self.first + per_page;
        for (number, place) in (0..).zip(&mut self.rows) {
            let mut height = self.row_height;
            if page.contains(&number) {
                // A rest below zero never gets to zero by counting down.
                let longer = i32::from(more != 0);
                more -= longer;
                height += share + longer;
            }
            *place = row(top, height);
            top += height + padding;
        }
    }

    /// Puts rows of different heights where they belong: one lies at the upper or the lower end of the box, and the others
    /// go on from it in both directions (K1 0x00419ee0).
    fn organize_uneven(&mut self) {
        let (padding, inside) = (self.padding, self.inside);
        let count = self.rows.len();
        let fixed = self.last.unwrap_or(self.first.max(0) as usize).min(count - 1);
        let start = if self.last.is_some() { inside.height - self.rows[fixed].height - padding } else { padding };
        let (before, after) = self.rows.split_at_mut(fixed);
        let place = |row: &mut Extent, top| (row.left, row.top, row.width) = (padding, top, inside.width - 2 * padding);
        let mut top = start;
        for row in before.iter_mut().rev() {
            top -= row.height + padding;
            place(row, top);
        }
        let mut top = start;
        for row in after {
            place(row, top);
            top += row.height + padding;
        }
        let (first, last) = if self.last.is_some() {
            let cut_off = self.rows[..fixed].iter().rposition(|row| row.top < 0);
            (cut_off.map_or(0, |row| row + 1), fixed)
        } else {
            let mut below = self.rows.iter().enumerate().skip(fixed + 1);
            let cut_off = below.find(|(_, row)| row.top + row.height > inside.height);
            (fixed, cut_off.map_or(count, |(row, _)| row) - 1)
        };
        self.first = first as i32;
        self.bar.visible = (last - first + 1) as i32;
        self.bar.max = self.places();
        self.bar.value = self.first;
    }

    /// Lays the first row at the upper end of the box, as happens when the player comes to the list (K1 0x0041c3b0).
    pub(crate) fn settle(&mut self) {
        self.last = None;
        self.organize();
    }

    /// Scrolls so that the selected row is seen.
    fn follow_selection(&mut self) {
        let (Some(selected), false) = (self.selected, self.is_oversized()) else { return };
        if self.is_uneven {
            if (selected as i32) < self.first {
                (self.first, self.last) = (selected as i32, None);
            } else if selected as i32 >= self.first + self.bar.visible {
                self.last = Some(selected);
            }
            return;
        }
        let (selected, per_page) = (selected as i32, self.per_page());
        if selected < self.first {
            self.first = selected;
        } else if selected >= self.first + per_page {
            self.first = (selected - per_page + 1).max(0);
        }
    }

    pub(crate) fn select(&mut self, row: Option<usize>) {
        self.selected = row.filter(|row| *row < self.rows.len());
        self.follow_selection();
        self.organize();
    }

    /// Goes to the row above (-1) or below (1), or scrolls a row that is too tall. Says whether anything moved (K1
    /// 0x0041ce20).
    pub(crate) fn go(&mut self, step: i32) -> bool {
        let count = self.rows.len();
        if self.is_oversized() {
            return self.scroll(step);
        }
        let Some(selected) = self.selected else {
            self.select(Some(0));
            return count > 0;
        };
        let next = match (selected, step) {
            (0, ..0) if self.looping => count - 1,
            (0, ..0) => return false,
            (_, ..0) => selected - 1,
            _ if selected + 1 < count => selected + 1,
            _ if self.looping => 0,
            _ => return false,
        };
        self.select(Some(next));
        true
    }

    /// Scrolls by so many places. Says whether anything moved.
    pub(crate) fn scroll(&mut self, places: i32) -> bool {
        let before = self.first;
        self.first = (before + places).clamp(0, self.places() - 1);
        self.last = None;
        self.organize();
        self.first != before
    }

    /// Scrolls to where the thumb was dragged: `moved` pixels from where it was when the list stood at `start` (K1
    /// 0x0041b670).
    pub(crate) fn drag(&mut self, start: i32, moved: i32) {
        let way = self.bar.way();
        if way > 0 {
            let part = f64::from(moved) / f64::from(way);
            let first = (part * f64::from(self.places() - 1) + f64::from(start) + 0.5) as i32;
            (self.first, self.last) = (first.clamp(0, self.places() - 1), None);
            self.organize();
        }
    }

    /// The place the list is scrolled to.
    pub(crate) fn first(&self) -> i32 {
        self.first
    }

    /// How tall the tallest row wants to be.
    pub(crate) fn row_height(&self) -> i32 {
        self.row_height
    }

    /// Does what a click on a part of the scroll bar asks for.
    pub(crate) fn click_bar(&mut self, part: ScrollPart) -> bool {
        let page = if self.is_oversized() { self.lines_per_page() as i32 } else { self.bar.visible };
        match part {
            ScrollPart::Back => self.scroll(-1),
            ScrollPart::Forward => self.scroll(1),
            ScrollPart::PageBack => self.scroll(-page),
            ScrollPart::PageForward => self.scroll(page),
            ScrollPart::Thumb => false,
        }
    }

    /// The row at a point given in the coordinates of the panel (K1 0x0041a5e0).
    pub(crate) fn row_at(&self, [x, y]: [i32; 2]) -> Option<usize> {
        let point = [x - self.inside.left, y - self.inside.top];
        (!self.bar.extent.contains([x, y])).then(|| self.rows.iter().position(|row| row.contains(point))).flatten()
    }

    /// The rows of which something is seen.
    pub(crate) fn seen(&self) -> Range<usize> {
        let is_seen = |row: &Extent| {
            let bottom = row.top + row.height;
            let is_whole = row.top >= 0 && bottom < self.inside.height;
            bottom > 0 && row.top <= self.inside.height && row.height > 0 && (is_whole || !self.whole_rows)
        };
        let start = self.rows.iter().position(is_seen).unwrap_or(0);
        let end = self.rows.iter().rposition(is_seen).map_or(start, |row| row + 1);
        start..end
    }

    /// Draws the bar and the frame, which come before the rows (K1 0x0041a3e0).
    pub(crate) fn draw(&self, canvas: &mut Canvas, pulse: &Pulse) {
        if !self.hides_idle_bar || self.places() > 1 {
            self.bar.draw(canvas, pulse.arrows, pulse);
        }
        self.border.draw(canvas, self.frame(), 1.0, pulse);
        if let Some(color) = self.color {
            canvas.within(self.inside, 1.0).fill(color, 1.0);
        }
    }
}
