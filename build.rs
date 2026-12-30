// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

fn main() {
    #[cfg(windows)]
    {
        embed_notices();
        println!("cargo:rerun-if-changed=ui/duck.ico");
        winresource::WindowsResource::new()
            .set_icon("ui/duck.ico")
            .set("ProductName", "cDuck")
            .set("FileDescription", "cDuck · Automatic audio ducking")
            .set("OriginalFilename", "cDuck.exe")
            .set("CompanyName", "Codec")
            .compile()
            .expect("Windows SDK is needed for the cDuck icon");
    }
}

// Keep the EXE self-contained even when the updater replaces only cDuck.exe.
// The generated files are read on demand, never added to the initial page.
#[cfg(windows)]
fn embed_notices() {
    use flate2::{Compression, write::ZlibEncoder};
    use std::{env, fs, io::Write, path::PathBuf, process::Command};

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let sysroot = Command::new(env::var_os("RUSTC").unwrap())
        .args(["--print", "sysroot"])
        .output()
        .expect("Could not locate the Rust toolchain");
    let root = String::from_utf8(sysroot.stdout).unwrap();
    for (name, path) in [
        ("gpl", PathBuf::from("LICENSE")),
        ("exception", PathBuf::from("WEBVIEW2-EXCEPTION.txt")),
        ("third", PathBuf::from("tools/ThirdPartyNotices.txt")),
        (
            "rust",
            PathBuf::from(root.trim()).join("share/doc/rust/COPYRIGHT-library.html"),
        ),
    ] {
        println!("cargo:rerun-if-changed={}", path.display());
        let text = fs::read(&path).unwrap_or_else(|e| {
            panic!(
                "Cannot read {} ({e}). For Rust notices, run rustup component add rust-docs.",
                path.display()
            )
        });
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&text).unwrap();
        fs::write(out.join(format!("{name}.z")), encoder.finish().unwrap()).unwrap();
    }
}
