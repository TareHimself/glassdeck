//! Copies library packages and layers into a project folder.

use std::collections::BTreeSet;

use anyhow::{Result, ensure};
use glassdeck_mcp::Copied;
use glassdeck_paths::DataFolder;

use super::record::Record;
use super::{ItemId, ProjectFolder, RunningApp, alone};
use crate::library::editing;
use crate::revision::Contents;

pub fn copy(folder: &str, ids: &[String], library: &std::path::Path, app: &dyn RunningApp) -> Result<Copied> {
    let data = DataFolder::around(library);
    let project = ProjectFolder::parse_for_adding(folder, &data)?;
    let ids: BTreeSet<ItemId> = ids.iter().map(|id| ItemId::parse(id)).collect::<Result<_>>()?;
    let ids: Vec<ItemId> = ids.into_iter().collect();
    ensure!(!ids.is_empty(), "`ids` names nothing to copy");
    let _alone = alone();
    project.check_free(&ids)?;
    for id in &ids {
        app.check_idle(id)?;
    }
    let _editing = editing();
    let items = ids.into_iter().map(|id| Ok((id.clone(), id.find_in_library(library)?))).collect::<Result<Vec<_>>>()?;
    let had = items.iter().map(|(id, place)| Ok((id.as_str().to_owned(), Contents::read(place)?))).collect::<Result<Vec<_>>>()?;
    let files = project.add(&items)?;
    Record::of(&data.imports(), &project.0)?.with(had).save(&data.imports())?;
    Ok(Copied { files })
}
