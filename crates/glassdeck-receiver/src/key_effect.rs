//! Which key effect the effect renderer draws, until themes choose one.

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub enum KeyEffectChoice {
    BuiltIn,
    /// A package folder with `keyboard.luau`; `reach` beyond the key in key heights, `linger` in seconds
    Scripted { folder: PathBuf, reach: f32, linger: f32 },
}

impl KeyEffectChoice {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn renderer_args(&self) -> Vec<String> {
        match self {
            Self::BuiltIn => vec!["--built-in-effect".into()],
            Self::Scripted { folder, reach, linger } => vec![
                "--effect".into(),
                folder.display().to_string(),
                "--reach".into(),
                reach.to_string(),
                "--linger".into(),
                linger.to_string(),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_choice_tells_the_renderer_what_to_draw() {
        assert_eq!(KeyEffectChoice::BuiltIn.renderer_args(), ["--built-in-effect"]);
        let scripted = KeyEffectChoice::Scripted { folder: PathBuf::from("/usr/lib/glassdeck/effects/sparkle"), reach: 1.5, linger: 0.6 };
        assert_eq!(scripted.renderer_args(), ["--effect", "/usr/lib/glassdeck/effects/sparkle", "--reach", "1.5", "--linger", "0.6"]);
    }
}
