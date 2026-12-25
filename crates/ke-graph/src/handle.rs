use std::marker::PhantomData;

/// A texture in one frame. It can't be used in another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureId<'f> {
    index: usize,
    frame: PhantomData<&'f ()>,
}

/// A buffer in one frame. It can't be used in another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferId<'f> {
    index: usize,
    frame: PhantomData<&'f ()>,
}

/// A [`TextureId`] or a [`BufferId`], for what a pass can do with both.
pub trait ResourceId<'f>: Copy + sealed::Index {}

impl<'f> ResourceId<'f> for TextureId<'f> {}
impl<'f> ResourceId<'f> for BufferId<'f> {}

pub(crate) mod sealed {
    /// The number of the resource within the frame.
    pub trait Index {
        fn index(self) -> usize;
    }
}

impl TextureId<'_> {
    pub(crate) fn new(index: usize) -> Self {
        Self { index, frame: PhantomData }
    }
}

impl BufferId<'_> {
    pub(crate) fn new(index: usize) -> Self {
        Self { index, frame: PhantomData }
    }
}

impl sealed::Index for TextureId<'_> {
    fn index(self) -> usize {
        self.index
    }
}

impl sealed::Index for BufferId<'_> {
    fn index(self) -> usize {
        self.index
    }
}
