//! The messages an AI sends a script, in place of its `host.luau`.

use std::collections::VecDeque;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use glassdeck_luau::messages::read_messages;
use glassdeck_mcp::TestMessage;
use glassdeck_messages::{Messages, check_size, encode, from_json};
use glassdeck_proto::compositor::MAX_SCRIPT_PAYLOAD_LEN;

use super::Studio;
use super::request::{Package, run_for};

pub struct DueMessage {
    pub at: Duration,
    pub name: String,
    pub number: u16,
    pub payload: Vec<u8>,
}

/// The messages to come, in order, and how long the run takes.
pub struct Schedule {
    messages: VecDeque<DueMessage>,
    pub run_for: Duration,
}

impl Schedule {
    /// Without `seconds`, it ends right after the last message.
    pub fn of(asked: &[TestMessage], seconds: Option<f64>, bridge: &Messages) -> Result<Self> {
        let limit = seconds.map(run_for).transpose()?;
        let mut before = Duration::ZERO;
        let mut messages = VecDeque::with_capacity(asked.len());
        for TestMessage { message: name, value, at } in asked {
            let at = at.map_or(Ok(before), run_for)?;
            ensure!(at >= before, "{name} is at {} seconds, before the message in front of it, which is at {}", at.as_secs_f64(), before.as_secs_f64());
            ensure!(limit.is_none_or(|limit| at <= limit), "{name} is at {} seconds, but the run ends at {}", at.as_secs_f64(), limit.unwrap_or(at).as_secs_f64());
            let (number, message) = bridge.get(name).with_context(|| format!("bridge.luau has no message {name}. {}", known(bridge)))?;
            let value = from_json(&message.shape, value, name).map_err(anyhow::Error::msg)?;
            let payload = encode(&message.shape, &value);
            check_size(name, &payload, MAX_SCRIPT_PAYLOAD_LEN).map_err(anyhow::Error::msg)?;
            messages.push_back(DueMessage { at, name: name.clone(), number, payload });
            before = at;
        }
        Ok(Self { messages, run_for: limit.unwrap_or(before) })
    }

    /// The messages for a run of `package` that lasts `run_for`.
    pub fn for_run(package: &Package, asked: &[TestMessage], run_for: Duration, studio: &Studio) -> Result<Self> {
        let bridge = read_messages(package.deck(studio.scratch)?.bridge_script()?.as_deref()).map_err(|e| package.unbuildable(&e))?;
        Self::of(asked, Some(run_for.as_secs_f64()), &bridge)
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    pub fn next_due(&mut self, now: Duration) -> Option<DueMessage> {
        self.messages.pop_front_if(|message| message.at <= now)
    }
}

fn known(bridge: &Messages) -> String {
    let names: Vec<&str> = bridge.0.iter().map(|message| message.name.as_str()).collect();
    if names.is_empty() { "It has none".to_owned() } else { format!("It has {}", names.join(", ")) }
}
