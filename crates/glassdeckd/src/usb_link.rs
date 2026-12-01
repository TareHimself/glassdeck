//! The PC's end of the Link over USB: finds the receiver's own USB function, drops what's left of the
//! last session, starts one with a vendor request, and gives it nusb's pipes.

use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use glassdeck_proto::connection::Connection;
use glassdeck_proto::usb::{
    INTERFACE_CLASS, INTERFACE_PROTOCOL, INTERFACE_SUBCLASS, NEW_SESSION, ReceivePipe, SendPipe, TRANSFER, UsbConnection,
};
use nusb::descriptors::TransferType;
use nusb::transfer::{Buffer, Bulk, ControlOut, ControlType, Direction, EndpointDirection, In, Out, Recipient, TransferError};
use nusb::{Endpoint, Interface, MaybeFuture};

/// The keyboard's USB device: the stock bridge's VID and PID, with our function beside garfield's.
const KEYBOARD_VID: u16 = 0x3761;
const KEYBOARD_PID: u16 = 0x0104;
const CONTROL_TIMEOUT: Duration = Duration::from_secs(2);
/// How long a closing session's sends get to finish. A cancelled one can leave the keyboard with part
/// of a transfer.
const FINISH_SENDS: Duration = Duration::from_millis(500);
/// How long cancelled transfers get to come back. nusb keeps their memory either way.
const CANCELLED: Duration = Duration::from_secs(5);

/// Data from the last session has finished arriving once there's been none for this long, or it's
/// been arriving for `OLD_DATA`.
const QUIET: Duration = Duration::from_millis(20);
const OLD_DATA: Duration = Duration::from_millis(500);

/// Starts a session with the keyboard, which ends any it already has.
pub fn connect() -> Result<Arc<dyn Connection>> {
    let Function { interface, out, input } = open()?;
    let sending = interface.endpoint::<Bulk, Out>(out).context("opening the endpoint to the keyboard")?;
    let mut receiving = interface.endpoint::<Bulk, In>(input).context("opening the endpoint from the keyboard")?;
    drop_old_data(&mut receiving).context("dropping what's left of the last session")?;
    let request = ControlOut {
        control_type: ControlType::Vendor,
        recipient: Recipient::Interface,
        request: NEW_SESSION,
        value: 0,
        index: u16::from(interface.interface_number()),
        data: &[],
    };
    interface.control_out(request, CONTROL_TIMEOUT).wait().context("starting a session on the keyboard")?;
    let session = UsbConnection::start(Box::new(Sending(sending)), Box::new(Receiving(receiving))).context("reading from the keyboard")?;
    Ok(Arc::new(session))
}

/// The keyboard cancels its own transfers when a session starts, but its USB controller can still hold
/// some of their data.
fn drop_old_data(receiving: &mut Endpoint<Bulk, In>) -> io::Result<()> {
    let until = Instant::now() + OLD_DATA;
    while Instant::now() < until {
        let read = receiving.transfer_blocking(Buffer::new(TRANSFER), QUIET);
        match read.status {
            Ok(()) => {}
            Err(TransferError::Cancelled) if read.actual_len > 0 => {}
            Err(TransferError::Cancelled) => return Ok(()),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// The receiver's function on the keyboard, claimed, with its bulk endpoints' addresses.
struct Function {
    interface: Interface,
    out: u8,
    input: u8,
}

fn open() -> Result<Function> {
    let device = nusb::list_devices()
        .wait()
        .context("listing USB devices")?
        .find(|d| d.vendor_id() == KEYBOARD_VID && d.product_id() == KEYBOARD_PID)
        .with_context(|| format!("the keyboard isn't on USB (looked for {KEYBOARD_VID:04x}:{KEYBOARD_PID:04x})"))?;
    let number = device
        .interfaces()
        .find(|i| (i.class(), i.subclass(), i.protocol()) == (INTERFACE_CLASS, INTERFACE_SUBCLASS, INTERFACE_PROTOCOL))
        .map(|i| i.interface_number())
        .context("the keyboard has no Glassdeck USB function; is Glassdeck running on it?")?;
    let interface = device.open().wait().context("opening the keyboard")?.claim_interface(number).wait().context("claiming the Glassdeck USB function")?;
    let descriptor = interface.descriptor().context("the Glassdeck USB function has no descriptor")?;
    let bulk = |direction: Direction| {
        descriptor
            .endpoints()
            .find(|e| e.transfer_type() == TransferType::Bulk && e.direction() == direction)
            .map(|e| e.address())
            .with_context(|| format!("the Glassdeck USB function has no bulk {direction:?} endpoint"))
    };
    let (out, input) = (bulk(Direction::Out)?, bulk(Direction::In)?);
    Ok(Function { interface, out, input })
}

struct Sending(Endpoint<Bulk, Out>);

impl SendPipe for Sending {
    fn submit(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut buffer = Buffer::new(bytes.len());
        buffer.extend_from_slice(bytes);
        self.0.submit(buffer);
        Ok(())
    }

    fn pending(&self) -> usize {
        self.0.pending()
    }

    fn wait(&mut self, timeout: Duration) -> Option<io::Result<()>> {
        self.0.wait_next_complete(timeout).map(|done| done.status.map_err(Into::into))
    }

    fn cancel(&mut self) {
        let until = Instant::now() + FINISH_SENDS;
        while self.pending() > 0 {
            match self.wait(until.saturating_duration_since(Instant::now())) {
                Some(Ok(())) => {}
                Some(Err(_)) | None => break,
            }
        }
        cancel(&mut self.0);
    }
}

struct Receiving(Endpoint<Bulk, In>);

impl ReceivePipe for Receiving {
    fn submit(&mut self) -> io::Result<()> {
        self.0.submit(Buffer::new(TRANSFER));
        Ok(())
    }

    fn wait(&mut self, timeout: Duration) -> Option<io::Result<Vec<u8>>> {
        self.0.wait_next_complete(timeout).map(|done| {
            done.status?;
            let mut data = done.buffer.into_vec();
            data.truncate(done.actual_len);
            Ok(data)
        })
    }

    fn cancel(&mut self) {
        cancel(&mut self.0);
    }
}

fn cancel<D: EndpointDirection>(endpoint: &mut Endpoint<Bulk, D>) {
    endpoint.cancel_all();
    let until = Instant::now() + CANCELLED;
    while endpoint.pending() > 0 {
        if endpoint.wait_next_complete(until.saturating_duration_since(Instant::now())).is_none() {
            eprintln!("USB link: {} cancelled transfers haven't come back", endpoint.pending());
            return;
        }
    }
}
