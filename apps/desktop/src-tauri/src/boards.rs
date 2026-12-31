//! Builds what the keyboard gets of each package, in the outbox that glassdeckd reads.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::{Result, anyhow};
use glassdeck_api::{PushedPackage, Theme};
use glassdeck_package::{Board, Deck};
use glassdeck_proto::{BUILT_IN_BACKGROUND, BUILT_IN_EFFECT, RunsOn};
use glassdeck_slang::compile::{AstcPictures, Compilers, build_board};

use crate::backgrounds;
use crate::commands::packages::export;
use crate::copies::LibraryCopies;
use crate::library::{self, LibraryError};
use crate::outbox::{self, Inputs, Outbox};
use crate::stills::FileStamp;

/// Two that build at once would lose each other's records.
static ALONE: Mutex<()> = Mutex::new(());

pub struct Workshop {
    library: PathBuf,
    native: PathBuf,
    copies: LibraryCopies,
    outbox: Outbox,
    builder: Vec<FileStamp>,
    pictures: Option<AstcPictures>,
    _alone: MutexGuard<'static, ()>,
}

fn failed(error: anyhow::Error) -> LibraryError {
    library::failed("building for the keyboard")(error)
}

impl Workshop {
    pub fn open(library: &Path, outbox: PathBuf, native: PathBuf, copies: LibraryCopies) -> Result<Self, LibraryError> {
        let alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let builder = outbox::builder(&native).map_err(failed)?;
        Ok(Self { library: library.to_owned(), native, copies, outbox: Outbox::open(outbox).map_err(failed)?, builder, pictures: None, _alone: alone })
    }

    /// Packs the package and makes its board, unless the outbox has them from the same content and app.
    pub fn build(&mut self, id: &str, runs_on: RunsOn) -> Result<PushedPackage, LibraryError> {
        let package = library::package_folder(&self.library, &library::parse_id(id)?)?;
        backgrounds::save_converted_details(&package.path)?;
        let deck = self.outbox.folder().join(Deck::file_name(&package.id));
        let board = self.outbox.folder().join(Board::file_name(&package.id));
        let inputs = Inputs { content_hash: self.copies.hash(id, &package.path).map_err(failed)?, builder: self.builder.clone() };
        // A board built for the host may lack what the keyboard needs to draw it.
        let current = self.outbox.is_current(id, &inputs, &deck, &board).map_err(failed)?
            && !(runs_on == RunsOn::Keyboard && Board::open(&board).map_err(failed)?.host_only());
        if !current {
            let pictures = match &mut self.pictures {
                Some(loaded) => loaded,
                None => self.pictures.insert(AstcPictures::load(&self.native).map_err(library::failed("loading the picture encoder"))?),
            };
            let packed = export(&package, &deck, &self.native)?;
            // Most of these are in the package's own shaders, which the user has to see to fix.
            build_board(&packed, &board, || Compilers::load(&self.native), pictures, runs_on).map_err(|e| LibraryError::NotBuilt { reason: format!("{e:#}") })?;
            self.outbox.record(id, inputs, &deck, &board).map_err(failed)?;
        }
        Ok(PushedPackage { deck: deck.display().to_string(), board: board.display().to_string() })
    }

    /// Remembers what was built, for the next time.
    pub fn save(self) -> Result<(), LibraryError> {
        self.outbox.save().map_err(failed)
    }
}

/// The packages a theme names itself, without the built-in ones. Its layers use key sets besides.
pub fn packages_of(theme: &Theme) -> BTreeSet<String> {
    let named = std::iter::once(&theme.background.package).chain(theme.widgets.iter().map(|widget| &widget.package));
    let named = named.chain(theme.effect.iter().map(|effect| &effect.package)).chain(&theme.stacks.controller);
    let named = named.chain(theme.stacks.base.iter().chain(&theme.stacks.fn_).map(|entry| &entry.layer.0));
    named.filter(|id| ![BUILT_IN_BACKGROUND, BUILT_IN_EFFECT].contains(&id.as_str())).cloned().collect()
}

/// Where the package `id` runs in `theme`.
pub fn runs_on(theme: &Theme, id: &str) -> RunsOn {
    match theme.background.runs_on {
        glassdeck_api::RunsOn::Host if theme.background.package == id => RunsOn::Host,
        _ => RunsOn::Keyboard,
    }
}

/// Builds `packages` ahead of applying `theme`, or says which one can't be built.
pub fn build_ahead(theme: &Theme, packages: &BTreeSet<String>, mut workshop: Workshop) -> Result<()> {
    for id in packages {
        workshop.build(id, runs_on(theme, id)).map_err(|e| match e {
            LibraryError::NotBuilt { reason } => anyhow!("{id} can't be built for the keyboard: {reason}"),
            other => anyhow!("{id} can't be built for the keyboard ({other:?})\nRun `check` on it to find every mistake"),
        })?;
    }
    workshop.save().map_err(|e| anyhow!("what was built couldn't be kept ({e:?})"))
}
