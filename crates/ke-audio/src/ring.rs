use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Numbers on their way from one thread to another. Neither ever waits for the other, and nothing is allocated after the
/// start.
///
/// One thread writes and one reads. As every word is atomic, a second writer could mix up numbers but never memory.
#[derive(Debug)]
pub(crate) struct Ring {
    words: Box<[AtomicU64]>,
    /// How many words were ever written, and how many of them were read.
    written: AtomicUsize,
    read: AtomicUsize,
}

impl Ring {
    /// A ring for this many words, which has to be a power of two.
    pub fn new(size: usize) -> Self {
        assert!(size.is_power_of_two(), "a ring of {size} words");
        let words = std::iter::repeat_with(AtomicU64::default).take(size).collect();
        Self { words, written: AtomicUsize::new(0), read: AtomicUsize::new(0) }
    }

    /// How many words the writer can write now.
    pub fn room(&self) -> usize {
        self.words.len() - self.written.load(Ordering::Relaxed).wrapping_sub(self.read.load(Ordering::Acquire))
    }

    /// Writes these words, or as many of them as there is room for.
    pub fn write(&self, words: impl IntoIterator<Item = u64>) {
        let mut place = self.written.load(Ordering::Relaxed);
        for word in words.into_iter().take(self.room()) {
            self.word(place).store(word, Ordering::Relaxed);
            place = place.wrapping_add(1);
        }
        self.written.store(place, Ordering::Release);
    }

    /// How many words the reader can read now.
    pub fn len(&self) -> usize {
        self.written.load(Ordering::Acquire).wrapping_sub(self.read.load(Ordering::Relaxed))
    }

    /// One of the words that can be read, counted from the oldest.
    pub fn get(&self, index: usize) -> u64 {
        self.word(self.read.load(Ordering::Relaxed).wrapping_add(index)).load(Ordering::Relaxed)
    }

    /// The oldest words that can be read, as many as asked for. There have to be so many.
    pub fn oldest(&self, count: usize) -> impl Iterator<Item = u64> {
        let start = self.read.load(Ordering::Relaxed) & (self.words.len() - 1);
        let (wrapped, rest) = self.words.split_at(start);
        rest.iter().chain(wrapped).take(count).map(|word| word.load(Ordering::Relaxed))
    }

    /// Gives up the oldest words, which makes room for new ones.
    pub fn skip(&self, count: usize) {
        self.read.store(self.read.load(Ordering::Relaxed).wrapping_add(count), Ordering::Release);
    }

    /// How many words the reader has given up until now.
    pub fn skipped(&self) -> usize {
        self.read.load(Ordering::Relaxed)
    }

    fn word(&self, place: usize) -> &AtomicU64 {
        &self.words[place & (self.words.len() - 1)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_come_out_in_their_order_and_never_too_many() {
        let ring = Ring::new(4);
        ring.write(1..=3);
        assert_eq!((ring.len(), ring.room()), (3, 1));
        ring.skip(2);
        ring.write(4..=9);
        assert_eq!(ring.room(), 0);
        assert_eq!([0, 1, 2, 3].map(|index| ring.get(index)), [3, 4, 5, 6], "there was room for three more");
        assert_eq!(ring.oldest(3).collect::<Vec<_>>(), [3, 4, 5]);
    }

    #[test]
    fn two_threads_exchange_every_word_once() {
        const COUNT: u64 = 200_000;
        let ring = Ring::new(64);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut next = 0;
                while next < COUNT {
                    let count = (ring.room() as u64).min(COUNT - next).min(7);
                    ring.write(next..next + count);
                    next += count;
                }
            });
            let mut expected = 0;
            while expected < COUNT {
                let count = ring.len();
                for index in 0..count {
                    assert_eq!(ring.get(index), expected);
                    expected += 1;
                }
                ring.skip(count);
            }
        });
    }
}
