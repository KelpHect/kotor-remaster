//! Counts what resources take and stays under a budget, on the software adapter.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use ke_gpu::{
    AdapterChoice, BufferDesc, Device, DeviceDesc, MemoryKind, MemoryUse, TextureDesc, TextureUsage, Validation,
};

const MB: u64 = 1 << 20;

/// Windows counts the memory of the whole process, so only one test at a time may have a device.
fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn open(video_budget: Option<u64>) -> Device {
    let sdk = PathBuf::from(env!("KE_DIRECTX_SDK"));
    Device::new(&DeviceDesc {
        adapter: AdapterChoice::Software(Some(sdk.join("microsoft.direct3d.warp/build/native/bin/x64/d3d10warp.dll"))),
        validation: Validation::Calls,
        agility: Some(sdk.join("microsoft.direct3d.d3d12/build/native/bin/x64")),
        video_budget,
        ..Default::default()
    })
    .expect("the software adapter meets the requirements")
}

fn assert_clean(device: &Device) {
    let problems: Vec<_> = device.take_messages().into_iter().filter(|m| m.is_problem).map(|m| m.text).collect();
    assert!(problems.is_empty(), "the debug layer complained:\n{}", problems.join("\n"));
}

fn texture(side: u32, usage: TextureUsage) -> TextureDesc<'static> {
    TextureDesc { name: "test", width: side, height: side, usage, ..Default::default() }
}

#[test]
fn every_byte_is_counted_until_it_is_back() {
    let _alone = alone();
    let device = open(None);
    let start = device.memory();
    assert!(start.video.budget > 0, "{start}");
    let buffer = |megabytes, memory| {
        let desc = BufferDesc { name: "test", size: megabytes * MB, memory, shader_writes: false };
        device.create_buffer(&desc).expect("a buffer")
    };
    let resources = (
        device.create_texture(&texture(1024, TextureUsage::SAMPLED)).expect("a texture"),
        device.create_texture(&texture(2048, TextureUsage::RENDER_TARGET)).expect("a target"),
        [buffer(100, MemoryKind::Gpu), buffer(2, MemoryKind::Upload), buffer(3, MemoryKind::Readback)],
        device.create_heap("test", 80 * MB).expect("a heap"),
    );
    // The software adapter has no memory of its own, so all of it counts as video memory.
    let full = device.memory();
    assert_eq!(MemoryUse::ALL.map(|what| full.of(what) / MB), [4, 100, 16, 80, 2, 3], "{full}");
    let heaps = 100 * MB + 80 * MB + 3 * 64 * MB;
    assert_eq!(full.video.used - start.video.used, heaps, "Windows counts the same");
    assert_eq!(full.video.free, heaps - 205 * MB, "the rest of three pooled heaps");

    drop(resources);
    let dropped = device.memory();
    assert_eq!(dropped.video.returning, 205 * MB, "the GPU may still use them");
    assert_eq!(dropped.video.used, full.video.used);
    device.end_frame();
    let back = device.memory();
    assert_eq!(MemoryUse::ALL.map(|what| back.of(what)), [0; 6], "{back}");
    assert_eq!((back.video.returning, back.video.free), (0, 3 * 64 * MB), "one empty heap of each kind stays");
    assert_eq!(back.video.used - start.video.used, 3 * 64 * MB, "the others are back at Windows");
    assert_clean(&device);
}

#[test]
fn empty_heaps_go_when_memory_is_short() {
    let _alone = alone();
    let device = open(Some(10 * MB));
    let small = device.create_texture(&texture(256, TextureUsage::SAMPLED)).expect("a texture");
    let status = device.memory();
    assert!(status.video.used < 10 * MB, "a pooled heap would have been too much: {status}");
    assert_eq!(status.video.lacks(0), 0, "{status}");

    // Too much for the budget all the same, and Direct3D doesn't mind.
    let large = device.create_texture(&texture(2048, TextureUsage::SAMPLED)).expect("a texture");
    assert!(device.memory().video.lacks(0) > 6 * MB, "{}", device.memory());
    drop((small, large));
    assert_eq!(device.memory().video.lacks(0), 0, "what was dropped counts as gone");
    device.end_frame();
    assert_eq!(device.memory().video.free, 0, "nothing stays");
    assert_clean(&device);
}

/// Loads textures of very different sizes as a streaming system does, far more than fit.
#[test]
fn an_owner_that_asks_stays_within_a_small_budget() {
    const BUDGET: u64 = 200 * MB;
    let _alone = alone();
    let device = open(Some(BUDGET));
    let mut loaded = VecDeque::new();
    let (mut next, mut frames, mut most) = (0, 0, 0);
    while next < 200 {
        let desc = texture([512, 4096, 1024, 2048, 3000][next % 5], TextureUsage::SAMPLED);
        let need = device.texture_memory(&desc).expect("a possible texture");
        while device.memory().video.lacks(need.size) > 0 {
            loaded.pop_front().expect("something to drop");
        }
        if device.has_room(need) {
            loaded.push_back(device.create_texture(&desc).expect("a texture"));
            next += 1;
        } else if device.memory().video.returning == 0 {
            loaded.pop_front().expect("the free room is in pieces");
        }
        let status = device.memory();
        assert!(status.video.used <= BUDGET, "frame {frames}: {status}");
        most = most.max(status.of(MemoryUse::Textures));
        device.end_frame();
        frames += 1;
        assert!(frames < 2000, "it is stuck at texture {next}: {status}");
    }
    // The rest is room in a pooled heap, which matters little when the budget is a real one.
    assert!(most > BUDGET / 2, "it used {} MB of the {} MB it had", most / MB, BUDGET / MB);
    assert_clean(&device);
}
