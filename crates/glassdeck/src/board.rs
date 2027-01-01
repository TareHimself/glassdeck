//! Making `.board`s: what `glassdeck board` does, and what a `.deck` needs before it's pushed.

use std::path::Path;

use anyhow::{Context, Result};
use glassdeck_luau_check::LuauChecker;
use glassdeck_package::{Board, Deck, ScriptFile, pack_folder};
use glassdeck_slang::compile::{AstcPictures, Compilers, build_board};
use glassdeck_slang::warning::Warning;
use glassdeck_slang::pack::{is_canvas_folder, is_shader_effect_folder, pack_canvas, pack_shader_effect};

use crate::{native_libraries, native_missing};

pub fn compilers() -> Result<Compilers> {
    let native = native_libraries()?;
    Compilers::load(&native).with_context(|| native_missing(&native))
}

/// Packs a source folder, checking its scripts first.
pub fn pack(folder: &Path, out: &Path) -> Result<Deck> {
    let checker = || -> Result<LuauChecker> {
        let native = native_libraries()?;
        LuauChecker::load(&native).with_context(|| native_missing(&native))
    };
    if is_canvas_folder(folder) {
        return logging_warnings(|warnings| pack_canvas(&compilers()?, &checker()?, folder, out, warnings));
    }
    if is_shader_effect_folder(folder) {
        return logging_warnings(|warnings| pack_shader_effect(&compilers()?, &checker()?, folder, out, warnings));
    }
    let scripted = ScriptFile::ALL.iter().any(|script| folder.join(script.name()).is_file());
    if scripted && let Some(warning) = glassdeck_slang::pack::check_package_scripts(&checker()?, folder)? {
        eprintln!("warning: {warning}");
    }
    Ok(pack_folder(folder, out)?)
}

pub fn build(deck: &Deck, out: &Path) -> Result<Board> {
    let native = native_libraries()?;
    let pictures = AstcPictures::load(&native).with_context(|| native_missing(&native))?;
    logging_warnings(|warnings| Ok(build_board(deck, out, compilers, &pictures, glassdeck_proto::RunsOn::Keyboard, warnings)?))
}

fn logging_warnings<T>(make: impl FnOnce(&mut Vec<Warning>) -> Result<T>) -> Result<T> {
    let mut warnings = Vec::new();
    let made = make(&mut warnings);
    for warning in &warnings {
        eprintln!("warning: {warning}");
    }
    made
}

/// `glassdeck board`: for what's built into programs and for tests, as nothing imports a board.
pub fn run(from: &Path, out: &Path) -> Result<()> {
    let packed = out.with_extension("packing.deck");
    let deck = if from.is_dir() { pack(from, &packed)? } else { Deck::open(from)? };
    let made = build(&deck, out);
    drop(deck);
    if from.is_dir() {
        std::fs::remove_file(&packed).with_context(|| format!("removing {}", packed.display()))?;
    }
    made?;
    println!("Made {}", out.display());
    Ok(())
}
