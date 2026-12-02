mod decode;
mod layers;

use anyhow::{Context, Result, ensure};

use crate::clips::Codec;
use crate::layer::Verdict;

/// What the postinst gives us in /proc/self/status: user nobody, only group video, no capabilities and
/// no way to regain any.
const UNPRIVILEGED: [(&str, &str); 5] = [
    ("Uid", "65534 65534 65534 65534"),
    ("Gid", "28 28 28 28"),
    ("Groups", ""),
    ("CapEff", "0000000000000000"),
    ("NoNewPrivs", "1"),
];

pub fn run() -> Result<()> {
    check_unprivileged().context("not running unprivileged, so nothing was opened")?;
    let card = layers::open()?;
    let layers = layers::read(&card)?;
    layers::has_writeback(&card)?;

    layers::check_mpp_can_avoid_it()?;

    let mut unknown = Vec::new();
    for codec in [Codec::H264, Codec::H265] {
        println!("\n===== {codec:?}");
        match decode::check(&card, &layers, codec) {
            Ok(Verdict::Possible(layers)) => println!("RESULT, {codec:?}: POSSIBLE on layers {layers:?}, but only showing a frame would prove it"),
            Ok(Verdict::NoLayer) => println!("RESULT, {codec:?}: NO. No layer on this display both turns and takes compressed 8-bit 4:2:0 video"),
            Ok(Verdict::Refused) => {
                println!("RESULT, {codec:?}: NOT KNOWN. The display driver refused each layout we tried, but might take another");
                unknown.push(codec);
            }
            Ok(Verdict::NotTheseLayouts(layers)) => {
                println!("RESULT, {codec:?}: NOT KNOWN. Layers {layers:?} turn, but don't list a layout the driver took");
                unknown.push(codec);
            }
            Err(e) => {
                println!("RESULT, {codec:?}: NOT KNOWN. {e:#}");
                unknown.push(codec);
            }
        }
    }
    ensure!(unknown.is_empty(), "there's no answer for {unknown:?}");
    Ok(())
}

fn check_unprivileged() -> Result<()> {
    let status = std::fs::read_to_string("/proc/self/status").context("reading our status")?;
    for (field, expected) in UNPRIVILEGED {
        let value = status
            .lines()
            .find_map(|line| line.strip_prefix(field)?.strip_prefix(':'))
            .with_context(|| format!("our status has no {field}"))?;
        let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
        println!("{field}: {value}");
        ensure!(value == expected, "{field} must be '{expected}'");
    }
    Ok(())
}
