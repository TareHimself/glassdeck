//! The PC's end of the Link over USB: finds the receiver's own USB function, drops what's left of the
//! last session, starts one with a vendor request, and gives it nusb's pipes. It also says when the
//! keyboard is plugged in.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use glassdeck_proto::connection::Connection;
use glassdeck_proto::usb::{
    INTERFACE_CLASS, INTERFACE_PROTOCOL, INTERFACE_SUBCLASS, KEYBOARD, NEW_SESSION, ReceivePipe, SendPipe, TRANSFER, UsbConnection,
};
use nusb::descriptors::TransferType;
use nusb::hotplug::HotplugEvent;
use nusb::transfer::{Buffer, Bulk, ControlOut, ControlType, Direction, EndpointDirection, In, Out, Recipient, TransferError};
use nusb::{DeviceInfo, Endpoint, Interface, MaybeFuture};
use tokio_stream::StreamExt;

use crate::system::time_of_day;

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

/// Hears each time Windows says the keyboard is plugged in, which is also when the receiver adds its USB
/// function. Only one waits to be read, as that's enough to try again.
pub fn watch_for_keyboard() -> Result<mpsc::Receiver<()>> {
    let mut devices = nusb::watch_devices().context("watching for the keyboard")?;
    let runtime = tokio::runtime::Builder::new_current_thread().build().context("watching for the keyboard")?;
    let (plugged_in, plugs) = mpsc::sync_channel(1);
    let watch = async move {
        while let Some(event) = devices.next().await {
            if let HotplugEvent::Connected(device) = event
                && is_keyboard(&device)
            {
                println!("{} Link: the keyboard was plugged in", time_of_day());
                if !tell(&plugged_in) {
                    return;
                }
            }
        }
    };
    thread::Builder::new().name("usb devices".into()).spawn(move || runtime.block_on(watch)).context("watching for the keyboard")?;
    Ok(plugs)
}

/// Returns whether anything's still listening.
fn tell(plugged_in: &SyncSender<()>) -> bool {
    !matches!(plugged_in.try_send(()), Err(TrySendError::Disconnected(())))
}

fn is_keyboard(device: &DeviceInfo) -> bool {
    device.vendor_id() == KEYBOARD.vendor && device.product_id() == KEYBOARD.product
}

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

/// The one keyboard among `found`. With two, nothing says which one a session is meant for.
fn only_keyboard<T>(mut found: Vec<T>) -> Result<T> {
    match found.len() {
        0 => bail!("the keyboard isn't on USB (looked for {KEYBOARD})"),
        1 => Ok(found.remove(0)),
        n => bail!("{n} keyboards are plugged in; unplug all but one"),
    }
}

fn open() -> Result<Function> {
    let keyboards = nusb::list_devices().wait().context("listing USB devices")?.filter(is_keyboard).collect();
    let device = only_keyboard(keyboards)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_waits_to_be_read_and_it_stops_once_nothings_listening() {
        let (plugged_in, plugs) = mpsc::sync_channel(1);
        assert!((0..3).all(|_| tell(&plugged_in)));
        assert_eq!(plugs.try_iter().count(), 1);
        drop(plugs);
        assert!(!tell(&plugged_in));
    }

    #[test]
    fn a_session_only_starts_with_exactly_one_keyboard_plugged_in() {
        assert_eq!(only_keyboard(vec!["desk"]).unwrap(), "desk");
        assert!(only_keyboard(Vec::<&str>::new()).unwrap_err().to_string().contains("isn't on USB"));
        assert_eq!(only_keyboard(vec!["desk", "spare"]).unwrap_err().to_string(), "2 keyboards are plugged in; unplug all but one");
    }

    #[test]
    fn windows_lets_it_keep_watching() {
        let plugs = watch_for_keyboard().unwrap();
        assert_ne!(plugs.recv_timeout(Duration::from_millis(200)), Err(mpsc::RecvTimeoutError::Disconnected), "it stopped watching");
    }
}
