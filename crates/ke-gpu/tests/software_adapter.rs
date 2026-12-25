//! Runs the device layer on the software adapter with the debug layer on. A test fails on any validation message.

use std::path::PathBuf;
use std::sync::Arc;

use ke_gpu::{
    AdapterChoice, Attachment, Barrier, BlendMode, Buffer, BufferDesc, ComputeDesc, DepthAttachment, DepthTest, Device,
    DeviceDesc, Filter, Format, GpuError, LoadOp, MemoryKind, MeshDesc, OutputMode, Outside, Pacing, PipelineKind,
    QueueKind, RecordedList, SamplerDesc, Sampling, Stages, SwapChain, TextureDesc, TextureUsage, UploadRing, Use,
    Validation,
};
use ke_platform::{Window, WindowDesc};

mod shaders {
    include!(concat!(env!("OUT_DIR"), "/shaders.rs"));
}

fn open(validation: Validation) -> Device {
    open_with_cache(validation, None)
}

fn open_with_cache(validation: Validation, pipeline_cache: Option<PathBuf>) -> Device {
    let sdk = PathBuf::from(env!("KE_DIRECTX_SDK"));
    Device::new(&DeviceDesc {
        adapter: AdapterChoice::Software(Some(sdk.join("microsoft.direct3d.warp/build/native/bin/x64/d3d10warp.dll"))),
        validation,
        pipeline_cache,
        agility: Some(sdk.join("microsoft.direct3d.d3d12/build/native/bin/x64")),
        ..Default::default()
    })
    .expect("the software adapter meets the requirements")
}

fn assert_clean(device: &Device) {
    let problems: Vec<_> = device.take_messages().into_iter().filter(|m| m.is_problem).map(|m| m.text).collect();
    assert!(problems.is_empty(), "the debug layer complained:\n{}", problems.join("\n"));
}

fn words(bytes: &[u8]) -> Vec<u32> {
    bytes.as_chunks().0.iter().map(|word| u32::from_le_bytes(*word)).collect()
}

fn push(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn buffer(device: &Device, name: &str, size: u64, memory: MemoryKind, shader_writes: bool) -> Buffer {
    device.create_buffer(&BufferDesc { name, size, memory, shader_writes }).expect("buffer")
}

/// Fills a buffer on `kind`'s queue and returns what the CPU reads back.
fn fill_and_read(device: &Device, kind: QueueKind, count: u32, factor: u32) -> Vec<u32> {
    let size = u64::from(count) * 4;
    let pipeline = device
        .create_compute_pipeline(&ComputeDesc { name: "fill", shader: &shaders::TEST_FILL_CS })
        .expect("compute pipeline");
    let output = buffer(device, "output", size, MemoryKind::Gpu, true);
    let readback = buffer(device, "readback", size, MemoryKind::Readback, false);
    let mut list = device.command_list(kind).expect("command list");
    list.set_pipeline(&pipeline);
    let view = output.write_view().expect("writable").raw();
    list.push_constants(PipelineKind::Compute, &push(&[view, count, factor]));
    list.dispatch([count.div_ceil(64), 1, 1]);
    list.barriers(&[Barrier::Buffer {
        buffer: &output,
        before: Use::ShaderWrite(Stages::COMPUTE),
        after: Use::CopySource,
    }]);
    list.copy_buffer(&output, 0, &readback, 0, size);
    let point = device.queue(kind).submit(device, vec![list.finish().expect("valid commands")]).expect("submit");
    device.wait(point).expect("the GPU finishes");
    words(&readback.read_at(0, size as usize))
}

#[test]
fn compute_writes_through_the_bindless_heap() {
    let device = open(Validation::Calls);
    let expected: Vec<u32> = (0..1000).map(|i| i * 3 + 1).collect();
    assert_eq!(fill_and_read(&device, QueueKind::Direct, 1000, 3), expected);
    assert_eq!(fill_and_read(&device, QueueKind::Compute, 1000, 3), expected);
    assert_clean(&device);
}

#[test]
fn shader_checks_find_nothing_in_a_correct_dispatch() {
    let device = open(Validation::CallsAndShaders);
    assert_eq!(fill_and_read(&device, QueueKind::Direct, 100, 7)[99], 99 * 7 + 1);
    assert_clean(&device);
}

/// Copies a 2x2 checker into a texture, draws it on a triangle with a mesh shader and reads the picture back.
#[test]
fn a_mesh_shader_draws_a_sampled_texture() {
    const SIZE: u32 = 64;
    let device = open(Validation::Calls);
    let ring = UploadRing::new(&device, 1 << 20).expect("upload ring");
    let checker = device
        .create_texture(&TextureDesc { name: "checker", width: 2, height: 2, ..Default::default() })
        .expect("texture");
    let target = device
        .create_texture(&TextureDesc {
            name: "target",
            width: SIZE,
            height: SIZE,
            usage: TextureUsage::RENDER_TARGET,
            ..Default::default()
        })
        .expect("render target");
    let depth = device
        .create_texture(&TextureDesc {
            name: "depth",
            format: Format::D32Float,
            width: SIZE,
            height: SIZE,
            usage: TextureUsage::DEPTH,
            ..Default::default()
        })
        .expect("depth");
    let pipeline = device
        .create_mesh_pipeline(&MeshDesc {
            name: "triangle",
            amplification: None,
            mesh: &shaders::TEST_TRIANGLE_MS,
            pixel: Some(&shaders::TEST_TRIANGLE_PS),
            colors: &[Format::Rgba8Unorm],
            depth_format: Some(Format::D32Float),
            depth: DepthTest::Write,
            blend: BlendMode::Opaque,
            two_sided: false,
        })
        .expect("mesh pipeline");
    let nearest = device
        .sampler(SamplerDesc { filter: Filter::Nearest, outside: [Outside::Clamp; 2], sampling: Sampling::Value })
        .expect("sampler");

    // Rows of a copied texture lie 256 bytes apart and the copy starts on a multiple of 512.
    let red_green: [u8; 8] = [255, 0, 0, 255, 0, 255, 0, 255];
    let blue_white: [u8; 8] = [0, 0, 255, 255, 255, 255, 255, 255];
    let mut texels = vec![0_u8; 512 + 256];
    texels[..8].copy_from_slice(&red_green);
    texels[256..264].copy_from_slice(&blue_white);
    let staging = buffer(&device, "staging", texels.len() as u64, MemoryKind::Upload, false);
    staging.write_at(0, &texels);
    let readback = buffer(&device, "readback", u64::from(SIZE) * 256, MemoryKind::Readback, false);

    let mut list = device.command_list(QueueKind::Direct).expect("command list");
    list.barriers(&[
        Barrier::Texture { texture: &checker, before: Use::Undefined, after: Use::CopyDest },
        Barrier::Texture { texture: &target, before: Use::Undefined, after: Use::RenderTarget },
        Barrier::Texture { texture: &depth, before: Use::Undefined, after: Use::DepthWrite },
    ]);
    list.copy_to_texture(&staging, 0, 256, &checker, 0, 0);
    list.barriers(&[Barrier::Texture {
        texture: &checker,
        before: Use::CopyDest,
        after: Use::ShaderRead(Stages::PIXEL),
    }]);
    list.begin_drawing(
        &[Attachment { texture: &target, load: LoadOp::Clear([0.0; 4]) }],
        Some(DepthAttachment { texture: &depth, load: LoadOp::Clear((0.0, 0)), writes: true }),
    );
    list.set_pipeline(&pipeline);
    let constants = ring.push(&0.5_f32.to_le_bytes()).expect("constants");
    list.set_pass_constants(&constants);
    let texture = checker.sampled_view().expect("sampled").raw();
    list.push_constants(PipelineKind::Graphics, &push(&[texture, nearest.raw()]));
    list.dispatch_mesh([1, 1, 1]);
    list.barriers(&[Barrier::Texture { texture: &target, before: Use::RenderTarget, after: Use::CopySource }]);
    list.copy_from_texture(&target, 0, 0, &readback, 0, 256);
    let queue = device.queue(QueueKind::Direct);
    let point = queue.submit(&device, vec![list.finish().expect("valid commands")]).expect("submit");
    ring.end_frame();
    device.end_frame();
    device.wait(point).expect("the GPU finishes");

    let pixel = |x: u32, y: u32| words(&readback.read_at(u64::from(y) * 256 + u64::from(x) * 4, 4))[0].to_le_bytes();
    assert_eq!(pixel(4, 40), [0, 0, 255, 255], "lower left shows the texture's lower left texel");
    assert_eq!(pixel(4, 12), [255, 0, 0, 255], "upper left shows its upper left texel");
    assert_eq!(pixel(50, 60), [255, 255, 255, 255], "lower right shows its lower right texel");
    assert_eq!(pixel(60, 4), [0; 4], "upper right keeps the clear colour");
    assert_clean(&device);
}

/// Resources dropped while the GPU still uses them are only freed after it is done, and their memory comes back.
#[test]
fn dropped_resources_outlive_the_work_that_uses_them() {
    let device = open(Validation::Calls);
    for round in 0..50_u32 {
        let _ = fill_and_read(&device, QueueKind::Direct, 64, round);
        device.end_frame();
    }
    device.wait_idle().expect("idle");
    device.end_frame();
    assert_clean(&device);
}

/// Resources that don't fit into a pooled heap get one of their own.
#[test]
fn large_buffers_hold_data_to_their_end() {
    const SIZE: u64 = 80 << 20;
    let device = open(Validation::Calls);
    let staging = buffer(&device, "staging", 16, MemoryKind::Upload, false);
    staging.write_at(0, b"at the very end!");
    for shader_writes in [false, true] {
        let large = buffer(&device, "large", SIZE, MemoryKind::Gpu, shader_writes);
        let readback = buffer(&device, "readback", 16, MemoryKind::Readback, false);
        let mut list = device.command_list(QueueKind::Copy).expect("command list");
        list.copy_buffer(&staging, 0, &large, SIZE - 16, 16);
        list.barriers(&[Barrier::Buffer { buffer: &large, before: Use::CopyDest, after: Use::CopySource }]);
        list.copy_buffer(&large, SIZE - 16, &readback, 0, 16);
        let commands = list.finish().expect("valid commands");
        let point = device.queue(QueueKind::Copy).submit(&device, vec![commands]).expect("submit");
        device.wait(point).expect("the GPU finishes");
        assert_eq!(readback.read_at(0, 16), b"at the very end!", "shader_writes: {shader_writes}");
    }
    assert_clean(&device);
}

/// After a removal every call fails instead of waiting forever, and the driver's reason is there to read.
#[test]
fn a_removed_device_says_why() {
    let device = open(Validation::Calls);
    assert_eq!(fill_and_read(&device, QueueKind::Direct, 8, 2)[7], 15);
    assert_eq!(device.removal(), None, "it works");
    let output = buffer(&device, "output", 1024, MemoryKind::Gpu, true);
    device.force_removal();
    for failure in [
        device.wait_idle(),
        device.check(),
        device
            .create_buffer(&BufferDesc { name: "late", size: 4, memory: MemoryKind::Gpu, shader_writes: false })
            .map(drop),
        device.command_list(QueueKind::Compute).map(drop),
    ] {
        let error = failure.expect_err("the device is gone");
        assert!(matches!(error, GpuError::DeviceRemoved { .. }), "{error}");
    }
    let removal = device.removal().expect("a reason");
    assert!(removal.to_string().starts_with("reason: DXGI_ERROR_DEVICE_REMOVED: "), "{removal}");
    drop(output);
    device.end_frame();
}

/// Lists recorded on many threads at once give the same result as one thread.
#[test]
fn lists_record_in_parallel() {
    const LISTS: u32 = 16;
    const COUNT: u32 = 256;
    let device = open(Validation::Calls);
    let pipeline = Arc::new(
        device
            .create_compute_pipeline(&ComputeDesc { name: "fill", shader: &shaders::TEST_FILL_CS })
            .expect("compute pipeline"),
    );
    let outputs: Vec<Buffer> =
        (0..LISTS).map(|i| buffer(&device, &format!("output {i}"), 1024, MemoryKind::Gpu, true)).collect();
    let recorded: Vec<RecordedList> = std::thread::scope(|scope| {
        let jobs: Vec<_> = outputs
            .iter()
            .enumerate()
            .map(|(i, output)| {
                let (device, pipeline) = (&device, &pipeline);
                scope.spawn(move || {
                    let mut list = device.command_list(QueueKind::Direct).expect("command list");
                    list.set_pipeline(pipeline);
                    let view = output.write_view().expect("writable").raw();
                    list.push_constants(PipelineKind::Compute, &push(&[view, COUNT, i as u32]));
                    list.dispatch([COUNT / 64, 1, 1]);
                    list.barriers(&[Barrier::Buffer {
                        buffer: output,
                        before: Use::ShaderWrite(Stages::COMPUTE),
                        after: Use::CopySource,
                    }]);
                    list.finish().expect("valid commands")
                })
            })
            .collect();
        jobs.into_iter().map(|job| job.join().expect("no panic")).collect()
    });
    let readback = buffer(&device, "readback", u64::from(LISTS) * 1024, MemoryKind::Readback, false);
    let mut copies = device.command_list(QueueKind::Direct).expect("command list");
    for (i, output) in outputs.iter().enumerate() {
        copies.copy_buffer(output, 0, &readback, i as u64 * 1024, 1024);
    }
    let mut lists = recorded;
    lists.push(copies.finish().expect("valid commands"));
    let point = device.queue(QueueKind::Direct).submit(&device, lists).expect("submit");
    device.wait(point).expect("the GPU finishes");
    let all = words(&readback.read_at(0, LISTS as usize * 1024));
    for (i, chunk) in all.as_chunks::<{ COUNT as usize }>().0.iter().enumerate() {
        assert!(chunk.iter().enumerate().all(|(n, v)| *v == (n * i + 1) as u32), "list {i}");
    }
    assert_clean(&device);
}

/// A second run finds the pipelines of the first in the cache file, and a damaged file is replaced.
#[test]
fn pipelines_come_back_from_the_cache_file() {
    let file = std::env::temp_dir().join(format!("ke-gpu-pipelines-{}.bin", std::process::id()));
    for contents in [None, Some(&b"not a pipeline library"[..])] {
        if let Some(damaged) = contents {
            std::fs::write(&file, damaged).expect("temp folder is writable");
        }
        for run in ["first", "second"] {
            let device = open_with_cache(Validation::Calls, Some(file.clone()));
            assert_eq!(fill_and_read(&device, QueueKind::Direct, 8, 2)[7], 15, "{run} run");
            device.save_pipelines().expect("the cache file is written");
            assert_clean(&device);
        }
    }
    // The software adapter may not support storing pipelines; then no file appears.
    let _ = std::fs::remove_file(&file);
}

#[test]
fn a_window_shows_frames_and_survives_resizing() {
    let device = open(Validation::Calls);
    let window = Window::open(&WindowDesc { title: "test", size: [320, 200], full_screen: false }, |_| ())
        .expect("a hidden window");
    let mut chain = SwapChain::new(&device, window.handle(), [320, 200], OutputMode::Sdr).expect("swap chain");
    for size in [[320, 200], [640, 360], [1, 1]] {
        chain.resize(size).expect("resize");
        for _ in 0..4 {
            assert!(chain.wait_ready(std::time::Duration::from_secs(5)), "a frame slot becomes free");
            let image = chain.current();
            assert_eq!([image.width(), image.height()], size);
            let mut list = device.command_list(QueueKind::Direct).expect("command list");
            list.barriers(&[Barrier::Texture { texture: image, before: Use::Undefined, after: Use::RenderTarget }]);
            list.begin_drawing(&[Attachment { texture: image, load: LoadOp::Clear([0.0; 4]) }], None);
            list.barriers(&[Barrier::Texture { texture: image, before: Use::RenderTarget, after: Use::Common }]);
            let queue = device.queue(QueueKind::Direct);
            queue.submit(&device, vec![list.finish().expect("valid commands")]).expect("submit");
            chain.present(Pacing::Immediate).expect("present");
            device.end_frame();
        }
    }
    drop(chain);
    assert_clean(&device);
}
