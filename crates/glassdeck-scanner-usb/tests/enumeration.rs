//! Plugs the key scanner's USB device into a pretend PC that enumerates it the way Windows does,
//! through a pretend RP2040 USB controller that hands out endpoints by rp2040-hal's rules.

use std::sync::{Arc, Mutex, MutexGuard};

use glassdeck_scanner_dsp::scanner::HidSink;
use glassdeck_scanner_proto::usb::{PID, PacketSink, VID};
use glassdeck_scanner_proto::usb_descriptors as desc;
use glassdeck_scanner_usb::Scanner;
use usb_device::bus::{PollResult, UsbBus, UsbBusAllocator};
use usb_device::endpoint::{EndpointAddress, EndpointType};
use usb_device::{Result, UsbDirection, UsbError};

const ENDPOINTS: usize = 16;
/// rp2040-hal hands out the RP2040's 4 KB of USB memory in 64-byte blocks.
const MEMORY_BLOCKS: u16 = 4096 / 64;
const LARGEST_PACKET: usize = 64;
const SERIAL: &str = "0123456789ABCDEF";
const ENGLISH: u16 = 0x0409;
const ADDRESS: u8 = 9;

const GET_STATUS: u8 = 0;
const SET_FEATURE: u8 = 3;
const SET_ADDRESS: u8 = 5;
const GET_DESCRIPTOR: u8 = 6;
const SET_CONFIGURATION: u8 = 9;
const DEVICE_REMOTE_WAKEUP: u16 = 1;

const DEVICE: u8 = 1;
const CONFIGURATION: u8 = 2;
const STRING: u8 = 3;
const INTERFACE: u8 = 4;
const ENDPOINT: u8 = 5;
const DEVICE_QUALIFIER: u8 = 6;
const ASSOCIATION: u8 = 11;
const BOS: u8 = 15;
const DEVICE_CAPABILITY: u8 = 16;
const HID: u8 = 0x21;
const HID_REPORT: u8 = 0x22;

const HID_GET_REPORT: u8 = 0x01;
const HID_GET_IDLE: u8 = 0x02;
const HID_SET_REPORT: u8 = 0x09;
const HID_SET_IDLE: u8 = 0x0A;
const HID_SET_PROTOCOL: u8 = 0x0B;
const CDC_SET_LINE_CODING: u8 = 0x20;
const CDC_GET_LINE_CODING: u8 = 0x21;
const CDC_SET_CONTROL_LINE_STATE: u8 = 0x22;
/// 115200 baud, 1 stop bit, no parity, 8 data bits.
const LINE_CODING: [u8; 7] = [0x00, 0xC2, 0x01, 0x00, 0, 0, 8];
const DTR_AND_RTS: u16 = 3;

struct Endpoint {
    max_packet: usize,
    /// On an IN endpoint, a packet the device wrote for the PC. On an OUT one, the PC's for the
    /// device.
    waiting: Option<Vec<u8>>,
    stalled: bool,
}

/// The pretend controller, shared by the device's bus and the PC.
#[derive(Default)]
struct Controller {
    inputs: [Option<Endpoint>; ENDPOINTS],
    outputs: [Option<Endpoint>; ENDPOINTS],
    blocks_used: u16,
    address: u8,
    reset: bool,
    suspend: bool,
    resume: bool,
    setup: Option<[u8; 8]>,
    setup_sent: bool,
    reading_setup: bool,
    in_taken: u16,
    out_sent: u16,
    wakeups: usize,
    /// The next answer written to EP0 fails with this.
    fail_next_answer: Option<UsbError>,
}

impl Controller {
    fn side(&mut self, direction: UsbDirection) -> &mut [Option<Endpoint>; ENDPOINTS] {
        match direction {
            UsbDirection::In => &mut self.inputs,
            UsbDirection::Out => &mut self.outputs,
        }
    }

    fn endpoint(&mut self, address: EndpointAddress) -> Option<&mut Endpoint> {
        self.side(address.direction())
            .get_mut(address.index())
            .and_then(Option::as_mut)
    }

    fn control_in(&mut self) -> &mut Endpoint {
        self.inputs[0].as_mut().expect("the control endpoint")
    }

    fn control_out(&mut self) -> &mut Endpoint {
        self.outputs[0].as_mut().expect("the control endpoint")
    }
}

struct TestBus {
    controller: Arc<Mutex<Controller>>,
}

impl TestBus {
    fn controller(&self) -> MutexGuard<'_, Controller> {
        self.controller.lock().unwrap()
    }
}

fn count_wakeup(bus: &TestBus) {
    bus.controller().wakeups += 1;
}

/// Each method does what rp2040-hal 0.11's `UsbBus` does, minus the registers.
impl UsbBus for TestBus {
    fn alloc_ep(
        &mut self,
        direction: UsbDirection,
        address: Option<EndpointAddress>,
        kind: EndpointType,
        max_packet_size: u16,
        _interval: u8,
    ) -> Result<EndpointAddress> {
        let mut c = self.controller();
        let control = kind == EndpointType::Control;
        let address = match address {
            Some(address) => address,
            None => {
                let first = if control { 0 } else { 1 };
                let side = c.side(direction);
                (first..ENDPOINTS)
                    .find(|&i| side[i].is_none())
                    .map(|i| EndpointAddress::from_parts(i, direction))
                    .ok_or(UsbError::EndpointOverflow)?
            }
        };
        if (address.index() == 0) != control {
            return Err(UsbError::Unsupported);
        }
        if address.index() >= ENDPOINTS {
            return Err(UsbError::EndpointOverflow);
        }
        if c.side(address.direction())[address.index()].is_some() {
            return Err(UsbError::InvalidEndpoint);
        }
        let isochronous = matches!(kind, EndpointType::Isochronous { .. });
        if (!isochronous && max_packet_size > 64) || max_packet_size > 1023 {
            return Err(UsbError::Unsupported);
        }
        if address.index() != 0 {
            let blocks = max_packet_size.div_ceil(64);
            if c.blocks_used + blocks > MEMORY_BLOCKS {
                return Err(UsbError::EndpointMemoryOverflow);
            }
            c.blocks_used += blocks;
        }
        c.side(address.direction())[address.index()] = Some(Endpoint {
            max_packet: max_packet_size as usize,
            waiting: None,
            stalled: false,
        });
        Ok(address)
    }

    fn enable(&mut self) {}

    fn reset(&self) {
        let mut guard = self.controller();
        let c = &mut *guard;
        c.address = 0;
        for endpoint in c.inputs.iter_mut().chain(c.outputs.iter_mut()).flatten() {
            endpoint.waiting = None;
            endpoint.stalled = false;
        }
    }

    fn set_device_address(&self, address: u8) {
        self.controller().address = address;
    }

    fn write(&self, address: EndpointAddress, packet: &[u8]) -> Result<usize> {
        let mut c = self.controller();
        if address.index() == 0
            && let Some(e) = c.fail_next_answer.take()
        {
            return Err(e);
        }
        let endpoint = c.endpoint(address).ok_or(UsbError::InvalidEndpoint)?;
        if endpoint.waiting.is_some() {
            return Err(UsbError::WouldBlock);
        }
        if packet.len() > endpoint.max_packet {
            return Err(UsbError::BufferOverflow);
        }
        endpoint.waiting = Some(packet.to_vec());
        Ok(packet.len())
    }

    fn read(&self, address: EndpointAddress, buf: &mut [u8]) -> Result<usize> {
        let mut c = self.controller();
        if address.index() == 0 && c.reading_setup {
            if buf.len() < 8 {
                return Err(UsbError::BufferOverflow);
            }
            c.reading_setup = false;
            let setup = c.setup.take().expect("the SETUP the poll reported");
            buf[..8].copy_from_slice(&setup);
            return Ok(8);
        }
        let endpoint = c.endpoint(address).ok_or(UsbError::InvalidEndpoint)?;
        match endpoint.waiting.take() {
            None => Err(UsbError::WouldBlock),
            Some(packet) if packet.len() > buf.len() => {
                endpoint.waiting = Some(packet);
                Err(UsbError::BufferOverflow)
            }
            Some(packet) => {
                buf[..packet.len()].copy_from_slice(&packet);
                Ok(packet.len())
            }
        }
    }

    fn set_stalled(&self, address: EndpointAddress, stalled: bool) {
        if let Some(endpoint) = self.controller().endpoint(address) {
            endpoint.stalled = stalled;
        }
    }

    fn is_stalled(&self, address: EndpointAddress) -> bool {
        self.controller()
            .endpoint(address)
            .is_some_and(|endpoint| endpoint.stalled)
    }

    fn suspend(&self) {}

    fn resume(&self) {}

    fn poll(&self) -> PollResult {
        let mut c = self.controller();
        if std::mem::take(&mut c.reset) {
            return PollResult::Reset;
        }
        let setup = std::mem::take(&mut c.setup_sent);
        let ep_out = std::mem::take(&mut c.out_sent);
        let ep_in_complete = std::mem::take(&mut c.in_taken);
        if setup || ep_out != 0 || ep_in_complete != 0 {
            if setup {
                c.reading_setup = true;
                // rp2040-hal drops a packet still waiting on the control endpoint when a SETUP
                // comes, so it can't go out in place of the next status packet.
                c.control_in().waiting = None;
            }
            return PollResult::Data {
                ep_out,
                ep_in_complete,
                ep_setup: setup as u16,
            };
        }
        if std::mem::take(&mut c.suspend) {
            return PollResult::Suspend;
        }
        if std::mem::take(&mut c.resume) {
            return PollResult::Resume;
        }
        PollResult::None
    }
}

#[derive(Clone, Copy, Debug)]
struct Setup {
    request_type: u8,
    request: u8,
    value: u16,
    index: u16,
    length: u16,
}

impl Setup {
    fn bytes(self) -> [u8; 8] {
        let [value_low, value_high] = self.value.to_le_bytes();
        let [index_low, index_high] = self.index.to_le_bytes();
        let [length_low, length_high] = self.length.to_le_bytes();
        [
            self.request_type,
            self.request,
            value_low,
            value_high,
            index_low,
            index_high,
            length_low,
            length_high,
        ]
    }
}

fn get_descriptor(kind: u8, index: u8, length: u16) -> Setup {
    let value = ((kind as u16) << 8) | index as u16;
    Setup {
        request_type: 0x80,
        request: GET_DESCRIPTOR,
        value,
        index: 0,
        length,
    }
}

fn get_string(index: u8) -> Setup {
    Setup {
        index: ENGLISH,
        ..get_descriptor(STRING, index, 255)
    }
}

fn get_report_descriptor(interface: u8, length: u16) -> Setup {
    let value = (HID_REPORT as u16) << 8;
    Setup {
        request_type: 0x81,
        request: GET_DESCRIPTOR,
        value,
        index: interface as u16,
        length,
    }
}

fn standard(request: u8, value: u16) -> Setup {
    Setup {
        request_type: 0x00,
        request,
        value,
        index: 0,
        length: 0,
    }
}

fn class_out(request: u8, value: u16, interface: u8, length: u16) -> Setup {
    Setup {
        request_type: 0x21,
        request,
        value,
        index: interface as u16,
        length,
    }
}

fn class_in(request: u8, value: u16, interface: u8, length: u16) -> Setup {
    Setup {
        request_type: 0xA1,
        request,
        value,
        index: interface as u16,
        length,
    }
}

fn vendor_in(request: u8, index: u16, length: u16) -> Setup {
    Setup {
        request_type: 0xC0,
        request,
        value: 0,
        index,
        length,
    }
}

/// Why a control request got no answer.
#[derive(Debug, PartialEq)]
enum Refusal {
    /// The device stalled it, saying it doesn't support the request.
    Stalled,
    /// The device sent nothing, so the PC would wait until it gave up. usb-device does this when
    /// an answer doesn't fit its control buffer, and Windows then reports that the request failed.
    Silent,
}

struct Plugged {
    scanner: Scanner<'static, TestBus>,
    controller: Arc<Mutex<Controller>>,
    sessions: usize,
}

fn plug_in() -> Plugged {
    let controller = Arc::new(Mutex::new(Controller::default()));
    let bus = TestBus {
        controller: controller.clone(),
    };
    let bus: &'static UsbBusAllocator<TestBus> = Box::leak(Box::new(UsbBusAllocator::new(bus)));
    let scanner = Scanner::new(bus, SERIAL, count_wakeup);
    Plugged {
        scanner,
        controller,
        sessions: 0,
    }
}

impl Plugged {
    fn wire(&self) -> MutexGuard<'_, Controller> {
        self.controller.lock().unwrap()
    }

    fn poll(&mut self) {
        if self.scanner.poll() {
            self.sessions += 1;
        }
    }

    fn reset(&mut self) {
        self.wire().reset = true;
        self.poll();
    }

    fn send_setup(&mut self, setup: Setup) {
        let mut c = self.wire();
        c.setup = Some(setup.bytes());
        c.setup_sent = true;
        // The RP2040 lifts a control endpoint stall when the next SETUP arrives.
        c.control_in().stalled = false;
        c.control_out().stalled = false;
        drop(c);
        self.poll();
    }

    fn send(&mut self, endpoint: u8, packet: &[u8]) {
        let index = (endpoint & 0x0F) as usize;
        let mut c = self.wire();
        let out = c.outputs[index].as_mut().expect("an OUT endpoint");
        assert!(
            out.waiting.is_none(),
            "the device hasn't read the last packet on {endpoint:#04x}"
        );
        assert!(
            packet.len() <= out.max_packet,
            "{endpoint:#04x} takes {} bytes at most",
            out.max_packet
        );
        out.waiting = Some(packet.to_vec());
        c.out_sent |= 1 << index;
        drop(c);
        self.poll();
    }

    /// The packet waiting on an IN endpoint, which the PC takes.
    fn take(&mut self, endpoint: u8) -> Option<Vec<u8>> {
        let index = (endpoint & 0x0F) as usize;
        let mut c = self.wire();
        let packet = c.inputs[index]
            .as_mut()
            .expect("an IN endpoint")
            .waiting
            .take()?;
        c.in_taken |= 1 << index;
        drop(c);
        self.poll();
        Some(packet)
    }

    fn control_in(&mut self, setup: Setup) -> std::result::Result<Vec<u8>, Refusal> {
        self.send_setup(setup);
        let mut answer = Vec::new();
        loop {
            let mut c = self.wire();
            let ep0 = c.control_in();
            if ep0.stalled {
                return Err(Refusal::Stalled);
            }
            let Some(packet) = ep0.waiting.take() else {
                return Err(Refusal::Silent);
            };
            c.in_taken |= 1;
            drop(c);
            self.poll();
            assert!(packet.len() <= LARGEST_PACKET);
            answer.extend_from_slice(&packet);
            if packet.len() < LARGEST_PACKET || answer.len() >= setup.length as usize {
                break;
            }
        }
        assert!(
            answer.len() <= setup.length as usize,
            "{setup:?} got {} bytes, more than it asked for",
            answer.len()
        );
        self.send(0, &[]);
        if self.wire().control_out().stalled {
            return Err(Refusal::Stalled);
        }
        Ok(answer)
    }

    fn control_out(&mut self, setup: Setup, data: &[u8]) -> std::result::Result<(), Refusal> {
        assert_eq!(data.len(), setup.length as usize);
        self.send_setup(setup);
        for packet in data.chunks(LARGEST_PACKET) {
            if self.wire().control_out().stalled {
                return Err(Refusal::Stalled);
            }
            self.send(0, packet);
        }
        let mut c = self.wire();
        let ep0 = c.control_in();
        if ep0.stalled {
            return Err(Refusal::Stalled);
        }
        let Some(status) = ep0.waiting.take() else {
            return Err(Refusal::Silent);
        };
        assert!(
            status.is_empty(),
            "the status packet of {setup:?} carried data"
        );
        c.in_taken |= 1;
        drop(c);
        self.poll();
        Ok(())
    }

    fn answer(&mut self, what: &str, setup: Setup) -> Vec<u8> {
        self.control_in(setup)
            .unwrap_or_else(|refusal| panic!("{what}: {refusal:?}"))
    }

    fn accept(&mut self, what: &str, setup: Setup, data: &[u8]) {
        self.control_out(setup, data)
            .unwrap_or_else(|refusal| panic!("{what}: {refusal:?}"));
    }

    fn string(&mut self, index: u8) -> String {
        let answer = self.answer(&format!("string {index}"), get_string(index));
        assert_eq!((answer[0] as usize, answer[1]), (answer.len(), STRING));
        let units: Vec<u16> = answer[2..]
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16(&units).unwrap()
    }
}

/// What the PC learned while enumerating.
struct Enumerated {
    device: Vec<u8>,
    configuration: Vec<u8>,
    ms_os_20: Vec<u8>,
}

/// The order Windows asks in, from its USB driver stack: a first look at the device descriptor
/// before a second reset, then the address, descriptors, Microsoft OS 2.0 set and configuration,
/// then each class driver's requests.
fn enumerate(pc: &mut Plugged) -> Enumerated {
    pc.reset();
    let first_look = pc.answer(
        "first look at the device descriptor",
        get_descriptor(DEVICE, 0, 64),
    );
    assert_eq!(first_look.len(), 18);
    pc.reset();
    pc.accept("SET_ADDRESS", standard(SET_ADDRESS, ADDRESS as u16), &[]);
    assert_eq!(pc.wire().address, ADDRESS);

    let device = pc.answer("device descriptor", get_descriptor(DEVICE, 0, 18));
    assert_eq!(device, first_look);
    let head = pc.answer(
        "first 9 bytes of the configuration descriptor",
        get_descriptor(CONFIGURATION, 0, 9),
    );
    let total = u16::from_le_bytes([head[2], head[3]]);
    let configuration = pc.answer(
        "whole configuration descriptor",
        get_descriptor(CONFIGURATION, 0, total),
    );
    assert_eq!(configuration[..9], head[..]);
    let longer = pc.answer(
        "configuration descriptor, asked for 255 bytes",
        get_descriptor(CONFIGURATION, 0, 255),
    );
    assert_eq!(longer, configuration);

    let head = pc.answer(
        "first 5 bytes of the BOS descriptor",
        get_descriptor(BOS, 0, 5),
    );
    let bos = pc.answer(
        "whole BOS descriptor",
        get_descriptor(BOS, 0, u16::from_le_bytes([head[2], head[3]])),
    );
    let (vendor_code, set_length) = ms_os_20_request(&bos);
    let ms_os_20 = pc.answer(
        "Microsoft OS 2.0 descriptor set",
        vendor_in(vendor_code, desc::MS_OS_20_INDEX, set_length),
    );

    assert_eq!(
        pc.control_in(get_descriptor(DEVICE_QUALIFIER, 0, 10)),
        Err(Refusal::Stalled),
        "a full-speed device has no device qualifier, and Windows expects a stall"
    );
    assert_eq!(
        pc.answer("languages", get_descriptor(STRING, 0, 255)),
        [4, STRING, 0x09, 0x04]
    );

    pc.accept("SET_CONFIGURATION", standard(SET_CONFIGURATION, 1), &[]);

    for (interface, report) in [
        (0, &desc::KEYBOARD_REPORT[..]),
        (4, &desc::FUNCTIONS_REPORT[..]),
    ] {
        pc.accept(
            "HID SET_IDLE",
            class_out(HID_SET_IDLE, 0, interface, 0),
            &[],
        );
        let length = report.len() as u16 + 0x40;
        let answer = pc.answer(
            "HID report descriptor",
            get_report_descriptor(interface, length),
        );
        assert_eq!(answer, report, "interface {interface}'s report descriptor");
    }
    let serial_port = 2;
    pc.accept(
        "CDC SET_LINE_CODING",
        class_out(CDC_SET_LINE_CODING, 0, serial_port, 7),
        &LINE_CODING,
    );
    let line = pc.answer(
        "CDC GET_LINE_CODING",
        class_in(CDC_GET_LINE_CODING, 0, serial_port, 7),
    );
    assert_eq!(line, LINE_CODING);

    Enumerated {
        device,
        configuration,
        ms_os_20,
    }
}

/// The vendor code and descriptor set length that the BOS's Microsoft OS 2.0 capability gives.
fn ms_os_20_request(bos: &[u8]) -> (u8, u16) {
    assert_eq!((bos[0], bos[1]), (5, BOS));
    assert_eq!(u16::from_le_bytes([bos[2], bos[3]]) as usize, bos.len());
    let capabilities = split(&bos[5..]);
    assert_eq!(capabilities.len(), bos[4] as usize);
    let platform = capabilities
        .iter()
        .find(|c| c[1] == DEVICE_CAPABILITY && c[2] == desc::PLATFORM_CAPABILITY)
        .expect("a platform capability");
    assert_eq!(platform[3..], desc::MS_OS_20_CAPABILITY);
    let set_length = u16::from_le_bytes([platform[24], platform[25]]);
    (platform[26], set_length)
}

/// Splits descriptors laid end to end.
fn split(mut bytes: &[u8]) -> Vec<&[u8]> {
    let mut descriptors = Vec::new();
    while !bytes.is_empty() {
        let length = bytes[0] as usize;
        assert!(
            length >= 2 && length <= bytes.len(),
            "a descriptor runs past the end: {bytes:02x?}"
        );
        descriptors.push(&bytes[..length]);
        bytes = &bytes[length..];
    }
    descriptors
}

#[derive(Debug)]
struct EndpointDescriptor {
    address: u8,
    attributes: u8,
    max_packet: u16,
    interval: u8,
}

#[derive(Debug, Default)]
struct Interface {
    number: u8,
    class: [u8; 3],
    name: u8,
    endpoint_count: u8,
    report_length: Option<u16>,
    endpoints: Vec<EndpointDescriptor>,
}

const BULK: u8 = 2;
const INTERRUPT: u8 = 3;

impl Interface {
    fn endpoint(&self, inward: bool, kind: u8) -> &EndpointDescriptor {
        let mut found = self
            .endpoints
            .iter()
            .filter(|e| (e.address & 0x80 != 0) == inward && e.attributes & 3 == kind);
        let endpoint = found.next().expect("the endpoint");
        assert!(found.next().is_none(), "one endpoint of each kind");
        endpoint
    }
}

struct Association {
    first: u8,
    count: u8,
    class: [u8; 3],
}

struct Configuration {
    interface_count: u8,
    attributes: u8,
    max_power: u8,
    interfaces: Vec<Interface>,
    associations: Vec<Association>,
}

fn parse(bytes: &[u8]) -> Configuration {
    let descriptors = split(bytes);
    let head = descriptors[0];
    assert_eq!((head.len(), head[1]), (9, CONFIGURATION));
    assert_eq!(u16::from_le_bytes([head[2], head[3]]) as usize, bytes.len());
    let mut configuration = Configuration {
        interface_count: head[4],
        attributes: head[7],
        max_power: head[8],
        interfaces: Vec::new(),
        associations: Vec::new(),
    };
    for d in &descriptors[1..] {
        match d[1] {
            ASSOCIATION => configuration.associations.push(Association {
                first: d[2],
                count: d[3],
                class: [d[4], d[5], d[6]],
            }),
            INTERFACE => configuration.interfaces.push(Interface {
                number: d[2],
                endpoint_count: d[4],
                class: [d[5], d[6], d[7]],
                name: d[8],
                ..Interface::default()
            }),
            HID => {
                let interface = configuration
                    .interfaces
                    .last_mut()
                    .expect("HID after its interface");
                assert_eq!(d[6], HID_REPORT);
                interface.report_length = Some(u16::from_le_bytes([d[7], d[8]]));
            }
            ENDPOINT => {
                let interface = configuration
                    .interfaces
                    .last_mut()
                    .expect("an endpoint after its interface");
                interface.endpoints.push(EndpointDescriptor {
                    address: d[2],
                    attributes: d[3],
                    max_packet: u16::from_le_bytes([d[4], d[5]]),
                    interval: d[6],
                });
            }
            _ => {}
        }
    }
    configuration
}

#[test]
fn windows_gets_a_whole_answer_to_every_enumeration_request() {
    let mut pc = plug_in();
    let enumerated = enumerate(&mut pc);

    let d = &enumerated.device;
    assert_eq!((d[0], d[1]), (18, DEVICE));
    assert!(
        u16::from_le_bytes([d[2], d[3]]) >= 0x0201,
        "Windows only asks for the BOS from USB 2.01"
    );
    assert_eq!(
        d[4..7],
        [0xEF, 0x02, 0x01],
        "a composite device with interface associations"
    );
    assert_eq!(d[7] as usize, LARGEST_PACKET);
    assert_eq!(u16::from_le_bytes([d[8], d[9]]), VID);
    assert_eq!(u16::from_le_bytes([d[10], d[11]]), PID);
    assert_eq!(d[17], 1, "one configuration");
    assert_eq!(pc.string(d[14]), desc::MANUFACTURER);
    assert_eq!(pc.string(d[15]), desc::PRODUCT);
    assert_eq!(pc.string(d[16]), SERIAL);

    assert_eq!(pc.sessions, 1, "configuring starts a session");
    assert!(pc.scanner.sending());
}

#[test]
fn the_configuration_puts_each_interface_where_the_cli_and_drivers_look() {
    let mut pc = plug_in();
    let enumerated = enumerate(&mut pc);
    let configuration = parse(&enumerated.configuration);

    assert_eq!(
        configuration.attributes,
        0x80 | 0x20,
        "bus powered, with remote wakeup"
    );
    assert_eq!(configuration.max_power, 50, "100 mA, in 2 mA units");
    assert_eq!(
        configuration.interface_count as usize,
        configuration.interfaces.len()
    );
    let numbers: Vec<u8> = configuration.interfaces.iter().map(|i| i.number).collect();
    assert_eq!(numbers, [0, 1, 2, 3, 4]);
    for interface in &configuration.interfaces {
        assert_eq!(
            interface.endpoint_count as usize,
            interface.endpoints.len(),
            "{interface:?}"
        );
    }
    let mut addresses: Vec<u8> = configuration
        .interfaces
        .iter()
        .flat_map(|i| &i.endpoints)
        .map(|e| e.address)
        .collect();
    let count = addresses.len();
    addresses.sort();
    addresses.dedup();
    assert_eq!(addresses.len(), count, "every endpoint has its own address");
    for endpoint in configuration.interfaces.iter().flat_map(|i| &i.endpoints) {
        assert!(
            endpoint.max_packet as usize <= LARGEST_PACKET && endpoint.address & 0x0F != 0,
            "{endpoint:?}"
        );
    }

    let keyboard = &configuration.interfaces[0];
    assert_eq!(
        keyboard.class,
        [0x03, 0x01, 0x01],
        "a HID keyboard with a BIOS mode"
    );
    assert_eq!(
        keyboard.report_length,
        Some(desc::KEYBOARD_REPORT.len() as u16)
    );
    let keys = keyboard.endpoint(true, INTERRUPT);
    assert!(keys.max_packet >= 34, "the NKRO report is 34 bytes");
    assert_eq!(keys.interval, 1);

    let commands = &configuration.interfaces[desc::INTERFACE_COMMANDS as usize];
    assert_eq!(commands.class, [0xFF, 0x00, 0x00]);
    assert_eq!(
        commands.endpoint(false, BULK).address,
        desc::EP_COMMANDS_OUT
    );
    assert_eq!(commands.endpoint(true, BULK).address, desc::EP_COMMANDS_IN);
    assert_eq!(
        enumerated.ms_os_20,
        desc::MS_OS_20,
        "the Microsoft OS 2.0 set binds WinUSB to the command interface"
    );
    assert_eq!(
        enumerated.ms_os_20[22], commands.number,
        "the set's function subset names the command interface"
    );

    let [association] = &configuration.associations[..] else {
        panic!("one interface association, for the serial port");
    };
    assert_eq!(
        (association.first, association.count, association.class),
        (2, 2, [0x02, 0x02, 0x00])
    );
    let control = &configuration.interfaces[2];
    assert_eq!(control.class[..2], [0x02, 0x02], "CDC ACM");
    control.endpoint(true, INTERRUPT);
    assert_eq!(pc.string(control.name), desc::SERIAL_PORT_NAME);
    let data = &configuration.interfaces[3];
    assert_eq!(data.class, [0x0A, 0x00, 0x00], "CDC data");
    data.endpoint(true, BULK);
    data.endpoint(false, BULK);

    let functions = &configuration.interfaces[4];
    assert_eq!(
        functions.class,
        [0x03, 0x00, 0x00],
        "a HID device with no BIOS mode"
    );
    assert_eq!(
        functions.report_length,
        Some(desc::FUNCTIONS_REPORT.len() as u16)
    );
    functions.endpoint(true, INTERRUPT);
}

#[test]
fn keys_commands_and_logs_reach_the_pc() {
    let mut pc = plug_in();
    let configuration = parse(&enumerate(&mut pc).configuration);
    let keys = configuration.interfaces[0]
        .endpoint(true, INTERRUPT)
        .address;
    let functions = configuration.interfaces[4]
        .endpoint(true, INTERRUPT)
        .address;
    let log = configuration.interfaces[3].endpoint(true, BULK).address;

    let mut bitmap = [0; 32];
    bitmap[0x04 / 8] |= 1 << (0x04 % 8);
    assert!(pc.scanner.keyboard(0, &[0x04, 0, 0, 0, 0, 0], &bitmap));
    assert!(
        !pc.scanner.keyboard(0, &[0; 6], &[0; 32]),
        "the endpoint still holds the last report"
    );
    let report = pc.take(keys).expect("the A report");
    assert_eq!(report[..2], [desc::REPORT_ID_KEYBOARD, 0]);
    assert_eq!(report[2..], bitmap);
    let again = pc.answer(
        "GET_REPORT",
        class_in(
            HID_GET_REPORT,
            0x0100 | desc::REPORT_ID_KEYBOARD as u16,
            0,
            64,
        ),
    );
    assert_eq!(again, report, "the PC can ask for the last report again");
    assert_eq!(pc.answer("GET_IDLE", class_in(HID_GET_IDLE, 0, 0, 1)), [0]);

    assert!(pc.scanner.consumer(0x00E9));
    assert_eq!(
        pc.take(keys).expect("volume up"),
        [desc::REPORT_ID_CONSUMER, 0xE9, 0x00]
    );
    assert!(pc.scanner.functions(0x8000_0001));
    assert_eq!(
        pc.take(functions).expect("function keys"),
        0x8000_0001u32.to_le_bytes()
    );

    let output = 0x0200 | desc::REPORT_ID_KEYBOARD as u16;
    pc.accept(
        "SET_REPORT with the LEDs",
        class_out(HID_SET_REPORT, output, 0, 2),
        &[desc::REPORT_ID_KEYBOARD, 0b010],
    );
    assert_eq!(pc.scanner.take_leds(), Some(0b010), "caps lock");

    pc.send(desc::EP_COMMANDS_OUT, b"ping");
    let mut packet = [0; LARGEST_PACKET];
    assert_eq!(pc.scanner.read_command(&mut packet), Some(4));
    assert_eq!(&packet[..4], b"ping");
    assert!(PacketSink::write(&mut pc.scanner, b"pong"));
    assert_eq!(pc.take(desc::EP_COMMANDS_IN).as_deref(), Some(&b"pong"[..]));

    assert!(
        !pc.scanner.log_open(),
        "no program has the serial port open yet"
    );
    pc.accept(
        "CDC SET_CONTROL_LINE_STATE",
        class_out(CDC_SET_CONTROL_LINE_STATE, DTR_AND_RTS, 2, 0),
        &[],
    );
    assert!(pc.scanner.log_open());
    assert_eq!(pc.scanner.write_log(b"loop 726 us"), 11);
    assert_eq!(pc.take(log).as_deref(), Some(&b"loop 726 us"[..]));
}

#[test]
fn a_control_answer_that_fails_is_kept_for_the_log_and_the_next_one_works() {
    let mut pc = plug_in();
    enumerate(&mut pc);
    assert_eq!(pc.scanner.take_failed_answer(), None);
    pc.wire().fail_next_answer = Some(UsbError::InvalidState);
    assert_eq!(
        pc.control_in(class_in(HID_GET_IDLE, 0, 0, 1)),
        Err(Refusal::Silent)
    );
    assert_eq!(pc.scanner.take_failed_answer(), Some(UsbError::InvalidState));
    assert_eq!(
        pc.scanner.take_failed_answer(),
        None,
        "each failure is handed out once"
    );
    assert_eq!(pc.answer("GET_IDLE", class_in(HID_GET_IDLE, 0, 0, 1)), [0]);
}

#[test]
fn a_pc_in_its_bios_gets_boot_reports() {
    let mut pc = plug_in();
    let configuration = parse(&enumerate(&mut pc).configuration);
    let keys = configuration.interfaces[0]
        .endpoint(true, INTERRUPT)
        .address;

    pc.accept(
        "SET_PROTOCOL boot",
        class_out(HID_SET_PROTOCOL, 0, 0, 0),
        &[],
    );
    assert_eq!(pc.sessions, 2, "switching protocol starts a session");
    assert!(pc.scanner.keyboard(0x02, &[0x04, 0, 0, 0, 0, 0], &[0; 32]));
    assert_eq!(
        pc.take(keys).expect("a boot report"),
        [0x02, 0, 0x04, 0, 0, 0, 0, 0]
    );
    assert!(
        pc.scanner.consumer(0x00E9),
        "a BIOS has no media keys, so there's nothing to send"
    );
    assert_eq!(pc.take(keys), None);
}

#[test]
fn a_key_wakes_a_sleeping_pc_once_and_only_if_the_pc_allows_it() {
    let mut pc = plug_in();
    enumerate(&mut pc);

    pc.wire().suspend = true;
    pc.poll();
    assert!(
        !pc.scanner.sending(),
        "nothing goes out while the PC sleeps"
    );
    pc.scanner.wake_host();
    assert_eq!(pc.wire().wakeups, 0, "this PC didn't allow remote wakeup");
    pc.wire().resume = true;
    pc.poll();
    assert!(pc.scanner.sending());

    pc.accept(
        "SET_FEATURE remote wakeup",
        standard(SET_FEATURE, DEVICE_REMOTE_WAKEUP),
        &[],
    );
    let status = pc.answer(
        "GET_STATUS",
        Setup {
            request_type: 0x80,
            request: GET_STATUS,
            value: 0,
            index: 0,
            length: 2,
        },
    );
    assert_eq!(status, [0b10, 0], "remote wakeup on, bus powered");
    pc.wire().suspend = true;
    pc.poll();
    pc.scanner.wake_host();
    pc.scanner.wake_host();
    assert_eq!(pc.wire().wakeups, 1, "one wakeup each time the PC sleeps");
    pc.wire().resume = true;
    pc.poll();
    assert!(pc.scanner.sending());
    assert_eq!(pc.sessions, 1, "a sleep keeps the session");
}

#[test]
fn a_reset_starts_over() {
    let mut pc = plug_in();
    enumerate(&mut pc);
    pc.reset();
    assert!(!pc.scanner.sending());
    assert_eq!(pc.wire().address, 0);
    assert_eq!(pc.sessions, 2, "a reset drops what was half sent");
    enumerate(&mut pc);
    assert!(pc.scanner.sending());
    assert_eq!(pc.sessions, 3);
}
