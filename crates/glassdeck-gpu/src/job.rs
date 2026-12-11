//! What one glassdeck-gpu process draws, and the command line that says so. The receiver starts
//! glassdeck-gpu with [`Job::args`], and glassdeck-gpu reads the job back with [`Job::from_command_line`].

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand, ValueEnum};
use glassdeck_layout::Variant;

#[derive(Clone, Debug, PartialEq, Eq, Subcommand)]
pub enum Job {
    /// Draw a canvas background on the display
    Canvas {
        /// The canvas (.board); without one, the built-in gradient
        #[arg(long)]
        board: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = KeyboardLayout::Ansi)]
        layout: KeyboardLayout,
        #[command(flatten)]
        display: Display,
    },
    /// Show an image background (.board) on the display: drawn once, then left there
    Image {
        #[arg(long)]
        board: PathBuf,
        #[command(flatten)]
        display: Display,
    },
    /// Run a canvas's script only, and send each frame for the host to draw: the canvas runs on the host
    ScriptForHost {
        #[arg(long)]
        board: PathBuf,
        #[arg(long, value_enum, default_value_t = KeyboardLayout::Ansi)]
        layout: KeyboardLayout,
        /// The receiver's compositor socket, open at this number when it starts glassdeck-gpu
        #[arg(long)]
        compositor_fd: i32,
    },
    /// Draw the built-in key effect on its layer, from the key presses the receiver sends
    BuiltInEffect {
        #[command(flatten)]
        display: Display,
    },
    /// Draw a key effect (.board), a script or a shader, on its layer, from the key presses the receiver sends
    Effect {
        #[arg(long)]
        board: PathBuf,
        #[arg(long, value_enum, default_value_t = KeyboardLayout::Ansi)]
        layout: KeyboardLayout,
        /// The .ttf or .otf a script effect draws text with
        #[arg(long)]
        font: PathBuf,
        #[command(flatten)]
        display: Display,
    },
    /// Draw a canvas off-screen this many times, with no receiver, and print what the frames cost
    Bench {
        #[arg(long)]
        frames: u32,
        /// The canvas (.board); without one, the built-in gradient
        #[arg(long)]
        board: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = KeyboardLayout::Ansi)]
        layout: KeyboardLayout,
        #[arg(long, value_enum, default_value_t = Driver::Murrine)]
        driver: Driver,
    },
    /// Draw one frame off-screen at 10 s and write it here as raw RGBA, to compare canvases
    Snapshot {
        #[arg(long)]
        out: PathBuf,
        /// The canvas or, on the PC, image (.board); without one, the built-in gradient
        #[arg(long)]
        board: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = KeyboardLayout::Ansi)]
        layout: KeyboardLayout,
        /// On the keyboard; the PC draws with desktop GL
        #[arg(long, value_enum, default_value_t = Driver::Murrine)]
        driver: Driver,
    },
}

/// How a job on the display reaches it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Args)]
pub struct Display {
    /// The receiver's compositor socket, open at this number when it starts glassdeck-gpu
    #[arg(long)]
    pub compositor_fd: i32,
    /// How the panel is mounted; on Flux's keyboard it's turned, and the video plane can't turn
    #[arg(long, value_enum, default_value_t = PanelRotation::Upright)]
    pub panel_rotation: PanelRotation,
}

/// How the panel is mounted. Flux's keyboard has it upside down (its Weston config says
/// `transform=rotate-180`), so the display controller turns every plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum PanelRotation {
    #[value(name = "0")]
    Upright,
    #[value(name = "180")]
    Turned180,
}

/// The keyboard's physical layout, which places `script.keys` and the key labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum KeyboardLayout {
    Ansi,
    Iso,
}

impl From<KeyboardLayout> for Variant {
    fn from(layout: KeyboardLayout) -> Self {
        match layout {
            KeyboardLayout::Ansi => Self::Ansi,
            KeyboardLayout::Iso => Self::Iso,
        }
    }
}

impl From<Variant> for KeyboardLayout {
    fn from(variant: Variant) -> Self {
        match variant {
            Variant::Ansi => Self::Ansi,
            Variant::Iso => Self::Iso,
        }
    }
}

/// Which driver draws off-screen on the keyboard's GPU. The display only takes compressed
/// pictures, which only Murrine draws, so a job on the display always draws with Murrine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Driver {
    /// ARM's
    Gl,
    Murrine,
}

#[derive(Parser)]
#[command(name = "glassdeck-gpu", about = "The keyboard's GPU renderer: draws a canvas or image background, or key effects, for the receiver")]
struct CommandLine {
    #[command(subcommand)]
    job: Job,
}

impl Job {
    /// The job this process was started for; clap explains and exits when the arguments aren't one.
    pub fn from_command_line() -> Self {
        CommandLine::parse().job
    }

    /// What glassdeck-gpu is started with for this job.
    pub fn args(&self) -> Vec<OsString> {
        let mut args = Vec::new();
        match self {
            Self::Canvas { board, layout, display } => {
                args.push("canvas".into());
                args.extend(board.as_deref().map(|board| path("board", board)));
                args.push(value("layout", *layout));
                args.extend(display.args());
            }
            Self::Image { board, display } => {
                args.extend(["image".into(), path("board", board)]);
                args.extend(display.args());
            }
            Self::ScriptForHost { board, layout, compositor_fd } => {
                args.extend(["script-for-host".into(), path("board", board), value("layout", *layout)]);
                args.push(format!("--compositor-fd={compositor_fd}").into());
            }
            Self::BuiltInEffect { display } => {
                args.push("built-in-effect".into());
                args.extend(display.args());
            }
            Self::Effect { board, layout, font, display } => {
                args.extend(["effect".into(), path("board", board), value("layout", *layout), path("font", font)]);
                args.extend(display.args());
            }
            Self::Bench { frames, board, layout, driver } => {
                args.extend(["bench".into(), format!("--frames={frames}").into()]);
                args.extend(board.as_deref().map(|board| path("board", board)));
                args.extend([value("layout", *layout), value("driver", *driver)]);
            }
            Self::Snapshot { out, board, layout, driver } => {
                args.extend(["snapshot".into(), path("out", out)]);
                args.extend(board.as_deref().map(|board| path("board", board)));
                args.extend([value("layout", *layout), value("driver", *driver)]);
            }
        }
        args
    }
}

impl Display {
    fn args(&self) -> [OsString; 2] {
        [format!("--compositor-fd={}", self.compositor_fd).into(), value("panel-rotation", self.panel_rotation)]
    }
}

fn path(flag: &str, path: &Path) -> OsString {
    let mut arg = OsString::from(format!("--{flag}="));
    arg.push(path);
    arg
}

fn value(flag: &str, value: impl ValueEnum) -> OsString {
    let value = value.to_possible_value().expect("no value is skipped");
    format!("--{flag}={}", value.get_name()).into()
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    const DISPLAY: Display = Display { compositor_fd: 3, panel_rotation: PanelRotation::Turned180 };

    #[test]
    fn the_command_line_is_well_formed() {
        CommandLine::command().debug_assert();
    }

    #[test]
    fn every_job_reads_back_from_its_arguments() {
        let jobs = [
            Job::Canvas { board: None, layout: KeyboardLayout::Ansi, display: DISPLAY },
            Job::Canvas { board: Some("/packages/background.a.b.c.board".into()), layout: KeyboardLayout::Iso, display: DISPLAY },
            Job::Image { board: "picture.board".into(), display: Display { compositor_fd: 4, panel_rotation: PanelRotation::Upright } },
            Job::ScriptForHost { board: "/packages/background.a.b.c.board".into(), layout: KeyboardLayout::Iso, compositor_fd: 5 },
            Job::BuiltInEffect { display: DISPLAY },
            Job::Effect { board: "sparkle.board".into(), layout: KeyboardLayout::Iso, font: "/usr/lib/glassdeck/font.otf".into(), display: DISPLAY },
            Job::Bench { frames: 600, board: None, layout: KeyboardLayout::Ansi, driver: Driver::Gl },
            Job::Snapshot { out: "out.rgba".into(), board: Some("bg.board".into()), layout: KeyboardLayout::Iso, driver: Driver::Murrine },
        ];
        for job in jobs {
            let line = CommandLine::try_parse_from(std::iter::once(OsString::from("glassdeck-gpu")).chain(job.args()));
            assert_eq!(line.map(|line| line.job).map_err(|e| e.to_string()), Ok(job.clone()), "{:?}", job.args());
        }
    }

    #[test]
    fn a_canvas_on_the_display_is_started_with_these() {
        let job = Job::Canvas { board: Some("/packages/background.a.b.c.board".into()), layout: KeyboardLayout::Iso, display: DISPLAY };
        assert_eq!(job.args(), ["canvas", "--board=/packages/background.a.b.c.board", "--layout=iso", "--compositor-fd=3", "--panel-rotation=180"]);
    }
}
