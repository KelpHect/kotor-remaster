use std::path::Path;

fn main() {
    let source = Path::new("src");
    ke_hlsl::compile_folder(source, &[source], "ke_gpu::Shader");
    // Tests load the runtime from the SDK cache; the game ships it beside the program.
    println!("cargo::rustc-env=KE_DIRECTX_SDK={}", ke_hlsl::sdk_folder().display());
}
