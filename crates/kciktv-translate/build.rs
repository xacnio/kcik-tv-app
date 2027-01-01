//! macOS: llama.cpp's Metal code checks the system version at run time (`@available`), which needs the
//! compiler's runtime library; linked through `cc` from Rust it isn't added on its own.
fn main() {
    if std::env::var_os("CARGO_FEATURE_ENGINE").is_none()
        || std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos")
    {
        return;
    }
    let resources = std::process::Command::new("xcrun")
        .args(["clang", "--print-resource-dir"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string());
    match resources {
        Some(dir) => {
            let lib = std::path::Path::new(&dir).join("lib/darwin/libclang_rt.osx.a");
            if lib.is_file() {
                println!("cargo:rustc-link-arg-bins={}", lib.display());
            } else {
                println!("cargo:warning=no {}: the helper may not link", lib.display());
            }
        }
        None => println!("cargo:warning=xcrun clang --print-resource-dir failed: the helper may not link"),
    }
}
