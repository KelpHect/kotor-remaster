use ke_jobs::Requests;

/// How the program goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// With the clock, before a player. Nothing waits for the disk: what is read in the background is taken in when it is there.
    Live,
    /// As fast as it can, without a window. What is read in the background is waited for, so that the speed of the disk doesn't
    /// change anything.
    Stepped,
}

impl Pace {
    /// The result of the oldest request, if it is time for it.
    pub fn collect<T: Send + 'static>(self, requests: &mut Requests<T>) -> Option<T> {
        match self {
            Self::Live => requests.take_ready(),
            Self::Stepped => requests.wait(),
        }
    }
}
