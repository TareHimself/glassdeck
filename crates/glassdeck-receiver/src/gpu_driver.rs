/// Which driver draws on the keyboard's GPU, chosen when the receiver starts. A failure of either is an
/// error like any other: nothing switches drivers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum GpuDriver {
    Arms,
    Murrine,
}
