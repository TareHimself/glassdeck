#![no_std]
//! The key scanner's USB interfaces 0 to 4: the keyboard, the command interface, a serial port for
//! timing logs and a HID interface for function keys. The keyboard is our own class because usbd-hid
//! can't send NKRO reports from a keyboard that also has a BIOS mode.
//!
//! A write only fails while the hardware still holds the last packet. Nothing waits for a
//! "transfer done" event, so a lost one can't stop an endpoint for good.
//!
//! It works with any [`UsbBus`]: the firmware gives it the RP2040's, and the tests a pretend one
//! that a pretend PC enumerates.

use glassdeck_scanner_dsp::scanner::HidSink;
use glassdeck_scanner_proto::usb::{FIRMWARE_PACKET, PID, PacketSink, VID};
use glassdeck_scanner_proto::usb_descriptors as desc;
use glassdeck_scanner_proto::usb_link::{BusState, Event, Link, Protocol};
use usb_device::UsbError;
use usb_device::bus::{InterfaceNumber, UsbBus, UsbBusAllocator};
use usb_device::class::{ControlIn, ControlOut, UsbClass};
use usb_device::control::{Recipient, Request, RequestType};
use usb_device::descriptor::{BosWriter, DescriptorWriter};
use usb_device::device::{
    StringDescriptors, UsbDevice, UsbDeviceBuilder, UsbDeviceState, UsbVidPid,
};
use usb_device::endpoint::{EndpointAddress, EndpointIn, EndpointOut, EndpointType};
use usbd_hid::hid_class::HIDClass;
use usbd_serial::CdcAcmClass;

const PACKET: usize = FIRMWARE_PACKET;
const REPORT_POLL_MS: u8 = 1;
const SERIAL_PACKET: u16 = 64;
/// Changes only with a release, like every other version.
const DEVICE_RELEASE: u16 = 0x0101;
const MAX_POWER_MA: usize = 100;

const CLASS_HID: u8 = 0x03;
const CLASS_VENDOR: u8 = 0xFF;
const HID_SUBCLASS_BOOT: u8 = 1;
const HID_PROTOCOL_KEYBOARD: u8 = 1;
const HID_VERSION: [u8; 2] = [0x11, 0x01];
const DESC_HID: u8 = 0x21;
const DESC_HID_REPORT: u8 = 0x22;
const HID_GET_REPORT: u8 = 0x01;
const HID_GET_IDLE: u8 = 0x02;
const HID_GET_PROTOCOL: u8 = 0x03;
const HID_SET_REPORT: u8 = 0x09;
const HID_SET_IDLE: u8 = 0x0A;
const HID_SET_PROTOCOL: u8 = 0x0B;
const HID_REPORT_INPUT: u8 = 1;
const HID_REPORT_OUTPUT: u8 = 2;
const BOOT_REPORT_LEN: usize = 8;
/// Report ID, a reserved byte, then a bit for each of the 256 usages.
const NKRO_REPORT_LEN: usize = 34;
/// Report ID, then the usage.
const CONSUMER_REPORT_LEN: usize = 3;

/// A keyboard with a BIOS mode whose normal reports carry every key and the media keys.
struct Keyboard<'a, B: UsbBus> {
    interface: InterfaceNumber,
    input: EndpointIn<'a, B>,
    protocol: Protocol,
    idle_rate: u8,
    leds: Option<u8>,
    sent: SentReports,
    failed_answer: Option<UsbError>,
}

/// The last report of each kind the endpoint took, for a PC that asks with GET_REPORT.
struct SentReports {
    boot: [u8; BOOT_REPORT_LEN],
    keys: [u8; NKRO_REPORT_LEN],
    consumer: [u8; CONSUMER_REPORT_LEN],
}

impl SentReports {
    const NONE: Self = Self {
        boot: [0; BOOT_REPORT_LEN],
        keys: empty_report(desc::REPORT_ID_KEYBOARD),
        consumer: empty_report(desc::REPORT_ID_CONSUMER),
    };

    /// The input report the PC asked for by `report_id`, with that ID in front.
    fn input(&self, protocol: Protocol, report_id: u8) -> Option<&[u8]> {
        match (protocol, report_id) {
            (Protocol::Boot, _) | (Protocol::Report, 0) => Some(&self.boot),
            (Protocol::Report, desc::REPORT_ID_KEYBOARD) => Some(&self.keys),
            (Protocol::Report, desc::REPORT_ID_CONSUMER) => Some(&self.consumer),
            (Protocol::Report, _) => None,
        }
    }
}

const fn empty_report<const N: usize>(report_id: u8) -> [u8; N] {
    let mut report = [0; N];
    report[0] = report_id;
    report
}

impl<'a, B: UsbBus> Keyboard<'a, B> {
    fn new(alloc: &'a UsbBusAllocator<B>) -> Self {
        Self {
            interface: alloc.interface(),
            input: alloc.interrupt(PACKET as u16, REPORT_POLL_MS),
            protocol: Protocol::Report,
            idle_rate: 0,
            leds: None,
            failed_answer: None,
            sent: SentReports::NONE,
        }
    }

    fn send_boot(&mut self, report: [u8; BOOT_REPORT_LEN]) -> bool {
        let taken = taken(self.input.write(&report));
        if taken {
            self.sent.boot = report;
        }
        taken
    }

    fn send_keys(&mut self, report: [u8; NKRO_REPORT_LEN]) -> bool {
        let taken = taken(self.input.write(&report));
        if taken {
            self.sent.keys = report;
        }
        taken
    }

    fn send_consumer(&mut self, report: [u8; CONSUMER_REPORT_LEN]) -> bool {
        let taken = taken(self.input.write(&report));
        if taken {
            self.sent.consumer = report;
        }
        taken
    }

    fn addressed(&self, request: &Request) -> bool {
        request.recipient == Recipient::Interface
            && request.index == u8::from(self.interface) as u16
    }

    /// The HID descriptor after its length and type.
    fn hid_descriptor() -> [u8; 7] {
        let len = (desc::KEYBOARD_REPORT.len() as u16).to_le_bytes();
        [
            HID_VERSION[0],
            HID_VERSION[1],
            0,
            1,
            DESC_HID_REPORT,
            len[0],
            len[1],
        ]
    }
}

impl<B: UsbBus> UsbClass<B> for Keyboard<'_, B> {
    fn get_configuration_descriptors(
        &self,
        writer: &mut DescriptorWriter,
    ) -> usb_device::Result<()> {
        writer.interface(
            self.interface,
            CLASS_HID,
            HID_SUBCLASS_BOOT,
            HID_PROTOCOL_KEYBOARD,
        )?;
        writer.write(DESC_HID, &Self::hid_descriptor())?;
        writer.endpoint(&self.input)
    }

    /// A reset puts every HID device back in report protocol.
    fn reset(&mut self) {
        self.protocol = Protocol::Report;
        self.idle_rate = 0;
        self.sent = SentReports::NONE;
    }

    fn control_in(&mut self, xfer: ControlIn<B>) {
        let req = *xfer.request();
        if !self.addressed(&req) {
            return;
        }
        let answer = match (req.request_type, req.request) {
            (RequestType::Standard, Request::GET_DESCRIPTOR) => match (req.value >> 8) as u8 {
                DESC_HID_REPORT => xfer.accept_with_static(&desc::KEYBOARD_REPORT),
                DESC_HID => {
                    let mut descriptor = [9, DESC_HID, 0, 0, 0, 0, 0, 0, 0];
                    descriptor[2..].copy_from_slice(&Self::hid_descriptor());
                    xfer.accept_with(&descriptor)
                }
                _ => return,
            },
            (RequestType::Class, HID_GET_REPORT) => {
                let (report_type, report_id) = ((req.value >> 8) as u8, req.value as u8);
                match self.sent.input(self.protocol, report_id) {
                    Some(report) if report_type == HID_REPORT_INPUT => xfer.accept_with(report),
                    _ => xfer.reject(),
                }
            }
            (RequestType::Class, HID_GET_IDLE) => xfer.accept_with(&[self.idle_rate]),
            (RequestType::Class, HID_GET_PROTOCOL) => xfer.accept_with(&[self.protocol as u8]),
            (RequestType::Class, _) => xfer.reject(),
            _ => return,
        };
        self.failed_answer = answered(answer).or(self.failed_answer);
    }

    fn control_out(&mut self, xfer: ControlOut<B>) {
        let req = *xfer.request();
        if req.request_type != RequestType::Class || !self.addressed(&req) {
            return;
        }
        let answer = match req.request {
            HID_SET_IDLE => {
                self.idle_rate = (req.value >> 8) as u8;
                xfer.accept()
            }
            HID_SET_PROTOCOL => {
                self.protocol = if req.value as u8 == Protocol::Boot as u8 {
                    Protocol::Boot
                } else {
                    Protocol::Report
                };
                xfer.accept()
            }
            HID_SET_REPORT => {
                if (req.value >> 8) as u8 == HID_REPORT_OUTPUT {
                    self.leds = led_byte(req.value as u8, xfer.data()).or(self.leds);
                }
                xfer.accept()
            }
            _ => xfer.reject(),
        };
        self.failed_answer = answered(answer).or(self.failed_answer);
    }
}

/// The LED byte of an output report, after its report ID when the PC sends one.
fn led_byte(report_id: u8, data: &[u8]) -> Option<u8> {
    let report = match data {
        [id, rest @ ..] if report_id != 0 && *id == report_id && !rest.is_empty() => rest,
        _ => data,
    };
    match report_id {
        0 | desc::REPORT_ID_KEYBOARD => report.first().copied(),
        _ => None,
    }
}

/// Vendor bulk endpoints at the addresses the CLI opens, bound to WinUSB on Windows through the
/// Microsoft OS 2.0 descriptors.
struct CommandInterface<'a, B: UsbBus> {
    interface: InterfaceNumber,
    output: EndpointOut<'a, B>,
    input: EndpointIn<'a, B>,
    failed_answer: Option<UsbError>,
}

impl<'a, B: UsbBus> CommandInterface<'a, B> {
    fn new(alloc: &'a UsbBusAllocator<B>) -> Self {
        Self {
            interface: alloc.interface(),
            output: alloc
                .alloc(
                    Some(EndpointAddress::from(desc::EP_COMMANDS_OUT)),
                    EndpointType::Bulk,
                    PACKET as u16,
                    0,
                )
                .expect("the command endpoints are free"),
            input: alloc
                .alloc(
                    Some(EndpointAddress::from(desc::EP_COMMANDS_IN)),
                    EndpointType::Bulk,
                    PACKET as u16,
                    0,
                )
                .expect("the command endpoints are free"),
            failed_answer: None,
        }
    }
}

impl<B: UsbBus> UsbClass<B> for CommandInterface<'_, B> {
    fn get_configuration_descriptors(
        &self,
        writer: &mut DescriptorWriter,
    ) -> usb_device::Result<()> {
        writer.interface(self.interface, CLASS_VENDOR, 0, 0)?;
        writer.endpoint(&self.output)?;
        writer.endpoint(&self.input)
    }

    fn get_bos_descriptors(&self, writer: &mut BosWriter) -> usb_device::Result<()> {
        writer.capability(desc::PLATFORM_CAPABILITY, &desc::MS_OS_20_CAPABILITY)
    }

    fn control_in(&mut self, xfer: ControlIn<B>) {
        let req = *xfer.request();
        if req.request_type == RequestType::Vendor
            && req.recipient == Recipient::Device
            && req.request == desc::MS_VENDOR_CODE
            && req.index == desc::MS_OS_20_INDEX
        {
            self.failed_answer = answered(xfer.accept_with_static(&desc::MS_OS_20)).or(self.failed_answer);
        }
    }
}

/// The whole USB device, and what the main loop asks of it.
pub struct Scanner<'a, B: UsbBus> {
    device: UsbDevice<'a, B>,
    keyboard: Keyboard<'a, B>,
    commands: CommandInterface<'a, B>,
    serial: CdcAcmClass<'a, B>,
    functions: HIDClass<'a, B>,
    link: Link,
    remote_wakeup: fn(&B),
}

impl<'a, B: UsbBus> Scanner<'a, B> {
    /// Makes the classes in interface order, which keeps the command interface at the number the
    /// CLI and app open. `remote_wakeup` signals resume on the bus, which usb-device leaves to
    /// each bus's own code.
    pub fn new(bus: &'a UsbBusAllocator<B>, serial_number: &'a str, remote_wakeup: fn(&B)) -> Self {
        let keyboard = Keyboard::new(bus);
        let commands = CommandInterface::new(bus);
        assert_eq!(
            u8::from(commands.interface),
            desc::INTERFACE_COMMANDS,
            "the command interface moved"
        );
        let serial = CdcAcmClass::new_with_interface_names(
            bus,
            SERIAL_PACKET,
            Some(desc::SERIAL_PORT_NAME),
            None,
        );
        let functions = HIDClass::new_ep_in(bus, &desc::FUNCTIONS_REPORT, REPORT_POLL_MS);
        let device = UsbDeviceBuilder::new(bus, UsbVidPid(VID, PID))
            .strings(&[StringDescriptors::default()
                .manufacturer(desc::MANUFACTURER)
                .product(desc::PRODUCT)
                .serial_number(serial_number)])
            .expect("one language's strings")
            .composite_with_iads()
            .device_release(DEVICE_RELEASE)
            .supports_remote_wakeup(true)
            .max_packet_size_0(PACKET as u8)
            .expect("64 is a valid EP0 size")
            .max_power(MAX_POWER_MA)
            .expect("100 mA is in range")
            .build();
        Self {
            device,
            keyboard,
            commands,
            serial,
            functions,
            link: Link::Down,
            remote_wakeup,
        }
    }

    /// Services USB once. Returns whether the PC started a new session, which drops earlier
    /// reports and any half-received command.
    pub fn poll(&mut self) -> bool {
        self.device.poll(&mut [
            &mut self.keyboard,
            &mut self.commands,
            &mut self.serial,
            &mut self.functions,
        ]);
        self.discard_serial_input();
        let state = match self.device.state() {
            UsbDeviceState::Configured => BusState::Configured,
            UsbDeviceState::Suspend => BusState::Suspended,
            UsbDeviceState::Default | UsbDeviceState::Addressed => BusState::Unconfigured,
        };
        let next = self
            .link
            .after(Event::Polled(state, self.keyboard.protocol))
            .expect("a poll always moves the link");
        let fresh = self.link.starts_session(next);
        self.link = next;
        fresh
    }

    /// Nothing reads the serial port, so whatever the PC writes to it is dropped.
    fn discard_serial_input(&mut self) {
        let mut packet = [0; SERIAL_PACKET as usize];
        while received(self.serial.read_packet(&mut packet)).is_some() {}
    }

    /// Wakes a sleeping PC that allows it. Call when a key changes.
    pub fn wake_host(&mut self) {
        if !self.device.remote_wakeup_enabled() {
            return;
        }
        if let Some(next) = self.link.after(Event::Wake) {
            (self.remote_wakeup)(self.device.bus());
            self.link = next;
        }
    }

    /// Whether reports and answers can go out now.
    pub fn sending(&self) -> bool {
        self.link.sending()
    }

    pub fn take_leds(&mut self) -> Option<u8> {
        self.keyboard.leds.take()
    }

    /// The latest control request answer that failed, for the log.
    pub fn take_failed_answer(&mut self) -> Option<UsbError> {
        self.keyboard.failed_answer.take().or_else(|| self.commands.failed_answer.take())
    }

    /// A program on the PC has the serial port open.
    pub fn log_open(&self) -> bool {
        self.sending() && self.serial.dtr()
    }

    /// Queues one packet for the serial port. Returns how much it took: 0 while the last packet
    /// is still unread.
    pub fn write_log(&mut self, packet: &[u8]) -> usize {
        match self.serial.write_packet(packet) {
            Ok(n) => n,
            Err(UsbError::WouldBlock) => 0,
            Err(e) => panic!("writing to the serial port failed: {e:?}"),
        }
    }

    /// The next packet of a request, if the PC sent one. A zero-length packet reads as 0.
    pub fn read_command(&mut self, packet: &mut [u8; PACKET]) -> Option<usize> {
        received(self.commands.output.read(packet))
    }
}

impl<B: UsbBus> PacketSink for Scanner<'_, B> {
    fn write(&mut self, packet: &[u8]) -> bool {
        self.sending() && taken(self.commands.input.write(packet))
    }
}

impl<B: UsbBus> HidSink for Scanner<'_, B> {
    fn keyboard(&mut self, modifiers: u8, keycodes: &[u8; 6], nkro_bitmap: &[u8; 32]) -> bool {
        match self.keyboard.protocol {
            Protocol::Boot => {
                let mut report = [0; BOOT_REPORT_LEN];
                report[0] = modifiers;
                report[2..].copy_from_slice(keycodes);
                self.keyboard.send_boot(report)
            }
            Protocol::Report => {
                let mut report = empty_report(desc::REPORT_ID_KEYBOARD);
                report[2..].copy_from_slice(nkro_bitmap);
                self.keyboard.send_keys(report)
            }
        }
    }

    fn consumer(&mut self, usage: u16) -> bool {
        match self.keyboard.protocol {
            // The boot report has no media keys, so there is nothing to send.
            Protocol::Boot => true,
            Protocol::Report => {
                let [low, high] = usage.to_le_bytes();
                self.keyboard
                    .send_consumer([desc::REPORT_ID_CONSUMER, low, high])
            }
        }
    }

    fn functions(&mut self, mask: u32) -> bool {
        taken(self.functions.push_raw_input(&mask.to_le_bytes()))
    }
}

/// Whether an endpoint took a packet: false while it still holds the last one.
fn taken(written: usb_device::Result<usize>) -> bool {
    match written {
        Ok(_) => true,
        Err(UsbError::WouldBlock) => false,
        Err(e) => panic!("writing to a USB endpoint failed: {e:?}"),
    }
}

/// Why a control request's answer failed, if it did. A busy EP0 leaves it unanswered; the host
/// times out and asks again.
fn answered(answer: usb_device::Result<()>) -> Option<UsbError> {
    match answer {
        Ok(()) | Err(UsbError::WouldBlock) => None,
        Err(e) => Some(e),
    }
}

/// How long a received packet is, or `None` if nothing has arrived.
fn received(read: usb_device::Result<usize>) -> Option<usize> {
    match read {
        Ok(n) => Some(n),
        Err(UsbError::WouldBlock) => None,
        Err(e) => panic!("reading a USB endpoint failed: {e:?}"),
    }
}
