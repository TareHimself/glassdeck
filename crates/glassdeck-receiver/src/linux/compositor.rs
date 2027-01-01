use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use drm::buffer::{Buffer, DrmFourcc, DrmModifier, Handle as BufferHandle, PlanarBuffer};
use drm::control::atomic::AtomicModeReq;

use glassdeck_gpu::job::PanelRotation;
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

use super::widget_painter::WidgetPainter;
use super::{Doorbell, Picture};
use super::mpp::{Color, Encoding, Range};
use crate::back_buffer::{self, BackBuffer};
use crate::overlay::Overlay;
use crate::presentation::Outcome;
use crate::scanout::{CommitTally, Effect, EffectsChange, Event, Scanout, Update, next_commit, step, vblank_every};
use crate::compressed::{AFBC_16X16_SPARSE, FrameLayout, rotation};
use crate::kept_framebuffers::{Freed, KeptFramebuffers};
use crate::{request, screenshot};
use crate::widgets::flat::Flat;
use crate::widgets::{Change, LabelLayers, LayerChange};
use glassdeck_gpu::widgets::rect::Rect;
use glassdeck_widget::caps::Labels;
use glassdeck_widget::{Drawing, Drawn};

const CARD: &str = "/dev/dri/card0";
/// The keyboard's panel; a monitor offering this mode shows exactly what the keyboard would.
const PANEL_MODE: ((u16, u16), u32) = ((1920, 1080), 60);
const PLANE_TYPE_PRIMARY: u64 = 1;
/// Backgrounds at the bottom, key effects over them, then the labels and widgets.
const BACKGROUND_ZPOS: u64 = 0;
const EFFECTS_ZPOS: u64 = 1;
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
        let words = NonNull::new(map.cast::<u32>()).context("the key layer was mapped at address 0")?;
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

/// The key layer: widgets and the labels over them, double-buffered so a frame is never drawn into the
/// buffer on screen.
struct KeyLayer {
    plane: plane::Handle,
    fb_id: property::Handle,
    buffers: [Surface; 2],
    front: usize,
    size: (u32, u32),
    /// The primary plane can't turn, so labels are drawn already turned when the panel is.
    turned: bool,
}

impl KeyLayer {
    /// What's on screen, the right way up. Nothing draws into that buffer until it's off screen.
    fn on_screen(&mut self) -> Vec<u32> {
        let (width, rows) = (self.size.0 as usize, self.size.1 as usize);
        let surface = &mut self.buffers[self.front];
        let stride = surface.stride;
        let mut pixels: Vec<u32> = surface.pixels.words().chunks(stride).take(rows).flat_map(|row| &row[..width]).copied().collect();
        if self.turned {
            pixels.reverse();
        }
        pixels
    }
}

/// The key layer's latest content, kept by the CPU when it draws the widgets: each buffer lists the
/// regions it lacks, copied in before it goes on screen.
struct Mirror {
    pixels: Vec<u32>,
    stale: [Vec<Rect>; 2],
}

impl Mirror {
    fn new(pixels: Vec<u32>) -> Self {
        Self { pixels, stale: [Vec::new(), Vec::new()] }
    }

    /// Replaces what's `at` on `keys` with `pixels`, as premultiplied ARGB.
    fn write(&mut self, keys: &KeyLayer, at: Rect, mut pixels: Vec<u32>) -> Result<()> {
        let size = keys.size;
        ensure!(Rect::of_size(size).contains(at) && pixels.len() as u64 == at.pixels(), "{} pixels at {at:?} don't fit on the {size:?} key layer", pixels.len());
        let region = if keys.turned {
            // A half turn puts the pixels in reverse, at the mirrored position.
            pixels.reverse();
            at.turned(size)
        } else {
            at
        };
        for (row, pixels) in pixels.chunks_exact(region.w as usize).enumerate() {
            let start = (region.y as usize + row) * size.0 as usize + region.x as usize;
            self.pixels[start..start + pixels.len()].copy_from_slice(pixels);
        }
        for stale in &mut self.stale {
            stale.push(region);
        }
        Ok(())
    }

    /// Brings buffer `index` of a key layer `width` wide up to date.
    fn fill(&mut self, width: u32, index: usize, surface: &mut Surface) {
        let regions = std::mem::take(&mut self.stale[index]);
        let stride = surface.stride;
        let words = surface.pixels.words();
        for region in regions {
            for row in region.y as usize..(region.y + region.h) as usize {
                let (x, w) = (region.x as usize, region.w as usize);
                let from = row * width as usize + x;
                words[row * stride + x..][..w].copy_from_slice(&self.pixels[from..from + w]);
            }
        }
    }
}

/// Draws the whole key layer with the GPU: widgets, with the labels over them.
fn paint_on_gpu(card: &Card, surfaces: &[Surface; 2], screen: (u32, u32), turned: bool) -> Result<WidgetPainter> {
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
    WidgetPainter::new([export(&surfaces[0])?, export(&surfaces[1])?], Rect::of_size(screen), turned)
}

/// What draws the widgets
enum Widgets {
    Gpu(WidgetPainter),
    /// On the key layer, with the labels
    Cpu { flat: Flat, mirror: Mirror },
}

/// Puts what's now in each of the key layer's `changed` parts on it.
fn show_flat(mirror: &mut Mirror, keys: &KeyLayer, flat: &Flat, changed: impl IntoIterator<Item = Rect>) -> Result<()> {
    for part in changed {
        mirror.write(keys, part, flat.blended(part))?;
    }
    Ok(())
}

/// A layer's properties, for atomic commits: the background's or the key effects'.
#[derive(Clone)]
struct PicturePlane {
    handle: plane::Handle,
    fb_id: property::Handle,
    crtc_id: property::Handle,
    src: [property::Handle; 4],
    dst: [property::Handle; 4],
    rotation: property::Handle,
    color_encoding: property::Handle,
    color_range: property::Handle,
}

/// Drives the screen directly: every background is on the video layer, which reads compressed pictures
/// (decoded ones from the decoder's own buffers, turned by the layer, and renderers' drawn turned), key
/// effects are over it on their own layer, and the key labels sit on the primary plane above both, blended
/// by the display controller. Pictures go up with non-blocking atomic commits; the flip event says when
/// each reached the screen.
pub struct Compositor {
    card: Arc<Card>,
    crtc: crtc::Handle,
    background: PicturePlane,
    effects: PicturePlane,
    /// Whether the video layer took a test commit of each layout of decoded picture
    showable: HashMap<FrameLayout, bool>,
    size: (u32, u32),
    applied_color: Option<Color>,
    scanout: Scanout,
    pictures: HashMap<u64, Picture>,
    /// Framebuffers made for decoded pictures, kept per decoder buffer; shared buffers keep theirs for their whole life.
    decoded: KeptFramebuffers<BufferHandle, FrameLayout, framebuffer::Handle>,
    outcomes: Vec<Outcome>,
    keys: KeyLayer,
    back_buffer: BackBuffer<OwnedFd>,
    widgets: Widgets,
    label_layers: LabelLayers,
    doorbell: Arc<Doorbell>,
    rotation: PanelRotation,
    /// From the display mode
    vblank_every: Duration,
    /// When the last flip happened, on CLOCK_MONOTONIC
    last_vblank: Option<Duration>,
    /// The vblank the commit in flight is for, unless it went at once
    in_flight_for: Option<Duration>,
    tally: CommitTally,
}

impl Compositor {
    pub fn open(labels: Option<Labels>, rotation: PanelRotation) -> Result<Self> {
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
            .context("the display driver doesn't support universal planes")?;
        card.set_client_capability(ClientCapability::Atomic, true)
            .context("the display driver doesn't support atomic modesetting")?;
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
            None => *resources.filter_crtcs(encoder.possible_crtcs()).first().context("no CRTC works with the display")?,
        };
        let size = (mode.size().0 as u32, mode.size().1 as u32);

        let Planes { labels: label_plane, background, effects } = pick_planes(&card, &resources, crtc)?;
        for (plane, zpos) in [(background, BACKGROUND_ZPOS), (effects, EFFECTS_ZPOS), (label_plane, LABELS_ZPOS)] {
            card.set_property(plane, property_handle(&card, plane, "zpos")?, zpos).with_context(|| format!("setting the position of plane {plane:?}"))?;
        }

        let turned = rotation == PanelRotation::Turned180;
        let mut image = match &labels {
            Some(labels) => Overlay::build(labels, size.0 as usize, size.1 as usize).premultiplied_argb(),
            None => vec![0; size.0 as usize * size.1 as usize],
        };
        let starting_labels = labels.map(|labels| Overlay::all_key_labels(&labels, size.0 as usize, size.1 as usize)).unwrap_or_default();
        if turned {
            image.reverse();
        }
        let buffers = [Surface::new(&card, size, &image)?, Surface::new(&card, size, &image)?];
        let widgets = match paint_on_gpu(&card, &buffers, size, turned) {
            Ok(painter) => {
                println!("Widgets: drawn by the GPU with Murrine");
                Widgets::Gpu(painter)
            }
            Err(e) => {
                eprintln!("error: widgets are drawn by the CPU: {e:#}");
                Widgets::Cpu { flat: Flat::default(), mirror: Mirror::new(image) }
            }
        };
        card.set_crtc(crtc, Some(buffers[0].fb), (0, 0), &[connector.handle()], Some(mode))
            .context("setting the display mode")?;
        let keys = KeyLayer {
            plane: label_plane,
            fb_id: property_handle(&card, label_plane, "FB_ID")?,
            buffers,
            front: 0,
            size,
            turned,
        };
        println!("Display: {}x{}@{} via CRTC {crtc:?}, backgrounds on plane {background:?}, key effects on plane {effects:?}", size.0, size.1, mode.vrefresh());

        let mut compositor = Self {
            background: PicturePlane::find(&card, background)?,
            effects: PicturePlane::find(&card, effects)?,
            showable: HashMap::new(),
            card: Arc::new(card),
            crtc,
            size,
            applied_color: None,
            scanout: Scanout::BLANK,
            pictures: HashMap::new(),
            decoded: KeptFramebuffers::new(),
            outcomes: Vec::new(),
            keys,
            back_buffer: BackBuffer::Drawn,
            widgets,
            label_layers: LabelLayers::default(),
            doorbell: Arc::new(Doorbell::new()?),
            rotation,
            vblank_every: vblank_every(mode.clock(), mode.hsync().2, mode.vsync().2).context("the display mode has no pixel clock")?,
            last_vblank: None,
            in_flight_for: None,
            tally: CommitTally::default(),
        };
        // The buffers already show these labels; as layers, every redraw keeps them over the widgets.
        compositor.change_key_layer(starting_labels)?;
        Ok(compositor)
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
        self.apply(Event::Submitted(token), None)
    }

    /// Hands over a key effect picture without waiting, as `submit` does a background's.
    pub fn submit_effect(&mut self, picture: Picture, token: u64) -> Result<()> {
        ensure!(matches!(picture, Picture::Shared(_)), "a key effect picture must come from a renderer");
        self.pictures.insert(token, picture);
        self.apply(Event::EffectsSubmitted(token), None)
    }

    /// Takes the key effect layer off the screen until the next effect picture.
    pub fn effects_off(&mut self) -> Result<()> {
        self.apply(Event::EffectsOff, None)
    }

    /// Whether the video layer takes decoded pictures laid out like this one. Each layout gets one test
    /// commit, and if it's refused, its pictures are dropped, with the reason in the log.
    fn can_show(&mut self, picture: &super::mpp::Picture) -> Result<bool> {
        if let Some(&known) = self.showable.get(&picture.layout) {
            return Ok(known);
        }
        let (handle, fb) = self.decoded_framebuffer(picture)?;
        let tested = self.card.atomic_commit(AtomicCommitFlags::TEST_ONLY, self.video_layer_request(fb, &picture.layout));
        if self.decoded.get(handle, picture.layout).is_none() {
            self.card.destroy_framebuffer(fb).context("freeing a test framebuffer")?;
            self.close_unless_kept(handle)?;
        }
        match &tested {
            Ok(()) => println!("Video: the display shows {:?}", picture.layout),
            Err(e) => eprintln!("error: the display doesn't support {:?}, so its pictures aren't shown: {e}", picture.layout),
        }
        self.showable.insert(picture.layout, tested.is_ok());
        Ok(tested.is_ok())
    }

    /// Puts changes on the key layer: its back buffer is drawn now if it's free, and goes up once drawn.
    pub fn show_changes(&mut self, changes: Vec<Change>) -> Result<()> {
        self.change_key_layer(changes)?;
        self.back_buffer_event(back_buffer::Event::LooksChanged)?;
        self.draw_back_buffer()
    }

    /// Starts drawing the key layer's back buffer, if looks changed and the scanout isn't holding it.
    fn draw_back_buffer(&mut self) -> Result<()> {
        if !self.back_buffer.is_behind() || self.scanout.holds_back_buffer() {
            return Ok(());
        }
        let back = 1 - self.keys.front;
        let done = match &mut self.widgets {
            Widgets::Gpu(painter) => painter.draw(back)?,
            Widgets::Cpu { mirror, .. } => {
                mirror.fill(self.keys.size.0, back, &mut self.keys.buffers[back]);
                None
            }
        };
        self.back_buffer_event(back_buffer::Event::DrawStarted(done))
    }

    /// Hands the key layer's back buffer to the scanout once the GPU has drawn it, and checks that worked.
    fn finish_back_buffer(&mut self) -> Result<()> {
        let Some(done) = self.back_buffer.drawing() else { return Ok(()) };
        if !signalled(done)? {
            return Ok(());
        }
        if let Widgets::Gpu(painter) = &mut self.widgets {
            painter.check()?;
        }
        self.back_buffer_event(back_buffer::Event::DrawFinished)
    }

    fn back_buffer_event(&mut self, event: back_buffer::Event<OwnedFd>) -> Result<()> {
        let (next, show) = back_buffer::step(std::mem::replace(&mut self.back_buffer, BackBuffer::Drawn), event)?;
        self.back_buffer = next;
        if show.is_some() {
            self.apply(Event::KeysChanged, None)?;
        }
        Ok(())
    }

    /// Widgets and labels are layers alike, labels on top, so a widget under a key never covers its label.
    fn change_key_layer(&mut self, changes: Vec<Change>) -> Result<()> {
        for change in changes {
            match (&mut self.widgets, self.label_layers.layer_change(change)) {
                (Widgets::Gpu(painter), LayerChange::Put { layer, at, look }) => {
                    // One bad widget isn't drawn, and the rest still are.
                    if let Err(e) = painter.put(layer, at, look) {
                        eprintln!("error: couldn't draw a widget or label: {e:#}");
                        painter.remove(layer);
                    }
                }
                (Widgets::Gpu(painter), LayerChange::Remove { layer }) => painter.remove(layer),
                (Widgets::Cpu { flat, mirror }, LayerChange::Put { layer, at, look }) => {
                    let Drawn::Pixels(pixels) = look else { bail!("the key layer can only show pixels, not a scene") };
                    let before = flat.put(layer, at, pixels)?;
                    show_flat(mirror, &self.keys, flat, before.into_iter().chain([at]))?;
                }
                (Widgets::Cpu { flat, mirror }, LayerChange::Remove { layer }) => {
                    let before = flat.remove(layer);
                    show_flat(mirror, &self.keys, flat, before)?;
                }
            }
        }
        Ok(())
    }

    /// Commits everything waiting for the next vblank once its deadline has come.
    pub fn commit_when_due(&mut self) -> Result<()> {
        if !self.scanout.waits_for_deadline() {
            return Ok(());
        }
        let now = monotonic_now();
        let next = next_commit(now, self.last_vblank, self.vblank_every);
        if next.at > now {
            return Ok(());
        }
        self.in_flight_for = next.for_vblank;
        self.apply(Event::Deadline, None)
    }

    /// How the commits flipped since the last call went.
    pub fn take_commit_summary(&mut self) -> Option<String> {
        std::mem::take(&mut self.tally).summary()
    }

    /// Collects finished page flips and what became of every picture since the last call, and moves the
    /// key layer's back buffer along.
    pub fn poll(&mut self) -> Result<Vec<Outcome>> {
        self.read_events()?;
        self.finish_back_buffer()?;
        self.draw_back_buffer()?;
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
                    self.tally = self.tally.flipped(flip.duration, self.in_flight_for.take(), self.vblank_every);
                    self.last_vblank = Some(flip.duration);
                    self.apply(Event::FlipDone, Some(flip.duration))?;
                }
            }
        }
        Ok(())
    }

    /// `flipped`: when the flip that `event` reports happened, on CLOCK_MONOTONIC.
    fn apply(&mut self, event: Event, flipped: Option<Duration>) -> Result<()> {
        let (next, effects) = step(self.scanout, event)?;
        self.scanout = next;
        for effect in effects {
            match effect {
                Effect::Commit(update) => self.commit(update)?,
                Effect::Presented(token) => {
                    let flipped = flipped.context("a picture was shown without a page flip")?;
                    if let Some(Picture::Shared(picture)) = self.pictures.get(&token) {
                        picture.shown(flipped, self.vblank_every);
                    }
                    self.outcomes.push(Outcome::Presented { token, at_us: flip_wall_time_us(flipped) });
                }
                Effect::Release(token) => {
                    let picture = self.pictures.remove(&token).context("released a picture that was never submitted")?;
                    if let Picture::Decoded(_) = picture {
                        for Freed { fb, handle } in self.decoded.released(token)? {
                            self.card.destroy_framebuffer(fb).context("freeing a decoded picture's framebuffer")?;
                            if let Some(handle) = handle {
                                self.card.close_buffer(handle).context("closing a decoded picture's buffer")?;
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
        let mut parts: Vec<(String, AtomicModeReq)> = Vec::new();
        let mut request = match update.background {
            Some(token) => {
                let request = self.background_request(token)?;
                parts.push((format!("the background ({})", self.framebuffer_of(token)), request.clone()));
                request
            }
            None => AtomicModeReq::new(),
        };
        match update.effects {
            Some(EffectsChange::Show(token)) => {
                let Some(Picture::Shared(shared)) = self.pictures.get(&token) else { bail!("committing a key effect picture that was never submitted") };
                let buffer = &shared.buffer;
                let mut part = AtomicModeReq::new();
                for request in [&mut request, &mut part] {
                    self.effects.add_to(request, self.crtc, self.size, &PlacedPicture::whole(buffer));
                }
                parts.push((format!("key effects ({})", self.framebuffer_of(token)), part));
            }
            Some(EffectsChange::Off) => {
                let mut part = AtomicModeReq::new();
                self.effects.hide(&mut part);
                self.effects.hide(&mut request);
                parts.push(("key effects off".into(), part));
            }
            None => {}
        }
        if update.keys {
            let fb = self.keys.buffers[1 - self.keys.front].fb;
            request.add_property(self.keys.plane, self.keys.fb_id, Value::Framebuffer(Some(fb)));
            let mut part = AtomicModeReq::new();
            part.add_property(self.keys.plane, self.keys.fb_id, Value::Framebuffer(Some(fb)));
            parts.push((format!("the key layer (framebuffer {})", u32::from(fb)), part));
        }
        let whole_request = request.clone();
        let committed = self.card.atomic_commit(AtomicCommitFlags::NONBLOCK | AtomicCommitFlags::PAGE_FLIP_EVENT, request);
        committed.with_context(|| format!("committing to the display, which then says: {}", self.test_each(&parts, whole_request)))
    }

    /// The framebuffer for `picture`'s decoder buffer, kept or new, and the handle the buffer was imported
    /// as. Importing a buffer already imported gives its open handle again.
    fn decoded_framebuffer(&self, picture: &super::mpp::Picture) -> Result<(BufferHandle, framebuffer::Handle)> {
        let handle = self.card.prime_fd_to_buffer(picture.dma_buf()).context("importing the decoded picture")?;
        if let Some(fb) = self.decoded.get(handle, picture.layout) {
            return Ok((handle, fb));
        }
        match self.card.add_planar_framebuffer(&Afbc { layout: picture.layout, handle }, FbCmd2Flags::MODIFIERS) {
            Ok(fb) => Ok((handle, fb)),
            Err(e) => {
                self.close_unless_kept(handle)?;
                Err(e).context("wrapping the decoded picture in a framebuffer")
            }
        }
    }

    fn close_unless_kept(&self, handle: BufferHandle) -> Result<()> {
        if self.decoded.holds(handle) {
            return Ok(());
        }
        self.card.close_buffer(handle).context("closing an imported picture")
    }

    /// Which framebuffer the picture `token` is in, for messages.
    fn framebuffer_of(&self, token: u64) -> String {
        let fb = match self.pictures.get(&token) {
            Some(Picture::Shared(shared)) => Some(shared.buffer.fb),
            Some(Picture::Decoded(_)) => self.decoded.framebuffer_of(token),
            None => None,
        };
        fb.map_or_else(|| format!("picture {token}, with no framebuffer"), |fb| format!("picture {token}, framebuffer {}", u32::from(fb)))
    }

    /// After a commit is refused: whether each of its parts would be taken by itself, and the whole again.
    fn test_each(&self, parts: &[(String, AtomicModeReq)], whole_request: AtomicModeReq) -> String {
        let test = |request: AtomicModeReq| match self.card.atomic_commit(AtomicCommitFlags::TEST_ONLY, request) {
            Ok(()) => "takes it".to_owned(),
            Err(e) => format!("refuses it ({e})"),
        };
        let mut said: Vec<String> = parts.iter().map(|(part, request)| format!("{part} alone: {}", test(request.clone()))).collect();
        said.push(format!("all of it again: {}", test(whole_request)));
        said.join("; ")
    }

    /// The picture on the background layer: a decoded one turned there with the panel, and a renderer's
    /// as it was drawn, turned already.
    fn background_request(&mut self, token: u64) -> Result<AtomicModeReq> {
        let picture = self.pictures.get(&token).context("committing a picture that was never submitted")?;
        match picture {
            Picture::Decoded(decoded) => {
                let (handle, fb) = self.decoded_framebuffer(decoded)?;
                let (layout, color) = (decoded.layout, decoded.color());
                self.decoded.committed(token, handle, layout, fb);
                let mut request = self.video_layer_request(fb, &layout);
                if self.applied_color != Some(color) {
                    let (encoding, range) = color_names(color);
                    let encoding = enum_value(&self.card, self.background.color_encoding, encoding)?;
                    let range = enum_value(&self.card, self.background.color_range, range)?;
                    request.add_property(self.background.handle, self.background.color_encoding, Value::Unknown(encoding));
                    request.add_property(self.background.handle, self.background.color_range, Value::Unknown(range));
                    println!("Video color: {color:?}");
                    self.applied_color = Some(color);
                }
                Ok(request)
            }
            Picture::Shared(shared) => {
                let buffer = &shared.buffer;
                Ok(self.background.show(self.crtc, self.size, &PlacedPicture::whole(buffer)))
            }
        }
    }

    /// A decoded picture on the background layer, turned with the panel.
    fn video_layer_request(&self, fb: framebuffer::Handle, layout: &FrameLayout) -> AtomicModeReq {
        let turned = rotation(self.rotation == PanelRotation::Turned180);
        self.background.show(self.crtc, self.size, &PlacedPicture { fb, source: layout.source(), size: layout.size(), rotation: turned })
    }

    /// Saves what the panel shows, every layer included, if a screenshot was asked for. A display without a
    /// writeback output only gives the key layer.
    pub fn answer_screenshot(&mut self) {
        match request::take(Path::new(screenshot::REQUEST)) {
            Ok(false) => return,
            Ok(true) => {}
            Err(e) => return eprintln!("error: couldn't take a screenshot: {e:#}"),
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

    /// Lets a renderer on the keyboard hand over scanout buffers for the background from another thread.
    pub fn registrar(&self) -> Registrar {
        Registrar { card: Arc::clone(&self.card), crtc: self.crtc, plane: self.background.clone(), screen: self.size, rotation: self.rotation }
    }

    /// The same, for the key effect layer.
    pub fn effects_registrar(&self) -> Registrar {
        Registrar { card: Arc::clone(&self.card), crtc: self.crtc, plane: self.effects.clone(), screen: self.size, rotation: self.rotation }
    }

    /// What rings to wake `wait`: a new picture or new changes.
    pub fn doorbell(&self) -> Arc<Doorbell> {
        Arc::clone(&self.doorbell)
    }

    /// Sleeps until a page flip finishes, the doorbell rings, the GPU finishes the key layer, `timeout`
    /// passes, or what waits is due.
    pub fn wait(&mut self, timeout: Duration) -> Result<()> {
        let timeout = if self.scanout.waits_for_deadline() {
            let now = monotonic_now();
            timeout.min(next_commit(now, self.last_vblank, self.vblank_every).at.saturating_sub(now))
        } else {
            timeout
        };
        let timeout = Timespec::try_from(timeout).context("the compose loop's wait is too long")?;
        let mut fds = vec![PollFd::new(&*self.card, PollFlags::IN), PollFd::new(&*self.doorbell, PollFlags::IN)];
        fds.extend(self.back_buffer.drawing().map(|done| PollFd::new(done, PollFlags::IN)));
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
            Widgets::Cpu { .. } => Drawing::Cpu,
        }
    }

    pub fn is_open(&self) -> bool {
        true
    }

    pub fn set_status(&mut self, _status: &str) {}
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
    plane: PicturePlane,
    screen: (u32, u32),
    rotation: PanelRotation,
}

impl Registrar {
    /// How renderers draw: turned with the panel, so their pictures go up as they are.
    pub fn rotation(&self) -> PanelRotation {
        self.rotation
    }

    /// Imports the buffer and checks with a test-only commit that its layer can show it.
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
        let request = self.plane.show(self.crtc, self.screen, &PlacedPicture::whole(&buffer));
        self.card
            .atomic_commit(AtomicCommitFlags::TEST_ONLY, request)
            .context("the layer cannot show this buffer")?;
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
    background: plane::Handle,
    effects: plane::Handle,
}

/// Labels go on the primary plane, which takes linear ARGB. Backgrounds go on the video layer, which takes
/// compressed 8-bit 4:2:0 (`YU08`) and RGB, and can turn them. Key effects go on the layer that takes
/// NV12 and plain ARGB, and blends it premultiplied.
fn pick_planes(card: &Card, resources: &drm::control::ResourceHandles, crtc: crtc::Handle) -> Result<Planes> {
    let (mut labels, mut background, mut effects) = (None, None, None);
    for handle in card.plane_handles()? {
        let info = card.get_plane(handle)?;
        if !resources.filter_crtcs(info.possible_crtcs()).contains(&crtc) {
            continue;
        }
        let primary = property_value(card, handle, "type")? == PLANE_TYPE_PRIMARY;
        let formats = info.formats();
        if primary && formats.contains(&(DrmFourcc::Argb8888 as u32)) {
            labels.get_or_insert(handle);
        } else if !primary && formats.contains(&(DrmFourcc::Yuv420_8bit as u32)) {
            background.get_or_insert(handle);
        } else if !primary && formats.contains(&(DrmFourcc::Nv12 as u32)) && formats.contains(&(DrmFourcc::Argb8888 as u32)) {
            effects.get_or_insert(handle);
        }
    }
    Ok(Planes {
        labels: labels.context("the primary plane cannot show ARGB labels")?,
        background: background.context("no plane can show compressed pictures")?,
        effects: effects.context("no plane can show key effects")?,
    })
}

/// The `source` part of `fb`, which is `size` big, turned by `rotation`.
struct PlacedPicture {
    fb: framebuffer::Handle,
    source: [u64; 4],
    size: (u32, u32),
    rotation: u64,
}

impl PlacedPicture {
    /// All of `buffer`, the right way up.
    fn whole(buffer: &SharedBuffer) -> Self {
        Self { fb: buffer.fb, source: whole(buffer.size), size: buffer.size, rotation: rotation(false) }
    }
}

impl PicturePlane {
    /// The request that puts `picture` on this plane, scaled to fit the screen.
    fn show(&self, crtc: crtc::Handle, screen: (u32, u32), picture: &PlacedPicture) -> AtomicModeReq {
        let mut request = AtomicModeReq::new();
        self.add_to(&mut request, crtc, screen, picture);
        request
    }

    /// The same, added to `request`.
    fn add_to(&self, request: &mut AtomicModeReq, crtc: crtc::Handle, screen: (u32, u32), picture: &PlacedPicture) {
        let &PlacedPicture { fb, source, size, rotation } = picture;
        request.add_property(self.handle, self.fb_id, Value::Framebuffer(Some(fb)));
        request.add_property(self.handle, self.crtc_id, Value::CRTC(Some(crtc)));
        for (property, value) in self.src.iter().zip(source) {
            request.add_property(self.handle, *property, Value::UnsignedRange(value));
        }
        request.add_property(self.handle, self.rotation, Value::Bitmask(rotation));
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
    wall_time_us(flipped.as_micros() as u64, monotonic_now().as_micros() as u64, unix_micros())
}

/// The clock page flips are timed by.
/// Whether a GPU fence has signalled, without waiting.
fn signalled(fence: &OwnedFd) -> Result<bool> {
    let mut fds = [PollFd::new(fence, PollFlags::IN)];
    match rustix::event::poll(&mut fds, Some(&Timespec { tv_sec: 0, tv_nsec: 0 })) {
        Ok(ready) => Ok(ready > 0),
        Err(Errno::INTR) => Ok(false),
        Err(e) => Err(e).context("checking whether the GPU drew the key layer"),
    }
}

fn monotonic_now() -> Duration {
    let now = clock_gettime(ClockId::Monotonic);
    Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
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
