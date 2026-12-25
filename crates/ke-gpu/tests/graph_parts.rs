//! The parts the render graph is made of, on the software adapter. A test fails on any validation message.

use std::path::PathBuf;

use ke_gpu::{
    AdapterChoice, Attachment, Buffer, BufferDesc, ComputeDesc, Device, DeviceDesc, Layout, LoadOp, MemoryKind,
    Pipeline, PipelineKind, QueueKind, Reach, Resource, TextureDesc, TextureUsage, Transition, UploadRing, Uses,
    Validation, View, ViewSlots, shader_data,
};
use ke_math::{Mat4, Vec3, Vec4};

mod shaders {
    include!(concat!(env!("OUT_DIR"), "/shaders.rs"));
}

fn open(validation: Validation) -> Device {
    let sdk = PathBuf::from(env!("KE_DIRECTX_SDK"));
    Device::new(&DeviceDesc {
        adapter: AdapterChoice::Software(Some(sdk.join("microsoft.direct3d.warp/build/native/bin/x64/d3d10warp.dll"))),
        validation,
        pipeline_cache: None,
        dump_folder: None,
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

fn buffer(device: &Device, name: &str, size: u64, memory: MemoryKind) -> Buffer {
    let shader_writes = memory == MemoryKind::Gpu;
    device.create_buffer(&BufferDesc { name, size, memory, shader_writes }).expect("buffer")
}

fn fill_pipeline(device: &Device) -> Pipeline {
    let desc = ComputeDesc { name: "fill", shader: &shaders::TEST_FILL_CS };
    device.create_compute_pipeline(&desc).expect("compute pipeline")
}

fn push(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A picture, a buffer and a second picture take turns in the same bytes, and each is copied out before the next turn.
#[test]
fn resources_take_turns_in_the_same_memory() {
    const SIZE: u32 = 64;
    let device = open(Validation::CallsAndShaders);
    let (red, green) = ([1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0]);
    let picture = TextureDesc {
        name: "picture",
        width: SIZE,
        height: SIZE,
        clear: red,
        usage: TextureUsage::RENDER_TARGET,
        ..Default::default()
    };
    let numbers = BufferDesc { name: "numbers", size: 4096, memory: MemoryKind::Gpu, shader_writes: true };
    let need = device.texture_memory(&picture).expect("a size");
    let small = device.buffer_memory(&numbers).expect("a size");
    assert!(small.size <= need.size && need.size.is_multiple_of(need.align), "{need:?} {small:?}");
    let heap = device.create_heap("shared", need.size).expect("heap");
    let first_picture = device.place_texture(&heap, 0, &picture).expect("texture");
    let numbers = device.place_buffer(&heap, 0, &numbers).expect("buffer");
    let last_picture = device.place_texture(&heap, 0, &TextureDesc { clear: green, ..picture }).expect("texture");
    let result = buffer(&device, "result", 3 * 16384, MemoryKind::Readback);
    let pipeline = fill_pipeline(&device);

    let mut list = device.command_list(QueueKind::Direct).expect("command list");
    let (drawn, copied) = (Layout::RenderTarget, Layout::CopySource(Reach::Direct));
    let first = Transition {
        resource: Resource::Texture(&first_picture),
        wait: Uses::NONE,
        flush: Uses::NONE,
        hold: Uses::RENDER_TARGET,
        reveal: Uses::RENDER_TARGET,
        from: Layout::Undefined,
        to: drawn,
    };
    let to_copy = Transition {
        wait: Uses::RENDER_TARGET,
        flush: Uses::RENDER_TARGET,
        hold: Uses::COPY_SOURCE,
        reveal: Uses::COPY_SOURCE,
        from: drawn,
        to: copied,
        ..first
    };
    list.transitions([first]);
    list.begin_drawing(&[Attachment { texture: &first_picture, load: LoadOp::Clear(red) }], None);
    list.transitions([to_copy]);
    list.copy_from_texture(&first_picture, 0, 0, &result, 0, 256);

    // The picture gives its memory up, then the buffer takes it.
    let retire = Transition {
        wait: Uses::COPY_SOURCE,
        flush: Uses::COPY_SOURCE,
        hold: Uses::COMPUTE_WRITE,
        reveal: Uses::NONE,
        from: copied,
        to: Layout::Undefined,
        ..first
    };
    let take = Transition {
        resource: Resource::Buffer(&numbers),
        flush: Uses::NONE,
        reveal: Uses::COMPUTE_WRITE,
        from: Layout::Undefined,
        ..retire
    };
    list.transitions([retire, take]);
    list.set_pipeline(&pipeline);
    let view = numbers.write_view().expect("writable").raw();
    list.push_constants(PipelineKind::Compute, &push(&[view, 1024, 5]));
    list.dispatch([16, 1, 1]);
    let written = Transition {
        wait: Uses::COMPUTE_WRITE,
        flush: Uses::COMPUTE_WRITE,
        hold: Uses::COPY_SOURCE,
        reveal: Uses::COPY_SOURCE,
        ..take
    };
    list.transitions([written]);
    list.copy_buffer(&numbers, 0, &result, 16384, 4096);

    let retire = Transition {
        wait: Uses::COPY_SOURCE,
        flush: Uses::COPY_SOURCE,
        hold: Uses::RENDER_TARGET,
        reveal: Uses::NONE,
        ..take
    };
    let last = Transition { resource: Resource::Texture(&last_picture), wait: Uses::COPY_SOURCE, ..first };
    list.transitions([retire, last]);
    list.begin_drawing(&[Attachment { texture: &last_picture, load: LoadOp::Clear(green) }], None);
    list.transitions([Transition { resource: Resource::Texture(&last_picture), ..to_copy }]);
    list.copy_from_texture(&last_picture, 0, 0, &result, 32768, 256);
    let lists = vec![list.finish().expect("valid commands")];
    let point = device.queue(QueueKind::Direct).submit(&device, lists).expect("submit");
    device.wait(point).expect("the GPU finishes");

    assert_eq!(words(&result.read_at(63 * 256 + 63 * 4, 4)), [0xff00_00ff], "red");
    assert_eq!(words(&result.read_at(16384 + 4092, 4)), [1023 * 5 + 1]);
    assert_eq!(words(&result.read_at(32768 + 63 * 256 + 63 * 4, 4)), [0xff00_ff00], "green");
    drop((first_picture, last_picture, numbers, heap));
    device.end_frame();
    device.wait_idle().expect("idle");
    device.end_frame();
    assert_clean(&device);
}

#[test]
fn a_shader_index_can_be_handed_out_before_the_buffer_exists() {
    let device = open(Validation::CallsAndShaders);
    let pipeline = fill_pipeline(&device);
    let mut slots = ViewSlots::new(&device);
    let index = slots.index(3).expect("a place");
    assert_eq!(slots.index(3).expect("a place"), index, "it stays the same");
    for factor in [2, 7] {
        let output = buffer(&device, "output", 256, MemoryKind::Gpu);
        let result = buffer(&device, "result", 256, MemoryKind::Readback);
        slots.show(3, View::BufferWrite(&output));
        let mut list = device.command_list(QueueKind::Compute).expect("command list");
        list.set_pipeline(&pipeline);
        list.push_constants(PipelineKind::Compute, &push(&[index.raw(), 64, factor]));
        list.dispatch([1, 1, 1]);
        list.transitions([Transition {
            resource: Resource::Buffer(&output),
            wait: Uses::COMPUTE_WRITE,
            flush: Uses::COMPUTE_WRITE,
            hold: Uses::COPY_SOURCE,
            reveal: Uses::COPY_SOURCE,
            from: Layout::Undefined,
            to: Layout::Undefined,
        }]);
        list.copy_buffer(&output, 0, &result, 0, 256);
        let lists = vec![list.finish().expect("valid commands")];
        let point = device.queue(QueueKind::Compute).submit(&device, lists).expect("submit");
        device.wait(point).expect("the GPU finishes");
        assert_eq!(words(&result.read_at(252, 4)), [63 * factor + 1]);
    }
    assert_clean(&device);
}

#[test]
fn moments_on_the_clock_follow_the_commands() {
    let device = open(Validation::Calls);
    let pipeline = fill_pipeline(&device);
    let output = buffer(&device, "output", 1 << 20, MemoryKind::Gpu);
    let view = output.write_view().expect("writable").raw();
    for kind in [QueueKind::Direct, QueueKind::Compute] {
        let stamps = device.create_timestamps(4).expect("room for moments");
        let mut list = device.command_list(kind).expect("command list");
        list.begin_event("a part of the frame with a name that is longer than anything a capture tool would ever show");
        list.set_pipeline(&pipeline);
        list.push_constants(PipelineKind::Compute, &push(&[view, 1 << 18, 1]));
        list.timestamp(&stamps, 1);
        list.dispatch([1 << 12, 1, 1]);
        list.timestamp(&stamps, 2);
        list.end_event();
        list.collect_timestamps(&stamps, 1..3);
        let queue = device.queue(kind);
        let point = queue.submit(&device, vec![list.finish().expect("valid commands")]).expect("submit");
        device.wait(point).expect("the GPU finishes");
        let moments = stamps.read(1..3);
        assert!(moments[0] > 0 && moments[0] < moments[1], "{moments:?}");
        let seconds = (moments[1] - moments[0]) as f64 / queue.ticks_per_second().expect("a clock") as f64;
        assert!(seconds < 60.0, "{seconds} s for one dispatch");
    }
    assert_clean(&device);
}

shader_data! {
    struct Inner {
        a: f32,
        b: f32,
    }

    /// The constants of `test_constants.cs.hlsl`.
    struct Constants {
        size: [f32; 2],
        tint: Vec3,
        after_tint: f32,
        inner: Inner,
        after_struct: u32,
        rows: [Vec4; 2],
        transform: Mat4,
        flag: bool,
        output: u32,
    }
}

#[test]
fn a_shader_reads_every_constant_where_it_was_written() {
    let device = open(Validation::CallsAndShaders);
    let ring = UploadRing::new(&device, 1 << 16).expect("upload ring");
    let output = buffer(&device, "output", 256, MemoryKind::Gpu);
    let result = buffer(&device, "result", 256, MemoryKind::Readback);
    let desc = ComputeDesc { name: "constants", shader: &shaders::TEST_CONSTANTS_CS };
    let pipeline = device.create_compute_pipeline(&desc).expect("compute pipeline");
    let move_by_10_20_30 = Mat4::from_cols(
        Vec4::new(1.0, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 1.0, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0, 0.0),
        Vec4::new(10.0, 20.0, 30.0, 1.0),
    );
    let constants = Constants {
        size: [1.0, 2.0],
        tint: Vec3::new(3.0, 4.0, 5.0),
        after_tint: 6.0,
        inner: Inner { a: 7.0, b: 8.0 },
        after_struct: 9,
        rows: [Vec4::splat(-1.0), Vec4::new(10.0, 11.0, 12.0, 13.0)],
        transform: move_by_10_20_30,
        flag: true,
        output: output.write_view().expect("writable").raw(),
    };
    let mut list = device.command_list(QueueKind::Compute).expect("command list");
    list.set_pipeline(&pipeline);
    list.set_pass_constants(&ring.push_data(&constants).expect("constants"));
    list.dispatch([1, 1, 1]);
    list.transitions([Transition {
        resource: Resource::Buffer(&output),
        wait: Uses::COMPUTE_WRITE,
        flush: Uses::COMPUTE_WRITE,
        hold: Uses::COPY_SOURCE,
        reveal: Uses::COPY_SOURCE,
        from: Layout::Undefined,
        to: Layout::Undefined,
    }]);
    list.copy_buffer(&output, 0, &result, 0, 256);
    let lists = vec![list.finish().expect("valid commands")];
    let point = device.queue(QueueKind::Compute).submit(&device, lists).expect("submit");
    ring.end_frame();
    device.wait(point).expect("the GPU finishes");
    let read: Vec<f32> = words(&result.read_at(0, 68)).into_iter().map(f32::from_bits).collect();
    let expected = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 11, 22, 33, 1].map(|n| n as f32);
    assert_eq!(read, expected);
    assert_clean(&device);
}
