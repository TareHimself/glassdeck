//! Runs the on-screen test. The compositor waits for it, so nothing else changes the display meanwhile.

use std::fmt::Display as Shown;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use drm::buffer::{DrmFourcc, DrmModifier, Handle as BufferHandle, PlanarBuffer};
use drm::control::atomic::AtomicModeReq;
use drm::control::property::Value;
use drm::control::{AtomicCommitFlags, Device as ControlDevice, FbCmd2Flags, crtc, framebuffer, plane, property};
use glassdeck_proto::Codec;

use super::super::mpp::{Compressed, Decoder};
use super::{Card, PLANE_TYPE_PRIMARY, color_names, enum_value, property_handle, property_value};
use crate::on_screen_test::{
    CLIP_FRAMES, CLIPS, CODECS, FrameLayout, LABELS_ABOVE_TEST_ZPOS, LAYOUTS, SHOW_FOR, TEST_ZPOS, access_units, clip,
    kernel_lines, rotation,
};

const DRAIN_WAIT_MS: i64 = 50;
const DRAIN_LIMIT: Duration = Duration::from_secs(2);
const RESTORE_RETRY: Duration = Duration::from_millis(100);
const KERNEL_LINES: usize = 30;

/// What the compositor is using
pub struct Display {
    pub crtc: crtc::Handle,
    pub screen: (u32, u32),
    pub video: plane::Handle,
    pub labels: plane::Handle,
    pub turned: bool,
    /// Why the test can't run now, if it can't
    pub not_now: Option<String>,
}

/// What happened, for the report
pub fn run(card: &Card, display: &Display) -> String {
    let mut report = Report(String::new());
    report.line(format!("===== display-test on screen, {}", output("date", &[])));
    if let Some(why) = &display.not_now {
        report.line(format!("not run: {why}"));
    } else if let Err(e) = test(card, display, &mut report) {
        report.line(format!("STOPPED: {e:#}"));
    }
    report.line("===== kernel, only the display and decoder, without serials");
    for line in kernel_lines(&output("dmesg", &[]), KERNEL_LINES) {
        report.line(line);
    }
    report.line(format!("===== end of report, {}", output("date", &[])));
    report.0
}

struct Report(String);

impl Report {
    fn line(&mut self, text: impl Shown) {
        self.0 += &format!("{text}\n");
    }
}

fn test(card: &Card, display: &Display, report: &mut Report) -> Result<()> {
    let plane = TestPlane::find(card, display)?;
    report.line(format!("layer {:?}", plane.handle));
    let before = Before::read(card, &plane, display.labels)?;
    let mut ready = Vec::new();
    for codec in CODECS {
        match prepare(card, display, &plane, codec, report) {
            Ok(Some(clip)) => ready.push(clip),
            Ok(None) => report.line(format!("RESULT, {codec:?}: REFUSED. The driver took neither layout")),
            Err(e) => report.line(format!("RESULT, {codec:?}: NOT KNOWN. {e:#}")),
        }
    }
    for clip in &ready {
        report.line(show(card, display, &plane, clip));
    }
    let restored = before.restore(card);
    for clip in ready {
        clip.free(card, report);
    }
    restored.context("putting the layers back. If the test picture is still there, replug the keyboard")
}

/// A layer that the compositor isn't using, which takes compressed 8-bit 4:2:0 video
struct TestPlane {
    handle: plane::Handle,
    fb: property::Handle,
    crtc: property::Handle,
    src: [property::Handle; 4],
    dst: [property::Handle; 4],
    rotation: property::Handle,
    zpos: property::Handle,
    encoding: property::Handle,
    range: property::Handle,
    labels_zpos: property::Handle,
}

impl TestPlane {
    /// The only one, as display-test found
    fn find(card: &Card, display: &Display) -> Result<Self> {
        let resources = card.resource_handles()?;
        let mut found = Vec::new();
        for handle in card.plane_handles()? {
            if handle == display.video || handle == display.labels {
                continue;
            }
            let info = card.get_plane(handle)?;
            if resources.filter_crtcs(info.possible_crtcs()).contains(&display.crtc)
                && property_value(card, handle, "type")? != PLANE_TYPE_PRIMARY
                && info.formats().contains(&(DrmFourcc::Yuv420_8bit as u32))
            {
                found.push(handle);
            }
        }
        let &[handle] = found.as_slice() else {
            bail!("{} other layers on this display take compressed 8-bit 4:2:0 video ({found:?}), not one", found.len())
        };
        let named = |name: &str| property_handle(card, handle, name);
        Ok(Self {
            handle,
            fb: named("FB_ID")?,
            crtc: named("CRTC_ID")?,
            src: [named("SRC_X")?, named("SRC_Y")?, named("SRC_W")?, named("SRC_H")?],
            dst: [named("CRTC_X")?, named("CRTC_Y")?, named("CRTC_W")?, named("CRTC_H")?],
            rotation: named("rotation")?,
            zpos: named("zpos")?,
            encoding: named("COLOR_ENCODING")?,
            range: named("COLOR_RANGE")?,
            labels_zpos: property_handle(card, display.labels, "zpos")?,
        })
    }

    fn changed(&self) -> Vec<property::Handle> {
        let mut changed = vec![self.fb, self.crtc];
        changed.extend(self.src);
        changed.extend(self.dst);
        changed.extend([self.rotation, self.zpos, self.encoding, self.range]);
        changed
    }

    fn showing(&self, card: &Card, display: &Display, frame: &Compressed, fb: framebuffer::Handle) -> Result<AtomicModeReq> {
        let mut request = AtomicModeReq::new();
        let mut set = |property: property::Handle, value: Value| request.add_property(self.handle, property, value);
        set(self.fb, Value::Framebuffer(Some(fb)));
        set(self.crtc, Value::CRTC(Some(display.crtc)));
        for (&property, value) in self.src.iter().zip(frame.layout.source()) {
            set(property, Value::UnsignedRange(value));
        }
        let (width, height) = display.screen;
        let dst = [Value::SignedRange(0), Value::SignedRange(0), Value::UnsignedRange(width.into()), Value::UnsignedRange(height.into())];
        for (&property, value) in self.dst.iter().zip(dst) {
            set(property, value);
        }
        set(self.rotation, Value::Bitmask(rotation(display.turned)));
        set(self.zpos, Value::UnsignedRange(TEST_ZPOS));
        let (encoding, range) = color_names(frame.color);
        set(self.encoding, Value::Unknown(enum_value(card, self.encoding, encoding)?));
        set(self.range, Value::Unknown(enum_value(card, self.range, range)?));
        request.add_property(display.labels, self.labels_zpos, Value::UnsignedRange(LABELS_ABOVE_TEST_ZPOS));
        Ok(request)
    }
}

type Setting = (plane::Handle, property::Handle, u64);

/// What the test changes, as it was
struct Before {
    every: Vec<Setting>,
    /// What matters most, if putting everything back fails: the test layer off, and the labels where they were
    least: [Setting; 3],
}

impl Before {
    fn read(card: &Card, plane: &TestPlane, labels: plane::Handle) -> Result<Self> {
        let mut every = Vec::new();
        for property in plane.changed() {
            every.push((plane.handle, property, current(card, plane.handle, property)?));
        }
        let labels_zpos = (labels, plane.labels_zpos, current(card, labels, plane.labels_zpos)?);
        every.push(labels_zpos);
        let showing = |property| every.iter().any(|&(_, changed, value)| changed == property && value != 0);
        ensure!(!showing(plane.fb) && !showing(plane.crtc), "layer {:?} is already showing something", plane.handle);
        Ok(Self { every, least: [(plane.handle, plane.fb, 0), (plane.handle, plane.crtc, 0), labels_zpos] })
    }

    fn restore(&self, card: &Card) -> Result<()> {
        let put_back = |settings: &[Setting]| {
            let mut request = AtomicModeReq::new();
            for &(plane, property, value) in settings {
                request.add_property(plane, property, Value::Unknown(value));
            }
            card.atomic_commit(AtomicCommitFlags::empty(), request)
        };
        let Err(first) = put_back(&self.every) else { return Ok(()) };
        thread::sleep(RESTORE_RETRY);
        let Err(second) = put_back(&self.every) else { return Ok(()) };
        match put_back(&self.least) {
            Ok(()) => bail!("only the test layer and the labels' order went back, after {first}, then {second}"),
            Err(third) => bail!("nothing went back: {first}, then {second}, then {third}"),
        }
    }
}

fn current(card: &Card, plane: plane::Handle, property: property::Handle) -> Result<u64> {
    let properties = card.get_properties(plane)?;
    let (handles, values) = properties.as_props_and_values();
    handles
        .iter()
        .zip(values)
        .find_map(|(&handle, &value)| (handle == property).then_some(value))
        .with_context(|| format!("plane {plane:?} has no property {property:?}"))
}

/// A clip's last frame, which the driver took in a test commit
struct Ready {
    codec: Codec,
    layout: &'static str,
    fb: framebuffer::Handle,
    decoded: Decoded,
}

/// Never take it apart: fields drop in order, so MPP gets its frame back before its decoder closes.
struct Decoded {
    frame: Compressed,
    _decoder: Decoder,
}

impl Ready {
    fn free(self, card: &Card, report: &mut Report) {
        if let Err(e) = card.destroy_framebuffer(self.fb) {
            report.line(format!("error: freeing {:?}'s framebuffer: {e}", self.codec));
        }
    }
}

fn prepare(card: &Card, display: &Display, plane: &TestPlane, codec: Codec, report: &mut Report) -> Result<Option<Ready>> {
    let decoded = decode(codec, report)?;
    let frame = &decoded.frame;
    report.line(format!("  {:?}, {:?}", frame.layout, frame.color));
    for layout in LAYOUTS {
        let fb = match framebuffer(card, frame, layout.modifier) {
            Ok(fb) => fb,
            Err(e) => {
                report.line(format!("  {}: no framebuffer: {e:#}", layout.name));
                continue;
            }
        };
        let request = match plane.showing(card, display, frame, fb) {
            Ok(request) => request,
            Err(e) => {
                card.destroy_framebuffer(fb).context("freeing a framebuffer")?;
                return Err(e);
            }
        };
        match card.atomic_commit(AtomicCommitFlags::TEST_ONLY, request) {
            Ok(()) => {
                report.line(format!("  {}: taken in a test commit", layout.name));
                return Ok(Some(Ready { codec, layout: layout.name, fb, decoded }));
            }
            Err(e) => {
                report.line(format!("  {}: refused in a test commit: {e}", layout.name));
                card.destroy_framebuffer(fb).context("freeing a refused framebuffer")?;
            }
        }
    }
    Ok(None)
}

/// The clip's last frame
fn decode(codec: Codec, report: &mut Report) -> Result<Decoded> {
    let path = Path::new(CLIPS).join(clip(codec));
    let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let units = access_units(codec, &bytes);
    ensure!(units.len() == CLIP_FRAMES, "{} has {} frames, not {CLIP_FRAMES}", path.display(), units.len());
    let started = Instant::now();
    let mut decoder = Decoder::compressed(codec)?;
    let (mut decoded, mut last) = (0, None);
    for (number, unit) in units.iter().enumerate() {
        for frame in decoder.decode_compressed(unit, number as u64)? {
            decoded += 1;
            last = Some(frame);
        }
    }
    while decoded < CLIP_FRAMES && started.elapsed() < DRAIN_LIMIT {
        if let Some(frame) = decoder.next_compressed(DRAIN_WAIT_MS)? {
            decoded += 1;
            last = Some(frame);
        }
    }
    let damaged = decoder.dropped();
    report.line(format!("{codec:?}: {decoded} of {CLIP_FRAMES} frames, {damaged} damaged, in {} ms", started.elapsed().as_millis()));
    ensure!(decoded == CLIP_FRAMES && damaged == 0, "the clip didn't decode properly");
    Ok(Decoded { frame: last.context("the decoder made no frames")?, _decoder: decoder })
}

fn framebuffer(card: &Card, frame: &Compressed, modifier: u64) -> Result<framebuffer::Handle> {
    let handle = card.prime_fd_to_buffer(frame.dma_buf()).context("importing the frame")?;
    let fb = card.add_planar_framebuffer(&Afbc { layout: frame.layout, handle, modifier }, FbCmd2Flags::MODIFIERS);
    let closed = card.close_buffer(handle);
    let fb = fb.context("wrapping the frame in a framebuffer")?;
    if let Err(e) = closed {
        card.destroy_framebuffer(fb).context("freeing a framebuffer")?;
        return Err(e).context("closing the imported frame");
    }
    Ok(fb)
}

fn show(card: &Card, display: &Display, plane: &TestPlane, clip: &Ready) -> String {
    let shown = plane
        .showing(card, display, &clip.decoded.frame, clip.fb)
        .and_then(|request| Ok(card.atomic_commit(AtomicCommitFlags::empty(), request)?));
    match shown {
        Ok(()) => {
            thread::sleep(SHOW_FOR);
            format!(
                "RESULT, {:?}: SHOWN for {} s with {}. Only what the keyboard showed says whether it worked",
                clip.codec,
                SHOW_FOR.as_secs(),
                clip.layout
            )
        }
        Err(e) => format!("RESULT, {:?}: NOT KNOWN. It was taken in a test commit, but not for real: {e:#}", clip.codec),
    }
}

struct Afbc {
    layout: FrameLayout,
    handle: BufferHandle,
    modifier: u64,
}

impl PlanarBuffer for Afbc {
    fn size(&self) -> (u32, u32) {
        (self.layout.row, self.layout.rows)
    }

    fn format(&self) -> DrmFourcc {
        DrmFourcc::Yuv420_8bit
    }

    fn modifier(&self) -> Option<DrmModifier> {
        Some(DrmModifier::from(self.modifier))
    }

    fn pitches(&self) -> [u32; 4] {
        [self.layout.pitch(), 0, 0, 0]
    }

    fn handles(&self) -> [Option<BufferHandle>; 4] {
        [Some(self.handle), None, None, None]
    }

    fn offsets(&self) -> [u32; 4] {
        [0; 4]
    }
}

fn output(program: &str, args: &[&str]) -> String {
    match Command::new(program).args(args).output() {
        Ok(output) => String::from_utf8_lossy(&output.stdout).trim_end().to_owned(),
        Err(e) => format!("({program} can't run: {e})"),
    }
}
