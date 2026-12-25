/// A rectangle in the unit of the layouts, which is one pixel at the original's sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extent {
    /// Distance from the left edge of what it lies in.
    pub left: i32,
    /// Distance from the top edge of what it lies in.
    pub top: i32,
    /// Width.
    pub width: i32,
    /// Height.
    pub height: i32,
}

impl Extent {
    /// From its four numbers.
    pub const fn new(left: i32, top: i32, width: i32, height: i32) -> Self {
        Self { left, top, width, height }
    }

    /// The part that both cover. Its size is negative when they don't touch (K1 0x0040a4a0).
    pub fn intersection(self, other: Self) -> Self {
        let (left, top) = (self.left.max(other.left), self.top.max(other.top));
        let right = (self.left + self.width).min(other.left + other.width);
        let bottom = (self.top + self.height).min(other.top + other.height);
        Self { left, top, width: right - left, height: bottom - top }
    }

    /// The smallest rectangle around both.
    pub(crate) fn union(self, other: Self) -> Self {
        let (left, top) = (self.left.min(other.left), self.top.min(other.top));
        let right = (self.left + self.width).max(other.left + other.width);
        let bottom = (self.top + self.height).max(other.top + other.height);
        Self { left, top, width: right - left, height: bottom - top }
    }

    /// Whether a point lies in it. The right and the bottom edge still count (K1 0x004187c0).
    pub fn contains(self, [x, y]: [i32; 2]) -> bool {
        (self.left..=self.left + self.width).contains(&x) && (self.top..=self.top + self.height).contains(&y)
    }

    /// Moved to the right and down.
    pub fn moved(self, [x, y]: [i32; 2]) -> Self {
        Self { left: self.left + x, top: self.top + y, ..self }
    }

    /// Whether it is taller than wide, which is how sliders and bars tell their direction.
    pub(crate) fn is_upright(self) -> bool {
        self.height > self.width
    }
}
