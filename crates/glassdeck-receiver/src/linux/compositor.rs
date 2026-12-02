use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use drm::buffer::{Buffer, DrmFourcc, DrmModifier, Handle as BufferHandle, PlanarBuffer};
use drm::control::atomic::AtomicModeReq;

use crate::PanelRotation;
use crate::gpu_driver::InUse;
use drm::control::dumbbuffer::DumbBuffer;
use drm::control::property::{Value, ValueType};
use drm::control::{
    AtomicCommitFlags, Device as ControlDevice, Event as DrmEvent, FbCmd2Flags, connector, crtc, framebuffer, plane,
    property,
};
use drm::{ClientCapability, Device};
use glassdeck_proto::compositor::BufferLayout;
use glassdeck_proto::unix_micros;
use rustix::event::{PollFd, PollFlags, Timespec};
use rustix::fs::OFlags;
use rustix::io::Errno;
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};
use rustix::time::{ClockId, clock_gettime};

use super::widget_painter::{Done, WidgetPainter};
use super::{Doorbell, Picture};
use super::mpp::{Color, Encoding, Range};
use crate::overlay::{Labels, Overlay};
use crate::presentation::Outcome;
use crate::scanout::{Effect, Event, Scanout, Update, step};
use crate::compressed::{AFBC_16X16_SPARSE, FrameLayout, rotation};
use crate::crossfade::{CROSSFADE, Layer, OPAQUE, Takeover, takeover, video_alpha};
use crate::{request, screenshot};
use crate::widgets::Change;
use crate::widgets::flat::Flat;
use glassdeck_gpu::widgets::rect::Rect;
use glassdeck_widget::{Drawing, Drawn};
use glassdeck_luau::placement::WidgetArea;

const CARD: &str = "/dev/dri/card0";
/// The keyboard's panel; a monitor offering this mode shows exactly what the keyboard would.
const PANEL_MODE: ((u16, u16), u32) = ((1920, 1080), 60);
const PLANE_TYPE_PRIMARY: u64 = 1;
/// The two background layers are under the labels. Only one shows at a time, in the order the on-screen
/// test showed working.
const CANVAS_ZPOS: u64 = 0;
const VIDEO_ZPOS: u64 = 1;
const LABELS_ZPOS: u64 = 2;

mod writeback;

struct Card(File);

impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Device for Card {}
impl ControlDevice for Card {}

/// ARGB8888 is stored little-endian, so a premultiplied ARGB word copies into the buffer as it is.
const _ARGB_WORDS_MATCH_THE_BUFFER: () = assert!(cfg!(target_endian = "little"));

/// One of the key layer's two buffers, mapped for its whole life.
struct Surface {
    _buffer: DumbBuffer,
    fb: framebuffer::Handle,
    pixels: Mapped,
    /// Words per row
    stride: usize,
}

/// A dumb buffer's memory, mapped once and unmapped on drop.
struct Mapped {
    words: NonNull<u32>,
    len: usize,
}

impl Mapped {
    fn new(card: &Card, buffer: &DumbBuffer) -> Result<Self> {
        let info = drm_ffi::mode::dumbbuffer::map(card.as_fd(), buffer.handle().into(), 0, 0).context("finding the key layer's memory")?;
        let bytes = buffer.pitch() as usize * buffer.size().1 as usize;
        let prot = ProtFlags::READ | ProtFlags::WRITE;
        // SAFETY: a fresh shared mapping of the buffer, which nothing else maps; it's unmapped in Drop.
        let map = unsafe { mmap(std::ptr::null_mut(), bytes, prot, MapFlags::SHARED, card.as_fd(), info.offset) }
            .context("mapping the key layer")?;
        let words = NonNull::new(map.cast::<u32>()).context("the key layer mapped at null")?;
        Ok(Self { words, len: bytes / 4 })
    }

    fn words(&mut self) -> &mut [u32] {
        // SAFETY: the mapping is page-aligned, `len` words long, and only reached through `&mut self`.
        unsafe { std::slice::from_raw_parts_mut(self.words.as_ptr(), self.len) }
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        // SAFETY: unmaps exactly what `new` mapped, once.
        if let Err(e) = unsafe { munmap(self.words.as_ptr().cast(), self.len * 4) } {
            eprintln!("error: unmapping the key layer: {e}");
        }
    }
}

/// The key layer: labels, and widgets if the CPU draws them, double-buffered so a frame is never drawn into the
/// buffer on screen. `mirror` holds the latest content; each buffer lists the regions it lacks.
struct KeyLayer {
    plane: plane::Handle,
    fb_id: property::Handle,
    buffers: [Surface; 2],
    front: usize,
    mirror: Vec<u32>,
    width: u32,
    stale: [Vec<Rect>; 2],
    /// The primary plane can't turn, so labels are drawn already turned when the panel is.
    turned: bool,
}

impl KeyLayer {
    /// Replaces what's `at` with `pixels`, as premultiplied ARGB.
    fn write(&mut self, at: Rect, mut pixels: Vec<u32>) -> Result<()> {
        let size = (self.width, self.mirror.len() as u32 / self.width);
        ensure!(Rect::of_size(size).contains(at) && pixels.len() as u64 == at.pixels(), "{} pixels at {at:?} don't fit the {size:?} key layer", pixels.len());
        let region = if self.turned {
            // A half turn puts the pixels in reverse, at the mirrored position.
            pixels.reverse();
            at.turned(size)
        } else {
            at
        };
        for (row, pixels) in pixels.chunks_exact(region.w as usize).enumerate() {
            let start = (region.y as usize + row) * self.width as usize + region.x as usize;
            self.mirror[start..start + pixels.len()].copy_from_slice(pixels);
        }
        for stale in &mut self.stale {
            stale.push(region);
        }
        Ok(())
    }

    /// What's on screen, the right way up. Nothing draws into that buffer until it's off screen.
    fn on_screen(&mut self) -> Vec<u32> {
        let width = self.width as usize;
        let surface = &mut self.buffers[self.front];
        let stride = surface.stride;
        let rows = self.mirror.len() / width;
        let mut pixels: Vec<u32> = surface.pixels.words().chunks(stride).take(rows).flat_map(|row| &row[..width]).copied().collect();
        if self.turned {
            pixels.reverse();
        }
        pixels
    }

    /// Writes all of each buffer again from `mirror` before it's next shown.
    fn spoil_all(&mut self) {
        let whole = Rect::of_size((self.width, self.mirror.len() as u32 / self.width));
        self.stale = [vec![whole], vec![whole]];
    }

    /// Brings the back buffer up to date and returns its framebuffer, to be committed.
    fn prepare_back(&mut self) -> framebuffer::Handle {
        let back = 1 - self.front;
        let regions = std::mem::take(&mut self.stale[back]);
        let surface = &mut self.buffers[back];
        let stride = surface.stride;
        let words = surface.pixels.words();
        for region in regions {
            for row in region.y as usize..(region.y + region.h) as usize {
                let (x, w) = (region.x as usize, region.w as usize);
                let from = row * self.width as usize + x;
                words[row * stride + x..][..w].copy_from_slice(&self.mirror[from..from + w]);
            }
        }
        surface.fb
    }
}

/// The widget area of the key layer, drawn by the GPU.
struct GpuWidgets {
    painter: WidgetPainter,
    /// The label plane's IN_FENCE_FD, so a commit can wait for the GPU instead of this thread
    in_fence: Option<property::Handle>,
}

impl GpuWidgets {
    fn open(card: &Card, plane: plane::Handle, surfaces: &[Surface; 2], screen: (u32, u32), turned: bool, driver: InUse) -> Result<Self> {
        let area = WidgetArea::of_panel();
        let (w, h) = (area.size.w, area.size.h);
        let rect = if turned {
            Rect { x: screen.0 - area.x - w, y: screen.1 - area.y - h, w, h }
        } else {
            Rect { x: area.x, y: area.y, w, h }
        };
        let export = |surface: &Surface| -> Result<(OwnedFd, BufferLayout)> {
            let flags = (OFlags::CLOEXEC | OFlags::RDWR).bits();
            let fd = card.buffer_to_prime_fd(surface._buffer.handle(), flags).context("sharing a key layer buffer with the GPU")?;
            let layout = BufferLayout {
                width: screen.0,
                height: screen.1,
                fourcc: DrmFourcc::Argb8888 as u32,
                stride: surface._buffer.pitch(),
                offset: 0,
                modifier: LINEAR,
            };
            Ok((fd, layout))
        };
        let painter = WidgetPainter::new([export(&surfaces[0])?, export(&surfaces[1])?], rect, turned, driver)?;
        let in_fence = property_handle(card, plane, "IN_FENCE_FD").ok();
        Ok(Self { painter, in_fence })
    }
}

/// What draws the widgets
enum Widgets {
    Gpu(GpuWidgets),
    /// On the key layer, with the labels
    Cpu(Flat),
}

/// Puts what's now in each of the widget area's `changed` parts on the key layer.
fn show_flat(keys: &mut KeyLayer, flat: &Flat, changed: impl IntoIterator<Item = Rect>) -> Result<()> {
    let area = WidgetArea::of_panel();
    for part in changed {
        keys.write(Rect { x: area.x + part.x, y: area.y + part.y, ..part }, flat.blended(part))?;
    }
    Ok(())
}

/// A background layer's properties, for atomic commits.
#[derive(Clone)]
struct BackgroundPlane {
    handle: plane::Handle,
    fb_id: property::Handle,
    crtc_id: property::Handle,
    src: [property::Handle; 4],
    dst: [property::Handle; 4],
    rotation: property::Handle,
    color_encoding: property::Handle,
    color_range: property::Handle,
    /// Its opacity for the whole layer, if the display has one
    alpha: Option<property::Handle>,
}

/// Which background layer is showing
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Background {
    /// A renderer's buffer, on the layer that takes them uncompressed
    Canvas,
    /// A decoded picture, read compressed from the decoder's own buffer and turned by the display
    Video,
}

/// The picture that was on screen, kept up while a new source's fades in over it or it fades out.
struct Held {
    picture: Picture,
    /// A decoded picture's framebuffer
    fb: Option<framebuffer::Handle>,
}

#[derive(Clone, Copy, Debug)]
enum FadeStage {
    /// The new source's first picture is committed, and the old one is still the scanout's.
    Committed,
    /// On screen since `started`, with the video layer at `alpha`
    Running { started: Instant, alpha: u16 },
    /// It's done, and the next commit takes the old picture off.
    Finishing,
    /// The commit that took the old picture off is the `commit`th; it's let go once that flips.
    Ending { commit: u64 },
}

/// A crossfade from the picture that was on screen (`old`, by its token) to a new source's.
struct Fade {
    held_on: Layer,
    new_fades_in: bool,
    old: u64,
    held: Option<Held>,
    stage: FadeStage,
}

/// Drives the screen directly: decoded pictures are scanned out of the decoder's buffers by the video
/// layer, which turns them, canvases are on another layer, and the key labels sit on the primary plane above
/// both, blended by the display controller. Pictures go up with non-blocking atomic commits; the flip event
/// says when each reached the screen.
pub struct Compositor {
    card: Arc<Card>,
    crtc: crtc::Handle,
    canvases: BackgroundPlane,
    video: BackgroundPlane,
    background: Option<Background>,
    /// Whether the video layer took a test commit of each layout of decoded picture
    showable: HashMap<FrameLayout, bool>,
    size: (u32, u32),
    applied_color: Option<Color>,
    scanout: Scanout,
    pictures: HashMap<u64, Picture>,
    /// Framebuffers made for decoded pictures; shared buffers keep theirs for their whole life.
    framebuffers: HashMap<u64, framebuffer::Handle>,
    outcomes: Vec<Outcome>,
    keys: KeyLayer,
    /// `None` when the GPU can't draw into the key layer; widgets are then written there by the CPU
    widgets: Widgets,
    doorbell: Arc<Doorbell>,
    rotation: PanelRotation,
    /// A new source's pictures are coming; the first to be committed takes over the screen.
    taking_over: bool,
    /// A new source's first picture, waiting for the crossfade before it to end
    pending: Option<u64>,
    fade: Option<Fade>,
    /// Commits made and flips seen, to tell which flip is which commit's: one is in flight at a time.
    commits: u64,
    flips: u64,
}

impl Compositor {
    pub fn open(labels: Option<Labels>, rotation: PanelRotation, driver: InUse) -> Result<Self> {
        // Non-blocking, so polling for flip events never stalls the compose loop.
        let card = Card(
            OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(OFlags::NONBLOCK.bits() as i32)
                .open(CARD)
                .with_context(|| format!("opening {CARD}"))?,
        );
        card.set_client_capability(ClientCapability::UniversalPlanes, true)
            .context("the display driver lacks universal planes")?;
        card.set_client_capability(ClientCapability::Atomic, true)
            .context("the display driver lacks atomic modesetting")?;
        let resources = card.resource_handles()?;

        let mut connected = None;
        for &handle in resources.connectors() {
            let info = card.get_connector(handle, true)?;
            if info.state() == connector::State::Connected {
                connected = Some(info);
                break;
            }
        }
        let connector = connected.context("no display is connected")?;
        let modes: Vec<_> = connector.modes().iter().map(|m| (m.size(), m.vrefresh())).collect();
        let mode = connector.modes()[pick_mode(&modes).context("the display offers no modes")?];
        let encoder_handle = connector
            .current_encoder()
            .or_else(|| connector.encoders().first().copied())
            .context("the connector has no encoder")?;
        let encoder = card.get_encoder(encoder_handle)?;
        let crtc = match encoder.crtc() {
            Some(crtc) => crtc,
            None => *resources.filter_crtcs(encoder.possible_crtcs()).first().context("no CRTC can drive the display")?,
        };
        let size = (mode.size().0 as u32, mode.size().1 as u32);

        let Planes { labels: label_plane, canvases, video } = pick_planes(&card, &resources, crtc)?;
        for (plane, zpos) in [(canvases, CANVAS_ZPOS), (video, VIDEO_ZPOS), (label_plane, LABELS_ZPOS)] {
            card.set_property(plane, property_handle(&card, plane, "zpos")?, zpos).with_context(|| format!("putting plane {plane:?} in its place"))?;
        }

        let turned = rotation == PanelRotation::Turned180;
        let mut image = match labels {
            Some(labels) => Overlay::build(&labels, size.0 as usize, size.1 as usize).premultiplied_argb(),
            None => vec![0; size.0 as usize * size.1 as usize],
        };
        if turned {
            image.reverse();
        }
        let buffers = [Surface::new(&card, size, &image)?, Surface::new(&card, size, &image)?];
        let widgets = match GpuWidgets::open(&card, label_plane, &buffers, size, turned, driver) {
            Ok(widgets) => {
                println!("Widgets: drawn by the GPU with {}{}", widgets.painter.driver(), if widgets.in_fence.is_some() { ", fenced" } else { "" });
                Widgets::Gpu(widgets)
            }
            Err(e) => {
                eprintln!("error: widgets are drawn by the CPU: {e:#}");
                Widgets::Cpu(Flat::default())
            }
        };
        card.set_crtc(crtc, Some(buffers[0].fb), (0, 0), &[connector.handle()], Some(mode))
            .context("setting the display mode")?;
        let keys = KeyLayer {
            plane: label_plane,
            fb_id: property_handle(&card, label_plane, "FB_ID")?,
            buffers,
            front: 0,
            mirror: image,
            width: size.0,
            stale: [Vec::new(), Vec::new()],
            turned,
        };
        println!("Display: {}x{}@{} via CRTC {crtc:?}, canvases on plane {canvases:?}, video on plane {video:?}", size.0, size.1, mode.vrefresh());

        Ok(Self {
            canvases: BackgroundPlane::find(&card, canvases)?,
            video: BackgroundPlane::find(&card, video)?,
            background: None,
            showable: HashMap::new(),
            card: Arc::new(card),
            crtc,
            size,
            applied_color: None,
            scanout: Scanout::Steady { on_screen: None },
            pictures: HashMap::new(),
            framebuffers: HashMap::new(),
            outcomes: Vec::new(),
            keys,
            widgets,
            doorbell: Arc::new(Doorbell::new()?),
            rotation,
            taking_over: false,
            pending: None,
            fade: None,
            commits: 0,
            flips: 0,
        })
    }

    /// Hands over a picture without waiting; its fate comes back from `poll`.
    pub fn submit(&mut self, picture: Picture, token: u64) -> Result<()> {
        if let Picture::Decoded(decoded) = &picture
            && !self.can_show(decoded)?
        {
            self.outcomes.push(Outcome::Dropped { token });
            return Ok(());
        }
        self.pictures.insert(token, picture);
        if self.pending.is_some() {
            return self.wait_for_fade(token);
        }
        self.apply(Event::Submitted(token), 0)
    }

    /// Hands over a new source's first picture, to replace what's on screen with a crossfade where
    /// the layers allow one. A crossfade still running finishes first.
    pub fn switch_to(&mut self, picture: Picture, token: u64) -> Result<()> {
        if let Picture::Decoded(decoded) = &picture
            && !self.can_show(decoded)?
        {
            self.outcomes.push(Outcome::Dropped { token });
            return Ok(());
        }
        self.pictures.insert(token, picture);
        if self.fade.is_some() {
            return self.wait_for_fade(token);
        }
        self.taking_over = true;
        self.apply(Event::Submitted(token), 0)
    }

    /// Keeps only the newest picture waiting for the crossfade to end.
    fn wait_for_fade(&mut self, token: u64) -> Result<()> {
        if let Some(older) = self.pending.replace(token) {
            self.pictures.remove(&older);
            self.outcomes.push(Outcome::Dropped { token: older });
        }
        Ok(())
    }

    /// Moves a crossfade on.
    pub fn tick(&mut self, now: Instant) -> Result<()> {
        let Some(fade) = &mut self.fade else { return Ok(()) };
        let FadeStage::Running { started, alpha } = fade.stage else { return Ok(()) };
        let elapsed = now.saturating_duration_since(started);
        fade.stage = if elapsed >= CROSSFADE {
            FadeStage::Finishing
        } else {
            let next = video_alpha(elapsed, fade.new_fades_in);
            if next == alpha {
                return Ok(());
            }
            FadeStage::Running { started, alpha: next }
        };
        self.apply(Event::KeysChanged, 0)
    }

    /// Whether a new source is still taking over the screen.
    pub fn fading(&self) -> bool {
        self.taking_over || self.pending.is_some() || self.fade.is_some()
    }

    /// Whether the video layer takes decoded pictures laid out like this one. Each layout gets one test
    /// commit, and if it's refused, its pictures are dropped, with the reason in the log.
    fn can_show(&mut self, picture: &super::mpp::Picture) -> Result<bool> {
        if let Some(&known) = self.showable.get(&picture.layout) {
            return Ok(known);
        }
        let fb = compressed_framebuffer(&self.card, picture)?;
        let tested = self.card.atomic_commit(AtomicCommitFlags::TEST_ONLY, self.video_layer_request(fb, &picture.layout));
        self.card.destroy_framebuffer(fb).context("freeing a test framebuffer")?;
        match &tested {
            Ok(()) => println!("Video: the display shows {:?}", picture.layout),
            Err(e) => eprintln!("error: the display won't show {:?}, so its pictures are dropped: {e}", picture.layout),
        }
        self.showable.insert(picture.layout, tested.is_ok());
        Ok(tested.is_ok())
    }

    /// Puts changes on the key layer at the next commit.
    pub fn show_changes(&mut self, changes: Vec<Change>) -> Result<()> {
        for change in changes {
            match (&mut self.widgets, change) {
                (_, Change::Label { at, pixels }) => self.keys.write(at, pixels)?,
                (Widgets::Gpu(widgets), Change::Put { layer, at, look }) => {
                    // One bad widget isn't drawn, and the rest still are.
                    if let Err(e) = widgets.painter.put(layer, at, look) {
                        eprintln!("error: a widget can't be drawn: {e:#}");
                        widgets.painter.remove(layer);
                    }
                }
                (Widgets::Gpu(widgets), Change::Remove { layer }) => widgets.painter.remove(layer),
                (Widgets::Cpu(flat), Change::Put { layer, at, look }) => {
                    let Drawn::Pixels(pixels) = look else { bail!("a scene can't go on the key layer, only pixels") };
                    let before = flat.put(layer, at, pixels)?;
                    show_flat(&mut self.keys, flat, before.into_iter().chain([at]))?;
                }
                (Widgets::Cpu(flat), Change::Remove { layer }) => {
                    let before = flat.remove(layer);
                    show_flat(&mut self.keys, flat, before)?;
                }
            }
        }
        self.apply(Event::KeysChanged, 0)
    }

    /// Collects finished page flips and what became of every picture since the last call.
    pub fn poll(&mut self) -> Result<Vec<Outcome>> {
        self.read_events()?;
        Ok(std::mem::take(&mut self.outcomes))
    }

    fn read_events(&mut self) -> Result<()> {
        loop {
            let events = match self.card.receive_events() {
                Ok(events) => events,
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(e).context("reading display events"),
            };
            for event in events {
                if let DrmEvent::PageFlip(flip) = event {
                    // Only one commit is ever in flight, so nothing has been drawn since the one that
                    // flipped. If drawing for it failed, the next commit draws everything again.
                    if let Widgets::Gpu(widgets) = &mut self.widgets {
                        widgets.painter.check()?;
                        if widgets.painter.take_failed_over() {
                            self.keys.spoil_all();
                            self.apply(Event::KeysChanged, 0)?;
                        }
                    }
                    self.flips += 1;
                    self.apply(Event::FlipDone, flip_wall_time_us(flip.duration))?;
                    self.let_go_of_faded()?;
                }
            }
        }
        Ok(())
    }

    fn apply(&mut self, event: Event, flipped_at_us: u64) -> Result<()> {
        let (next, effects) = step(self.scanout, event)?;
        self.scanout = next;
        for effect in effects {
            match effect {
                Effect::Commit(update) => self.commit(update)?,
                Effect::Presented(token) => self.outcomes.push(Outcome::Presented { token, at_us: flipped_at_us }),
                Effect::Release(token) => {
                    let picture = self.pictures.remove(&token).context("released a picture that was never submitted")?;
                    let fb = match picture {
                        Picture::Decoded(_) => Some(self.framebuffers.remove(&token).context("released a picture with no framebuffer")?),
                        Picture::Shared(_) => None,
                    };
                    match &mut self.fade {
                        // The new source's first picture is up: the old one stays for the crossfade.
                        Some(fade) if fade.old == token && matches!(fade.stage, FadeStage::Committed) => {
                            let alpha = if fade.new_fades_in { 0 } else { OPAQUE };
                            fade.held = Some(Held { picture, fb });
                            fade.stage = FadeStage::Running { started: Instant::now(), alpha };
                        }
                        _ => {
                            if let Some(fb) = fb {
                                self.card.destroy_framebuffer(fb)?;
                            }
                        }
                    }
                }
                Effect::Drop(token) => {
                    self.pictures.remove(&token);
                    self.outcomes.push(Outcome::Dropped { token });
                }
                Effect::KeysFlipped => self.keys.front = 1 - self.keys.front,
            }
        }
        Ok(())
    }

    fn commit(&mut self, update: Update) -> Result<()> {
        // The GPU's fence stays open until the commit has taken it
        let mut waiting_on: Option<OwnedFd> = None;
        let mut request = match update.video() {
            Some(token) => self.video_request(token)?,
            None => AtomicModeReq::new(),
        };
        if update.keys() {
            let back = 1 - self.keys.front;
            let mut fb = self.keys.prepare_back();
            if let Widgets::Gpu(widgets) = &mut self.widgets {
                let fenced = widgets.in_fence.is_some();
                let mut done = widgets.painter.draw(back, fenced)?;
                if widgets.painter.take_failed_over() {
                    // A failed job could have written anywhere in the buffers, labels included, and
                    // nothing was drawn, so all of this one is written and drawn again.
                    self.keys.spoil_all();
                    widgets.painter.spoil_all();
                    fb = self.keys.prepare_back();
                    done = widgets.painter.draw(back, fenced)?;
                }
                if let (Done::After(fence), Some(in_fence)) = (done, widgets.in_fence) {
                    request.add_property(self.keys.plane, in_fence, Value::SignedRange(fence.as_raw_fd() as i64));
                    waiting_on = Some(fence);
                }
            }
            request.add_property(self.keys.plane, self.keys.fb_id, Value::Framebuffer(Some(fb)));
        }
        self.add_fade(&mut request);
        let committed = self
            .card
            .atomic_commit(AtomicCommitFlags::NONBLOCK | AtomicCommitFlags::PAGE_FLIP_EVENT, request)
            .context("committing to the display");
        drop(waiting_on);
        if committed.is_ok() {
            self.commits += 1;
            if let Some(fade) = &mut self.fade
                && matches!(fade.stage, FadeStage::Finishing)
            {
                fade.stage = FadeStage::Ending { commit: self.commits };
            }
        }
        committed
    }

    /// The crossfade's part of a commit: the video layer's alpha while it runs, and at the end the old
    /// picture taken off and the video layer opaque again.
    fn add_fade(&self, request: &mut AtomicModeReq) {
        let Some(fade) = &self.fade else { return };
        let Some(alpha) = self.video.alpha else { return };
        let opacity = match fade.stage {
            FadeStage::Ending { .. } => return,
            FadeStage::Committed if fade.new_fades_in => 0,
            FadeStage::Committed => OPAQUE,
            FadeStage::Running { alpha, .. } => alpha,
            FadeStage::Finishing => {
                match fade.held_on {
                    Layer::Video => self.video.hide(request),
                    Layer::Canvas => self.canvases.hide(request),
                }
                OPAQUE
            }
        };
        request.add_property(self.video.handle, alpha, Value::UnsignedRange(u64::from(opacity)));
    }

    /// Lets go of the old picture once the commit that took it off has flipped, and starts the next
    /// source's crossfade if one was waiting.
    fn let_go_of_faded(&mut self) -> Result<()> {
        let done = matches!(&self.fade, Some(Fade { stage: FadeStage::Ending { commit }, .. }) if self.flips >= *commit);
        if !done {
            return Ok(());
        }
        let fade = self.fade.take().expect("it was just looked at");
        if let Some(Held { picture, fb }) = fade.held {
            drop(picture);
            if let Some(fb) = fb {
                self.card.destroy_framebuffer(fb).context("freeing a faded picture's framebuffer")?;
            }
        }
        match self.pending.take() {
            Some(token) => {
                self.taking_over = true;
                self.apply(Event::Submitted(token), 0)
            }
            None => Ok(()),
        }
    }

    /// The layer a picture goes on.
    fn layer_of(picture: &Picture) -> Layer {
        match picture {
            Picture::Decoded(_) => Layer::Video,
            Picture::Shared(_) => Layer::Canvas,
        }
    }

    /// How the new source's first picture, `token`, replaces the one on screen. Two canvases are
    /// checked first with a test commit, as the old one has to move to the video layer.
    fn plan_takeover(&self, token: u64) -> Result<(Takeover, Option<u64>)> {
        let old = match self.scanout {
            Scanout::Steady { on_screen } | Scanout::Flipping { on_screen, .. } => on_screen,
        };
        let new = self.pictures.get(&token).context("taking over with a picture that was never submitted")?;
        let old_picture = old.and_then(|old| self.pictures.get(&old));
        if self.video.alpha.is_none() {
            return Ok((Takeover::Cut, old));
        }
        let canvas_on_video = match (old_picture, new) {
            (Some(Picture::Shared(old)), Picture::Shared(new)) => {
                let mut request = self.canvases.show(new.buffer.fb, self.crtc, whole(new.buffer.size), new.buffer.size, self.size, None);
                self.add_held_canvas(&mut request, old);
                let tested = self.card.atomic_commit(AtomicCommitFlags::TEST_ONLY, request);
                if let Err(e) = &tested {
                    println!("Switch: the video layer won't take a canvas ({e}), so canvases cut");
                }
                tested.is_ok()
            }
            _ => false,
        };
        Ok((takeover(old_picture.map(Self::layer_of), Self::layer_of(new), canvas_on_video), old))
    }

    /// The old canvas, moved onto the video layer above the new one, unturned as it was drawn turned.
    fn add_held_canvas(&self, request: &mut AtomicModeReq, old: &super::renderer::SharedPicture) {
        self.video.add_to(request, old.buffer.fb, self.crtc, whole(old.buffer.size), old.buffer.size, self.size, Some(rotation(false)));
        if let Some(alpha) = self.video.alpha {
            request.add_property(self.video.handle, alpha, Value::UnsignedRange(u64::from(OPAQUE)));
        }
    }

    /// The background layer the picture goes on, with the other one taken off if it was showing. The
    /// first picture of a new source takes over: it's planned here, as the picture it replaces is known now.
    fn video_request(&mut self, token: u64) -> Result<AtomicModeReq> {
        if std::mem::take(&mut self.taking_over) {
            let (plan, old) = self.plan_takeover(token)?;
            if let (Takeover::Crossfade { held, new_fades_in }, Some(old)) = (plan, old) {
                println!("Switch: crossfade, the old picture held on the {held:?} layer");
                self.fade = Some(Fade { held_on: held, new_fades_in, old, held: None, stage: FadeStage::Committed });
            } else {
                println!("Switch: cut");
            }
        }
        let fading = self.fade.is_some();
        let picture = self.pictures.get(&token).context("committing a picture that was never submitted")?;
        let (request, background) = match picture {
            Picture::Decoded(decoded) => {
                let fb = compressed_framebuffer(&self.card, decoded)?;
                self.framebuffers.insert(token, fb);
                let mut request = self.video_layer_request(fb, &decoded.layout);
                let color = decoded.color();
                if self.applied_color != Some(color) {
                    let (encoding, range) = color_names(color);
                    let encoding = enum_value(&self.card, self.video.color_encoding, encoding)?;
                    let range = enum_value(&self.card, self.video.color_range, range)?;
                    request.add_property(self.video.handle, self.video.color_encoding, Value::Unknown(encoding));
                    request.add_property(self.video.handle, self.video.color_range, Value::Unknown(range));
                    println!("Video color: {color:?}");
                    self.applied_color = Some(color);
                }
                (request, Background::Video)
            }
            Picture::Shared(shared) => {
                let mut request = self.canvases.show(shared.buffer.fb, self.crtc, whole(shared.buffer.size), shared.buffer.size, self.size, None);
                if let Some(Fade { held_on: Layer::Video, old, stage: FadeStage::Committed, .. }) = &self.fade
                    && let Some(Picture::Shared(old)) = self.pictures.get(old)
                {
                    self.add_held_canvas(&mut request, old);
                }
                if self.background == Some(Background::Video) && !fading {
                    self.video.hide(&mut request);
                }
                (request, Background::Canvas)
            }
        };
        self.background = Some(background);
        Ok(request)
    }

    /// A decoded picture on the video layer, turned with the panel, and the canvas layer taken off.
    fn video_layer_request(&self, fb: framebuffer::Handle, layout: &FrameLayout) -> AtomicModeReq {
        let turned = Some(rotation(self.rotation == PanelRotation::Turned180));
        let mut request = self.video.show(fb, self.crtc, layout.source(), layout.size(), self.size, turned);
        if self.background == Some(Background::Canvas) && self.fade.is_none() {
            self.canvases.hide(&mut request);
        }
        request
    }

    /// Saves what the panel shows, every layer included, if a screenshot was asked for. A display without a
    /// writeback output only gives the key layer.
    pub fn answer_screenshot(&mut self) {
        match request::take(Path::new(screenshot::REQUEST)) {
            Ok(false) => return,
            Ok(true) => {}
            Err(e) => return eprintln!("error: not taking a screenshot: {e:#}"),
        }
        let turned = self.rotation == PanelRotation::Turned180;
        let pixels = match writeback::capture(&self.card, self.crtc, self.size, turned) {
            Ok(Some(pixels)) => pixels,
            Ok(None) => {
                println!("Screenshot: the display has no writeback output, so it only has the key layer");
                self.keys.on_screen()
            }
            Err(e) => {
                eprintln!("error: no screenshot of every layer, so it only has the key layer: {e:#}");
                self.keys.on_screen()
            }
        };
        let size = self.size;
        // Making a PNG takes longer than a frame.
        let saving = thread::Builder::new().name("screenshot".into()).spawn(move || {
            match screenshot::save(size, &pixels, Path::new(screenshot::PICTURE)) {
                Ok(()) => println!("Screenshot saved as {}", screenshot::PICTURE),
                Err(e) => eprintln!("error: saving a screenshot: {e:#}"),
            }
        });
        if let Err(e) = saving {
            eprintln!("error: saving a screenshot: {e}");
        }
    }

    /// Lets a renderer on the keyboard hand over scanout buffers from another thread.
    pub fn registrar(&self) -> Registrar {
        Registrar { card: Arc::clone(&self.card), crtc: self.crtc, canvases: self.canvases.clone(), screen: self.size, rotation: self.rotation }
    }

    /// What rings to wake `wait`: a new picture or new changes.
    pub fn doorbell(&self) -> Arc<Doorbell> {
        Arc::clone(&self.doorbell)
    }

    /// Sleeps until a page flip finishes, the doorbell rings, or `timeout` passes.
    pub fn wait(&mut self, timeout: Duration) -> Result<()> {
        let timeout = Timespec::try_from(timeout).context("the compose loop's wait is too long")?;
        let mut fds = [PollFd::new(&*self.card, PollFlags::IN), PollFd::new(&*self.doorbell, PollFlags::IN)];
        match rustix::event::poll(&mut fds, Some(&timeout)) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(e) => return Err(e).context("waiting for the display"),
        }
        self.doorbell.answer();
        Ok(())
    }

    /// Whether widgets should come as scenes, for the GPU, or as pixels.
    pub fn widget_drawing(&self) -> Drawing {
        match self.widgets {
            Widgets::Gpu(_) => Drawing::Gpu,
            Widgets::Cpu(_) => Drawing::Cpu,
        }
    }

    pub fn is_open(&self) -> bool {
        true
    }

    pub fn set_status(&mut self, _status: &str) {}
}

fn compressed_framebuffer(card: &Card, picture: &super::mpp::Picture) -> Result<framebuffer::Handle> {
    let handle = card.prime_fd_to_buffer(picture.dma_buf()).context("importing the decoded picture")?;
    let fb = card.add_planar_framebuffer(&Afbc { layout: picture.layout, handle }, FbCmd2Flags::MODIFIERS);
    let closed = card.close_buffer(handle);
    let fb = fb.context("wrapping the decoded picture in a framebuffer")?;
    if let Err(e) = closed {
        card.destroy_framebuffer(fb).context("freeing a framebuffer")?;
        return Err(e).context("closing the imported picture");
    }
    Ok(fb)
}

/// A renderer's buffer, wrapped in a framebuffer once and shown as often as it is presented.
pub struct SharedBuffer {
    card: Arc<Card>,
    pub fb: framebuffer::Handle,
    pub size: (u32, u32),
}

impl Drop for SharedBuffer {
    fn drop(&mut self) {
        if let Err(e) = self.card.destroy_framebuffer(self.fb) {
            eprintln!("error: freeing a shared framebuffer: {e}");
        }
    }
}

#[derive(Clone)]
pub struct Registrar {
    card: Arc<Card>,
    crtc: crtc::Handle,
    canvases: BackgroundPlane,
    screen: (u32, u32),
    rotation: PanelRotation,
}

impl Registrar {
    /// How renderers must draw: the canvas layer can't turn on this display controller.
    pub fn rotation(&self) -> PanelRotation {
        self.rotation
    }

    /// Imports the buffer and checks with a test-only commit that the canvas layer can show it.
    pub fn register(&self, dma_buf: &OwnedFd, layout: BufferLayout) -> Result<SharedBuffer> {
        let format = match DrmFourcc::try_from(layout.fourcc) {
            Ok(format @ (DrmFourcc::Xrgb8888 | DrmFourcc::Argb8888)) => format,
            _ => bail!("buffer format {:#x} is not XRGB8888 or ARGB8888", layout.fourcc),
        };
        let handle = self.card.prime_fd_to_buffer(dma_buf.as_fd()).context("importing the buffer")?;
        let single = SinglePlane { layout, format, handle };
        let flags = if layout.modifier == LINEAR { FbCmd2Flags::empty() } else { FbCmd2Flags::MODIFIERS };
        let fb = self.card.add_planar_framebuffer(&single, flags);
        self.card.close_buffer(handle)?;
        let buffer = SharedBuffer {
            card: Arc::clone(&self.card),
            fb: fb.context("wrapping the buffer in a framebuffer")?,
            size: (layout.width, layout.height),
        };
        let request = self.canvases.show(buffer.fb, self.crtc, whole(buffer.size), buffer.size, self.screen, None);
        self.card
            .atomic_commit(AtomicCommitFlags::TEST_ONLY, request)
            .context("the canvas layer cannot show this buffer")?;
        Ok(buffer)
    }
}

const LINEAR: u64 = 0;

struct SinglePlane {
    layout: BufferLayout,
    format: DrmFourcc,
    handle: BufferHandle,
}

impl PlanarBuffer for SinglePlane {
    fn size(&self) -> (u32, u32) {
        (self.layout.width, self.layout.height)
    }

    fn format(&self) -> DrmFourcc {
        self.format
    }

    fn modifier(&self) -> Option<DrmModifier> {
        (self.layout.modifier != LINEAR).then(|| DrmModifier::from(self.layout.modifier))
    }

    fn pitches(&self) -> [u32; 4] {
        [self.layout.stride, 0, 0, 0]
    }

    fn handles(&self) -> [Option<BufferHandle>; 4] {
        [Some(self.handle), None, None, None]
    }

    fn offsets(&self) -> [u32; 4] {
        [self.layout.offset, 0, 0, 0]
    }
}

impl Surface {
    fn new(card: &Card, size: (u32, u32), premultiplied_argb: &[u32]) -> Result<Self> {
        let buffer = card.create_dumb_buffer(size, DrmFourcc::Argb8888, 32).context("allocating the label buffer")?;
        ensure!(buffer.pitch() % 4 == 0, "the label buffer's rows aren't whole pixels");
        let stride = buffer.pitch() as usize / 4;
        let mut pixels = Mapped::new(card, &buffer)?;
        let words = pixels.words();
        for (row, source) in premultiplied_argb.chunks_exact(size.0 as usize).enumerate() {
            words[row * stride..][..source.len()].copy_from_slice(source);
        }
        let fb = card.add_framebuffer(&buffer, 32, 32).context("wrapping the label buffer in a framebuffer")?;
        Ok(Self { _buffer: buffer, fb, pixels, stride })
    }
}

/// A decoded picture: 8-bit 4:2:0, compressed as 16x16 AFBC
struct Afbc {
    layout: FrameLayout,
    handle: BufferHandle,
}

impl PlanarBuffer for Afbc {
    fn size(&self) -> (u32, u32) {
        (self.layout.row, self.layout.rows)
    }

    fn format(&self) -> DrmFourcc {
        DrmFourcc::Yuv420_8bit
    }

    fn modifier(&self) -> Option<DrmModifier> {
        Some(DrmModifier::from(AFBC_16X16_SPARSE))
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

struct Planes {
    labels: plane::Handle,
    canvases: plane::Handle,
    video: plane::Handle,
}

/// Labels go on the primary plane, which takes linear ARGB. Canvases go on a plane that takes NV12 and ARGB
/// uncompressed, and decoded video on one that takes compressed 8-bit 4:2:0 (`YU08`) and can turn it.
fn pick_planes(card: &Card, resources: &drm::control::ResourceHandles, crtc: crtc::Handle) -> Result<Planes> {
    let (mut labels, mut canvases, mut video) = (None, None, None);
    for handle in card.plane_handles()? {
        let info = card.get_plane(handle)?;
        if !resources.filter_crtcs(info.possible_crtcs()).contains(&crtc) {
            continue;
        }
        let primary = property_value(card, handle, "type")? == PLANE_TYPE_PRIMARY;
        let formats = info.formats();
        if primary && formats.contains(&(DrmFourcc::Argb8888 as u32)) {
            labels.get_or_insert(handle);
        } else if !primary && formats.contains(&(DrmFourcc::Nv12 as u32)) {
            canvases.get_or_insert(handle);
        } else if !primary && formats.contains(&(DrmFourcc::Yuv420_8bit as u32)) {
            video.get_or_insert(handle);
        }
    }
    Ok(Planes {
        labels: labels.context("the primary plane cannot show ARGB labels")?,
        canvases: canvases.context("no plane can show canvases")?,
        video: video.context("no plane can show compressed video")?,
    })
}

impl BackgroundPlane {
    /// The request that puts the `source` part of `fb` on this plane, scaled to fit the screen, and turned
    /// by `rotation` if it's given.
    fn show(
        &self,
        fb: framebuffer::Handle,
        crtc: crtc::Handle,
        source: [u64; 4],
        size: (u32, u32),
        screen: (u32, u32),
        rotation: Option<u64>,
    ) -> AtomicModeReq {
        let mut request = AtomicModeReq::new();
        self.add_to(&mut request, fb, crtc, source, size, screen, rotation);
        request
    }

    /// The same, added to `request`.
    fn add_to(
        &self,
        request: &mut AtomicModeReq,
        fb: framebuffer::Handle,
        crtc: crtc::Handle,
        source: [u64; 4],
        size: (u32, u32),
        screen: (u32, u32),
        rotation: Option<u64>,
    ) {
        request.add_property(self.handle, self.fb_id, Value::Framebuffer(Some(fb)));
        request.add_property(self.handle, self.crtc_id, Value::CRTC(Some(crtc)));
        for (property, value) in self.src.iter().zip(source) {
            request.add_property(self.handle, *property, Value::UnsignedRange(value));
        }
        if let Some(rotation) = rotation {
            request.add_property(self.handle, self.rotation, Value::Bitmask(rotation));
        }
        let (dx, dy, dw, dh) = fit(size, screen);
        let dst = [
            Value::SignedRange(dx as i64),
            Value::SignedRange(dy as i64),
            Value::UnsignedRange(dw as u64),
            Value::UnsignedRange(dh as u64),
        ];
        for (property, value) in self.dst.iter().zip(dst) {
            request.add_property(self.handle, *property, value);
        }
    }

    /// Takes this plane off the screen in `request`.
    fn hide(&self, request: &mut AtomicModeReq) {
        request.add_property(self.handle, self.fb_id, Value::Framebuffer(None));
        request.add_property(self.handle, self.crtc_id, Value::CRTC(None));
    }

    fn find(card: &Card, handle: plane::Handle) -> Result<Self> {
        let named = |name: &str| property_handle(card, handle, name);
        Ok(Self {
            handle,
            fb_id: named("FB_ID")?,
            crtc_id: named("CRTC_ID")?,
            src: [named("SRC_X")?, named("SRC_Y")?, named("SRC_W")?, named("SRC_H")?],
            dst: [named("CRTC_X")?, named("CRTC_Y")?, named("CRTC_W")?, named("CRTC_H")?],
            rotation: named("rotation")?,
            color_encoding: named("COLOR_ENCODING")?,
            color_range: named("COLOR_RANGE")?,
            alpha: named("alpha").ok(),
        })
    }
}

fn color_names(color: Color) -> (&'static str, &'static str) {
    let encoding = match color.encoding {
        Encoding::Bt601 => "ITU-R BT.601 YCbCr",
        Encoding::Bt709 => "ITU-R BT.709 YCbCr",
        Encoding::Bt2020 => "ITU-R BT.2020 YCbCr",
    };
    let range = match color.range {
        Range::Limited => "YCbCr limited range",
        Range::Full => "YCbCr full range",
    };
    (encoding, range)
}

/// Flip events carry CLOCK_MONOTONIC; latency figures use the wall clock.
fn flip_wall_time_us(flipped: Duration) -> u64 {
    let now = clock_gettime(ClockId::Monotonic);
    let now_monotonic_us = now.tv_sec as u64 * 1_000_000 + now.tv_nsec as u64 / 1_000;
    wall_time_us(flipped.as_micros() as u64, now_monotonic_us, unix_micros())
}

fn wall_time_us(event_monotonic_us: u64, now_monotonic_us: u64, now_wall_us: u64) -> u64 {
    now_wall_us.saturating_sub(now_monotonic_us.saturating_sub(event_monotonic_us))
}

fn property_handle(card: &Card, plane: plane::Handle, name: &str) -> Result<property::Handle> {
    let properties = card.get_properties(plane)?;
    let (handles, _) = properties.as_props_and_values();
    for &handle in handles {
        if card.get_property(handle)?.name().to_bytes() == name.as_bytes() {
            return Ok(handle);
        }
    }
    bail!("plane {plane:?} has no {name} property")
}

fn property_value(card: &Card, plane: plane::Handle, name: &str) -> Result<u64> {
    let properties = card.get_properties(plane)?;
    let (handles, values) = properties.as_props_and_values();
    for (&handle, &value) in handles.iter().zip(values) {
        if card.get_property(handle)?.name().to_bytes() == name.as_bytes() {
            return Ok(value);
        }
    }
    bail!("plane {plane:?} has no {name} property")
}

fn enum_value(card: &Card, property: property::Handle, name: &str) -> Result<u64> {
    let info = card.get_property(property)?;
    let ValueType::Enum(values) = info.value_type() else {
        bail!("{:?} is not an enum property", info.name());
    };
    let (raw, entries) = values.values();
    for (&raw, entry) in raw.iter().zip(entries) {
        if entry.name().to_bytes() == name.as_bytes() {
            return Ok(raw);
        }
    }
    bail!("{:?} has no {name} option", info.name())
}

fn pick_mode(modes: &[((u16, u16), u32)]) -> Option<usize> {
    modes.iter().position(|&m| m == PANEL_MODE).or(if modes.is_empty() { None } else { Some(0) })
}

/// SRC_X, SRC_Y, SRC_W and SRC_H for all of a picture, in 16.16 fixed point
fn whole(size: (u32, u32)) -> [u64; 4] {
    [0, 0, u64::from(size.0) << 16, u64::from(size.1) << 16]
}

/// Largest rectangle with the source's aspect ratio, centred in the destination.
fn fit(src: (u32, u32), dst: (u32, u32)) -> (i32, i32, u32, u32) {
    let (sw, sh, dw, dh) = (src.0 as u64, src.1 as u64, dst.0 as u64, dst.1 as u64);
    let (w, h) = if sw * dh >= sh * dw { (dw, sh * dw / sw) } else { (sw * dh / sh, dh) };
    (((dw - w) / 2) as i32, ((dh - h) / 2) as i32, w as u32, h as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flip_time_moves_onto_the_wall_clock() {
        assert_eq!(wall_time_us(1_000, 5_000, 1_000_000), 996_000);
    }

    #[test]
    fn prefers_the_panel_mode() {
        assert_eq!(pick_mode(&[((2560, 1440), 60), ((1920, 1080), 120), ((1920, 1080), 60)]), Some(2));
    }

    #[test]
    fn falls_back_to_the_preferred_mode() {
        assert_eq!(pick_mode(&[((2560, 1440), 60), ((1280, 720), 60)]), Some(0));
        assert_eq!(pick_mode(&[]), None);
    }

    #[test]
    fn same_size_fills_the_screen() {
        assert_eq!(fit((1920, 1080), (1920, 1080)), (0, 0, 1920, 1080));
    }

    #[test]
    fn wider_source_is_letterboxed() {
        assert_eq!(fit((1920, 800), (1920, 1080)), (0, 140, 1920, 800));
    }

    #[test]
    fn taller_source_is_pillarboxed() {
        assert_eq!(fit((1080, 1080), (1920, 1080)), (420, 0, 1080, 1080));
    }

    #[test]
    fn smaller_source_is_scaled_up() {
        assert_eq!(fit((1280, 720), (1920, 1080)), (0, 0, 1920, 1080));
    }
}
