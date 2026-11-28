//! Formatting scripts on save: Luau through StyLua, in the app, in the repo's own style.

use serde::Serialize;
use specta::Type;
use stylua_lib::{Config, IndentType, LuaVersion, OutputVerification, format_code};

#[derive(Debug, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FormatError {
    /// The script doesn't parse, so it can't be formatted
    Unparsed { reason: String },
}

pub fn format_luau(text: &str) -> Result<String, FormatError> {
    let config = Config { syntax: LuaVersion::Luau, indent_type: IndentType::Spaces, indent_width: 4, ..Config::default() };
    format_code(text, config, None, OutputVerification::None).map_err(|e| FormatError::Unparsed { reason: e.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luau_comes_out_in_the_repo_style() {
        let messy = "local  x:number=1\nif x>0 then\nprint('big')\nend\n";
        assert_eq!(format_luau(messy).unwrap(), "local x: number = 1\nif x > 0 then\n    print(\"big\")\nend\n");
    }

    #[test]
    fn a_script_that_does_not_parse_is_refused() {
        assert!(matches!(format_luau("local = = 3"), Err(FormatError::Unparsed { .. })));
    }
}
