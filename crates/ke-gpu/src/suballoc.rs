use std::collections::{BTreeMap, BTreeSet};

/// Hands out ranges of a fixed span, best fit first, and joins neighbours again when they come back.
///
/// It only does arithmetic; the caller owns whatever the offsets point into.
#[derive(Debug)]
pub(crate) struct SubAllocator {
    size: u64,
    free: u64,
    by_offset: BTreeMap<u64, u64>,
    by_size: BTreeSet<(u64, u64)>,
}

impl SubAllocator {
    pub(crate) fn new(size: u64) -> Self {
        let mut this = Self { size, free: 0, by_offset: BTreeMap::new(), by_size: BTreeSet::new() };
        this.insert(0, size);
        this
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.free == self.size
    }

    /// Whether [`allocate`](Self::allocate) would find a range.
    pub(crate) fn has_room(&self, size: u64, align: u64) -> bool {
        self.find(size, align).is_some()
    }

    /// The smallest free range that holds `size` bytes from a multiple of `align`: offset, length, and where they start.
    fn find(&self, size: u64, align: u64) -> Option<(u64, u64, u64)> {
        debug_assert!(size > 0 && align.is_power_of_two(), "size {size}, align {align}");
        self.by_size.range((size, 0)..).find_map(|&(length, offset)| {
            let start = offset.next_multiple_of(align);
            (start - offset + size <= length).then_some((offset, length, start))
        })
    }

    /// Returns the offset of a free range of `size` that starts on a multiple of `align` (a power of two).
    pub(crate) fn allocate(&mut self, size: u64, align: u64) -> Option<u64> {
        let (offset, length, start) = self.find(size, align)?;
        self.remove(offset, length);
        if start > offset {
            self.insert(offset, start - offset);
        }
        let end = start + size;
        if end < offset + length {
            self.insert(end, offset + length - end);
        }
        Some(start)
    }

    /// Takes back a range that [`allocate`](Self::allocate) returned.
    pub(crate) fn release(&mut self, offset: u64, size: u64) {
        let (mut start, mut end) = (offset, offset + size);
        if let Some((&before, &length)) = self.by_offset.range(..offset).next_back() {
            assert!(before + length <= offset, "range {offset}+{size} was released twice");
            if before + length == offset {
                self.remove(before, length);
                start = before;
            }
        }
        if let Some((&after, &length)) = self.by_offset.range(offset..).next() {
            assert!(after >= end, "range {offset}+{size} was released twice");
            if after == end {
                self.remove(after, length);
                end = after + length;
            }
        }
        self.insert(start, end - start);
    }

    fn insert(&mut self, offset: u64, length: u64) {
        self.by_offset.insert(offset, length);
        self.by_size.insert((length, offset));
        self.free += length;
    }

    fn remove(&mut self, offset: u64, length: u64) {
        self.by_offset.remove(&offset);
        self.by_size.remove(&(length, offset));
        self.free -= length;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_alignment_and_reuses_the_gap() {
        let mut heap = SubAllocator::new(1024);
        assert_eq!(heap.allocate(10, 1), Some(0));
        assert_eq!(heap.allocate(64, 256), Some(256));
        assert_eq!(heap.allocate(200, 1), Some(10), "the gap before the aligned range is the best fit");
    }

    #[test]
    fn refuses_what_does_not_fit() {
        let mut heap = SubAllocator::new(128);
        assert_eq!(heap.allocate(129, 1), None);
        assert_eq!(heap.allocate(100, 1), Some(0));
        assert_eq!(heap.allocate(28, 64), None, "28 bytes are free, but none start on a multiple of 64");
        assert!(heap.has_room(28, 4) && !heap.has_room(28, 64));
        assert_eq!(heap.allocate(28, 4), Some(100));
    }

    #[test]
    #[should_panic(expected = "released twice")]
    fn notices_a_double_release() {
        let mut heap = SubAllocator::new(128);
        let a = heap.allocate(32, 1).expect("fits");
        heap.release(a, 32);
        heap.release(a, 32);
    }

    /// A long random run never hands out overlapping ranges and ends with one free span.
    #[test]
    fn random_run_never_overlaps_and_joins_everything() {
        let mut heap = SubAllocator::new(1 << 20);
        let mut live: Vec<(u64, u64)> = Vec::new();
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = |limit: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % limit
        };
        for _ in 0..20_000 {
            if live.is_empty() || next(100) < 55 {
                let (size, align) = (1 + next(6000), 1 << next(9));
                if let Some(start) = heap.allocate(size, align) {
                    assert_eq!(start % align, 0);
                    assert!(start + size <= 1 << 20);
                    assert!(live.iter().all(|&(s, n)| start + size <= s || s + n <= start), "{start}+{size} overlaps");
                    live.push((start, size));
                }
            } else {
                let at = usize::try_from(next(live.len() as u64)).expect("index fits");
                let (start, size) = live.swap_remove(at);
                heap.release(start, size);
            }
        }
        for (start, size) in live {
            heap.release(start, size);
        }
        assert!(heap.is_empty());
        assert_eq!(heap.by_offset.len(), 1, "all free ranges joined");
    }
}
