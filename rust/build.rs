use std::io::Write;
use std::path::Path;

fn largest_png(ico: &[u8]) -> &[u8] {
    let word = |at: usize| u16::from_le_bytes([ico[at], ico[at + 1]]) as usize;
    let long = |at: usize| u32::from_le_bytes([ico[at], ico[at + 1], ico[at + 2], ico[at + 3]]) as usize;
    let side = |byte: u8| if byte == 0 { 256 } else { byte as usize };
    let (_, size, offset) = (0..word(4))
        .map(|i| 6 + 16 * i)
        .map(|e| (side(ico[e]), long(e + 8), long(e + 12)))
        .max_by_key(|&(width, _, _)| width)
        .expect("packaging/icon.ico has no images");
    let png = &ico[offset..offset + size];
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "the largest image in packaging/icon.ico must be a PNG");
    png
}

fn main() {
    println!("cargo:rerun-if-changed=../features.jsonc");
    println!("cargo:rerun-if-changed=../descriptions.json");
    println!("cargo:rerun-if-changed=../packaging/icon.ico");
    let ico = std::fs::read("../packaging/icon.ico").expect("couldn't read packaging/icon.ico");
    let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    std::fs::write(Path::new(&out).join("icon.png"), largest_png(&ico)).expect("couldn't write the window icon");
    let descriptions = std::fs::read("../descriptions.json").expect("couldn't read descriptions.json");
    let mut packed = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    packed.write_all(&descriptions).expect("couldn't pack descriptions.json");
    std::fs::write(Path::new(&out).join("descriptions.deflate"), packed.finish().expect("couldn't pack descriptions.json"))
        .expect("couldn't write the packed descriptions");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../packaging/icon.ico");
        res.set("FileDescription", "Skyblock Config Manager");
        res.set("ProductName", "Skyblock Config Manager");
        res.set("OriginalFilename", "SkyblockConfigManager.exe");
        res.set("InternalName", "SkyblockConfigManager");
        res.compile().expect("couldn't add the Windows resources");
    }
}
