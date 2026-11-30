//! Making `.board`s: what `glassdeck board` does, and what a `.deck` needs before it's pushed.

use std::path::Path;

use anyhow::{Context, Result};
use glassdeck_luau_check::LuauChecker;
use glassdeck_package::{CanvasCode, Deck, Preview, pack_folder};
use glassdeck_slang::compile::{Compilers, MurrineBuild, build_board};
use glassdeck_slang::pack::{is_canvas_folder, pack_canvas};

use crate::{native_libraries, native_missing};

pub fn compilers() -> Result<Compilers> {
    let native = native_libraries()?;
    Compilers::load(&native).with_context(|| native_missing(&native))
}

/// Packs a source folder, checking its scripts first.
pub fn pack(folder: &Path, out: &Path, preview: Option<&Preview>) -> Result<Deck> {
    let checker = || -> Result<LuauChecker> {
        let native = native_libraries()?;
        LuauChecker::load(&native).with_context(|| native_missing(&native))
    };
    if is_canvas_folder(folder) {
        return pack_canvas(&compilers()?, &checker()?, folder, out, preview);
    }
    if [glassdeck_package::OPTIONS_SCRIPT, glassdeck_package::HOST_SCRIPT].iter().any(|script| folder.join(script).is_file()) {
        glassdeck_slang::pack::check_widget(&checker()?, folder)?;
    }
    pack_folder(folder, out, preview)
}

/// Makes `deck`'s board. If it's a canvas that couldn't be compiled for Murrine, says why.
pub fn build(deck: &Deck, out: &Path) -> Result<Option<String>> {
    Ok(match build_board(deck, out, compilers)?.murrine {
        MurrineBuild::NotACanvas | MurrineBuild::Built => None,
        MurrineBuild::Failed(reason) => Some(reason),
    })
}

/// `glassdeck board`: for what's built into programs and for tests, as nothing imports a board.
/// `arm_only` leaves out a canvas's code for Murrine.
pub fn run(from: &Path, out: &Path, arm_only: bool) -> Result<()> {
    let packed = out.with_extension("packing.deck");
    let deck = if from.is_dir() { pack(from, &packed, None)? } else { Deck::open(from)? };
    let made = if arm_only {
        let arm = |source: &_| Ok(CanvasCode { arm: compilers()?.arm(source)?, murrine: None });
        deck.write_board(out, arm).map(|_| None)
    } else {
        build(&deck, out)
    };
    drop(deck);
    if from.is_dir() {
        std::fs::remove_file(&packed).with_context(|| format!("removing {}", packed.display()))?;
    }
    if let Some(reason) = made? {
        anyhow::bail!("{} only has its GL shaders, as it couldn't be compiled for Murrine: {reason}", out.display());
    }
    println!("Made {}", out.display());
    Ok(())
}
