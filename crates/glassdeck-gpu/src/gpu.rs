//! The GPU through GBM and EGL, with no window: scanout buffers from GBM, each made a GLES
//! framebuffer through a dma-buf EGLImage. libgbm and libEGL load at run time, so the cross-build
//! needs neither.

use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};

use anyhow::{Context, Result, anyhow, ensure};
use glassdeck_proto::compositor::BufferLayout;
use glow::HasContext;
use khronos_egl as egl;
use murrine::framebuffer::{AFBC_MODIFIER, AfbcLayout};

const DISPLAY_DRIVER: &str = "rockchip";
/// What a scanout buffer holds: opaque for a background, with alpha for a layer over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferFormat {
    Xrgb8888,
    Argb8888,
}

impl BufferFormat {
    fn fourcc(self) -> u32 {
        match self {
            Self::Xrgb8888 => u32::from_le_bytes(*b"XR24"),
            Self::Argb8888 => u32::from_le_bytes(*b"AR24"),
        }
    }
}

const GBM_BO_USE_SCANOUT: u32 = 1 << 0;
const GBM_BO_USE_RENDERING: u32 = 1 << 2;
const DRM_FORMAT_MOD_INVALID: u64 = 0x00ff_ffff_ffff_ffff;
const EGL_PLATFORM_GBM_KHR: egl::Enum = 0x31D7;
const EGL_LINUX_DMA_BUF_EXT: egl::Enum = 0x3270;
const EGL_LINUX_DRM_FOURCC_EXT: egl::Attrib = 0x3271;
const EGL_DMA_BUF_PLANE0_FD_EXT: egl::Attrib = 0x3272;
const EGL_DMA_BUF_PLANE0_OFFSET_EXT: egl::Attrib = 0x3273;
const EGL_DMA_BUF_PLANE0_PITCH_EXT: egl::Attrib = 0x3274;
const EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT: egl::Attrib = 0x3443;
const EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT: egl::Attrib = 0x3444;

const EGL_SYNC_NATIVE_FENCE_ANDROID: egl::Enum = 0x3144;

type ImageTargetRenderbuffer = unsafe extern "C" fn(target: u32, image: *const c_void);
type DupNativeFenceFd = unsafe extern "C" fn(display: *mut c_void, sync: *mut c_void) -> i32;

/// The few libgbm calls we make.
struct Gbm {
    _lib: libloading::Library,
    create_device: unsafe extern "C" fn(fd: i32) -> *mut c_void,
    bo_create: unsafe extern "C" fn(device: *mut c_void, width: u32, height: u32, format: u32, flags: u32) -> *mut c_void,
    bo_get_fd: unsafe extern "C" fn(bo: *mut c_void) -> i32,
    bo_get_stride: unsafe extern "C" fn(bo: *mut c_void) -> u32,
    bo_get_offset: unsafe extern "C" fn(bo: *mut c_void, plane: i32) -> u32,
    bo_get_modifier: unsafe extern "C" fn(bo: *mut c_void) -> u64,
    bo_get_format: unsafe extern "C" fn(bo: *mut c_void) -> u32,
    /// Not in every libgbm
    bo_create_with_modifiers: Option<BoCreateWithModifiers>,
}

type QueryDmaBufModifiers =
    unsafe extern "C" fn(display: *mut c_void, format: i32, max: i32, modifiers: *mut u64, external_only: *mut u32, count: *mut i32) -> u32;

type BoCreateWithModifiers = unsafe extern "C" fn(device: *mut c_void, width: u32, height: u32, format: u32, modifiers: *const u64, count: u32) -> *mut c_void;

impl Gbm {
    fn load() -> Result<Self> {
        // SAFETY: libgbm's initialisers have no preconditions.
        let lib = unsafe { libloading::Library::new("libgbm.so.1") }.context("loading libgbm")?;
        macro_rules! symbol {
            ($name:literal) => {
                // SAFETY: the field's type is the function's C signature from gbm.h.
                *unsafe { lib.get(concat!($name, "\0").as_bytes()) }.context(concat!("libgbm has no ", $name))?
            };
        }
        Ok(Self {
            create_device: symbol!("gbm_create_device"),
            bo_create: symbol!("gbm_bo_create"),
            bo_get_fd: symbol!("gbm_bo_get_fd"),
            bo_get_stride: symbol!("gbm_bo_get_stride"),
            bo_get_offset: symbol!("gbm_bo_get_offset"),
            bo_get_modifier: symbol!("gbm_bo_get_modifier"),
            bo_get_format: symbol!("gbm_bo_get_format"),
            // SAFETY: when present, it has this C signature from gbm.h.
            bo_create_with_modifiers: unsafe { lib.get::<BoCreateWithModifiers>(b"gbm_bo_create_with_modifiers\0") }.ok().map(|f| *f),
            _lib: lib,
        })
    }
}

struct Card(File);

impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl drm::Device for Card {}
impl drm::control::Device for Card {}

/// The display card: GBM on it allocates buffers the display can scan out.
fn open_display_card() -> Result<Card> {
    for entry in fs::read_dir("/dev/dri").context("listing /dev/dri")? {
        let path = entry?.path();
        if !path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("card")) {
            continue;
        }
        let card = Card(OpenOptions::new().read(true).write(true).open(&path).with_context(|| format!("opening {}", path.display()))?);
        if drm::Device::get_driver(&card).is_ok_and(|d| d.name() == std::ffi::OsStr::new(DISPLAY_DRIVER)) {
            return Ok(card);
        }
    }
    Err(anyhow!("no {DISPLAY_DRIVER} display card in /dev/dri"))
}

pub struct Gpu {
    gbm: Gbm,
    device: *mut c_void,
    _card: Card,
    egl: egl::DynamicInstance<egl::EGL1_5>,
    display: egl::Display,
    pub gl: glow::Context,
    image_target_renderbuffer: ImageTargetRenderbuffer,
    /// `None` without EGL_ANDROID_native_fence_sync
    dup_native_fence_fd: Option<DupNativeFenceFd>,
}

/// A buffer as the display driver sees it, for `display_wraps`.
struct Wrapped {
    layout: BufferLayout,
    handle: drm::buffer::Handle,
}

impl drm::buffer::PlanarBuffer for Wrapped {
    fn size(&self) -> (u32, u32) {
        (self.layout.width, self.layout.height)
    }

    fn format(&self) -> drm::buffer::DrmFourcc {
        drm::buffer::DrmFourcc::try_from(self.layout.fourcc).unwrap_or(drm::buffer::DrmFourcc::Xrgb8888)
    }

    fn modifier(&self) -> Option<drm::buffer::DrmModifier> {
        Some(drm::buffer::DrmModifier::from(self.layout.modifier))
    }

    fn pitches(&self) -> [u32; 4] {
        [self.layout.stride, 0, 0, 0]
    }

    fn handles(&self) -> [Option<drm::buffer::Handle>; 4] {
        [Some(self.handle), None, None, None]
    }

    fn offsets(&self) -> [u32; 4] {
        [self.layout.offset, 0, 0, 0]
    }
}

/// A scanout buffer only Murrine draws into: in its compressed layout (`AFBC_MODIFIER`), the only RGB
/// layout the video layer takes, or plain, for the key effect layer. GL has no framebuffer for it.
pub struct DisplayBuffer {
    pub dma_buf: OwnedFd,
    pub layout: BufferLayout,
}

/// A scanout buffer the GPU draws into.
pub struct Target {
    pub dma_buf: OwnedFd,
    pub layout: BufferLayout,
    pub framebuffer: glow::Framebuffer,
}

impl Gpu {
    pub fn open() -> Result<Self> {
        let card = open_display_card()?;
        let gbm = Gbm::load()?;
        // SAFETY: the card fd outlives the device, both living in this struct.
        let device = unsafe { (gbm.create_device)(card.0.as_raw_fd()) };
        ensure!(!device.is_null(), "GBM can't use the display card");

        // SAFETY: libEGL's loader has no preconditions.
        let egl = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required() }.map_err(|e| anyhow!("loading libEGL 1.5: {e}"))?;
        // SAFETY: `device` is a live gbm_device.
        let display = unsafe { egl.get_platform_display(EGL_PLATFORM_GBM_KHR, device, &[egl::ATTRIB_NONE]) }.context("opening EGL on GBM")?;
        egl.initialize(display).context("initialising EGL")?;
        egl.bind_api(egl::OPENGL_ES_API)?;
        let config = egl
            .choose_first_config(display, &[egl::RENDERABLE_TYPE, egl::OPENGL_ES3_BIT, egl::NONE])?
            .context("EGL offers no GLES 3 config")?;
        let context = egl
            .create_context(display, config, None, &[egl::CONTEXT_MAJOR_VERSION, 3, egl::CONTEXT_MINOR_VERSION, 0, egl::NONE])
            .context("creating a GLES 3.0 context")?;
        egl.make_current(display, None, None, Some(context)).context("using the context with no surface")?;

        let load = |name: &str| egl.get_proc_address(name).map_or(std::ptr::null(), |f| f as *const c_void);
        // SAFETY: the context is current on this thread for the life of the process.
        let gl = unsafe { glow::Context::from_loader_function(load) };
        let target = load("glEGLImageTargetRenderbufferStorageOES");
        ensure!(!target.is_null(), "GLES lacks glEGLImageTargetRenderbufferStorageOES");
        // SAFETY: the pointer is that GL_OES_EGL_image entry point.
        let image_target_renderbuffer = unsafe { std::mem::transmute::<*const c_void, ImageTargetRenderbuffer>(target) };
        let dup = load("eglDupNativeFenceFDANDROID");
        // SAFETY: when present, the pointer is that EGL_ANDROID_native_fence_sync entry point.
        let dup_native_fence_fd = (!dup.is_null()).then(|| unsafe { std::mem::transmute::<*const c_void, DupNativeFenceFd>(dup) });
        Ok(Self { gbm, device, _card: card, egl, display, gl, image_target_renderbuffer, dup_native_fence_fd })
    }

    /// A fence that signals once the GPU has done everything asked of it so far, as a file the display
    /// can wait on, so the CPU needn't. `None` when the driver can't make one.
    pub fn fence(&self) -> Result<Option<OwnedFd>> {
        let Some(dup) = self.dup_native_fence_fd else { return Ok(None) };
        // SAFETY: the context is current; the sync is made, exported and destroyed here.
        unsafe {
            let sync = self.egl.create_sync(self.display, EGL_SYNC_NATIVE_FENCE_ANDROID, &[egl::ATTRIB_NONE]).context("making a GPU fence")?;
            self.gl.flush();
            let fd = dup(self.display.as_ptr(), sync.as_ptr());
            self.egl.destroy_sync(self.display, sync).context("letting go of a GPU fence")?;
            ensure!(fd >= 0, "exporting a GPU fence");
            Ok(Some(OwnedFd::from_raw_fd(fd)))
        }
    }

    pub fn renderer_name(&self) -> String {
        // SAFETY: the context is current.
        unsafe { self.gl.get_parameter_string(glow::RENDERER) }
    }

    pub fn target(&self, width: u32, height: u32, format: BufferFormat) -> Result<Target> {
        // SAFETY: `device` is live; GBM returns null on failure, checked below.
        let bo = unsafe { (self.gbm.bo_create)(self.device, width, height, format.fourcc(), GBM_BO_USE_SCANOUT | GBM_BO_USE_RENDERING) };
        ensure!(!bo.is_null(), "allocating a {width}x{height} scanout buffer");
        self.wrap(bo, width, height)
    }

    /// A scanout buffer for a compressed `width` x `height` picture. ARM's libgbm won't allocate one in
    /// that layout, so it's a linear buffer with enough rows for it.
    pub fn compressed(&self, width: u32, height: u32) -> Result<DisplayBuffer> {
        let size = AfbcLayout::new(width, height)?.size();
        let row = width.checked_mul(4).context("the picture is too wide")?;
        let rows = size.div_ceil(row);
        let fourcc = BufferFormat::Xrgb8888.fourcc();
        // SAFETY: `device` is live; GBM returns null on failure, checked below.
        let bo = unsafe { (self.gbm.bo_create)(self.device, width, rows, fourcc, GBM_BO_USE_SCANOUT | GBM_BO_USE_RENDERING) };
        ensure!(!bo.is_null(), "allocating a scanout buffer for a compressed {width}x{height} picture");
        // SAFETY: `bo` is live; it stays allocated for the life of the process, as the buffer on screen.
        let (fd, stride, offset) = unsafe { ((self.gbm.bo_get_fd)(bo), (self.gbm.bo_get_stride)(bo), (self.gbm.bo_get_offset)(bo, 0)) };
        ensure!(fd >= 0, "exporting the scanout buffer");
        // SAFETY: gbm_bo_get_fd hands us a new descriptor.
        let dma_buf = unsafe { OwnedFd::from_raw_fd(fd) };
        let room = u64::from(stride) * u64::from(rows);
        ensure!(offset == 0 && room >= u64::from(size), "libgbm gave {room} bytes at {offset} for a {size}-byte compressed picture");
        Ok(DisplayBuffer { dma_buf, layout: BufferLayout { width, height, fourcc, stride: row, offset, modifier: AFBC_MODIFIER } })
    }

    /// A plain scanout buffer for Murrine to draw into.
    pub fn plain(&self, width: u32, height: u32, format: BufferFormat) -> Result<DisplayBuffer> {
        // SAFETY: `device` is live; GBM returns null on failure, checked below.
        let bo = unsafe { (self.gbm.bo_create)(self.device, width, height, format.fourcc(), GBM_BO_USE_SCANOUT | GBM_BO_USE_RENDERING) };
        ensure!(!bo.is_null(), "allocating a {width}x{height} scanout buffer");
        let (dma_buf, layout) = self.exported(bo, width, height)?;
        Ok(DisplayBuffer { dma_buf, layout })
    }

    /// A scanout buffer in one of `modifiers`' layouts, which the allocator picks.
    pub fn target_with_modifiers(&self, width: u32, height: u32, format: BufferFormat, modifiers: &[u64]) -> Result<Target> {
        let create = self.gbm.bo_create_with_modifiers.context("libgbm can't allocate by layout: it has no gbm_bo_create_with_modifiers")?;
        let count = u32::try_from(modifiers.len()).context("too many layouts")?;
        // SAFETY: `device` is live and `modifiers` holds `count` layouts; GBM returns null on failure.
        let bo = unsafe { create(self.device, width, height, format.fourcc(), modifiers.as_ptr(), count) };
        ensure!(!bo.is_null(), "libgbm won't allocate a {width}x{height} buffer in any of these layouts");
        self.wrap(bo, width, height)
    }

    /// The layouts EGL imports `format` in, each with whether it can only be read (not drawn into).
    pub fn importable_layouts(&self, format: BufferFormat) -> Result<Vec<(u64, bool)>> {
        let query = self.egl.get_proc_address("eglQueryDmaBufModifiersEXT").context("EGL can't list layouts: no eglQueryDmaBufModifiersEXT")?;
        // SAFETY: the pointer is that EGL_EXT_image_dma_buf_import_modifiers entry point.
        let query = unsafe { std::mem::transmute::<extern "system" fn(), QueryDmaBufModifiers>(query) };
        let (display, fourcc) = (self.display.as_ptr(), format.fourcc() as i32);
        let mut count = 0;
        // SAFETY: with no room given, it only counts.
        ensure!(unsafe { query(display, fourcc, 0, std::ptr::null_mut(), std::ptr::null_mut(), &mut count) } != 0, "EGL won't list its layouts");
        let room = usize::try_from(count).context("EGL counted a negative number of layouts")?;
        let (mut modifiers, mut external_only) = (vec![0u64; room], vec![0u32; room]);
        // SAFETY: both lists have room for `count`.
        ensure!(
            unsafe { query(display, fourcc, count, modifiers.as_mut_ptr(), external_only.as_mut_ptr(), &mut count) } != 0,
            "EGL won't list its layouts"
        );
        Ok(modifiers.into_iter().zip(external_only).take(usize::try_from(count).unwrap_or(0)).map(|(modifier, only)| (modifier, only != 0)).collect())
    }

    /// Whether the display driver takes `target` as a framebuffer, as it is laid out. It's taken and
    /// removed at once, so nothing is shown.
    pub fn display_wraps(&self, target: &Target) -> Result<()> {
        use drm::control::Device as _;
        let handle = self._card.prime_fd_to_buffer(target.dma_buf.as_fd()).context("handing the buffer to the display driver")?;
        let buffer = Wrapped { layout: target.layout, handle };
        let fb = self._card.add_planar_framebuffer(&buffer, drm::control::FbCmd2Flags::MODIFIERS);
        let closed = self._card.close_buffer(handle);
        let fb = fb.context("the display driver won't take it as a framebuffer")?;
        self._card.destroy_framebuffer(fb).context("removing the test framebuffer")?;
        closed.context("closing the buffer's display handle")
    }

    fn wrap(&self, bo: *mut c_void, width: u32, height: u32) -> Result<Target> {
        let (dma_buf, layout) = self.exported(bo, width, height)?;
        self.import(dma_buf, layout)
    }

    /// `bo`'s memory as a dma-buf, and how it's laid out.
    fn exported(&self, bo: *mut c_void, width: u32, height: u32) -> Result<(OwnedFd, BufferLayout)> {
        let gbm = &self.gbm;
        // SAFETY: `bo` is live; it stays allocated for the life of the process, as the buffer on screen.
        let (fd, layout) = unsafe {
            let layout = BufferLayout {
                width,
                height,
                fourcc: (gbm.bo_get_format)(bo),
                stride: (gbm.bo_get_stride)(bo),
                offset: (gbm.bo_get_offset)(bo, 0),
                modifier: (gbm.bo_get_modifier)(bo),
            };
            ((gbm.bo_get_fd)(bo), layout)
        };
        ensure!(fd >= 0, "exporting the scanout buffer");
        // SAFETY: gbm_bo_get_fd hands us a new descriptor.
        Ok((unsafe { OwnedFd::from_raw_fd(fd) }, layout))
    }

    /// Draws into a buffer made elsewhere, such as a display buffer the CPU also writes to.
    pub fn import(&self, dma_buf: OwnedFd, layout: BufferLayout) -> Result<Target> {
        let fd = dma_buf.as_raw_fd();
        let (width, height) = (layout.width, layout.height);
        let mut attribs = vec![
            egl::WIDTH as egl::Attrib,
            width as egl::Attrib,
            egl::HEIGHT as egl::Attrib,
            height as egl::Attrib,
            EGL_LINUX_DRM_FOURCC_EXT,
            layout.fourcc as egl::Attrib,
            EGL_DMA_BUF_PLANE0_FD_EXT,
            fd as egl::Attrib,
            EGL_DMA_BUF_PLANE0_OFFSET_EXT,
            layout.offset as egl::Attrib,
            EGL_DMA_BUF_PLANE0_PITCH_EXT,
            layout.stride as egl::Attrib,
        ];
        if layout.modifier != DRM_FORMAT_MOD_INVALID {
            attribs.extend([
                EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT,
                (layout.modifier & 0xffff_ffff) as egl::Attrib,
                EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT,
                (layout.modifier >> 32) as egl::Attrib,
            ]);
        }
        attribs.push(egl::ATTRIB_NONE);
        // SAFETY: dma-buf imports take no context and no client buffer.
        let image = unsafe {
            self.egl.create_image(
                self.display,
                egl::Context::from_ptr(egl::NO_CONTEXT),
                EGL_LINUX_DMA_BUF_EXT,
                egl::ClientBuffer::from_ptr(std::ptr::null_mut()),
                &attribs,
            )
        }
        .context("importing the scanout buffer into EGL")?;

        let gl = &self.gl;
        // SAFETY: the context is current; every object is checked before use.
        unsafe {
            let renderbuffer = gl.create_renderbuffer().map_err(|e| anyhow!("creating a renderbuffer: {e}"))?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
            (self.image_target_renderbuffer)(glow::RENDERBUFFER, image.as_ptr());
            let framebuffer = gl.create_framebuffer().map_err(|e| anyhow!("creating a framebuffer: {e}"))?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(renderbuffer));
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            ensure!(status == glow::FRAMEBUFFER_COMPLETE, "the scanout buffer isn't a complete framebuffer ({status:#x})");
            Ok(Target { dma_buf, layout, framebuffer })
        }
    }
}
