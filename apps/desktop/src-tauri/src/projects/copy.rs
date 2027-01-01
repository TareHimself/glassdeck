//! Copies library packages into a project folder.

use std::collections::BTreeSet;

use anyhow::{Result, ensure};
use glassdeck_mcp::Copied;
use glassdeck_package::QualifiedId;
use glassdeck_paths::DataFolder;

use super::record::Record;
use super::{ProjectFolder, RunningApp, alone, find_in_library, package_id};
use crate::library::editing;
use crate::revision::Contents;

pub fn copy(folder: &str, ids: &[String], library: &std::path::Path, app: &dyn RunningApp) -> Result<Copied> {
    let data = DataFolder::around(library);
    let project = ProjectFolder::parse_for_adding(folder, &data)?;
    let ids: BTreeSet<QualifiedId> = ids.iter().map(|id| package_id(id)).collect::<Result<_>>()?;
    let ids: Vec<QualifiedId> = ids.into_iter().collect();
    ensure!(!ids.is_empty(), "`ids` is empty, so there is nothing to copy");
    let _alone = alone();
    project.check_free(&ids)?;
    for id in &ids {
        app.check_idle(id)?;
    }
    let _editing = editing();
    let items = ids.into_iter().map(|id| {
        let folder = find_in_library(&id, library)?;
        Ok((id, folder))
    }).collect::<Result<Vec<_>>>()?;
    let had = items.iter().map(|(id, place)| Ok((id.as_str().to_owned(), Contents::read(place)?))).collect::<Result<Vec<_>>>()?;
    let files = project.add(&items)?;
    Record::of(&data.imports(), &project.0)?.with(had).save(&data.imports())?;
    Ok(Copied { files })
}
