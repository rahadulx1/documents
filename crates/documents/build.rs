//! Compiles every icon into the program.
use std::fmt::Write;

fn main() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .expect("assets/icons")
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".svg").map(str::to_owned))
        .collect();
    names.sort();
    let mut out = String::from("pub static FILES: &[(&str, &[u8])] = &[\n");
    for n in names {
        let path = dir.join(format!("{n}.svg"));
        writeln!(out, "    ({n:?}, include_bytes!({path:?})),").unwrap();
    }
    out.push_str("];\n");
    let to = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("icons.rs");
    std::fs::write(to, out).unwrap();
    println!("cargo:rerun-if-changed=../../assets/icon/documents.ico");
    main_stack();
    #[cfg(windows)]
    windows_resources();
}

/// Windows gives a program's first thread 1 MB of stack; the Mac gives 8.
const MAIN_STACK: u32 = 8 * 1024 * 1024;

/// Links the documents binary with `MAIN_STACK` for its main thread, on
/// Windows: MSVC's linker takes `/STACK`, the GNU toolchain's `--stack`.
/// The size is reserved address space; pages are committed as used.
fn main_stack() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => println!("cargo:rustc-link-arg-bin=documents=/STACK:{MAIN_STACK}"),
        Ok("gnu") => println!("cargo:rustc-link-arg-bin=documents=-Wl,--stack,{MAIN_STACK}"),
        _ => {}
    }
}

#[cfg(windows)]
fn windows_resources() {
    // A cross build from Windows to another target has nothing to embed.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    // The first icon in the file is the one Explorer shows for the exe.
    res.set_icon("../../assets/icon/documents.ico")
        .set("ProductName", "Documents")
        .set("FileDescription", "Documents")
        .set("CompanyName", "The Documents Authors")
        .set("LegalCopyright", "MIT OR Apache-2.0")
        .set("OriginalFilename", "documents.exe")
        .set("InternalName", "documents");
    // FileVersion and ProductVersion come from CARGO_PKG_VERSION.
    if let Err(err) = res.compile() {
        panic!("embedding the Windows resources failed: {err}");
    }
}
