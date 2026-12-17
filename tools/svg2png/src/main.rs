//! `svg2png <input.svg> <out_dir> <size>...` writes `<out_dir>/icon-<size>.png`
//! for every size: the SVG scaled to fit a transparent square and centred.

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

fn run(args: &[String]) -> Result<(), String> {
    let [input, out_dir, sizes @ ..] = args else {
        return Err("usage: svg2png <input.svg> <out_dir> <size>...".into());
    };
    if sizes.is_empty() {
        return Err("usage: svg2png <input.svg> <out_dir> <size>...".into());
    }
    let sizes = sizes
        .iter()
        .map(|s| match s.parse::<u32>() {
            Ok(n) if (1..=4096).contains(&n) => Ok(n),
            _ => Err(format!("invalid size {s:?}: expected 1..=4096")),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let data = std::fs::read(input).map_err(|e| format!("cannot read {input}: {e}"))?;
    let tree = Tree::from_data(&data, &Options::default(), &Resolvers::default())
        .map_err(|e| format!("cannot parse {input}: {e}"))?;
    for size in sizes {
        let path = Path::new(out_dir).join(format!("icon-{size}.png"));
        render(&tree, size)?
            .save_png(&path)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    Ok(())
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
