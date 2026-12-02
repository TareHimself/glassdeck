//! Reads what each layer (a DRM plane) can do. It changes nothing, and never controls the display.

use std::ffi::c_char;
use std::fs::File;
use std::io::ErrorKind;
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::fs::MetadataExt;

use anyhow::{Context, Result, bail};
use drm_ffi::{auth, mode, set_capability};
use rustix::io::Errno;

use crate::layer::{Layer, Zpos, format_name, modifier_name, read_in_formats};

const CARD: &str = "/dev/dri/card0";
/// Where some versions of MPP get memory. They try this before the display.
const RENDER: &str = "/dev/dri/renderD128";
const UNIVERSAL_PLANES: u64 = 2;
const ATOMIC: u64 = 3;
const WRITEBACK_OUTPUTS: u64 = 5;
const PLANE: u32 = 0xeeee_eeee;
/// An output's type, from uapi/drm/drm_mode.h
const WRITEBACK: u32 = 18;

const RANGE: u32 = 1 << 1;
const IMMUTABLE: u32 = 1 << 2;
const ENUM: u32 = 1 << 3;
const BLOB: u32 = 1 << 4;
const BITMASK: u32 = 1 << 5;

pub fn open() -> Result<File> {
    let card = File::options().read(true).write(true).open(CARD).with_context(|| format!("opening {CARD}"))?;
    // Whoever opens it while nothing controls the display gets control, which would stop the receiver
    // from starting.
    match auth::release_master(card.as_fd()) {
        Ok(()) => bail!("the receiver doesn't have the display, so this stopped. Opening the display took control of it for a moment, and it's been given back"),
        Err(e) if matches!(Errno::from_io_error(&e), Some(Errno::ACCESS | Errno::INVAL)) => {}
        Err(e) => return Err(e).context("making sure this doesn't control the display"),
    }
    for capability in [UNIVERSAL_PLANES, ATOMIC] {
        set_capability(card.as_fd(), capability, true).with_context(|| format!("asking for client capability {capability}"))?;
    }
    Ok(card)
}

pub fn check_mpp_can_avoid_it() -> Result<()> {
    let opened = File::options().read(true).write(true).open(RENDER);
    opened.map(drop).with_context(|| format!("opening {RENDER}, so MPP might open {CARD} instead"))
}

/// MPP may open the display itself to get memory. If the receiver were restarting, that would take the
/// display from it until this closes it, so this ends the whole program.
pub fn stop_if_mpp_opened_it(card: &File) {
    match opened_again(card) {
        Ok(false) => {}
        Ok(true) => {
            println!("STOPPED: MPP opened {CARD}. Nothing was shown");
            exit_now(3);
        }
        Err(e) => {
            println!("STOPPED: can't check whether MPP opened {CARD}: {e}");
            exit_now(3);
        }
    }
}

fn opened_again(card: &File) -> std::io::Result<bool> {
    let (ours, device) = (card.as_raw_fd().to_string(), card.metadata()?.rdev());
    for entry in std::fs::read_dir("/proc/self/fd")? {
        let entry = entry?;
        match std::fs::metadata(entry.path()) {
            Ok(file) if file.rdev() == device && entry.file_name().to_str() != Some(&ours) => return Ok(true),
            Ok(_) => {}
            // Another thread has closed it since it was listed.
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(false)
}

/// Doesn't run exit handlers: MPP's could hang while its threads are running, which would keep the
/// display open.
fn exit_now(status: i32) -> ! {
    unsafe extern "C" {
        fn _exit(status: i32) -> !;
    }
    // SAFETY: `_exit` has no preconditions, and runs nothing else in this process.
    unsafe { _exit(status) }
}

pub fn read(card: &File) -> Result<Vec<Layer>> {
    let mut ids = Vec::new();
    mode::get_plane_resources(card.as_fd(), Some(&mut ids)).context("listing the layers")?;
    let display = display_in_use(card, &ids)?;
    ids.into_iter().map(|id| read_layer(card, id, display).with_context(|| format!("reading layer {id}"))).collect()
}

/// The one display that layers are on, as its bit in `possible_crtcs`.
fn display_in_use(card: &File, layers: &[u32]) -> Result<u32> {
    let mut displays = Vec::new();
    mode::get_resources(card.as_fd(), None, Some(&mut displays), None, None).context("listing the displays")?;
    let mut used = Vec::new();
    for &layer in layers {
        used.push(mode::get_plane(card.as_fd(), layer, None).context("finding a layer's display")?.crtc_id);
    }
    used.retain(|&display| display != 0);
    used.sort_unstable();
    used.dedup();
    let [display] = used[..] else { bail!("the layers in use are on displays {used:?}, not one") };
    let at = displays.iter().position(|&listed| listed == display).context("the display in use isn't listed")?;
    println!("\ndisplays: {displays:?}, with {display} in use");
    Ok(1 << at)
}

fn read_layer(card: &File, id: u32, display: u32) -> Result<Layer> {
    let mut formats = Vec::new();
    let plane = mode::get_plane(card.as_fd(), id, Some(&mut formats))?;
    println!("\n===== layer {id}: could be on displays {:#x}, on {} now", plane.possible_crtcs, plane.crtc_id);
    println!("formats: {}", formats.iter().map(|&format| format_name(format)).collect::<Vec<_>>().join(" "));

    let (mut properties, mut values) = (Vec::new(), Vec::new());
    mode::get_properties(card.as_fd(), id, PLANE, Some(&mut properties), Some(&mut values)).context("listing its settings")?;
    let mut layer = Layer { id, on_this_display: plane.possible_crtcs & display != 0, ..Layer::default() };
    for (property, now) in properties.into_iter().zip(values) {
        let (mut limits, mut choices) = (Vec::new(), Vec::new());
        let property = mode::get_property(card.as_fd(), property, Some(&mut limits), Some(&mut choices)).context("reading a setting")?;
        let name = text(&property.name);
        let fixed = property.flags & IMMUTABLE != 0;
        let choices: Vec<(u64, String)> = choices.iter().map(|choice| (choice.value, text(&choice.name))).collect();
        let limits = if property.flags & (ENUM | BITMASK) == 0 { limits } else { Vec::new() };
        println!("{name}: {now}{}{}", describe(property.flags, &limits, &choices), if fixed { ", fixed" } else { "" });
        match (name.as_str(), &limits[..]) {
            ("rotation", _) if property.flags & BITMASK != 0 => layer.rotations = choices.into_iter().map(|(_, name)| name).collect(),
            ("zpos", &[min, max]) if property.flags & RANGE != 0 => layer.zpos = Some(Zpos { now, min, max, fixed }),
            ("IN_FORMATS", _) if property.flags & BLOB != 0 && now != 0 => {
                let mut blob = Vec::new();
                let blob_id = u32::try_from(now).context("its list of formats has a bad ID")?;
                mode::get_property_blob(card.as_fd(), blob_id, Some(&mut blob)).context("reading its formats")?;
                layer.formats = read_in_formats(&blob)?;
            }
            _ => {}
        }
    }
    summarise(&layer);
    Ok(layer)
}

/// Whether the display can write what it shows into memory, which would let a screenshot have every
/// layer. Only reads: no output is probed, and nothing is written.
pub fn has_writeback(card: &File) -> Result<bool> {
    println!("\n===== outputs");
    if let Err(e) = set_capability(card.as_fd(), WRITEBACK_OUTPUTS, true) {
        println!("the kernel won't list writeback outputs: {e}");
        return Ok(false);
    }
    let mut outputs = Vec::new();
    mode::get_resources(card.as_fd(), None, None, Some(&mut outputs), None).context("listing the outputs")?;
    let mut writeback = false;
    for id in outputs {
        let (mut properties, mut values, mut encoders) = (Vec::new(), Vec::new(), Vec::new());
        let output = mode::get_connector(card.as_fd(), id, Some(&mut properties), Some(&mut values), None, Some(&mut encoders), false)
            .with_context(|| format!("reading output {id}"))?;
        let is_writeback = output.connector_type == WRITEBACK;
        writeback |= is_writeback;
        println!(
            "output {id}: type {}{}, connection {}, encoders {encoders:?}",
            output.connector_type,
            if is_writeback { " (writeback)" } else { "" },
            output.connection
        );
        for &encoder in &encoders {
            let encoder = mode::get_encoder(card.as_fd(), encoder).context("reading an encoder")?;
            println!("  encoder {}: could be on displays {:#x}, on {} now", encoder.encoder_id, encoder.possible_crtcs, encoder.crtc_id);
        }
        for (property, now) in properties.into_iter().zip(values) {
            let (mut limits, mut choices) = (Vec::new(), Vec::new());
            let property = mode::get_property(card.as_fd(), property, Some(&mut limits), Some(&mut choices)).context("reading a setting")?;
            let name = text(&property.name);
            let choices: Vec<(u64, String)> = choices.iter().map(|choice| (choice.value, text(&choice.name))).collect();
            let limits = if property.flags & (ENUM | BITMASK) == 0 { limits } else { Vec::new() };
            println!("  {name}: {now}{}", describe(property.flags, &limits, &choices));
            if name == "WRITEBACK_PIXEL_FORMATS" && property.flags & BLOB != 0 && now != 0 {
                let mut blob = Vec::new();
                let blob_id = u32::try_from(now).context("its list of formats has a bad ID")?;
                mode::get_property_blob(card.as_fd(), blob_id, Some(&mut blob)).context("reading its formats")?;
                let formats: Vec<String> = blob.chunks_exact(4).map(|bytes| format_name(u32::from_le_bytes(bytes.try_into().expect("4 bytes")))).collect();
                println!("    formats it writes: {}", formats.join(" "));
            }
        }
    }
    println!("WRITEBACK: {}", if writeback { "YES" } else { "NO" });
    Ok(writeback)
}

fn describe(flags: u32, limits: &[u64], choices: &[(u64, String)]) -> String {
    if !choices.is_empty() {
        let kind = if flags & BITMASK != 0 { "any of, by bit" } else { "one of" };
        let choices: Vec<String> = choices.iter().map(|(value, name)| format!("{value}={name}")).collect();
        format!(" ({kind}: {})", choices.join(" "))
    } else if flags & RANGE != 0 && limits.len() == 2 {
        format!(" ({} to {})", limits[0], limits[1])
    } else if flags & BLOB != 0 {
        " (data)".into()
    } else {
        String::new()
    }
}

fn summarise(layer: &Layer) {
    let compressed: Vec<String> = layer.compressed_video().map(modifier_name).collect();
    println!("SUMMARY, layer {}:", layer.id);
    println!("  can be used with this display: {}", yes(layer.on_this_display));
    println!("  turns 180 degrees, by what it says: {}", yes(layer.can_turn()));
    println!("  compressed 8-bit 4:2:0 layouts: {}", if compressed.is_empty() { "none".into() } else { compressed.join(" | ") });
    println!("  can show turned, compressed video, by what it says: {}", yes(layer.could_show_turned_video()));
    for format in [*b"XR24", *b"AR24"] {
        let fourcc = u32::from_le_bytes(format);
        let layouts: Vec<String> = layer.formats.iter().filter(|(taken, _)| *taken == fourcc).map(|(_, modifier)| modifier_name(*modifier)).collect();
        println!("  {} layouts: {}", format_name(fourcc), if layouts.is_empty() { "none".into() } else { layouts.join(" | ") });
    }
    match &layer.zpos {
        Some(Zpos { now, min, max, fixed }) => println!("  zpos: {now}, from {min} to {max}, {}", if *fixed { "fixed" } else { "can be changed" }),
        None => println!("  zpos: it doesn't say"),
    }
}

pub fn yes(answer: bool) -> &'static str {
    if answer { "YES" } else { "no" }
}

fn text(name: &[c_char]) -> String {
    let bytes: Vec<u8> = name.iter().map(|&byte| byte as u8).take_while(|&byte| byte != 0).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}
