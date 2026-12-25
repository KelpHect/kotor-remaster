//! Tables: rows of numbers in buffers that shaders index.

use std::ops::Range;

use ke_gpu::{Buffer, BufferDesc, Device, MemoryKind, UploadSlice, ViewIndex};
use ke_graph::{BufferId, Contents, Frame};

use crate::RenderError;

/// A struct that lies in a buffer as HLSL's `Load<T>` reads it: every value right behind the one before.
///
/// [`rows!`](crate::rows) defines them.
pub(crate) trait Row: Copy + PartialEq {
    /// Its bytes.
    const SIZE: usize;

    /// Writes the values to `bytes`, which are [`SIZE`](Self::SIZE) long.
    fn write(&self, bytes: &mut [u8]);
}

/// Defines structs for tables. The HLSL struct has the same members.
///
/// Every value is made of numbers with 32 bits, so there are no gaps between them.
macro_rules! rows {
    ($($(#[$doc:meta])* $visible:vis struct $name:ident {
        $($(#[$field_doc:meta])* $field_visible:vis $field:ident: $type:ty),* $(,)?
    })*) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq)]
        $visible struct $name { $($(#[$field_doc])* $field_visible $field: $type),* }

        impl $crate::rows::Row for $name {
            const SIZE: usize = 0 $(+ <$type as ::ke_gpu::ShaderData>::SIZE)*;

            fn write(&self, bytes: &mut [u8]) {
                let rest = bytes;
                $(
                    let (value, rest) = rest.split_at_mut(<$type as ::ke_gpu::ShaderData>::SIZE);
                    ::ke_gpu::ShaderData::write(&self.$field, value);
                )*
                debug_assert!(rest.is_empty(), "the size is the sum of the parts");
            }
        }
    )*};
}
pub(crate) use rows;

/// Rows on the graphics card, with a copy here. Only rows that changed are sent.
#[derive(Debug)]
pub(crate) struct Table<R> {
    name: &'static str,
    rows: Vec<R>,
    slots: Slots,
    /// What has to be sent, in the order it changed.
    changed: Vec<Range<usize>>,
    buffer: Option<Buffer>,
}

/// Hands out numbers from 0 up, neighbours to whoever wants several, and takes them back.
#[derive(Debug, Default)]
pub(crate) struct Slots {
    end: usize,
    /// Numbers that were given back, in order.
    free: Vec<Range<usize>>,
}

impl Slots {
    /// How many numbers there have been at the same time, at most.
    pub(crate) fn len(&self) -> usize {
        self.end
    }

    /// Returns the first of `count` numbers.
    pub(crate) fn take(&mut self, count: usize) -> usize {
        let first = match self.free.iter_mut().find(|free| free.len() >= count) {
            Some(free) => {
                free.start += count;
                free.start - count
            }
            None => {
                self.end += count;
                self.end - count
            }
        };
        self.free.retain(|free| !free.is_empty());
        first
    }

    /// Lets others have these numbers.
    pub(crate) fn give_back(&mut self, numbers: Range<usize>) {
        self.free.push(numbers);
        self.free = merged(&mut self.free, 0);
    }
}

impl<R: Row> Table<R> {
    pub(crate) fn new(name: &'static str) -> Self {
        Self { name, rows: Vec::new(), slots: Slots::default(), changed: Vec::new(), buffer: None }
    }

    /// Puts rows next to each other into the table and returns the number of the first.
    pub(crate) fn take(&mut self, rows: impl ExactSizeIterator<Item = R>) -> u32 {
        let count = rows.len();
        let first = self.slots.take(count);
        self.rows.splice(first..self.rows.len().min(first + count), rows);
        self.mark(first..first + count);
        first as u32
    }

    /// Lets others have these rows.
    pub(crate) fn give_back(&mut self, first: u32, count: u32) {
        self.slots.give_back(first as usize..(first + count) as usize);
    }

    /// Changes a row. The same values again cost nothing.
    pub(crate) fn set(&mut self, number: u32, row: R) {
        let number = number as usize;
        if self.rows[number] != row {
            self.rows[number] = row;
            self.mark(number..number + 1);
        }
    }

    pub(crate) fn get(&self, number: u32) -> &R {
        &self.rows[number as usize]
    }

    /// Where shaders find it, after the first [`send`](Self::send).
    pub(crate) fn view(&self) -> ViewIndex {
        self.buffer.as_ref().map_or(ViewIndex::NONE, Buffer::read_view)
    }

    fn mark(&mut self, rows: Range<usize>) {
        match self.changed.last_mut() {
            Some(last) if last.end == rows.start => last.end = rows.end,
            _ => self.changed.push(rows),
        }
    }

    /// Hands what changed to `copies`, and the table to the frame.
    pub(crate) fn send<'f>(
        &mut self,
        device: &Device,
        frame: &mut Frame<'f>,
        copies: &mut Copies<'f>,
    ) -> Result<BufferId<'f>, RenderError> {
        /// A table has room for that many rows at least, so that small ones don't grow all the time.
        const FEWEST: usize = 64;
        let needed = (self.rows.len().max(FEWEST) * R::SIZE) as u64;
        let is_new = self.buffer.as_ref().is_none_or(|buffer| buffer.size() < needed);
        if is_new {
            let size = needed.next_power_of_two();
            let desc = BufferDesc { name: self.name, size, memory: MemoryKind::Gpu, shader_writes: false };
            self.buffer = Some(device.create_buffer(&desc)?);
            // An empty table gets a row of zeros, because nothing may read a buffer that was never written.
            self.changed.clear();
            self.mark(0..self.rows.len().max(1));
        }
        let Some(buffer) = &self.buffer else { unreachable!("it was made above") };
        let target = frame.import_buffer(self.name, buffer);
        for rows in merged(&mut self.changed, 256 / R::SIZE) {
            let mut bytes = vec![0; rows.len() * R::SIZE];
            for (row, bytes) in self.rows[rows.start..].iter().zip(bytes.chunks_exact_mut(R::SIZE)) {
                row.write(bytes);
            }
            let contents = if is_new { Contents::Replace } else { Contents::Keep };
            copies.0.push(Transfer {
                from: frame.upload(&bytes)?,
                to: target,
                offset: (rows.start * R::SIZE) as u64,
                contents,
            });
        }
        Ok(target)
    }
}

/// Takes the ranges out and joins those that overlap or have no more than `gap` rows between them.
fn merged(ranges: &mut Vec<Range<usize>>, gap: usize) -> Vec<Range<usize>> {
    let mut ranges = std::mem::take(ranges);
    ranges.retain(|range| !range.is_empty());
    ranges.sort_unstable_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start <= last.end + gap => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

/// What goes from the upload memory of a frame into buffers that live longer.
#[derive(Debug, Default)]
pub(crate) struct Copies<'f>(Vec<Transfer<'f>>);

#[derive(Debug)]
struct Transfer<'f> {
    from: UploadSlice,
    to: BufferId<'f>,
    offset: u64,
    /// What happens to the rest of the target.
    contents: Contents<()>,
}

impl<'f> Copies<'f> {
    /// Adds the pass that copies, if there is anything to copy.
    pub(crate) fn add_pass(self, frame: &mut Frame<'f>) {
        if self.0.is_empty() {
            return;
        }
        let mut pass = frame.pass("send scene");
        for copy in &self.0 {
            pass.copy_to(copy.to, copy.contents);
        }
        pass.record(move |commands| {
            for Transfer { from, to, offset, .. } in &self.0 {
                commands.copy_upload(from, *to, *offset);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use ke_math::Vec3;

    use super::*;

    rows! {
        struct Mixed {
            place: Vec3,
            count: u32,
            corner: [f32; 2],
            last: i32,
        }
    }

    #[test]
    fn values_lie_right_behind_each_other() {
        let row = Mixed { place: Vec3::new(1.0, 2.0, 3.0), count: 4, corner: [5.0, 6.0], last: -7 };
        assert_eq!(Mixed::SIZE, 28);
        let mut bytes = [0; 28];
        row.write(&mut bytes);
        let words: Vec<u32> = bytes.as_chunks().0.iter().map(|word| u32::from_le_bytes(*word)).collect();
        assert_eq!(words[..3], [1.0_f32, 2.0, 3.0].map(f32::to_bits));
        assert_eq!(words[3..], [4, 5.0_f32.to_bits(), 6.0_f32.to_bits(), (-7_i32).cast_unsigned()]);
    }

    fn ends(ranges: &[Range<usize>]) -> Vec<(usize, usize)> {
        ranges.iter().map(|range| (range.start, range.end)).collect()
    }

    #[test]
    fn only_changed_rows_are_marked() {
        let row = |count| Mixed { place: Vec3::ZERO, count, corner: [0.0; 2], last: 0 };
        let mut table = Table::new("test");
        assert_eq!((table.take([row(0); 3].into_iter()), table.take([row(1); 2].into_iter())), (0, 3));
        assert_eq!(ends(&table.changed), [(0, 5)]);
        table.changed.clear();
        table.set(1, row(0));
        assert_eq!(ends(&table.changed), [], "the same values");
        table.set(4, row(2));
        table.set(0, row(2));
        table.set(1, row(2));
        assert_eq!(ends(&table.changed), [(4, 5), (0, 2)]);
        assert_eq!(ends(&merged(&mut table.changed, 1)), [(0, 2), (4, 5)]);
        assert_eq!(ends(&table.changed), []);
        assert_eq!(ends(&merged(&mut vec![4..5, 0..2, 1..3, 9..9], 1)), [(0, 5)], "small gaps are sent too");
    }

    #[test]
    fn rows_that_were_given_back_are_used_again() {
        let rows = |count| vec![Mixed { place: Vec3::ZERO, count: 7, corner: [0.0; 2], last: 0 }; count].into_iter();
        let mut table = Table::new("test");
        let first = [table.take(rows(4)), table.take(rows(2)), table.take(rows(1))];
        assert_eq!(first, [0, 4, 6]);
        table.give_back(4, 2);
        table.give_back(0, 4);
        assert_eq!(ends(&table.slots.free), [(0, 6)], "neighbours become one");
        assert_eq!((table.take(rows(5)), table.take(rows(2)), table.take(rows(1))), (0, 7, 5));
        assert_eq!(ends(&table.slots.free), []);
    }
}
