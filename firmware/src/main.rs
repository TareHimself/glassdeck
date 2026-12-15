//! The key scanner firmware: Keyglass's `rp2040_main.c` loop, one core, same order and timing.
//! Each pass services USB, the command interface and the serial link, sweeps the sensors,
//! runs `glassdeck_scanner_dsp::scanner::Runtime`, sends HID reports and the key state.
#![no_std]
#![no_main]
#![allow(
    clippy::needless_range_loop,
    reason = "indexes mirror the C so the port can be checked line by line"
)]

mod board;
mod link;
#[cfg(feature = "profile")]
mod profile;
mod recovery;
mod stack;
mod storage;
mod sweeper;
mod timing;

use core::fmt::Write as _;

use board::{RestMeasurement, Sweep};
use sweeper::{Readings, Sweeper};
use timing::{LoopTiming, Outbox, PassClock};
use glassdeck_scanner_dsp::commands::{self, AfterAnswer, Storage, StoredRefinement};
use glassdeck_scanner_dsp::layout::SENSORS;
use glassdeck_scanner_dsp::scanner::{HidReport, HidScheduler, Runtime};
use glassdeck_scanner_proto::crash::Stage;
use glassdeck_scanner_proto::keymap::MAX_BLOB;
use glassdeck_scanner_proto::serial::HostMessage;
use glassdeck_scanner_proto::usb::{
    FIRMWARE_MAX_REQUEST, FIRMWARE_PACKET, Received, Receiver, Reply, Transmitter,
};
use glassdeck_scanner_proto::usb_descriptors;
use glassdeck_scanner_usb::Scanner;
use rp2040_hal::fugit::{ExtU32, RateExtU32};
use rp2040_hal::uart::{DataBits, StopBits, UartConfig, UartPeripheral};
use rp2040_hal::usb::UsbBus;
use rp2040_hal::{Clock, Sio, Watchdog, clocks, gpio, pac};
use usb_device::class_prelude::UsbBusAllocator;

#[unsafe(link_section = ".boot2")]
#[used]
static BOOT2: [u8; 256] = rp2040_boot2::BOOT_LOADER_W25Q080;

const XOSC_HZ: u32 = 12_000_000;
/// The release, then the commit this build came from. The release changes only when one is made.
const VERSION: &[u8] = concat!(
    "glassdeck-scanner ",
    env!("CARGO_PKG_VERSION"),
    "+",
    env!("GLASSDECK_COMMIT"),
    "\0"
)
.as_bytes();
const BRIDGE_HEARTBEAT_MS: u32 = 1000;
/// A bridge counts as connected for three heartbeats after its last good response.
const BRIDGE_ACK_LIFETIME_US: u64 = 3 * BRIDGE_HEARTBEAT_MS as u64 * 1000;
const FULL_SWEEP_EVERY_MS: u32 = 16;
const VENDOR_PACKETS_PER_PASS: u32 = 4;
/// A command whose packets stop arriving for this long is dropped.
const COMMAND_IDLE_TIMEOUT_MS: u32 = 1000;
const BOOTLOADER_DELAY_MS: u32 = 50;
const COMPUTER_RESET_HOLD_MS: u32 = 200;
/// A failed save waits this long before the next try, so a failing flash isn't written every pass.
const SAVE_RETRY_MS: u32 = 60_000;

type CommandReceiver = Receiver<FIRMWARE_PACKET, FIRMWARE_MAX_REQUEST>;
type CommandTransmitter = Transmitter<FIRMWARE_PACKET, FIRMWARE_MAX_REQUEST>;

/// What the command interface asked for, done once its answer is out.
#[derive(Default)]
struct Pending {
    enter_bootloader: bool,
    reset_computer: bool,
}

/// Builds a value into its own static from a separate function, so any temporary copy the
/// compiler makes lives only while that function runs, not for as long as main.
macro_rules! in_static {
    ($t:ty, $init:expr) => {{
        static mut SLOT: core::mem::MaybeUninit<$t> = core::mem::MaybeUninit::uninit();
        #[inline(never)]
        fn init(slot: &'static mut core::mem::MaybeUninit<$t>) -> &'static mut $t {
            slot.write($init)
        }
        // SAFETY: main runs once, so each slot is written and borrowed once.
        init(unsafe { &mut *core::ptr::addr_of_mut!(SLOT) })
    }};
}

struct Commands {
    receiver: CommandReceiver,
    transmitter: CommandTransmitter,
    last_rx_ms: u32,
}

impl Commands {
    /// Keyglass `rp2040_usb_vendor_service`: one bounded pass that never waits on the endpoint.
    fn service(
        &mut self,
        now_ms: u32,
        scanner: &mut Scanner<'_, UsbBus>,
        rt: &mut Runtime,
        store: &mut storage::Store,
        pending: &mut Pending,
    ) {
        self.transmitter
            .step(now_ms, VENDOR_PACKETS_PER_PASS, scanner);
        let mut packet = [0u8; FIRMWARE_PACKET];
        for _ in 0..VENDOR_PACKETS_PER_PASS {
            if self.transmitter.is_busy() {
                break;
            }
            let Some(n) = scanner.read_command(&mut packet) else {
                break;
            };
            if n > 0 {
                self.feed(&packet[..n], rt, store, pending);
                self.last_rx_ms = now_ms;
            }
        }
        if self.transmitter.is_busy() {
            self.transmitter
                .step(now_ms, VENDOR_PACKETS_PER_PASS, scanner);
        }
        if self.receiver.is_busy()
            && now_ms.wrapping_sub(self.last_rx_ms) >= COMMAND_IDLE_TIMEOUT_MS
        {
            self.receiver.reset();
        }
    }

    fn feed(
        &mut self,
        packet: &[u8],
        rt: &mut Runtime,
        store: &mut storage::Store,
        pending: &mut Pending,
    ) {
        match self.receiver.push(packet) {
            Received::Pending => {}
            Received::Refused => self.transmitter.start(Reply::Nak, 0),
            Received::Request { command, payload } => {
                let answer = commands::answer(
                    rt,
                    store,
                    VERSION,
                    command,
                    payload,
                    self.transmitter.payload_mut(),
                );
                self.transmitter.start(answer.reply, answer.len);
                match answer.then {
                    AfterAnswer::Nothing => {}
                    AfterAnswer::EnterBootloader => pending.enter_bootloader = true,
                    AfterAnswer::ResetComputer => pending.reset_computer = true,
                }
            }
        }
    }

    fn reset(&mut self) {
        self.receiver.reset();
        self.transmitter.reset();
    }
}

/// Changes that make the bridge want a fresh key state even when no key moved.
#[derive(PartialEq, Eq)]
struct Reported {
    bitmap: [u8; 32],
    leds: u8,
    profile: u32,
    actuation_mode: u32,
    platform: u32,
    layers: u32,
    function_events: u16,
}

impl Reported {
    fn of(rt: &Runtime) -> Self {
        Self {
            bitmap: rt.key_bitmap,
            leds: rt.host_state_status,
            profile: rt.active_profile,
            actuation_mode: rt.effective_actuation_mode(),
            platform: rt.platform_code,
            layers: rt.effective_layer_bitfield,
            function_events: rt.of_event_seq,
        }
    }
}

fn reset_computer(link: &mut link::Link, bridge_ack_expires_us: &mut u64) {
    board::gpio_init(board::SOC_RESET);
    board::gpio_set_output(board::SOC_RESET);
    board::gpio_put(board::SOC_RESET, true);
    board::gpio_put(board::SOC_POWER, true);
    board::sleep_ms(COMPUTER_RESET_HOLD_MS);
    link.discard_input();
    *bridge_ack_expires_us = 0;
    board::gpio_put(board::SOC_RESET, false);
}

#[cortex_m_rt::entry]
fn main() -> ! {
    stack::paint();
    let mut unlogged_crash = recovery::boot();
    #[cfg(feature = "crash-drill")]
    recovery::crash_drill();
    let mut pac = pac::Peripherals::take().expect("taken once");
    let mut watchdog = Watchdog::new(pac.WATCHDOG);
    let clocks = clocks::init_clocks_and_plls(
        XOSC_HZ,
        pac.XOSC,
        pac.CLOCKS,
        pac.PLL_SYS,
        pac.PLL_USB,
        &mut pac.RESETS,
        &mut watchdog,
    )
    .unwrap_or_else(|_| panic!("the 12 MHz crystal didn't start"));
    // Started before anything else can hang, so a hang during setup still ends in a reset.
    watchdog.start(recovery::WATCHDOG_TIMEOUT_US.micros());
    let mut sio = Sio::new(pac.SIO);
    let pins = gpio::Pins::new(
        pac.IO_BANK0,
        pac.PADS_BANK0,
        sio.gpio_bank0,
        &mut pac.RESETS,
    );

    board::init_pins();
    board::init_adc(&mut pac.RESETS);
    let uart_pins = (
        pins.gpio8.into_function::<gpio::FunctionUart>(),
        pins.gpio9.into_function::<gpio::FunctionUart>(),
    );
    let _uart = UartPeripheral::new(pac.UART1, uart_pins, &mut pac.RESETS)
        .enable(
            UartConfig::new(board::UART_BAUD.Hz(), DataBits::Eight, None, StopBits::One),
            clocks.peripheral_clock.freq(),
        )
        .expect("921600 baud divides the peripheral clock");
    let unique_id = storage::unique_id();

    let rt: &'static mut Runtime = {
        // Initialized before main, from flash like any other static: no stack copy.
        static mut RUNTIME: Runtime = Runtime::DEFAULT;
        // SAFETY: main runs once, so this is the only reference.
        unsafe { &mut *core::ptr::addr_of_mut!(RUNTIME) }
    };
    let mut store = storage::Store::mount();
    let commands: &'static mut Commands = in_static!(
        Commands,
        Commands {
            receiver: Receiver::default(),
            transmitter: Transmitter::default(),
            last_rx_ms: 0,
        }
    );
    if store.is_mounted() {
        let scratch: &mut [u8; MAX_BLOB] = commands.transmitter.payload_mut();
        store.load_boot_state(rt, scratch);
        let buf = scratch.first_chunk_mut().expect("the scratch holds a refinement record");
        if let StoredRefinement::Installed(record) = store.read_refinement(buf) {
            rt.install_refinement(record.payload());
        }
    }

    let bus: &'static UsbBusAllocator<UsbBus> = cortex_m::singleton!(: UsbBusAllocator<UsbBus> =
        UsbBusAllocator::new(UsbBus::new(pac.USBCTRL_REGS, pac.USBCTRL_DPRAM, clocks.usb_clock, true, &mut pac.RESETS)))
    .expect("taken once");
    let serial_number: &'static [u8; 16] =
        cortex_m::singleton!(: [u8; 16] = usb_descriptors::serial_number(&unique_id))
            .expect("taken once");
    let mut scanner = Scanner::new(
        bus,
        core::str::from_utf8(serial_number).expect("the serial number is hex digits"),
        UsbBus::remote_wakeup,
    );
    let mut link = link::Link::new(&mut pac.RESETS);

    let raw: &'static mut Readings =
        cortex_m::singleton!(: Readings = [0; SENSORS]).expect("taken once");
    let mut spare: Option<&'static mut Readings> =
        Some(cortex_m::singleton!(: Readings = [0; SENSORS]).expect("taken once"));
    let rest: &'static mut RestMeasurement =
        cortex_m::singleton!(: RestMeasurement = RestMeasurement::new()).expect("taken once");
    // With no frame identified yet these are only starting offsets; the first attached frame
    // gets its own measurement.
    board::measure_rest(raw, rest);
    rt.baseline_adc = rest.mean;

    let mut hid = HidScheduler::default();
    let mut last_report = HidReport::default();
    let mut pending = Pending::default();
    let mut bridge_ack_expires_us = 0u64;
    let mut reported = Reported::of(rt);
    let boot_ms = board::now_ms();
    let mut healthy = false;
    let mut last_full_ms = boot_ms;
    let mut last_uart_ms = boot_ms.wrapping_sub(BRIDGE_HEARTBEAT_MS);
    let mut platform_save_failed_ms: Option<u32> = None;
    // Started after the boot rest measurement, which uses the ADC from this core.
    let mut sweeper = Sweeper::spawn(&mut pac.PSM, &mut pac.PPB, &mut sio.fifo);
    begin_sweep(&mut sweeper, raw, &mut last_full_ms);
    let mut timing = LoopTiming::new(boot_ms);
    #[cfg(feature = "profile")]
    let mut profiler =
        profile::Profiler::start(cortex_m::Peripherals::take().expect("taken once").SYST);
    let log: &'static mut Outbox =
        cortex_m::singleton!(: Outbox = Outbox::new()).expect("taken once");

    loop {
        let mut clock = PassClock::start(board::now_us());
        watchdog.feed();
        if scanner.poll() {
            // A new session knows nothing of earlier reports or a half-received command.
            hid = HidScheduler::default();
            commands.reset();
        }
        if let Some(leds) = scanner.take_leds() {
            rt.host_state_status = leds;
        }
        if let Some(e) = scanner.take_failed_answer() {
            let _ = write!(log, "answering a USB control request failed: {e:?}\r\n");
        }

        commands.service(board::now_ms(), &mut scanner, rt, &mut store, &mut pending);

        link.receive(|message| match message {
            HostMessage::Response(response) => {
                if !response.rejected {
                    bridge_ack_expires_us = board::now_us() + BRIDGE_ACK_LIFETIME_US;
                }
                rt.handle_response(response);
            }
            HostMessage::Mask(mask) => rt.set_key_mask(*mask),
            HostMessage::Send(send) => rt.send_key(*send),
        });

        if pending.enter_bootloader && !commands.transmitter.is_busy() {
            board::sleep_ms(BOOTLOADER_DELAY_MS);
            recovery::enter_usb_boot();
        }
        if pending.reset_computer && !commands.transmitter.is_busy() {
            pending.reset_computer = false;
            reset_computer(&mut link, &mut bridge_ack_expires_us);
        }
        clock.end(Stage::Usb, board::now_us());

        // Core 1 swept these during the last pass; it sweeps the next ones during this one.
        let swept = sweeper.finish().expect("a sweep is always in flight");
        let raw = swept.readings;
        let scan_us = swept.started_us;
        let scan_ms = (scan_us / 1000) as u32;
        let mut full = swept.sweep == Sweep::All;
        let next = spare.take().expect("the spare buffer is free");
        begin_sweep(&mut sweeper, next, &mut last_full_ms);
        clock.end(Stage::Sweep, board::now_us());
        if rt.poll_frame(raw, scan_ms) {
            // Measuring rest uses the ADC, so core 1 must be idle first.
            let early = sweeper.finish().expect("a sweep is in flight");
            board::measure_rest(raw, rest);
            full = true;
            last_full_ms = board::now_ms();
            store.load_rest_reference(rt);
            let calibrated_ms = board::now_ms();
            let bridge_connected = board::now_us() < bridge_ack_expires_us;
            rt.calibrate(&rest.mean, &rest.unstable, calibrated_ms, bridge_connected);
            begin_sweep(&mut sweeper, early.readings, &mut last_full_ms);
        }
        clock.end(Stage::Frame, board::now_us());
        let sending = scanner.sending();
        rt.set_time(scan_us);
        // A macro moves on once its last step's report is with the endpoint, so none is skipped.
        rt.set_hid_ready(sending && hid.caught_up(&last_report));
        let report = rt.process_scan(raw);
        if report != last_report {
            scanner.wake_host();
        }
        clock.end(Stage::Scan, board::now_us());
        let now_ms = board::now_ms();
        if rt.finish_scan(now_ms) && !store.save_rest_reference(rt) {
            let _ = write!(log, "saving the rest reference failed\r\n");
        }
        let platform_save_due = platform_save_failed_ms
            .is_none_or(|failed_ms| now_ms.wrapping_sub(failed_ms) >= SAVE_RETRY_MS);
        if rt.platform_dirty && platform_save_due {
            if store.save_platform_code(rt.platform_code) {
                rt.platform_dirty = false;
                platform_save_failed_ms = None;
            } else {
                platform_save_failed_ms = Some(now_ms);
                let _ = write!(log, "saving the platform failed\r\n");
            }
        }
        clock.end(Stage::Finish, board::now_us());
        hid.step(&report, sending, sending, &mut scanner);
        last_report = report;
        clock.end(Stage::Hid, board::now_us());

        let now_reported = Reported::of(rt);
        if now_reported != reported || now_ms.wrapping_sub(last_uart_ms) >= BRIDGE_HEARTBEAT_MS {
            let seq = link.next_seq();
            link.send(&rt.key_state(seq, now_ms).encode());
            reported = now_reported;
            last_uart_ms = now_ms;
        }
        if rt.qc_mode && full {
            let seq = link.next_seq();
            link.send(&rt.sensor_readings(seq).encode());
        }
        link.pump();
        clock.end(Stage::Link, board::now_us());

        if !healthy && now_ms.wrapping_sub(boot_ms) >= recovery::HEALTHY_AFTER_MS {
            recovery::mark_healthy();
            healthy = true;
        }

        timing.record(&clock);
        let log_open = scanner.log_open();
        if !log_open {
            log.clear();
        } else if let Some(crash) = unlogged_crash.take() {
            let _ = write!(log, "restarted after it {crash}\r\n");
        }
        timing.report(now_ms, log_open.then_some(&mut *log));
        #[cfg(feature = "profile")]
        profiler.step(log_open, log);
        if let Some(packet) = log.next_packet() {
            let n = scanner.write_log(packet);
            log.mark_sent(n);
        }
        spare = Some(raw);
    }
}

/// Starts the next sweep on core 1: all sensors every `FULL_SWEEP_EVERY_MS`, otherwise only the
/// key sensors.
fn begin_sweep(sweeper: &mut Sweeper, readings: &'static mut Readings, last_full_ms: &mut u32) {
    let now_us = board::now_us();
    let now_ms = (now_us / 1000) as u32;
    let sweep = if now_ms.wrapping_sub(*last_full_ms) >= FULL_SWEEP_EVERY_MS {
        *last_full_ms = now_ms;
        Sweep::All
    } else {
        Sweep::Keys
    };
    sweeper.begin(readings, sweep, now_us);
}
