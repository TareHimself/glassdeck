//! The receiver's own USB function, added beside the stock bridge's while the receiver runs, which
//! carries the Link over USB. The PC finds it by class, subclass and protocol and starts each session
//! with a vendor request.

mod connection;

use std::fmt;

pub use connection::{ReceivePipe, SendPipe, UsbConnection};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsbId {
    pub vendor: u16,
    pub product: u16,
}

impl fmt::Display for UsbId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04x}:{:04x}", self.vendor, self.product)
    }
}

/// The keyboard's USB device: the stock bridge's, with the receiver's function beside garfield's.
pub const KEYBOARD: UsbId = UsbId { vendor: 0x3761, product: 0x0104 };

/// Vendor-specific; subclass 'G' and protocol 'D' tell it from the stock bridge's FF/00/00.
pub const INTERFACE_CLASS: u8 = 0xFF;
pub const INTERFACE_SUBCLASS: u8 = 0x47;
pub const INTERFACE_PROTOCOL: u8 = 0x44;

/// Vendor request to the interface, with no data: end any session and start a new one.
/// Not 0x01: that's the gadget's Microsoft OS descriptor vendor code, which the kernel answers itself.
pub const NEW_SESSION: u8 = 0x47;

/// Windows picks WinUSB for the interface from its Microsoft OS descriptors, and programs open it by
/// this GUID.
pub const DEVICE_INTERFACE_GUID: &str = "{8184EF6B-F0FE-4909-84EA-AAFAC38A073E}";

pub const FULL_SPEED_PACKET: u16 = 64;
pub const HIGH_SPEED_PACKET: u16 = 512;

/// The most one transfer holds, and the size of each end's read buffers.
pub const TRANSFER: usize = 64 * 1024;
/// Transfers going at once each way, so USB always has the next one ready.
pub const IN_FLIGHT: usize = 4;

/// `bytes` as transfers. A read only finishes when it's full or gets a short packet, so a last transfer
/// that fills its packets but not the read needs an empty one after it. The speed isn't known here, so
/// it goes by the smaller full-speed packet. The other side ignores an empty one it didn't need.
fn transfers(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    let needs_empty = bytes.len().is_multiple_of(FULL_SPEED_PACKET.into()) && !bytes.len().is_multiple_of(TRANSFER);
    bytes.chunks(TRANSFER).chain(needs_empty.then_some(&[][..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_last_transfer_that_fills_its_packets_but_not_the_read_needs_an_empty_one() {
        let sizes = |len: usize| transfers(&vec![0; len]).map(<[u8]>::len).collect::<Vec<_>>();
        assert_eq!(sizes(0), [] as [usize; 0]);
        assert_eq!(sizes(63), [63]);
        assert_eq!(sizes(64), [64, 0]);
        assert_eq!(sizes(576), [576, 0]);
        assert_eq!(sizes(511), [511]);
        assert_eq!(sizes(512), [512, 0]);
        assert_eq!(sizes(513), [513]);
        assert_eq!(sizes(16 * 1024), [16 * 1024, 0]);
        assert_eq!(sizes(TRANSFER), [TRANSFER]);
        assert_eq!(sizes(TRANSFER + 1024), [TRANSFER, 1024, 0]);
        assert_eq!(sizes(3 * TRANSFER), [TRANSFER; 3]);
    }
}
