// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Regenerate cDuck's three embedded assets from ui/duck.svg.
//! From the repository root in PowerShell, set up the temporary generator once.
//!
//!     cargo new --bin --vcs none target/icon-gen
//!     cargo add --manifest-path target/icon-gen/Cargo.toml resvg@=0.51.0 --no-default-features
//!     cargo add --manifest-path target/icon-gen/Cargo.toml base64@=0.23.1
//!
//! Whenever the artwork changes, run these two commands.
//!
//!     Copy-Item tools/build-icon.rs target/icon-gen/src/main.rs
//!     cargo run --manifest-path target/icon-gen/Cargo.toml

use base64::{Engine, engine::general_purpose::STANDARD};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg,
};
use std::{error::Error, fs};

const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

fn main() -> Result<(), Box<dyn Error>> {
    let svg = fs::read_to_string("ui/duck.svg")?.replace("\r\n", "\n");
    let tree = usvg::Tree::from_data(
        svg.as_bytes(),
        &usvg::Options::default(),
        &usvg::Resolvers::default(),
    )?;
    fs::write("ui/duck.base64", STANDARD.encode(svg))?;

    // The ICO starts with a six-byte header and one 16-byte directory
    // entry per size. PNG data follows the directory in the same order.
    let mut ico = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut images = Vec::new();
    for size in SIZES {
        let mut image = Pixmap::new(size, size).unwrap();
        let scale = size as f32 / tree.size().width();
        resvg::render(
            &tree,
            Transform::from_scale(scale, scale),
            &mut image.as_mut(),
        );
        let png = image.encode_png()?;
        let offset = 6 + 16 * SIZES.len() + images.len();
        // In ICO, a zero dimension denotes 256 pixels.
        ico.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend((offset as u32).to_le_bytes());
        images.extend(png);
        if size == 64 {
            fs::write("ui/duck.rgba", image.take_demultiplied())?;
        }
    }
    ico.extend(images);
    fs::write("ui/duck.ico", ico)?;
    Ok(())
}
