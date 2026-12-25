/// Collects values in the compact binary form.
///
/// A whole number takes one byte for every seven bits it needs, one of eight bits a single byte. Other numbers keep their
/// four or eight bytes. Texts and lists start with their length, enums with the number of the variant. Names of fields
/// and types aren't stored.
#[derive(Clone, Debug, Default)]
pub struct Encoder {
    bytes: Vec<u8>,
}

impl Encoder {
    /// Starts without any bytes.
    pub fn new() -> Self {
        Self::default()
    }

    /// Everything collected so far.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Everything collected.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// Starts again and keeps the memory, which saves time where values are encoded at every step.
    pub fn clear(&mut self) {
        self.bytes.clear();
    }

    /// Adds one byte as it is.
    #[inline]
    pub fn byte(&mut self, value: u8) {
        self.bytes.push(value);
    }

    /// Adds bytes as they are.
    #[inline]
    pub fn bytes(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    /// Adds a whole number that isn't negative.
    #[inline]
    pub fn unsigned(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.bytes.push(value as u8 | 0x80);
            value >>= 7;
        }
        self.bytes.push(value as u8);
    }

    /// Adds a whole number. Small ones take one byte on both sides of zero.
    #[inline]
    pub fn signed(&mut self, value: i64) {
        self.unsigned((value << 1 ^ value >> 63).cast_unsigned());
    }

    /// Adds the number of items that follow.
    #[inline]
    pub fn count(&mut self, count: usize) {
        self.unsigned(count as u64);
    }

    /// Adds a text with its length.
    #[inline]
    pub fn text(&mut self, text: &str) {
        self.count(text.len());
        self.bytes(text.as_bytes());
    }
}
