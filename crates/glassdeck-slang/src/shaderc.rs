//! Runs `glassdeck-shaderc`, which turns a canvas function's SPIR-V into code for the keyboard's GPU. Its
//! Mesa code stops the whole process when it meets something it can't compile, so it isn't a library.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use murrine::program::Program;
use glassdeck_package::MurrineFunction;

use crate::murrine::Function;

/// The slowest canvas in the repo takes about 50 ms in all.
const TIME_LIMIT: Duration = Duration::from_secs(10);
const LOOK_EVERY: Duration = Duration::from_millis(2);
/// What Slang names every entry point in SPIR-V
const ENTRY: &str = "main";
const MESSAGES: &str = "messages.txt";
/// How much of the end of its messages an error shows
const SHOWN: usize = 600;

pub struct Shaderc {
    program: PathBuf,
}

/// How many draws a pass makes with a function's code. A pilot runs once per pass, so only a function
/// drawn once per pass, as a canvas's are, may have one; an effect draws once per press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawsPerPass {
    One,
    Several,
}

impl Shaderc {
    /// The one in `native`, the folder Slang is in.
    pub fn in_folder(native: &Path) -> Self {
        Self { program: native.join("glassdeck-shaderc").with_extension(std::env::consts::EXE_EXTENSION) }
    }

    /// Also checks that the driver can run the result.
    pub fn compile(&self, function: &Function, draws: DrawsPerPass) -> Result<MurrineFunction> {
        ensure!(self.program.is_file(), "{} isn't there; build the native modules", self.program.display());
        let scratch = Scratch::new()?;
        let file = |name: &str| scratch.0.join(name);
        for (name, spirv) in [("vertex.spv", &function.vertex), ("fragment.spv", &function.fragment)] {
            fs::write(file(name), spirv).with_context(|| format!("writing {name}"))?;
        }
        let mut command = Command::new(&self.program);
        command.current_dir(&scratch.0).args(["--vertex", &format!("vertex.spv:{ENTRY}"), "--fragment", &format!("fragment.spv:{ENTRY}"), "--out", "out", "--aligned-pointers"]);
        if draws == DrawsPerPass::One {
            command.arg("--pilot");
        }
        let status = run(command, &file(MESSAGES), TIME_LIMIT)?;
        if !status.success() {
            let messages = fs::read(file(MESSAGES)).with_context(|| format!("reading {MESSAGES}"))?;
            bail!("{status}: {}", end_of(&String::from_utf8_lossy(&messages)));
        }

        let read = |name: &str| fs::read(file(name)).with_context(|| format!("glassdeck-shaderc wrote no {name}"));
        let json = String::from_utf8(read("out.json")?).context("its JSON isn't UTF-8")?;
        let (vertex, fragment) = (read("out.vert.bin")?, read("out.frag.bin")?);
        let pilot = match fs::read(file("out.pilot.bin")) {
            Ok(code) => Some(code),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(e).context("reading its pilot"),
        };
        Program::parse_with_pilot(&json, &vertex, &fragment, pilot.as_deref()).context("the driver can't run it")?;
        Ok(MurrineFunction { json, vertex, fragment, pilot })
    }
}

/// Runs `command` with its output in the file `messages`. A pipe could fill up and block it.
fn run(mut command: Command, messages: &Path, limit: Duration) -> Result<ExitStatus> {
    let output = File::create(messages).with_context(|| format!("creating {}", messages.display()))?;
    command.stdin(Stdio::null()).stdout(output.try_clone()?).stderr(output);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().with_context(|| format!("starting {:?}", command.get_program()))?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().context("waiting for glassdeck-shaderc")? {
            return Ok(status);
        }
        if started.elapsed() >= limit {
            child.kill().context("stopping glassdeck-shaderc")?;
            child.wait().context("waiting for glassdeck-shaderc to stop")?;
            bail!("glassdeck-shaderc took more than {limit:?}, so it was stopped");
        }
        thread::sleep(LOOK_EVERY);
    }
}

fn end_of(messages: &str) -> &str {
    let messages = messages.trim();
    let start = messages.len().saturating_sub(SHOWN);
    messages[messages.ceil_char_boundary(start)..].trim_start()
}

/// A new folder for one run, deleted afterwards.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("glassdeck-shaderc-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).with_context(|| format!("creating {}", folder.display()))?;
        Ok(Self(folder))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.0) {
            eprintln!("error: deleting {}: {e}", self.0.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn function() -> Function {
        Function { name: "show".into(), vertex: b"not SPIR-V".to_vec(), fragment: b"not SPIR-V".to_vec() }
    }

    #[test]
    fn a_missing_compiler_says_where_it_should_be() {
        let error = Shaderc::in_folder(Path::new("no-such-folder")).compile(&function(), DrawsPerPass::One).unwrap_err().to_string();
        assert!(error.contains("no-such-folder") && error.contains("glassdeck-shaderc"), "{error}");
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn a_pilot_never_reads_a_texture() {
        let native = crate::test_native();
        let (slang, shaderc) = (crate::Slang::load(&native).unwrap(), Shaderc::in_folder(&native));
        let pilots = |s: &str| {
            let text = format!(
                "import glassdeck;
                [Target] [Feedback] [Scale(0.25)] [FormatRGBA16F] Sampler2D<float4> state;
                [Pass(0)] [Writes(\"state\")] float4 keep(Pixel p) {{ return float4(frame.time, p.uv, 1.0); }}
                [Canvas] float4 show(Pixel p) {{
                    float s = {s};
                    float k = sin(s * 3.0) + cos(s * 5.0) + sin(s * 7.0 + 1.0) + cos(s * 11.0 + 2.0);
                    return float4(k * p.uv, k, 1.0);
                }}"
            );
            let shader = crate::Source { name: "canvas", path: "canvas.slang", text: &text };
            let functions = crate::pack::compile_murrine(&slang, shader, false).unwrap();
            functions.iter().map(|function| shaderc.compile(function, DrawsPerPass::One).unwrap().pilot.is_some()).collect::<Vec<_>>()
        };
        assert_eq!(pilots("frame.time"), [false, true], "there's enough for a pilot");
        for read in ["state.SampleLevel(float2(0.5), 0).r", "state.Sample(float2(0.5)).r", "state.Load(int3(0)).r"] {
            assert_eq!(pilots(read), [false, false], "{read}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_program_that_takes_too_long_is_stopped() {
        let scratch = Scratch::new().unwrap();
        let mut command = Command::new("ping");
        command.args(["-n", "60", "127.0.0.1"]);
        let started = Instant::now();
        let error = run(command, &scratch.0.join(MESSAGES), Duration::from_millis(200)).unwrap_err().to_string();
        assert!(error.contains("so it was stopped"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn only_the_end_of_long_messages_is_shown() {
        assert_eq!(end_of("  short \n"), "short");
        let long = format!("{}the reason\n", "é".repeat(SHOWN));
        assert!(end_of(&long).ends_with("the reason") && end_of(&long).len() <= SHOWN);
    }

    #[test]
    fn each_run_has_its_own_folder_thats_deleted() {
        let (first, second) = (Scratch::new().unwrap(), Scratch::new().unwrap());
        assert_ne!(first.0, second.0);
        let folder = first.0.clone();
        fs::write(folder.join("file"), "").unwrap();
        drop(first);
        assert!(!folder.exists() && second.0.exists());
    }
}
