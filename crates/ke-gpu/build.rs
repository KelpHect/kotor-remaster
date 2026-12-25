use std::path::Path;

fn main() {
    let hlsl = Path::new("hlsl");
    ke_hlsl::compile_root_signature(&hlsl.join("root.hlsli"), "KE_ROOT");
    ke_hlsl::compile_folder(hlsl, &[], "ke_gpu::Shader");
    // Tests load the runtime from the SDK cache; the game ships it beside the program.
    println!("cargo::rustc-env=KE_DIRECTX_SDK={}", ke_hlsl::sdk_folder().display());
}
