//! What the receiver tells the key scanner: answers, the key mask and sent keys. The scanner keeps
//! the mask in RAM only, so it goes again whenever the link opens or the scanner restarts.

use std::io::Write;
use std::sync::Mutex;

use anyhow::{Context, Result};
use glassdeck_scanner_proto::hdlc::{self, SERIAL_MAX_PAYLOAD};
use glassdeck_scanner_proto::serial::{KeyMask, SendKey};

#[derive(Default)]
pub struct ScannerOut {
    out: Mutex<Out>,
}

#[derive(Default)]
struct Out {
    port: Option<Box<dyn Write + Send>>,
    mask: KeyMask,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard has a key scanner link"))]
    last_sequence: Option<u32>,
}

impl ScannerOut {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard has a key scanner link"))]
    pub fn connected(&self, port: Box<dyn Write + Send>) -> Result<()> {
        let mut out = self.lock();
        out.port = Some(port);
        out.last_sequence = None;
        let mask = out.mask.encode();
        out.write(&mask).context("sending the key mask")
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard has a key scanner link"))]
    pub fn disconnected(&self) {
        self.lock().port = None;
    }

    /// A key state's sequence number; one that goes back means the scanner restarted and lost the mask.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard has a key scanner link"))]
    pub fn heard(&self, sequence: u32) -> Result<()> {
        let mut out = self.lock();
        let restarted = out.last_sequence.is_some_and(|last| sequence < last);
        out.last_sequence = Some(sequence);
        if !restarted {
            return Ok(());
        }
        let mask = out.mask.encode();
        out.write(&mask).context("sending the key mask again after the key scanner restarted")
    }

    pub fn set_mask(&self, mask: KeyMask) -> Result<()> {
        let mut out = self.lock();
        if out.mask == mask {
            return Ok(());
        }
        out.mask = mask;
        out.write(&mask.encode()).context("sending the key mask")
    }

    pub fn send(&self, key: SendKey) -> Result<()> {
        self.lock().write(&key.encode()).context("sending a key through the key scanner")
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard has a key scanner link"))]
    pub fn answer(&self, payload: &[u8]) -> Result<()> {
        self.lock().write(payload).context("answering the key scanner")
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Out> {
        self.out.lock().expect("scanner output poisoned")
    }
}

impl Out {
    /// Nothing to do while the link is closed: the mask goes when it opens.
    fn write(&mut self, payload: &[u8]) -> Result<()> {
        let Some(port) = &mut self.port else { return Ok(()) };
        let mut wire = [0u8; hdlc::max_encoded_len(SERIAL_MAX_PAYLOAD)];
        let len = hdlc::encode::<SERIAL_MAX_PAYLOAD>(payload, &mut wire).map_err(|e| anyhow::anyhow!("framing it: {e:?}"))?;
        port.write_all(&wire[..len])?;
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use glassdeck_scanner_proto::hdlc::Decoder;
    use glassdeck_scanner_proto::serial::{HostMessage, SentKey};

    use super::*;

    /// What was sent to the key scanner.
    #[derive(Clone, Default)]
    pub(crate) struct Wire(Arc<Mutex<Vec<u8>>>);

    impl Write for Wire {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Wire {
        /// Those since the last time
        pub(crate) fn messages(&self) -> Vec<HostMessage> {
            let mut decoder = Decoder::<SERIAL_MAX_PAYLOAD>::default();
            let bytes = std::mem::take(&mut *self.0.lock().unwrap());
            let mut messages = Vec::new();
            for &b in &bytes {
                if let Some(payload) = decoder.push(b) {
                    messages.push(HostMessage::parse(payload.unwrap()).unwrap());
                }
            }
            messages
        }
    }

    #[test]
    fn the_mask_goes_on_connect_on_change_and_after_a_scanner_restart() {
        let out = ScannerOut::default();
        let mut mask = KeyMask::default();
        mask.layers[0][1] = 4;
        out.set_mask(mask).unwrap();
        let wire = Wire::default();
        out.connected(Box::new(wire.clone())).unwrap();
        assert_eq!(wire.messages(), [HostMessage::Mask(mask)], "kept while the link was closed");

        out.set_mask(mask).unwrap();
        out.heard(10).unwrap();
        out.heard(11).unwrap();
        assert_eq!(wire.messages(), [], "nothing changed");

        out.heard(1).unwrap();
        assert_eq!(wire.messages(), [HostMessage::Mask(mask)]);

        let send = SendKey { key: SentKey::Consumer(0xCD), down: true };
        out.send(send).unwrap();
        assert_eq!(wire.messages(), [HostMessage::Send(send)]);
    }
}
