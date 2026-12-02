//! The display's writeback output, which writes what the panel shows into memory, every layer included.

use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use drm::buffer::{Buffer, DrmFourcc};
use drm::control::atomic::AtomicModeReq;
use drm::control::property::Value;
use drm::control::{AtomicCommitFlags, Device as ControlDevice, ResourceHandle, connector, crtc, framebuffer, property};
use drm::{ClientCapability, Device};
use rustix::event::{PollFd, PollFlags, Timespec};

use super::Card;
use crate::screenshot::as_seen;

const WRITTEN_WITHIN: Duration = Duration::from_secs(1);

/// What the display shows now, as the keyboard is seen, or `None` if it has no writeback output. Writeback
/// outputs are only listed on this connection while it looks, as the panel's own search mustn't find one.
pub fn capture(card: &Card, crtc: crtc::Handle, screen: (u32, u32), turned: bool) -> Result<Option<Vec<u32>>> {
    card.set_client_capability(ClientCapability::WritebackConnectors, true).context("asking to see writeback outputs")?;
    let pictured = Writeback::find(card, crtc).and_then(|found| found.map(|writeback| writeback.picture(card, crtc, screen)).transpose());
    let hidden = card.set_client_capability(ClientCapability::WritebackConnectors, false).context("hiding writeback outputs again");
    let pictured = pictured?;
    hidden?;
    Ok(pictured.map(|pixels| as_seen(pixels, turned)))
}

/// The driver treats taking it off the display as a change of mode, so once used it stays on, writing
/// nothing, until the receiver starts again and sets the mode.
struct Writeback {
    output: connector::Handle,
    crtc: property::Handle,
    fb: property::Handle,
    fence: property::Handle,
}

impl Writeback {
    fn find(card: &Card, display: crtc::Handle) -> Result<Option<Self>> {
        let resources = card.resource_handles()?;
        for &output in resources.connectors() {
            let info = card.get_connector(output, false)?;
            if info.interface() != connector::Interface::Writeback {
                continue;
            }
            let mut on_this_display = false;
            for &encoder in info.encoders() {
                on_this_display |= resources.filter_crtcs(card.get_encoder(encoder)?.possible_crtcs()).contains(&display);
            }
            if on_this_display {
                let named = |name: &str| named_property(card, output, name);
                return Ok(Some(Self {
                    output,
                    crtc: named("CRTC_ID")?,
                    fb: named("WRITEBACK_FB_ID")?,
                    fence: named("WRITEBACK_OUT_FENCE_PTR")?,
                }));
            }
        }
        Ok(None)
    }

    fn picture(&self, card: &Card, display: crtc::Handle, (width, height): (u32, u32)) -> Result<Vec<u32>> {
        let mut buffer = card.create_dumb_buffer((width, height), DrmFourcc::Argb8888, 32).context("allocating the picture")?;
        let written = card.add_framebuffer(&buffer, 32, 32).context("wrapping the picture").and_then(|fb| {
            let written = self.write(card, display, fb);
            card.destroy_framebuffer(fb).context("freeing the picture's framebuffer")?;
            written
        });
        let read = written.and_then(|()| {
            let pitch = buffer.pitch() as usize;
            let mapping = card.map_dumb_buffer(&mut buffer).context("mapping the picture")?;
            let words = mapping
                .chunks_exact(pitch)
                .take(height as usize)
                .flat_map(|row| row[..width as usize * 4].chunks_exact(4).map(|bytes| u32::from_le_bytes(bytes.try_into().expect("4 bytes"))))
                .collect();
            Ok(words)
        });
        card.destroy_dumb_buffer(buffer).context("freeing the picture")?;
        read
    }

    fn write(&self, card: &Card, display: crtc::Handle, fb: framebuffer::Handle) -> Result<()> {
        let attach = |fence: Option<*mut i32>| {
            let mut request = AtomicModeReq::new();
            request.add_property(self.output, self.crtc, Value::CRTC(Some(display)));
            request.add_property(self.output, self.fb, Value::Framebuffer(Some(fb)));
            if let Some(fence) = fence {
                request.add_property(self.output, self.fence, Value::UnsignedRange(fence as u64));
            }
            request
        };
        card.atomic_commit(AtomicCommitFlags::TEST_ONLY, attach(None)).context("the driver won't write back without changing the display's mode")?;
        let mut fence: i32 = -1;
        let committed = card.atomic_commit(AtomicCommitFlags::empty(), attach(Some(&raw mut fence))).context("writing back");
        // SAFETY: the kernel set it to a new fd that nothing else owns, or left it at -1.
        let fence = (fence >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fence) });
        committed?;
        let fence = fence.context("the driver gave no fence for the picture")?;
        let wait = Timespec::try_from(WRITTEN_WITHIN).context("the wait is too long")?;
        let ready = rustix::event::poll(&mut [PollFd::new(&fence.as_fd(), PollFlags::IN)], Some(&wait)).context("waiting for the picture")?;
        ensure!(ready == 1, "the picture wasn't written within {WRITTEN_WITHIN:?}");
        Ok(())
    }
}

fn named_property(card: &Card, handle: impl ResourceHandle, name: &str) -> Result<property::Handle> {
    let properties = card.get_properties(handle)?;
    let (handles, _) = properties.as_props_and_values();
    for &property in handles {
        if card.get_property(property)?.name().to_bytes() == name.as_bytes() {
            return Ok(property);
        }
    }
    bail!("an output has no {name} property")
}
