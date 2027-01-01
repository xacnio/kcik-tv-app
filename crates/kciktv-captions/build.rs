//! The helper finds sherpa-onnx's libraries next to itself, where the packages put them: sherpa-onnx-sys's
//! own rpath reaches only its own crate. An old-style rpath, so onnxruntime (which sherpa-onnx loads) is found
//! there too.
fn main() {
    if std::env::var_os("CARGO_FEATURE_ENGINE").is_none() {
        return;
    }
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux") => {
            println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
            println!("cargo:rustc-link-arg-bins=-Wl,--disable-new-dtags");
        }
        Ok("macos") => println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@loader_path"),
        _ => {}
    }
}
