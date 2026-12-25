use std::time::Duration;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::core::Interface;

use crate::error::Context;
use crate::{Device, Format, GpuError, QueueKind, Result, Texture};

const BUFFERS: u32 = 3;

/// What the display receives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputMode {
    /// 8-bit colour in the sRGB range.
    Sdr,
    /// 10-bit colour in the BT.2020 range with absolute brightness (PQ).
    Hdr10,
}

/// When a finished frame appears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pacing {
    /// With the display's next refresh.
    VSync,
    /// At once. Shows tearing unless the display has a variable refresh rate.
    Immediate,
}

/// The images a window shows, in turn.
///
/// The images may only be used on the direct queue. A frame goes: [`wait_ready`](Self::wait_ready), draw into
/// [`current`](Self::current), move it to [`Use::Common`](crate::Use::Common), submit, [`present`](Self::present).
#[derive(Debug)]
pub struct SwapChain {
    raw: IDXGISwapChain4,
    device: Device,
    images: Vec<Texture>,
    mode: OutputMode,
    flags: DXGI_SWAP_CHAIN_FLAG,
    ready: HANDLE,
}

// SAFETY: the waitable handle is a kernel object that any thread may wait on; it is closed once, on drop.
unsafe impl Send for SwapChain {}

impl SwapChain {
    /// Creates the images for a window.
    ///
    /// # Errors
    ///
    /// Fails when the window isn't a Win32 window, already has a swap chain, or the display refuses the mode.
    pub fn new(device: &Device, window: &impl HasWindowHandle, size: [u32; 2], mode: OutputMode) -> Result<Self> {
        let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|handle| handle.as_raw()) else {
            return Err(GpuError::Unsupported("a Win32 window to draw into"));
        };
        let hwnd = HWND(handle.hwnd.get() as *mut _);
        let mut tearing = windows::core::BOOL(0);
        // SAFETY: the feature's documented argument is a BOOL. Failure leaves it off.
        let _ = unsafe {
            device.0.dxgi.CheckFeatureSupport(
                DXGI_FEATURE_PRESENT_ALLOW_TEARING,
                (&raw mut tearing).cast(),
                size_of_val(&tearing) as u32,
            )
        };
        let mut flags = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
        if tearing.as_bool() {
            flags = DXGI_SWAP_CHAIN_FLAG(flags.0 | DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0);
        }
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: size[0].max(1),
            Height: size[1].max(1),
            Format: mode.format().dxgi(),
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: BUFFERS,
            Scaling: DXGI_SCALING_NONE,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            Flags: flags.0 as u32,
            ..Default::default()
        };
        let queue = &device.queue(QueueKind::Direct).raw;
        // SAFETY: the description is valid for the call. A stale window handle makes the call fail, nothing worse.
        let raw = unsafe { device.0.dxgi.CreateSwapChainForHwnd(queue, hwnd, &desc, None, None) }
            .during("IDXGIFactory2::CreateSwapChainForHwnd")?;
        // SAFETY: as above. The program handles Alt+Enter itself; failing only leaves DXGI's own handling on.
        let _ = unsafe { device.0.dxgi.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER) };
        let raw: IDXGISwapChain4 = raw.cast().during("IDXGISwapChain4")?;
        // SAFETY: the swap chain was made with the waitable flag, which both calls need.
        let ready = unsafe {
            raw.SetMaximumFrameLatency(2).during("IDXGISwapChain2::SetMaximumFrameLatency")?;
            raw.GetFrameLatencyWaitableObject()
        };
        let mut this = Self { raw, device: device.clone(), images: Vec::new(), mode, flags, ready };
        this.collect_images(size)?;
        Ok(this)
    }

    fn collect_images(&mut self, size: [u32; 2]) -> Result<()> {
        let space = match self.mode {
            OutputMode::Sdr => DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
            OutputMode::Hdr10 => DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020,
        };
        // SAFETY: plain value; the call fails when the display can't show that space.
        unsafe { self.raw.SetColorSpace1(space) }.during("IDXGISwapChain3::SetColorSpace1")?;
        for index in 0..BUFFERS {
            // SAFETY: the index is below the buffer count.
            let image: ID3D12Resource = unsafe { self.raw.GetBuffer(index) }.during("IDXGISwapChain::GetBuffer")?;
            self.images.push(Texture::of_swap_chain(&self.device, image, self.mode.format(), size)?);
        }
        Ok(())
    }

    /// Blocks until the next frame may start, at most `timeout`. Returns whether it may.
    pub fn wait_ready(&self, timeout: Duration) -> bool {
        // SAFETY: the handle belongs to the swap chain and stays open as long as `self` lives.
        unsafe { WaitForSingleObject(self.ready, timeout.as_millis() as u32) }.0 == 0
    }

    /// The image the next [`present`](Self::present) shows. Its contents are undefined at the start of a frame.
    pub fn current(&self) -> &Texture {
        // SAFETY: a query without arguments.
        &self.images[unsafe { self.raw.GetCurrentBackBufferIndex() } as usize]
    }

    /// Shows the current image once the submitted work on the direct queue is done.
    ///
    /// # Errors
    ///
    /// Fails when the device was removed.
    pub fn present(&self, pacing: Pacing) -> Result<()> {
        let tearing = self.flags.0 & DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 != 0;
        let (interval, flags) = match pacing {
            Pacing::VSync => (1, DXGI_PRESENT(0)),
            Pacing::Immediate if tearing => (0, DXGI_PRESENT_ALLOW_TEARING),
            Pacing::Immediate => (0, DXGI_PRESENT(0)),
        };
        // SAFETY: plain values. Success codes such as "occluded" need no handling.
        unsafe { self.raw.Present(interval, flags) }.ok().during("IDXGISwapChain::Present")?;
        // Showing the image is work on the queue too: without this point, waiting for the queue would not wait for it.
        self.device.queue(QueueKind::Direct).mark().map(|_| ())
    }

    /// Replaces the images after the window changed size.
    ///
    /// # Errors
    ///
    /// Fails when the device was removed.
    ///
    /// # Panics
    ///
    /// Panics when a clone of an image is still held: the old images must all be gone first.
    pub fn resize(&mut self, size: [u32; 2]) -> Result<()> {
        self.device.wait_idle()?;
        for image in self.images.drain(..) {
            assert!(image.is_last_clone(), "a swap chain image was still in use while resizing");
        }
        self.device.end_frame();
        let size = size.map(|side| side.max(1));
        // SAFETY: every reference to the old images was released above.
        unsafe { self.raw.ResizeBuffers(BUFFERS, size[0], size[1], self.mode.format().dxgi(), self.flags) }
            .during("IDXGISwapChain::ResizeBuffers")?;
        self.collect_images(size)
    }

    /// What the display receives.
    pub fn mode(&self) -> OutputMode {
        self.mode
    }
}

impl OutputMode {
    fn format(self) -> Format {
        match self {
            Self::Sdr => Format::Bgra8Unorm,
            Self::Hdr10 => Format::Rgb10A2Unorm,
        }
    }
}

impl Drop for SwapChain {
    fn drop(&mut self) {
        if let Err(error) = self.device.wait_idle() {
            tracing::error!(%error, "waiting for the last frame");
        }
        // SAFETY: the handle was opened by `new` and is closed only here.
        if let Err(error) = unsafe { CloseHandle(self.ready) } {
            tracing::error!(%error, "closing the swap chain's event");
        }
    }
}
