//! Puts a project folder's packages in the library, all or none.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use glassdeck_api::{AppliedTheme, KeyboardLink, ScriptLog, Theme};
use glassdeck_mcp::{Imported, LibraryItem, Problem, Severity, WhyKept};
use glassdeck_package::QualifiedId;
use glassdeck_paths::DataFolder;

use super::differences::{LINES_PER_ANSWER, differences, line_count};
use super::plan::{DELETED, Decision, decide};
use super::record::Record;
use super::swap::{self, Move};
use super::{GIT, ProjectFolder, alone, copy_files, package_id};
use crate::apply_request::{ApplyQuestion, OpenQuestion};
use crate::check::project::{FoundPackage, Project, name_of};
use crate::check::{Folders, check_project};
use crate::library::editing;
use crate::revision::Contents;

/// What the tools need of the running app.
pub trait RunningApp: Send + Sync {
    /// Fails while the app itself still writes the item's files, as while it converts a video.
    fn check_idle(&self, id: &QualifiedId) -> Result<()>;
    fn library_changed(&self, ids: &[QualifiedId]);
    fn applied(&self) -> Result<AppliedSetup>;
    /// What the applied scripts printed, and why they stopped
    fn script_log(&self) -> Result<ScriptLog>;
    /// Fails while the keyboard has no Glassdeck, or is being updated.
    fn check_can_apply(&self) -> Result<()>;
    fn keyboard_link(&self) -> Result<KeyboardLink>;
    /// Builds what the keyboard would get of `packages` for `theme`. Fails for one that applying would fail for.
    fn build(&self, theme: &Theme, packages: &std::collections::BTreeSet<String>) -> Result<()>;
    fn open_question(&self) -> &OpenQuestion;
    /// Brings the window to the front with the question in it.
    fn show_question(&self, question: &ApplyQuestion);
}

/// What the keyboard was last told to show.
#[derive(Clone)]
pub struct AppliedSetup {
    pub theme: Theme,
    /// Which copy of each package that was. One that isn't here isn't on the keyboard.
    pub copies: AppliedTheme,
    /// Why the keyboard shows none of it, if glassdeckd can't use it any more
    pub problem: Option<String>,
}

/// Finishes or undoes an import that Glassdeck stopped in the middle of.
pub fn recover(data: &DataFolder) -> Result<()> {
    swap::settle(&data.importing())
}

/// `replace` has the revisions of the user's versions that may be lost, by id.
pub fn import(folder: &str, replace: &BTreeMap<String, String>, folders: &Folders, app: &dyn RunningApp) -> Result<Imported> {
    let data = DataFolder::around(&folders.library);
    let project = ProjectFolder::parse(folder, &data)?;
    let _alone = alone();
    recover(&data)?;
    let imported = import_staged(&project, replace, folders, &data, app);
    if let Err(e) = recover(&data) {
        eprintln!("error: cleaning up after an import: {e:#}; Glassdeck tries again when it starts");
    }
    imported
}

fn import_staged(project: &ProjectFolder, replace: &BTreeMap<String, String>, folders: &Folders, data: &DataFolder, app: &dyn RunningApp) -> Result<Imported> {
    let staging = swap::new_folder(&data.importing());
    let staged = stage(&project.0, &staging)?;
    let problems = check_staged(&staged, &staging, &project.0, folders)?;
    if problems.iter().any(|problem| problem.severity == Severity::Error) {
        return Ok(Imported::Mistakes { message: "Nothing was imported, because of these errors", problems });
    }
    let items = staged_items(&staged)?;
    check_named(replace, &items)?;

    let editing = editing();
    let record = Record::of(&data.imports(), project.recorded_as())?;
    let compared = items.into_iter().map(|item| Compared::new(item, &folders.library, &record, replace)).collect::<Result<Vec<_>>>()?;
    let kept = library_items(&compared, &record);
    if !kept.is_empty() {
        return Ok(Imported::LibraryDiffers {
            message: "Nothing was imported, because these packages in the library were changed, deleted, or never copied to this folder. Update your files from the differences, then import again with each package's revision in `replace`",
            items: kept,
        });
    }
    let as_compared: Vec<_> = compared.iter().filter(|item| item.decision != Decision::Same).map(|item| item.library.as_ref().map(Contents::revision)).collect();
    let moved = moves(&compared, &folders.library, &data.importing(), app)?;
    let changed = ids_of(&compared, |decision| decision != Decision::Same);
    let answer = Imported::Imported {
        added: names(&ids_of(&compared, |decision| decision == Decision::Add)),
        replaced: names(&ids_of(&compared, |decision| decision == Decision::Replace)),
        same: names(&ids_of(&compared, |decision| decision == Decision::Same)),
        warnings: problems,
    };
    let record = record.with(compared.into_iter().map(|item| (item.id.as_str().to_owned(), item.project)));
    let replaced: Vec<_> = moved.iter().map(|item| (item.id.clone(), item.old.clone())).zip(as_compared).collect();
    swap::swap(&data.importing(), moved, || {
        replaced.iter().try_for_each(|((id, old), compared)| check_unchanged(id, old, compared.as_deref()))?;
        record.save(&data.imports())
    })?;
    drop(editing);
    if !changed.is_empty() {
        app.library_changed(&changed);
    }
    Ok(answer)
}

/// Fails if what was moved to `old` isn't what the project was compared with, as any program can write to the library.
fn check_unchanged(id: &str, old: &Path, compared: Option<&str>) -> Result<()> {
    let moved = if old.exists() { Some(Contents::read(old)?.revision()) } else { None };
    ensure!(moved.as_deref() == compared, "{id} changed while the import ran. Import again to see the change");
    Ok(())
}

/// Copies the project aside under the same folder names, so what is checked is what goes in.
fn stage(folder: &Path, staging: &Path) -> Result<Project> {
    let found = Project::folder(folder)?;
    let copied = |package: &FoundPackage| -> Result<FoundPackage> {
        let to = staging.join(name_of(&package.path));
        copy_files(&package.path, &to).with_context(|| format!("copying {}", package.id))?;
        Ok(FoundPackage::at(&to))
    };
    Ok(Project { packages: found.packages.iter().map(copied).collect::<Result<_>>()?, old_layers: found.old_layers })
}

/// Its problems name the project's files, not the copies.
fn check_staged(staged: &Project, staging: &Path, folder: &Path, folders: &Folders) -> Result<Vec<Problem>> {
    let (copies, own) = (staging.display().to_string(), folder.display().to_string());
    let in_project = |mut problem: Problem| {
        problem.message = problem.message.replace(&copies, &own);
        problem
    };
    Ok(check_project(staged, folders)?.problems.into_iter().map(in_project).collect())
}

struct StagedItem {
    id: QualifiedId,
    path: PathBuf,
}

fn staged_items(staged: &Project) -> Result<Vec<StagedItem>> {
    staged.packages.iter().map(|package| Ok(StagedItem { id: package_id(&package.id)?, path: package.path.clone() })).collect()
}

fn check_named(replace: &BTreeMap<String, String>, items: &[StagedItem]) -> Result<()> {
    match replace.keys().find(|named| !items.iter().any(|item| item.id.as_str() == *named)) {
        Some(unknown) => bail!("`replace` names {unknown}, which isn't in the folder, so nothing was imported"),
        None => Ok(()),
    }
}

/// An item with what the project and the library have of it, and what to do about that.
struct Compared {
    id: QualifiedId,
    path: PathBuf,
    project: Contents,
    library: Option<Contents>,
    decision: Decision,
}

impl Compared {
    fn new(StagedItem { id, path }: StagedItem, library: &Path, record: &Record, replace: &BTreeMap<String, String>) -> Result<Self> {
        let project = Contents::read(&path)?;
        let place = library.join(id.as_str());
        let library = if place.exists() { Some(Contents::read(&place)?) } else { None };
        let decision = decide(&project, library.as_ref(), record.last(&id), replace.get(id.as_str()).map(String::as_str));
        Ok(Self { id, path, project, library, decision })
    }
}

/// What the AI is shown of the items that can't be replaced.
fn library_items(compared: &[Compared], record: &Record) -> Vec<LibraryItem> {
    let mut room = LINES_PER_ANSWER;
    let mut items = Vec::new();
    for item in compared {
        let Decision::Stop(why) = item.decision else { continue };
        let before = match why {
            WhyKept::UserChanged | WhyKept::UserDeleted => record.last(&item.id).unwrap_or(&item.project),
            WhyKept::NeverCopied => &item.project,
        };
        let files = item.library.as_ref().map_or_else(Vec::new, |library| differences(before, library, room));
        room -= files.iter().map(line_count).sum::<usize>();
        let revision = item.library.as_ref().map_or_else(|| DELETED.to_owned(), Contents::revision);
        items.push(LibraryItem { id: item.id.as_str().to_owned(), why, revision, files });
    }
    items
}

fn moves(compared: &[Compared], library: &Path, importing: &Path, app: &dyn RunningApp) -> Result<Vec<Move>> {
    let mut moves = Vec::new();
    for item in compared.iter().filter(|item| item.decision != Decision::Same) {
        app.check_idle(&item.id)?;
        let place = library.join(item.id.as_str());
        ensure!(!place.join(GIT).exists(), "{} in the user's library has its own Git repository, which an import would replace, so nothing was imported. Ask the user to move it out of the library first", item.id);
        let old = swap::old_folder(importing).join(name_of(&place));
        moves.push(Move { id: item.id.as_str().to_owned(), new: item.path.clone(), place, old });
    }
    Ok(moves)
}

fn ids_of(compared: &[Compared], wanted: impl Fn(Decision) -> bool) -> Vec<QualifiedId> {
    compared.iter().filter(|item| wanted(item.decision)).map(|item| item.id.clone()).collect()
}

fn names(ids: &[QualifiedId]) -> Vec<String> {
    ids.iter().map(|id| id.as_str().to_owned()).collect()
}
