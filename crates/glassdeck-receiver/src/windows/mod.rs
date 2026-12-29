mod compositor;
mod decode;
mod doorbell;
mod canvas;
mod yuv;

pub use compositor::Compositor;
pub use doorbell::Doorbell;
pub use decode::{Decoder, Picture, init_decoder_thread};
pub use canvas::{BuiltInCanvas, CanvasBackground, HostCanvasScript, ImageBackground, KeySink};

/// The window has no shared buffers to register; it exists so both platforms build the same director.
#[derive(Clone)]
pub struct Registrar;

pub const DEFAULT_LISTEN: &str = "127.0.0.1:7878";
pub const DEFAULT_PACKAGES: &str = r"C:\ProgramData\Glassdeck\packages";
pub const DEFAULT_STATE: &str = r"C:\ProgramData\Glassdeck\state";

/// The built-in font; the preview starts no key effects, so it needs no file.
pub fn default_font() -> anyhow::Result<(&'static fontdue::Font, Option<std::path::PathBuf>)> {
    Ok((crate::built_in_font(), None))
}

/// Windows stops the other threads before any library cleans up.
pub fn exit_now(status: i32) -> ! {
    std::process::exit(status)
}

/// Only the keyboard's comes from a package.
pub fn report_running_build() {}

/// Only the keyboard has a launcher to tell.
pub fn report_pc_connected() {}

/// The USB link needs FunctionFS, so it only runs on the keyboard.
pub fn start_usb_link(_function: &std::path::Path) -> anyhow::Result<std::sync::Arc<crate::sessions::UsbSessions>> {
    anyhow::bail!("--usb-function only works on the keyboard")
}

/// The desktop window runs on the host itself, whose clock this is.
pub fn set_clock(_unix_ms: u64) -> anyhow::Result<()> {
    anyhow::bail!("the desktop window leaves the host's clock alone")
}

pub fn decoded(picture: Picture) -> Picture {
    picture
}

pub fn follow_scanner(
    _path: std::path::PathBuf,
    _out: std::sync::Arc<crate::scanner_out::ScannerOut>,
    _report: impl FnMut(&glassdeck_scanner_proto::key_states::ScannerKeyState) + Send + 'static,
) -> anyhow::Result<()> {
    anyhow::bail!("the key scanner's serial link is only on the keyboard")
}

/// The preview has no key scanner, so no key effects.
pub enum KeyEffects {}

impl KeyEffects {
    pub fn start(
        _registrar: Registrar,
        _feed: std::sync::Arc<crate::effect_feed::EffectFeed>,
        _effect: &crate::key_effect::KeyEffectChoice,
        _font: Option<&std::path::Path>,
        _log: crate::script_log::PackageLog,
        _stopped: impl FnOnce(anyhow::Error) + Send + 'static,
    ) -> anyhow::Result<Self> {
        anyhow::bail!("key effects are only on the keyboard")
    }

    pub fn stop(self) {
        match self {}
    }

    pub fn has_ended(&self) -> bool {
        match *self {}
    }

    pub fn key(&self, _change: glassdeck_proto::compositor::KeyChange) -> anyhow::Result<()> {
        match *self {}
    }

    pub fn deliver(&self, _payload: &[u8]) -> anyhow::Result<()> {
        match *self {}
    }

    pub fn deliver_message(&self, _message: u16, _payload: &[u8]) -> anyhow::Result<()> {
        match *self {}
    }
}
