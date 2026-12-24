//! Checks whether one of the display's layers could show the decoder's compressed frames turned 180
//! degrees. It only reads what the layers can do, decodes clips off-screen, and asks the display driver
//! to wrap their frames. It never shows anything or changes a setting.

#[cfg(any(target_os = "linux", test))]
mod afbc;
#[cfg(any(target_os = "linux", test))]
mod clips;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard uses it, but its tests run anywhere"))]
mod layer;
#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    linux::run()
}

#[cfg(not(target_os = "linux"))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("display-test only runs on the keyboard")
}
