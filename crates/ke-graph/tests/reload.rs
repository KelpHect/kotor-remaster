//! Shaders that change while the program draws with them.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::*;
use ke_gpu::{ComputeDesc, Device, Format, Pipeline, Shader, ShaderSource, ShaderStage};
use ke_graph::{Extent, Graph};
use ke_jobs::{Background, Workers};

const SIZE: Extent = Extent::new(8, 8);

/// A folder for this test alone, gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("ke-graph-reload-{}", std::process::id()));
        fs::create_dir_all(&path).expect("a folder for temporary files");
        Self(path)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, text).expect("the folder is writable");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A shader that fills a texture with the number that its include file defines, times `factor`.
fn text(factor: &str) -> String {
    format!(
        "#include \"number.hlsli\"
        struct Push {{ uint target; uint seed; uint2 size; }};
        ConstantBuffer<Push> push : register(b0);
        [numthreads(8, 8, 1)]
        void main(uint2 at : SV_DispatchThreadID)
        {{
            RWTexture2D<float4> target = ResourceDescriptorHeap[push.target];
            target[at] = {factor} * NUMBER;
        }}"
    )
}

fn leak(path: &Path) -> &'static str {
    Box::leak(path.to_string_lossy().into_owned().into_boxed_str())
}

/// The shader as a build script would have embedded it.
fn built_in(file: &Path) -> Shader {
    let compiler = Path::new(env!("KE_DIRECTX_SDK")).join("microsoft.direct3d.dxc/build/native/bin/x64/dxc.exe");
    let source = ShaderSource { file: leak(file), includes: &[], compiler: leak(&compiler) };
    let dxil = source.compile().expect("the shader compiles");
    Shader { name: "fill", stage: ShaderStage::Compute, dxil: Vec::leak(dxil), source: Some(source) }
}

fn pipeline(device: &Device, name: &str, shader: &Shader) -> Pipeline {
    device.create_compute_pipeline(&ComputeDesc { name, shader }).expect("a pipeline")
}

/// Draws one frame after the other.
struct Drawing {
    graph: Graph,
    workers: Workers,
    fill: Pipeline,
}

impl Drawing {
    fn number(&mut self) -> f32 {
        let mut frame = self.graph.begin(SIZE).expect("a frame starts");
        let target = frame.texture("target", Format::Rgba32Float, SIZE);
        let mut pass = frame.pass("fill");
        let push = Pattern { target: pass.write(target), seed: 0, size: SIZE };
        pass.dispatch(&self.fill, &push, SIZE.groups(8));
        let picture = frame.capture(target).expect("memory for the picture");
        frame.run(&self.workers).expect("the frame runs");
        floats(picture.wait().expect("the picture arrives").texel(3, 3))[0]
    }

    /// Goes on until `done`, or for as long as only a failing test takes.
    fn until(&mut self, done: impl Fn(f32) -> bool) -> f32 {
        let started = Instant::now();
        loop {
            let number = self.number();
            if done(number) {
                return number;
            }
            assert!(started.elapsed() < Duration::from_secs(300), "still {number}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// How often the log says this.
fn reports(text: &str) -> usize {
    ke_log::recent().iter().filter(|line| line.contains(text)).count()
}

#[test]
fn a_shader_knows_its_file_only_in_a_development_build() {
    let shader = &shaders::TEST_MIX_PS;
    assert_eq!(shader.source.is_some(), cfg!(debug_assertions));
    if let Some(source) = shader.source {
        assert_eq!(source.file, "crates/ke-graph/hlsl/test_mix.ps.hlsl", "every checkout describes it alike");
        assert!(source.compile().expect("it compiled before") == shader.dxil, "the build made something else of it");
    }
}

#[test]
fn a_changed_shader_shows_and_a_broken_one_changes_nothing() {
    let device = open();
    let folder = Folder::new();
    folder.write("number.hlsli", "#define NUMBER 7");
    let shader = built_in(&folder.write("fill.cs.hlsl", &text("1")));
    let mut graph = Graph::new(&device, 1 << 16).expect("graph");
    let background = Background::new(1).expect("a thread starts");
    graph.watch_shaders(&background);
    let mut drawing = Drawing { graph, workers: workers(0), fill: pipeline(&device, "fill", &shader) };
    assert_eq!(drawing.number(), 7.0);

    folder.write("fill.cs.hlsl", &text("2"));
    drawing.until(|number| number == 14.0);
    folder.write("number.hlsli", "#define NUMBER 5");
    drawing.until(|number| number == 10.0);

    // A pipeline that the program needs only now still has the shader from the build.
    drawing.fill = pipeline(&device, "late", &shader);
    drawing.until(|number| number == 10.0);

    folder.write("fill.cs.hlsl", &text("3 * nonsense"));
    let number = drawing.until(|_| reports("undeclared identifier 'nonsense'") > 0);
    assert_eq!(number, 10.0, "the old shader stays");
    folder.write("fill.cs.hlsl", &text("3"));
    drawing.until(|number| number == 15.0);
    assert_clean(&device);

    // The compiler accepts this one, and Direct3D doesn't: no pipeline has a place for such a texture.
    folder.write("fill.cs.hlsl", &format!("Texture2D<float4> bound : register(t0);\n{}", text("bound[at].x")));
    drawing.until(|_| reports("\"late\" keeps its old shaders") > 0);
    let refused = Instant::now();
    assert_eq!(drawing.until(|_| refused.elapsed() > Duration::from_secs(1)), 15.0, "the old shader stays");
    assert_eq!(reports("\"late\" keeps its old shaders"), 1, "nobody tries again before the next change");
    device.take_messages();
    folder.write("fill.cs.hlsl", &text("4"));
    drawing.until(|number| number == 20.0);
    assert_clean(&device);
}
