//! The render thread.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use ke_gpu::{
    AdapterChoice, AntiLag, Attachment, Barrier, Device, DeviceDesc, GpuError, LoadOp, OutputMode, Pacing, QueueKind,
    SwapChain, Use, Validation,
};
use ke_platform::{Event, WindowHandle};

use crate::crash;
use crate::failure::Failure;
use crate::options::{Fault, Options};
use crate::pacing::{Pacer, Timeline};

/// Draws until the player closes the window or the asked number of frames is done.
pub fn run(window: WindowHandle, events: &Receiver<Event>, options: &Options) -> Result<(), Failure> {
    let device = open_device(options)?;
    let _watched = crash::watch_device(&device);
    let result = show_frames(&device, window, events, options);
    if let Err(failure @ (Failure::Gpu(_) | Failure::System(_))) = &result {
        // Here and now the device can still say why.
        crash::write(&failure.to_string(), None);
    }
    result
}

fn show_frames(
    device: &Device,
    window: WindowHandle,
    events: &Receiver<Event>,
    options: &Options,
) -> Result<(), Failure> {
    let mut view = View::default();
    view.update(events);
    if view.closing {
        return Ok(());
    }
    let mut chain = SwapChain::new(device, window, view.size, OutputMode::Sdr)?;
    let anti_lag = AntiLag::new(device);
    ke_log::info!("AMD Anti-Lag 2: {}", if anti_lag.is_some() { "on" } else { "not offered by the driver" });
    let (mut pacer, mut timeline) = (Pacer::default(), Timeline::default());
    let mut frames = 0;
    while options.frames.is_none_or(|limit| frames < limit) {
        if let Some(cap) = options.cap {
            pacer.wait(Duration::from_secs(1) / cap.get());
        }
        let ready = chain.wait_ready(Duration::from_secs(1));
        if let Some(anti_lag) = &anti_lag {
            anti_lag.wait();
        }
        // What happened to the window is read after all waiting, so that the picture shows the newest.
        let interrupted = view.update(events);
        let input_read = Instant::now();
        if view.closing {
            break;
        }
        if !ready {
            // A removed device never finishes the frames that are on their way.
            device.check()?;
            continue;
        }
        if interrupted {
            timeline.pause();
        }
        if view.size != chain.size() {
            chain.resize(view.size)?;
        }
        if frames + 1 == options.frames.unwrap_or(1) {
            provoke(options.fail, device);
        }
        draw(device, &chain)?;
        let presented = chain.present(Pacing::VSync)?;
        device.end_frame();
        frames += 1;
        timeline.sent(presented.frame, input_read);
        if let Some(shown) = chain.shown() {
            timeline.saw(shown);
        }
        if frames == 1 {
            ke_log::info!("the first frame is on its way");
            if !options.hidden {
                window.show();
            }
        }
        if interrupted || frames == 1 {
            ke_log::debug!("the picture is {} by {} pixels", view.size[0], view.size[1]);
        }
        if presented.unseen && !options.hidden {
            // Windows doesn't hold back frames that nobody can see.
            timeline.pause();
            thread::sleep(Duration::from_millis(50));
        }
    }
    drop(chain);
    device.wait_idle()?;
    ke_log::info!("{frames} frames: {timeline}");
    let mistakes = device.take_messages().iter().filter(|message| message.is_problem).count();
    if mistakes == 0 { Ok(()) } else { Err(Failure::Validation(mistakes)) }
}

/// Makes something fail, for whoever wants to see what happens then.
fn provoke(fault: Option<Fault>, device: &Device) {
    match fault {
        Some(Fault::Device) => device.force_removal(),
        Some(Fault::Panic) => panic!("asked for on the command line"),
        None => {}
    }
}

fn open_device(options: &Options) -> Result<Device, GpuError> {
    let runtime = runtime_folder();
    let software = || AdapterChoice::Software(Some(runtime.join("d3d10warp.dll")));
    Device::new(&DeviceDesc {
        adapter: if options.software { software() } else { AdapterChoice::Fastest },
        validation: if options.validate { Validation::CallsAndShaders } else { Validation::Off },
        pipeline_cache: None,
        agility: Some(runtime),
        dump_folder: crash::folder().ok(),
        ..Default::default()
    })
}

/// Where the build puts the Direct3D runtime: in a folder beside the program.
#[cfg(not(test))]
fn runtime_folder() -> PathBuf {
    let program = std::env::current_exe().unwrap_or_default();
    program.with_file_name("D3D12")
}

/// The same folder. The program that runs the tests lies elsewhere.
#[cfg(test)]
fn runtime_folder() -> PathBuf {
    env!("KE_RUNTIME").into()
}

fn draw(device: &Device, chain: &SwapChain) -> Result<(), GpuError> {
    let image = chain.current();
    let mut list = device.command_list(QueueKind::Direct)?;
    list.barriers(&[Barrier::Texture { texture: image, before: Use::Undefined, after: Use::RenderTarget }]);
    list.begin_drawing(&[Attachment { texture: image, load: LoadOp::Clear([0.0, 0.0, 0.0, 1.0]) }], None);
    list.barriers(&[Barrier::Texture { texture: image, before: Use::RenderTarget, after: Use::Common }]);
    device.queue(QueueKind::Direct).submit(device, vec![list.finish()?])?;
    Ok(())
}

/// The window as the render thread knows it.
#[derive(Debug, Default)]
struct View {
    /// Pixels of the picture. One side is 0 while there is nothing to draw.
    size: [u32; 2],
    /// The player wants the window closed, or it is gone.
    closing: bool,
}

impl View {
    /// Takes in what happened to the window. Waits as long as there is nothing to draw.
    ///
    /// Returns whether the picture changed its size or was away.
    fn update(&mut self, events: &Receiver<Event>) -> bool {
        let mut changed = false;
        while !self.closing {
            let event =
                if self.size.contains(&0) { events.recv().map_err(TryRecvError::from) } else { events.try_recv() };
            match event {
                Ok(Event::Resized(size)) => {
                    self.size = size;
                    changed = true;
                }
                Ok(Event::CloseRequested) | Err(TryRecvError::Disconnected) => self.closing = true,
                Ok(_) => {}
                Err(TryRecvError::Empty) => break,
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn the_last_size_counts() {
        let (window, events) = mpsc::channel();
        for size in [[10, 10], [20, 10], [30, 20]] {
            window.send(Event::Resized(size)).expect("somebody listens");
        }
        let mut view = View::default();
        assert!(view.update(&events), "it changed");
        assert_eq!((view.size, view.closing), ([30, 20], false));
        assert!(!view.update(&events), "and now it doesn't");
    }

    #[test]
    fn a_minimised_window_makes_the_renderer_wait() {
        let (window, events) = mpsc::channel();
        window.send(Event::Resized([0, 0])).expect("somebody listens");
        let restore = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            window.send(Event::Resized([64, 64])).expect("somebody listens");
            window
        });
        let mut view = View { size: [64, 64], closing: false };
        let started = Instant::now();
        view.update(&events);
        assert!(started.elapsed() >= Duration::from_millis(30), "it came back at once");
        assert_eq!(view.size, [64, 64]);
        restore.join().expect("the window is still there");
    }

    #[test]
    fn a_window_that_is_gone_ends_the_wait() {
        let (window, events) = mpsc::channel();
        drop(window);
        let mut view = View::default();
        view.update(&events);
        assert!(view.closing);
    }
}
