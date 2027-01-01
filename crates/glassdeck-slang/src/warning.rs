//! What a program should log about compiling or checking code. The caller gives the list, so it has the
//! warnings even when a later step fails.

use std::fmt;

use glassdeck_package::ApiVersion;

#[derive(Debug)]
pub enum Warning {
    /// So it was compiled again
    SavedCodeUnusable(anyhow::Error),
    CodeNotSaved(anyhow::Error),
    /// The keyboard can't draw this canvas
    HostOnly(anyhow::Error),
    /// Scripts that don't type-check, but are made for an older API than this one
    OlderApi { made_for: ApiVersion, problems: String },
    /// A temporary folder that is left over
    FolderNotDeleted(anyhow::Error),
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::SavedCodeUnusable(e) => write!(f, "compiling again, as the saved code can't be used: {e:#}"),
            Self::CodeNotSaved(e) => write!(f, "couldn't save the compiled code: {e:#}"),
            Self::HostOnly(e) => write!(f, "only the PC can draw this canvas: {e:#}"),
            Self::OlderApi { made_for, problems } => write!(f, "{problems}\nIt's made for API {made_for}, so it's used anyway"),
            Self::FolderNotDeleted(e) => write!(f, "{e:#}"),
        }
    }
}
