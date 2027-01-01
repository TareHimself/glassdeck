//! Runs a package's `host.luau` for a script that has no keyboard, and gives what it sends.

use std::rc::Rc;

use glassdeck_host::{HostSide, Services};
use glassdeck_luau::messages::Sent;
use glassdeck_mcp::LogKind;
use glassdeck_package::Deck;
use glassdeck_proto::compositor::MAX_SCRIPT_PAYLOAD_LEN;

use super::Studio;
use super::log::Log;
use crate::host_half::{HostStart, host_does, run_host, start_host};

pub struct RunningHost {
    id: String,
    /// None once it has stopped
    side: Option<HostSide>,
    /// The app in front that it last heard of
    focused_app: Option<String>,
    log: Log,
}

impl RunningHost {
    /// Never fails: one that can't start has stopped, and the log says why.
    pub fn start(deck: &Rc<Deck>, studio: &Studio) -> Self {
        let (id, log) = (deck.id().to_string(), studio.log.clone());
        let services = Services::silent(studio.internet);
        let options = serde_json::Map::new();
        let start = HostStart { services: &services, message_limit: Some(MAX_SCRIPT_PAYLOAD_LEN), print: log.printer(&id), wake: None, options: &options };
        let side = start_host(deck, start).unwrap_or_else(|e| {
            log.error(&id, &e.context("couldn't start host.luau"));
            None
        });
        Self { id, side, focused_app: focused_app(&log).flatten(), log }
    }

    pub fn has_stopped(&self) -> bool {
        self.side.is_none()
    }

    /// Runs its timers and answers, and gives the messages it has sent the keyboard half since.
    pub fn step(&mut self) -> Vec<Sent> {
        self.follow_focused_app();
        let (id, log) = (&self.id, &self.log);
        run_host(&mut self.side, &|text| log.add(id, LogKind::Error, text));
        self.side.as_ref().map(HostSide::take_messages).unwrap_or_default()
    }

    fn follow_focused_app(&mut self) {
        if let Some(app) = focused_app(&self.log)
            && app != self.focused_app
        {
            let (id, log) = (&self.id, &self.log);
            host_does(&mut self.side, &|text| log.add(id, LogKind::Error, text), |side| side.set_focused_app(app.as_deref()));
            self.focused_app = app;
        }
    }
}

/// The app in front, if there is one. None if that can't be found out.
fn focused_app(log: &Log) -> Option<Option<String>> {
    glassdeck_platform::focused_app().map_err(|e| log.note_once(format!("host.luau missed a change of the app in front: {e:#}"))).ok()
}
