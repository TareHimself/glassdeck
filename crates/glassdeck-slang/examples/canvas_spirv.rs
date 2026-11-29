//! Writes each function of a canvas as SPIR-V, for `native/glassdeck-shaderc/canvases.sh`:
//! `canvas_spirv NATIVE CANVAS OUT` writes `OUT/CANVAS.N.{vertex,fragment}.spv`,
//! where N counts its functions from 0 in drawing order.

use std::path::Path;

use anyhow::{Context, Result, bail};
use glassdeck_package::KEYBOARD_SCRIPT;
use glassdeck_slang::pack::{self, CANVAS_SOURCE};
use glassdeck_slang::{Slang, Source};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [native, canvas, out] = args.as_slice() else { bail!("usage: canvas_spirv NATIVE CANVAS OUT") };
    let (canvas, out) = (Path::new(canvas), Path::new(out));
    let name = canvas.file_name().context("the canvas has no name")?.to_string_lossy();
    let path = canvas.join(CANVAS_SOURCE);
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let shader = Source { name: "canvas", path: &path.to_string_lossy(), text: &text };
    let scripted = canvas.join(KEYBOARD_SCRIPT).is_file();
    let functions = pack::compile_murrine(&Slang::load(Path::new(native))?, shader, scripted)?;
    for (n, function) in functions.into_iter().enumerate() {
        println!("{name}.{n} is {}", function.name);
        for (stage, spirv) in [("vertex", function.vertex), ("fragment", function.fragment)] {
            let to = out.join(format!("{name}.{n}.{stage}.spv"));
            std::fs::write(&to, spirv).with_context(|| format!("writing {}", to.display()))?;
        }
    }
    Ok(())
}
