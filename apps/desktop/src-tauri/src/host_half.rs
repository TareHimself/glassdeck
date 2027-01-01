//! Starts a package's host half as glassdeckd does, and passes on what it sends the keyboard half.

use std::rc::Rc;
use std::time::Instant;

use anyhow::Result;
use glassdeck_gpu::state::CanvasState;
use glassdeck_host::{HostSide, Services, Sources, Wake};
use glassdeck_luau::options::Secrets;
use glassdeck_luau::{PackageResources, Print};
use glassdeck_package::{Deck, PackageType};
use serde_json::{Map, Value as Json};

use crate::script_log;

/// What a host half runs with. It never gets secrets.
pub struct HostStart<'a> {
    pub services: &'a Services,
    /// The most one message to the keyboard half may be
    pub message_limit: Option<usize>,
    pub print: Print,
    /// Called when a `net` answer arrives. None when the caller looks for them by itself
    pub wake: Option<Wake>,
    /// Option values by path; the rest are at their defaults
    pub options: &'a Map<String, Json>,
}

/// `None` for a package with neither options nor a `host.luau`.
pub fn start_host(deck: &Rc<Deck>, start: HostStart) -> Result<Option<HostSide>> {
    let is_layer = deck.id().package_type() == PackageType::Layer;
    let sources = Sources {
        label: "host.luau".into(),
        // A layer's config.luau declares actions, for the keyboard half.
        options: if is_layer { None } else { deck.options_script()? },
        host: deck.host_script()?,
        resources: Some(PackageResources::of(deck)),
        live: !is_layer,
        message_limit: start.message_limit,
        print: start.print,
        messages: deck.bridge_script()?,
        wake: start.wake,
        package: None,
    };
    let host = HostSide::start(sources, start.services)?;
    if let Some(host) = &host {
        let chosen = host.first().resolve_stored(start.options);
        script_log::dropped_options(deck.id().as_str(), &chosen.dropped);
        host.apply_options(&chosen.values, &Secrets::new(), None)?;
    }
    Ok(host)
}

/// A keyboard half that hears its host half.
pub trait KeyboardHalf {
    fn deliver_options(&self, payload: &[u8]) -> Result<()>;
    fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()>;
}

impl KeyboardHalf for CanvasState {
    fn deliver_options(&self, payload: &[u8]) -> Result<()> {
        self.deliver_options(payload)
    }

    fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()> {
        self.deliver_message(message, payload)
    }
}

/// Runs the host half's timers and answers. It stops on its own errors, which go to `log`.
pub fn run_host(running: &mut Option<HostSide>, log: &dyn Fn(String)) {
    host_does(running, log, |host| host.run_timers(Instant::now()).and_then(|()| host.run_answers()));
}

/// Does `act` with the host half, if it's still running.
pub fn host_does(running: &mut Option<HostSide>, log: &dyn Fn(String), act: impl FnOnce(&HostSide) -> Result<()>) {
    if let Some(host) = running
        && let Err(e) = act(host)
    {
        log(format!("{e:#}; host.luau stopped"));
        *running = None;
    }
}

/// Runs the host half, and gives `keyboard` what it sent. The keyboard half's errors come back.
pub fn step_host(running: &mut Option<HostSide>, keyboard: &dyn KeyboardHalf, log: &dyn Fn(String)) -> Result<()> {
    run_host(running, log);
    let Some(host) = running else { return Ok(()) };
    if let Some(payload) = host.take_options() {
        keyboard.deliver_options(&payload)?;
    }
    for sent in host.take_messages() {
        keyboard.deliver_message(sent.message, &sent.payload)?;
    }
    Ok(())
}
