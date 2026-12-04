//! Making `.board`s: what `glassdeck board` does, and what a `.deck` needs before it's pushed.

use std::path::Path;

use anyhow::{Context, Result};
use glassdeck_luau_check::LuauChecker;
use glassdeck_package::{Board, Deck, pack_folder};
use glassdeck_slang::compile::{AstcPictures, Compilers, build_board};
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
        return pack_canvas(&compilers()?, &checker()?, folder, out);
    }
    if is_shader_effect_folder(folder) {
        return pack_shader_effect(&compilers()?, &checker()?, folder, out);
    }
    if [glassdeck_package::OPTIONS_SCRIPT, glassdeck_package::HOST_SCRIPT].iter().any(|script| folder.join(script).is_file()) {
        glassdeck_slang::pack::check_package_scripts(&checker()?, folder)?;
    }
    pack_folder(folder, out)
}

pub fn build(deck: &Deck, out: &Path) -> Result<Board> {
    let native = native_libraries()?;
    let pictures = AstcPictures::load(&native).with_context(|| native_missing(&native))?;
    build_board(deck, out, compilers, &pictures)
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
