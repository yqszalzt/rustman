//! `svg2png <input.svg> <out_dir> <size>...` writes `<out_dir>/icon-<size>.png`
//! for every size: the SVG scaled to fit a transparent square and centred.
//!
//! `svg2png --ico <input.svg> <out.ico> <size>...` writes one Windows icon file with a
//! PNG-compressed entry per size (sizes up to 256).

use std::path::Path;
use std::process::ExitCode;

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Resolvers, Tree};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("svg2png: {err}");
            ExitCode::FAILURE
        }
    }
}

const USAGE: &str =
    "usage: svg2png <input.svg> <out_dir> <size>... | svg2png --ico <input.svg> <out.ico> <size>...";

fn run(args: &[String]) -> Result<(), String> {
    if let [flag, input, out, sizes @ ..] = args {
        if flag == "--ico" {
            let sizes = parse_sizes(sizes, 256)?;
            let tree = load(input)?;
            let ico = write_ico(&tree, &sizes)?;
            return std::fs::write(out, ico).map_err(|e| format!("cannot write {out}: {e}"));
        }
    }
    let [input, out_dir, sizes @ ..] = args else {
        return Err(USAGE.into());
    };
    let sizes = parse_sizes(sizes, 4096)?;
    let tree = load(input)?;
    for size in sizes {
        let path = Path::new(out_dir).join(format!("icon-{size}.png"));
        render(&tree, size)?
            .save_png(&path)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    Ok(())
}

fn parse_sizes(sizes: &[String], max: u32) -> Result<Vec<u32>, String> {
    if sizes.is_empty() {
        return Err(USAGE.into());
    }
    sizes
        .iter()
        .map(|s| match s.parse::<u32>() {
            Ok(n) if (1..=max).contains(&n) => Ok(n),
            _ => Err(format!("invalid size {s:?}: expected 1..={max}")),
        })
        .collect()
}

fn load(input: &str) -> Result<Tree, String> {
    let data = std::fs::read(input).map_err(|e| format!("cannot read {input}: {e}"))?;
    Tree::from_data(&data, &Options::default(), &Resolvers::default())
        .map_err(|e| format!("cannot parse {input}: {e}"))
}

/// ICO container: 6-byte header, a 16-byte directory entry per image, then the PNG data.
fn write_ico(tree: &Tree, sizes: &[u32]) -> Result<Vec<u8>, String> {
    let count = u16::try_from(sizes.len()).map_err(|_| "too many sizes")?;
    let mut images = Vec::with_capacity(sizes.len());
    for &size in sizes {
        let png = render(tree, size)?
            .encode_png()
            .map_err(|e| format!("cannot encode {size}px: {e}"))?;
        images.push((size, png));
    }
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * sizes.len();
    for (size, png) in &images {
        // A width or height byte of 0 means 256.
        let side = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        let len = u32::try_from(png.len()).map_err(|_| "image too large")?;
        let at = u32::try_from(offset).map_err(|_| "icon too large")?;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&at.to_le_bytes());
        offset += png.len();
    }
    for (_, png) in &images {
        out.extend_from_slice(png);
    }
    Ok(out)
}

fn render(tree: &Tree, size: u32) -> Result<Pixmap, String> {
    let mut pixmap = Pixmap::new(size, size).ok_or("cannot allocate pixmap")?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let side = size as f32;
    let scale = side / w.max(h);
    let dx = (side - w * scale) / 2.0;
    let dy = (side - h * scale) / 2.0;
    let transform = Transform::from_row(scale, 0.0, 0.0, scale, dx, dy);
    resvg::render(tree, transform, &mut pixmap.as_mut());
    Ok(pixmap)
}
