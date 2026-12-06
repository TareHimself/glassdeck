//! What the key scanner sends the PC about itself on USB beyond what usb-device and its classes
//! build: its names, the report descriptors, and the Microsoft OS 2.0 descriptors that bind WinUSB
//! to the command interface.

/// The command interface's number and endpoints, the same as the stock firmware's, so the CLI and
/// app can talk to either.
pub const INTERFACE_COMMANDS: u8 = 1;
pub const EP_COMMANDS_OUT: u8 = 0x01;
pub const EP_COMMANDS_IN: u8 = 0x84;

pub const REPORT_ID_KEYBOARD: u8 = 1;
pub const REPORT_ID_CONSUMER: u8 = 2;

pub const MANUFACTURER: &str = "Glassdeck";
pub const PRODUCT: &str = "Glassdeck Key Scanner";
pub const SERIAL_PORT_NAME: &str = "Glassdeck Timing Log";

/// `bRequest` of the vendor control request that fetches [`MS_OS_20`].
pub const MS_VENDOR_CODE: u8 = 0x02;
/// `wIndex` of that request (MS_OS_20_DESCRIPTOR_INDEX).
pub const MS_OS_20_INDEX: u16 = 7;

/// Keyboard interface: report 1 is a full NKRO bitmap (one reserved byte, 256 usage bits, five LED
/// outputs); report 2 is a 16-bit consumer usage. Boot-protocol hosts get the 8-byte boot report.
pub const KEYBOARD_REPORT: [u8; 76] = [
    0x05,
    0x01,
    0x09,
    0x06,
    0xA1,
    0x01,
    0x85,
    REPORT_ID_KEYBOARD, //
    0x95,
    0x01,
    0x75,
    0x08,
    0x81,
    0x01, //
    0x05,
    0x07,
    0x19,
    0x00,
    0x2A,
    0xFF,
    0x00,
    0x15,
    0x00,
    0x25,
    0x01, //
    0x96,
    0x00,
    0x01,
    0x75,
    0x01,
    0x81,
    0x02, //
    0x05,
    0x08,
    0x19,
    0x01,
    0x29,
    0x05,
    0x95,
    0x05,
    0x75,
    0x01,
    0x91,
    0x02, //
    0x95,
    0x01,
    0x75,
    0x03,
    0x91,
    0x01,
    0xC0, //
    0x05,
    0x0C,
    0x09,
    0x01,
    0xA1,
    0x01,
    0x85,
    REPORT_ID_CONSUMER, //
    0x15,
    0x00,
    0x26,
    0xFF,
    0x03,
    0x19,
    0x00,
    0x2A,
    0xFF,
    0x03, //
    0x95,
    0x01,
    0x75,
    0x10,
    0x81,
    0x00,
    0xC0,
];

/// Function-key interface: a 32-bit mask, no report ID, so host software can read it without the
/// OS asking for keyboard-monitoring permission.
pub const FUNCTIONS_REPORT: [u8; 25] = [
    0x06, 0x00, 0xFF, 0x09, 0x01, 0xA1, 0x01, //
    0x06, 0x00, 0xFF, 0x19, 0x00, 0x29, 0x1F, 0x15, 0x00, 0x25, 0x01, //
    0x75, 0x01, 0x95, 0x20, 0x81, 0x02, 0xC0,
];

/// The BOS device capability type of [`MS_OS_20_CAPABILITY`].
pub const PLATFORM_CAPABILITY: u8 = 0x05;

const MS_OS_20_LEN: usize = 0xB2;
const MS_OS_20_UUID: [u8; 16] = [
    0xDF, 0x60, 0xDD, 0xD8, 0x89, 0x45, 0xC7, 0x4C, 0x9C, 0xD2, 0x65, 0x9D, 0x9E, 0x64, 0x8A, 0x9F,
];
const WINDOWS_8_1: u32 = 0x0603_0000;

/// The platform capability, after its length and types, that points Windows to [`MS_OS_20`].
pub const MS_OS_20_CAPABILITY: [u8; 25] = Bytes::new()
    .put(&[0])
    .put(&MS_OS_20_UUID)
    .u32(WINDOWS_8_1)
    .u16(MS_OS_20_LEN as u16)
    .put(&[MS_VENDOR_CODE, 0])
    .finish();

const COMMANDS_INTERFACE_GUID: &str = "{8E9A3F42-5C71-4B0E-9D26-4F1A2B3C4D5E}";

/// Binds WinUSB to the command interface and gives it a fixed interface GUID.
pub const MS_OS_20: [u8; MS_OS_20_LEN] = Bytes::new()
    .u16(0x0A)
    .u16(0x00)
    .u32(WINDOWS_8_1)
    .u16(MS_OS_20_LEN as u16)
    .u16(0x08)
    .u16(0x01)
    .put(&[0, 0])
    .u16(MS_OS_20_LEN as u16 - 0x0A)
    .u16(0x08)
    .u16(0x02)
    .put(&[INTERFACE_COMMANDS, 0])
    .u16(MS_OS_20_LEN as u16 - 0x0A - 0x08)
    .u16(0x14)
    .u16(0x03)
    .put(b"WINUSB\0\0")
    .put(&[0; 8])
    .u16(MS_OS_20_LEN as u16 - 0x0A - 0x08 - 0x08 - 0x14)
    .u16(0x04)
    .u16(0x07)
    .u16(0x2A)
    .utf16z("DeviceInterfaceGUIDs")
    .u16(0x50)
    .utf16z(COMMANDS_INTERFACE_GUID)
    .put(&[0, 0])
    .finish();

/// The serial number: the flash chip's 64-bit unique ID in upper-case hex.
pub fn serial_number(unique_id: &[u8; 8]) -> [u8; 16] {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = [0; 16];
    for (i, b) in unique_id.iter().enumerate() {
        out[2 * i] = HEX[(b >> 4) as usize];
        out[2 * i + 1] = HEX[(b & 15) as usize];
    }
    out
}

/// Builds a descriptor at compile time. [`Bytes::finish`] checks it filled exactly `N` bytes.
struct Bytes<const N: usize> {
    out: [u8; N],
    len: usize,
}

impl<const N: usize> Bytes<N> {
    const fn new() -> Self {
        Self {
            out: [0; N],
            len: 0,
        }
    }

    const fn put(mut self, bytes: &[u8]) -> Self {
        let mut i = 0;
        while i < bytes.len() {
            self.out[self.len + i] = bytes[i];
            i += 1;
        }
        self.len += bytes.len();
        self
    }

    const fn u16(self, value: u16) -> Self {
        self.put(&value.to_le_bytes())
    }

    const fn u32(self, value: u32) -> Self {
        self.put(&value.to_le_bytes())
    }

    /// An ASCII string as UTF-16LE with a terminating NUL.
    const fn utf16z(mut self, text: &str) -> Self {
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            self = self.put(&[bytes[i], 0]);
            i += 1;
        }
        self.put(&[0, 0])
    }

    const fn finish(self) -> [u8; N] {
        assert!(self.len == N);
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Vectors, hex};

    const VECTORS: Vectors = Vectors(include_str!("../vectors/usb_descriptors.txt"));

    #[test]
    fn report_and_microsoft_descriptors_match_the_stock_firmware() {
        for (name, bytes) in [
            ("hid_report.0", &KEYBOARD_REPORT[..]),
            ("hid_report.1", &FUNCTIONS_REPORT[..]),
            ("ms_os_20", &MS_OS_20[..]),
        ] {
            assert_eq!(hex(bytes), VECTORS.get(name), "{name}");
        }
    }

    #[test]
    fn the_platform_capability_is_the_one_in_the_stock_bos() {
        // Past the BOS header (5 bytes) and the capability's length and types (3 bytes).
        assert_eq!(hex(&MS_OS_20_CAPABILITY), VECTORS.get("bos")[16..]);
    }

    #[test]
    fn the_serial_number_is_the_unique_id_in_hex() {
        let serial = serial_number(&[0xE6, 0x61, 0x41, 0x03, 0xE7, 0x45, 0x2D, 0x2F]);
        assert_eq!(&serial, b"E6614103E7452D2F");
    }
}
