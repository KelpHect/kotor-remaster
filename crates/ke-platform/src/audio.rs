use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::{io, slice};

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient, IAudioRenderClient,
    IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::w;

use crate::error::Context;
use crate::thread::OnTime;
use crate::{Error, Result};

/// How many frames a second is made of.
const RATE: u32 = 48_000;

/// How often it is looked whether Windows uses another device by now, and for how long a device may ask for nothing.
const WATCH: Duration = Duration::from_millis(500);

/// Where sound goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundTarget {
    /// The device that Windows uses by default, also when that becomes another one.
    Default,
    /// Nowhere: for tests and for programs that nobody listens to.
    Nowhere,
}

/// Plays what a function fills in: frames of a left and a right sample at 48 kHz.
///
/// The function runs on a thread that Windows prefers to all others, and has a few milliseconds for each call. Without a
/// device it is called at the same pace and nobody hears it, so whoever is behind it doesn't have to know.
#[derive(Debug)]
pub struct SoundOutput {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

#[derive(Debug, Default)]
struct Shared {
    is_over: AtomicBool,
    /// Windows uses another device now.
    has_changed: AtomicBool,
    /// The device that plays, and why there is none.
    device: Mutex<Option<String>>,
    problem: Mutex<Option<Error>>,
}

impl SoundOutput {
    /// Starts to play.
    ///
    /// # Errors
    ///
    /// Fails when Windows has no thread left. A missing sound device is no error.
    pub fn start(target: SoundTarget, mut fill: impl FnMut(&mut [[f32; 2]]) + Send + 'static) -> io::Result<Self> {
        let mut this = Self { shared: Arc::default(), threads: Vec::new() };
        let shared = this.shared.clone();
        let device = thread::Builder::new().name("sound device".into());
        this.threads.push(device.spawn(move || match target {
            SoundTarget::Default => play(&mut fill, &shared),
            SoundTarget::Nowhere => {
                while !shared.is_over.load(Ordering::Relaxed) {
                    play_nowhere(&mut fill, &shared);
                }
            }
        })?);
        if target == SoundTarget::Default {
            let shared = this.shared.clone();
            let watch = thread::Builder::new().name("sound device watch".into());
            this.threads.push(watch.spawn(move || watch_default(&shared))?);
        }
        Ok(this)
    }

    /// Whether a device plays.
    pub fn is_playing(&self) -> bool {
        lock(&self.shared.device).is_some()
    }

    /// Why the last attempt to play failed. It is given out only once.
    pub fn take_problem(&self) -> Option<Error> {
        lock(&self.shared.problem).take()
    }
}

impl Drop for SoundOutput {
    fn drop(&mut self) {
        self.shared.is_over.store(true, Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            thread.thread().unpark();
            // Its panic was reported when it happened.
            let _ = thread.join();
        }
    }
}

fn lock<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    // Whoever panicked with the lock had only set a plain value.
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Plays on one device after the other.
fn play(fill: &mut impl FnMut(&mut [[f32; 2]]), shared: &Shared) {
    let _com = Com::new();
    // Without it the sound may stutter when the machine is busy.
    let _on_time = OnTime::with(w!("Pro Audio"));
    while !shared.is_over.load(Ordering::Relaxed) {
        shared.has_changed.store(false, Ordering::Relaxed);
        let result = default_device().and_then(|device| {
            let (stream, name) = (Stream::open(&device)?, name(&device)?);
            *lock(&shared.device) = Some(name);
            stream.play(fill, shared)
        });
        *lock(&shared.device) = None;
        if let Err(error) = result {
            *lock(&shared.problem) = Some(error);
            play_nowhere(fill, shared);
        }
    }
}

/// Lets a second pass as if there were a device.
fn play_nowhere(fill: &mut impl FnMut(&mut [[f32; 2]]), shared: &Shared) {
    let mut frames = [[0.0; 2]; RATE as usize / 100];
    let start = Instant::now();
    let mut done = 0;
    while start.elapsed() < Duration::from_secs(1) && !shared.is_over.load(Ordering::Relaxed) {
        while done < start.elapsed().as_millis() / 10 {
            fill(&mut frames);
            done += 1;
        }
        thread::park_timeout(Duration::from_millis(10));
    }
}

/// Notices when Windows uses another device.
fn watch_default(shared: &Shared) {
    let _com = Com::new();
    while !shared.is_over.load(Ordering::Relaxed) {
        thread::park_timeout(WATCH);
        // Without a device the other thread looks for one itself.
        let Some(playing) = lock(&shared.device).clone() else { continue };
        if default_device().and_then(|device| name(&device)).is_ok_and(|default| default != playing) {
            shared.has_changed.store(true, Ordering::Relaxed);
        }
    }
}

fn default_device() -> Result<IMMDevice> {
    // SAFETY: the class and the interface belong together, and COM was started on this thread.
    let devices: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.during("CoCreateInstance")?;
    // SAFETY: a plain call without pointers.
    unsafe { devices.GetDefaultAudioEndpoint(eRender, eConsole) }.during("IMMDeviceEnumerator::GetDefaultAudioEndpoint")
}

/// The name by which Windows tells devices apart.
fn name(device: &IMMDevice) -> Result<String> {
    // SAFETY: the text ends with a zero and is ours to free, which happens once and after its last use.
    unsafe {
        let text = device.GetId().during("IMMDevice::GetId")?;
        let name = String::from_utf16_lossy(text.as_wide());
        CoTaskMemFree(Some(text.0.cast()));
        Ok(name)
    }
}

/// A device that is open.
struct Stream {
    client: IAudioClient,
    render: IAudioRenderClient,
    /// Set by Windows whenever there is room for more.
    ready: Ready,
    size: u32,
}

impl Stream {
    fn open(device: &IMMDevice) -> Result<Self> {
        // SAFETY: the interface is one that devices for sound have.
        let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }.during("IMMDevice::Activate")?;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
            nChannels: 2,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 8,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        // Windows turns this into whatever the device wants.
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        // SAFETY: the format is valid for the whole call. A length of 0 is the shortest buffer that Windows recommends.
        unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, &format, None) }
            .during("IAudioClient::Initialize")?;
        let ready = Ready::new()?;
        // SAFETY: the event lives as long as the client, because both are dropped together after the client was stopped.
        unsafe { client.SetEventHandle(ready.0) }.during("IAudioClient::SetEventHandle")?;
        // SAFETY: the client is initialised, which is all that these need.
        let (size, render) = unsafe { (client.GetBufferSize(), client.GetService::<IAudioRenderClient>()) };
        let (size, render) = (size.during("IAudioClient::GetBufferSize")?, render.during("IAudioClient::GetService")?);
        // SAFETY: the buffer is given back at once, and marked as silence instead of being written.
        unsafe {
            render.GetBuffer(size).during("IAudioRenderClient::GetBuffer")?;
            render
                .ReleaseBuffer(size, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)
                .during("IAudioRenderClient::ReleaseBuffer")?;
            client.Start().during("IAudioClient::Start")?;
        }
        Ok(Self { client, render, ready, size })
    }

    /// Plays until it is over or another device is to be used.
    fn play(&self, fill: &mut impl FnMut(&mut [[f32; 2]]), shared: &Shared) -> Result<()> {
        while !shared.is_over.load(Ordering::Relaxed) && !shared.has_changed.load(Ordering::Relaxed) {
            // When nothing comes for so long, the next call says what is wrong.
            self.ready.wait(WATCH);
            // SAFETY: a plain call without pointers.
            let waiting = unsafe { self.client.GetCurrentPadding() }.during("IAudioClient::GetCurrentPadding")?;
            let count = self.size - waiting;
            if count == 0 {
                continue;
            }
            // SAFETY: until the buffer is given back, its frames of two floats each belong to us alone.
            unsafe {
                let data = self.render.GetBuffer(count).during("IAudioRenderClient::GetBuffer")?;
                fill(slice::from_raw_parts_mut(data.cast(), count as usize));
                self.render.ReleaseBuffer(count, 0).during("IAudioRenderClient::ReleaseBuffer")?;
            }
        }
        Ok(())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: a plain call without pointers. When the device is gone it fails, and there is nothing left to stop.
        let _ = unsafe { self.client.Stop() };
    }
}

/// An event of Windows that resets itself.
struct Ready(HANDLE);

impl Ready {
    fn new() -> Result<Self> {
        // SAFETY: an event without a name and with the usual rights needs no pointers.
        unsafe { CreateEventW(None, false, false, None) }.map(Self).during("CreateEventW")
    }

    fn wait(&self, time: Duration) -> bool {
        // SAFETY: the handle is open until this is dropped.
        unsafe { WaitForSingleObject(self.0, time.as_millis() as u32) == WAIT_OBJECT_0 }
    }
}

impl Drop for Ready {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and closed only here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// COM on this thread.
struct Com(bool);

impl Com {
    fn new() -> Self {
        // SAFETY: a thread of our own, on which nobody has started COM in another way.
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: it was started by this value, whose thread holds no COM object any more: those live in calls that
            // have returned.
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    /// An output that plays silence, and how many frames it has asked for.
    fn silent(target: SoundTarget) -> (SoundOutput, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let asked = count.clone();
        let output = SoundOutput::start(target, move |frames| {
            frames.fill([0.0; 2]);
            asked.fetch_add(frames.len(), Ordering::Relaxed);
        });
        (output.expect("a thread"), count)
    }

    fn wait_until(is_so: impl Fn() -> bool, otherwise: &str) {
        let start = Instant::now();
        while !is_so() {
            assert!(start.elapsed() < Duration::from_secs(30), "{otherwise}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn asks_for_no_more_than_time_passes_with_and_without_a_device() {
        for target in [SoundTarget::Nowhere, SoundTarget::Default] {
            let start = Instant::now();
            let (output, count) = silent(target);
            // 600 ms, of which a device takes a little at once. A busy machine needs longer.
            wait_until(|| count.load(Ordering::Relaxed) >= 28_800, "it stops asking");
            assert!(start.elapsed() > Duration::from_millis(300), "{target:?} in {:?}", start.elapsed());
            drop(output);
            let asked = count.load(Ordering::Relaxed);
            thread::sleep(Duration::from_millis(50));
            assert_eq!(count.load(Ordering::Relaxed), asked, "nothing is asked for after the end");
        }
    }

    #[test]
    fn goes_over_to_the_device_that_windows_uses_now() {
        let (output, count) = silent(SoundTarget::Default);
        wait_until(|| count.load(Ordering::Relaxed) > 0, "nothing is asked for");
        // Machines that build the engine may have none. Then it goes on without.
        let has_device = output.is_playing();
        let old = Some("a device that was the default one before".to_owned());
        *lock(&output.shared.device) = old.clone();
        wait_until(|| *lock(&output.shared.device) != old, "it stays with the old device");
        let asked = count.load(Ordering::Relaxed);
        wait_until(|| count.load(Ordering::Relaxed) > asked + 4800, "it doesn't go on");
        assert_eq!(output.is_playing(), has_device);
    }
}
