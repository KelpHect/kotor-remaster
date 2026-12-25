use std::marker::PhantomData;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::{AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW};
use windows::core::{PCWSTR, w};

use crate::Result;
use crate::error::Context;

/// Keeps a thread on time. See [`run_on_time`].
#[derive(Debug)]
pub struct OnTime {
    task: HANDLE,
    /// Only the thread that asked can take it back.
    _not_send: PhantomData<*mut ()>,
}

/// Has Windows run this thread as soon as it is ready, before the threads of ordinary programs, until the result is dropped.
///
/// It is the service that keeps sound and video from stuttering while other programs use every processor core. A thread
/// that works more than four fifths of the time loses the privilege for the rest.
///
/// # Errors
///
/// Fails when the service is switched off.
pub fn run_on_time() -> Result<OnTime> {
    OnTime::with(w!("Games"))
}

impl OnTime {
    /// The names are those of the service. "Pro Audio" goes before "Games".
    pub(crate) fn with(name: PCWSTR) -> Result<Self> {
        let mut group = 0;
        // SAFETY: the name is a literal and `group` is valid for the call.
        let task =
            unsafe { AvSetMmThreadCharacteristicsW(name, &mut group) }.during("AvSetMmThreadCharacteristicsW")?;
        Ok(Self { task, _not_send: PhantomData })
    }
}

impl Drop for OnTime {
    fn drop(&mut self) {
        // SAFETY: the task belongs to this thread and is given back once.
        let _ = unsafe { AvRevertMmThreadCharacteristics(self.task) };
    }
}
