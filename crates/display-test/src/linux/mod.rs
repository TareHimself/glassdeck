mod decode;
mod layers;

use anyhow::{Context, Result, ensure};

use crate::clips::Codec;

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

    let mut unfinished = Vec::new();
    for codec in [Codec::H264, Codec::H265] {
        println!("\n===== {codec:?}");
        if let Err(e) = decode::check(&card, &layers, codec) {
            println!("ERROR: {e:#}");
            unfinished.push(codec);
        }
    }
    ensure!(unfinished.is_empty(), "couldn't finish checking {unfinished:?}");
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
