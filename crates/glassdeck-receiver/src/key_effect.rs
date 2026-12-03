//! Which key effect the effect renderer draws, until themes choose one.

use std::path::PathBuf;

use glassdeck_layout::Variant;

#[derive(Clone, Debug, PartialEq)]
pub enum KeyEffectChoice {
    BuiltIn,
    /// A package folder with `keyboard.luau`; `linger` in seconds; `layout` places `script.keys`
    Scripted { folder: PathBuf, whole_board: bool, linger: f32, layout: Variant },
}

impl KeyEffectChoice {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn renderer_args(&self) -> Vec<String> {
        match self {
            Self::BuiltIn => vec!["--built-in-effect".into()],
            Self::Scripted { folder, whole_board, linger, layout } => {
                let layout = match layout {
                    Variant::Ansi => "ansi",
                    Variant::Iso => "iso",
                };
                let mut args = vec!["--effect".into(), folder.display().to_string(), "--linger".into(), linger.to_string(), "--layout".into(), layout.into()];
                if *whole_board {
                    args.push("--whole-board".into());
                }
                args
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_choice_tells_the_renderer_what_to_draw() {
        assert_eq!(KeyEffectChoice::BuiltIn.renderer_args(), ["--built-in-effect"]);
        let folder = PathBuf::from("/usr/lib/glassdeck/effects/sparkle");
        let scripted = KeyEffectChoice::Scripted { folder: folder.clone(), whole_board: false, linger: 0.6, layout: Variant::Iso };
        assert_eq!(scripted.renderer_args(), ["--effect", "/usr/lib/glassdeck/effects/sparkle", "--linger", "0.6", "--layout", "iso"]);
        let board = KeyEffectChoice::Scripted { folder, whole_board: true, linger: 0.6, layout: Variant::Ansi };
        assert_eq!(board.renderer_args().last().map(String::as_str), Some("--whole-board"));
    }
}
