//! The render thread.

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

use ke_gpu::{AdapterChoice, AntiLag, Device, DeviceDesc, Format, GpuError, OutputMode, Pacing, SwapChain, Validation};
use ke_graph::Capture;
use ke_jobs::Background;
use ke_platform::{Event, Pads, WindowHandle};

use crate::crash;
use crate::cursors::Look;
use crate::exchange::{Exchange, Moments};
use crate::failure::Failure;
use crate::folders::Folders;
use crate::front::Front;
use crate::options::{Fault, Options};
use crate::pacing::Pacer;
use crate::painter::Painter;
use crate::screens::Glance;

/// Runs the screens and draws until the program ends or the asked number of frames is done.
pub fn run(
    window: WindowHandle,
    events: &Receiver<Event>,
    exchange: &Arc<Exchange>,
    front: Front,
    options: &Options,
    folders: &Folders,
    workers: &Background,
) -> Result<(), Failure> {
    let device = open_device(options, Some(folders))?;
    let _watched = crash::watch_device(&device);
    let result = Loop::new(&device, window, exchange, front, options).and_then(|mut this| {
        if cfg!(debug_assertions) {
            this.painter.watch_shaders(workers);
        }
        this.run(events)
    });
    if let Err(failure @ (Failure::Gpu(_) | Failure::Render(_) | Failure::System(_))) = &result {
        // Here and now the device can still say why.
        crash::write(&failure.to_string(), None);
    }
    result?;
    device.wait_idle()?;
    let mistakes = device.take_messages().iter().filter(|message| message.is_problem).count();
    if mistakes == 0 { Ok(()) } else { Err(Failure::Validation(mistakes)) }
}

/// What the thread works with from one frame to the next.
struct Loop<'a> {
    device: &'a Device,
    window: WindowHandle,
    exchange: &'a Exchange,
    options: &'a Options,
    front: Front,
    painter: Painter,
    /// There is none before the window has a size.
    chain: Option<SwapChain>,
    anti_lag: Option<AntiLag>,
    pacer: Pacer,
    /// Whether pictures wait for the display.
    pacing: Pacing,
    pads: Pads,
    /// The open game, and what the pointer looks like in it.
    look: (Option<usize>, Look),
    /// The step of the program that the next picture shows.
    step: u64,
    /// The last step whose picture had nothing missing.
    drawn: Option<u64>,
    /// Those who want a picture of the world.
    photos: Vec<SyncSender<Capture>>,
    view: View,
    /// When the last picture was.
    last: Instant,
    frames: u32,
}

/// The picture is dark for as long as this at most before the next look at the window, when nobody can see it.
const UNSEEN: Duration = Duration::from_millis(50);

/// How many pictures there are in a second at most when they don't wait for the display. More would only make noise.
const MOST_PICTURES: u32 = 300;

/// No picture brings more time than this to the screens, whatever has held up the program.
const LONGEST_FRAME: f32 = 0.25;

impl<'a> Loop<'a> {
    fn new(
        device: &'a Device,
        window: WindowHandle,
        exchange: &'a Exchange,
        front: Front,
        options: &'a Options,
    ) -> Result<Self, Failure> {
        let anti_lag = AntiLag::new(device);
        ke_log::info!("AMD Anti-Lag 2: {}", if anti_lag.is_some() { "on" } else { "not offered by the driver" });
        Ok(Self {
            device,
            window,
            exchange,
            options,
            front,
            painter: Painter::new(device, Format::Bgra8Unorm)?,
            chain: None,
            anti_lag,
            pacer: Pacer::default(),
            pacing: Pacing::VSync,
            pads: Pads::default(),
            look: (None, Look::default()),
            step: 0,
            drawn: None,
            photos: Vec::new(),
            view: View::default(),
            last: Instant::now(),
            frames: 0,
        })
    }

    fn run(&mut self, events: &Receiver<Event>) -> Result<(), Failure> {
        while !self.exchange.is_over() && self.options.frames.is_none_or(|limit| self.frames < limit) {
            if !self.wait_for_display()? {
                continue;
            }
            // What happened to the window is read after all waiting, so that the picture shows the newest.
            let news = self.view.update(events);
            if self.view.is_closing {
                break;
            }
            self.frame(&news)?;
        }
        ke_log::info!("{} frames: {}", self.frames, self.front.timeline);
        Ok(())
    }

    /// Waits until the display can take another picture. Says whether it can.
    fn wait_for_display(&mut self) -> Result<bool, Failure> {
        let Some(chain) = self.chain.as_ref().filter(|_| !self.view.is_hidden()) else { return Ok(true) };
        let cap = self.options.cap.map(NonZeroU32::get);
        if let Some(cap) = cap.or((self.pacing == Pacing::Immediate).then_some(MOST_PICTURES)) {
            self.pacer.wait(Duration::from_secs(1) / cap);
        }
        let is_ready = chain.wait_ready(Duration::from_secs(1));
        if let Some(anti_lag) = &self.anti_lag {
            anti_lag.wait();
        }
        if !is_ready {
            // A removed device never finishes the frames that are on their way.
            self.device.check()?;
        }
        Ok(is_ready)
    }

    fn frame(&mut self, news: &News) -> Result<(), Failure> {
        let input_read = Instant::now();
        let seconds = (input_read - std::mem::replace(&mut self.last, input_read)).as_secs_f32().min(LONGEST_FRAME);
        if !self.view.is_hidden() {
            self.front.size = self.view.size;
        }
        for question in self.exchange.take_questions() {
            question(&mut self.front);
        }
        if let Some(moments) = self.exchange.moments() {
            self.show(&moments, news, seconds);
            self.photos.extend(moments.photos);
        }
        if news.is_new_picture {
            self.front.timeline.pause();
        }
        if self.view.is_hidden() {
            return Ok(());
        }
        self.draw(news, input_read)
    }

    /// Lets the screens act on what the player did.
    fn show(&mut self, moments: &Moments, news: &News, seconds: f32) {
        let glance = Glance {
            events: &news.events,
            pad: self.pads.read(),
            now: Some(self.last),
            seconds,
            size: self.front.size,
            moments,
            renderer: self.painter.renderer(),
        };
        let mut wishes = self.front.screens.frame(&glance);
        wishes.drawn = self.drawn;
        self.exchange.wish(wishes);
        self.step = moments.now.number;
        let seen = self.front.screens.seen();
        self.pads.shake(seen.shaking);
        self.pacing = if seen.graphics.vertical_sync { Pacing::VSync } else { Pacing::Immediate };
        if let Some(place) = seen.pointer {
            self.window.move_pointer([place.x as i32, place.y as i32]);
        }
        let look = (seen.game.map(|game| Arc::as_ptr(game) as usize), seen.look);
        if self.look != look {
            self.look = look;
            seen.game.inspect(|game| game.cursors.show(self.window, seen.look));
        }
    }

    fn draw(&mut self, news: &News, input_read: Instant) -> Result<(), Failure> {
        let chain = match &mut self.chain {
            Some(chain) => {
                if self.view.size != chain.size() {
                    chain.resize(self.view.size)?;
                }
                chain
            }
            none => none.insert(SwapChain::new(self.device, self.window, self.view.size, OutputMode::Sdr)?),
        };
        if self.frames + 1 == self.options.frames.unwrap_or(1) {
            provoke(self.options.fail, self.device);
        }
        for photo in std::mem::take(&mut self.photos) {
            if let Some(copy) = self.painter.photograph(&self.front.screens.seen(), self.view.size)? {
                // Whoever asked may have lost patience.
                let _ = photo.try_send(copy);
            }
        }
        let wants_picture = self.front.wants_picture.take();
        self.painter.keep_pace();
        let copy = self.painter.paint(
            &self.front.screens.seen(),
            &self.front.remaster,
            chain.current(),
            wants_picture.is_some(),
        )?;
        if self.painter.is_complete() {
            self.drawn = Some(self.step);
        }
        if let (Some(answer), Some(copy)) = (wants_picture, copy) {
            let _ = answer.try_send(copy);
        }
        let presented = chain.present(self.pacing)?;
        self.frames += 1;
        self.front.timeline.sent(presented.frame, input_read);
        self.front.timeline.worked(input_read, input_read.elapsed(), self.painter.drawing_time());
        if let Some(shown) = chain.shown() {
            self.front.timeline.saw(shown);
        }
        if self.frames == 1 {
            ke_log::info!("the first frame is on its way");
            if !self.options.hidden {
                self.window.show();
            }
        }
        if news.is_new_picture || self.frames == 1 {
            ke_log::debug!("the picture is {} by {} pixels", self.view.size[0], self.view.size[1]);
        }
        if presented.unseen && !self.options.hidden {
            // Windows doesn't hold back frames that nobody can see.
            self.front.timeline.pause();
            std::thread::sleep(UNSEEN);
        }
        Ok(())
    }
}

/// Makes something fail, for whoever wants to see what happens then.
fn provoke(fault: Option<Fault>, device: &Device) {
    match fault {
        Some(Fault::Device) => device.force_removal(),
        Some(Fault::Panic) => panic!("asked for on the command line"),
        Some(Fault::Native) => ke_platform::provoke_fault(),
        None => {}
    }
}

/// Opens the graphics card, or the software adapter if the options say so. Without folders nothing is kept.
pub fn open_device(options: &Options, folders: Option<&Folders>) -> Result<Device, GpuError> {
    let runtime = runtime_folder();
    let software = || AdapterChoice::Software(Some(runtime.join("d3d10warp.dll")));
    Device::new(&DeviceDesc {
        adapter: if options.software { software() } else { AdapterChoice::Fastest },
        validation: if options.validate { Validation::CallsAndShaders } else { Validation::Off },
        pipeline_cache: folders.filter(|_| !options.software).map(Folders::pipelines),
        agility: Some(runtime),
        dump_folder: folders.map(Folders::crashes),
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

/// The window as the render thread knows it.
#[derive(Debug, Default)]
struct View {
    /// Pixels of the picture. One side is 0 while there is nothing to draw.
    size: [u32; 2],
    /// The player wants the window closed, or it is gone.
    is_closing: bool,
}

/// What happened to the window since the last frame.
#[derive(Debug, Default)]
struct News {
    events: Vec<Event>,
    /// The picture has another size, or was away.
    is_new_picture: bool,
}

impl View {
    /// Whether the window is minimised, or has no size yet.
    fn is_hidden(&self) -> bool {
        self.size.contains(&0)
    }

    /// Takes in what happened to the window. When there is nothing to draw it waits a moment for the next event.
    fn update(&mut self, events: &Receiver<Event>) -> News {
        let mut news = News::default();
        let mut patience = if self.is_hidden() { UNSEEN } else { Duration::ZERO };
        while !self.is_closing {
            match events.recv_timeout(patience) {
                Ok(event) => {
                    match event {
                        Event::Resized(size) => (self.size, news.is_new_picture) = (size, true),
                        Event::CloseRequested => self.is_closing = true,
                        _ => {}
                    }
                    news.events.push(event);
                }
                Err(RecvTimeoutError::Disconnected) => self.is_closing = true,
                Err(RecvTimeoutError::Timeout) => break,
            }
            patience = Duration::ZERO;
        }
        news
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;

    use super::*;

    #[test]
    fn the_last_size_counts_and_no_event_gets_lost() {
        let (window, events) = mpsc::channel();
        let sent = [Event::Resized([10, 10]), Event::Wheel(1.0), Event::Resized([30, 20]), Event::Focused(true)];
        sent.iter().for_each(|event| window.send(*event).expect("somebody listens"));
        let mut view = View::default();
        let news = view.update(&events);
        assert_eq!((view.size, view.is_closing, news.is_new_picture), ([30, 20], false, true));
        assert_eq!(news.events, sent);
        let news = view.update(&events);
        assert!(news.events.is_empty() && !news.is_new_picture, "and now nothing has changed");
    }

    #[test]
    fn a_minimised_window_makes_the_renderer_wait() {
        let (window, events) = mpsc::channel();
        let mut view = View { size: [64, 0], is_closing: false };
        let started = Instant::now();
        assert!(view.update(&events).events.is_empty());
        assert!(started.elapsed() >= UNSEEN / 2, "it came back at once");
        let restore = thread::spawn(move || {
            window.send(Event::Resized([64, 64])).expect("somebody listens");
            window
        });
        while view.is_hidden() {
            view.update(&events);
        }
        restore.join().expect("the window is still there");
    }

    #[test]
    fn a_window_that_is_gone_ends_the_wait() {
        let (window, events) = mpsc::channel();
        drop(window);
        let mut view = View::default();
        view.update(&events);
        assert!(view.is_closing);
    }
}
