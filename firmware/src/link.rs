//! The serial link to the keyboard's computer: UART1 at 921600 8N1, HDLC frames. Sent frames
//! wait in a queue that DMA drains, so the main loop never waits on the line unless it's full.

use glassdeck_scanner_proto::hdlc::{self, Decoder, SERIAL_MAX_PAYLOAD};
use glassdeck_scanner_proto::serial::{RESPONSE_LEN, Response, SENSOR_READINGS_LEN};
use core::sync::atomic::{Ordering, compiler_fence};
use rp2040_hal::pac;

const WIRE_LEN: usize = hdlc::max_encoded_len(SENSOR_READINGS_LEN);
/// A power of two, so the wrapping byte counts below index it correctly.
const QUEUE_LEN: usize = 2048;
const TX_CHANNEL: usize = 0;
const DREQ_UART1_TX: u8 = 22;

fn uart() -> &'static pac::uart0::RegisterBlock {
    // SAFETY: UART1 is the link's alone, set up by the HAL before the loop.
    unsafe { &*pac::UART1::ptr() }
}

fn tx_dma() -> &'static pac::dma::CH {
    // SAFETY: this DMA channel is the link's alone.
    unsafe { (*pac::DMA::ptr()).ch(TX_CHANNEL) }
}

pub struct Link {
    decoder: Decoder<SERIAL_MAX_PAYLOAD>,
    wire: [u8; WIRE_LEN],
    queue: [u8; QUEUE_LEN],
    /// Bytes ever queued and ever sent, wrapping; their difference is what waits.
    queued: usize,
    sent: usize,
    /// Bytes the running DMA transfer is sending, from `sent` on.
    in_flight: usize,
    seq: u32,
}

impl Link {
    pub fn new(resets: &mut pac::RESETS) -> Self {
        resets.reset().modify(|_, w| w.dma().clear_bit());
        while resets.reset_done().read().dma().bit_is_clear() {}
        uart().uartdmacr().modify(|_, w| w.txdmae().set_bit());
        Self {
            decoder: Decoder::default(),
            wire: [0; WIRE_LEN],
            queue: [0; QUEUE_LEN],
            queued: 0,
            sent: 0,
            in_flight: 0,
            seq: 0,
        }
    }

    /// Numbers the next message, from 1 and wrapping.
    pub fn next_seq(&mut self) -> u32 {
        self.seq = self.seq.wrapping_add(1);
        self.seq
    }

    /// Queues one frame. Waits only while the queue has no room for it.
    pub fn send(&mut self, payload: &[u8]) {
        let len = hdlc::encode::<SERIAL_MAX_PAYLOAD>(payload, &mut self.wire)
            .expect("scanner messages fit the link");
        while QUEUE_LEN - self.queued.wrapping_sub(self.sent) < len {
            self.pump();
        }
        for &b in &self.wire[..len] {
            self.queue[self.queued % QUEUE_LEN] = b;
            self.queued = self.queued.wrapping_add(1);
        }
        self.pump();
    }

    /// Once the running transfer ends, starts the next one. Call every loop: a frame that wraps
    /// past the queue's end goes out as two transfers.
    pub fn pump(&mut self) {
        if self.in_flight > 0 {
            if tx_dma().ch_ctrl_trig().read().busy().bit_is_set() {
                return;
            }
            self.sent = self.sent.wrapping_add(self.in_flight);
            self.in_flight = 0;
        }
        let waiting = self.queued.wrapping_sub(self.sent);
        if waiting == 0 {
            return;
        }
        let start = self.sent % QUEUE_LEN;
        let len = waiting.min(QUEUE_LEN - start);
        compiler_fence(Ordering::SeqCst);
        let ch = tx_dma();
        ch.ch_read_addr()
            .write(|w| unsafe { w.bits(self.queue[start..].as_ptr() as u32) });
        ch.ch_write_addr()
            .write(|w| unsafe { w.bits(uart().uartdr().as_ptr() as u32) });
        ch.ch_trans_count().write(|w| unsafe { w.bits(len as u32) });
        ch.ch_ctrl_trig().write(|w| unsafe {
            w.data_size()
                .size_byte()
                .incr_read()
                .set_bit()
                .incr_write()
                .clear_bit()
                .treq_sel()
                .bits(DREQ_UART1_TX)
                .chain_to()
                .bits(TX_CHANNEL as u8)
                .irq_quiet()
                .set_bit()
                .en()
                .set_bit()
        });
        self.in_flight = len;
    }

    /// Reads every byte waiting, calling `on_response` for each valid response. Like the stock
    /// firmware, frames that aren't a 4-byte response to a key-state or sensor message are dropped.
    pub fn receive(&mut self, mut on_response: impl FnMut(&Response)) {
        while uart().uartfr().read().rxfe().bit_is_clear() {
            let b = uart().uartdr().read().data().bits();
            if let Some(Ok(payload)) = self.decoder.push(b)
                && payload.len() == RESPONSE_LEN
                && let Ok(response) = Response::parse(payload)
            {
                on_response(&response);
            }
        }
    }

    /// Drops everything received so far, after resetting the keyboard's computer.
    pub fn discard_input(&mut self) {
        while uart().uartfr().read().rxfe().bit_is_clear() {
            let _ = uart().uartdr().read();
        }
        self.decoder = Decoder::default();
    }
}
