//! Checks what an AI asks of a controller test, and says what is allowed when it can't be done.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use glassdeck_mcp::TestMessage;
use glassdeck_messages::{Messages, check_size, encode, from_json};
use glassdeck_package::json_hash;
use glassdeck_proto::compositor::MAX_SCRIPT_PAYLOAD_LEN;

use crate::check::project::FoundLayer;
use crate::picture::{changed_since_applied, left_out, not_shown};
use crate::picture::request::run_for;
use crate::projects::{ItemId, RunningApp};

/// What the Controlled layers are called.
pub struct Names {
    pub names: BTreeSet<String>,
    pub notes: Vec<String>,
}

/// The names given, or those of the setup that was last applied.
pub fn names(given: Option<&[String]>, library: &Path, app: &dyn RunningApp) -> Result<Names> {
    if let Some(given) = given {
        return Ok(Names { names: given.iter().cloned().collect(), notes: Vec::new() });
    }
    let applied = app.applied().context("the names of the Controlled layers aren't known. Give them in `layers`")?;
    let stacks = &applied.theme.stacks;
    let controlled: BTreeSet<String> = stacks.base.iter().chain(&stacks.fn_).filter(|entry| entry.controlled).map(|entry| entry.layer.0.clone()).collect();
    if controlled.is_empty() {
        let note = "the setup that was last applied has no Controlled layers. Give the names to test with in `layers`";
        return Ok(Names { names: BTreeSet::new(), notes: vec![note.to_owned()] });
    }
    let mut notes = if left_out(&applied).iter().any(|id| controlled.contains(id)) { not_shown(&applied) } else { Vec::new() };
    let copies: BTreeMap<String, String> = applied.copies.layers.into_iter().map(|copy| (copy.layer.0, copy.content_hash)).collect();
    let mut names = BTreeSet::new();
    for id in controlled {
        match ItemId::parse(&id).and_then(|item| item.find_in_library(library)).and_then(|path| FoundLayer::at(path).read()) {
            Ok(layer) => {
                let now = json_hash(&layer)?;
                if copies.get(&id).is_some_and(|applied| *applied != now) {
                    notes.push(changed_since_applied(&id));
                }
                names.insert(layer.name);
            }
            Err(e) => notes.push(format!("the name of the Controlled layer {id} isn't known: {e:#}")),
        }
    }
    Ok(Names { names, notes })
}

pub struct DueMessage {
    pub at: Duration,
    pub name: String,
    pub number: u16,
    pub payload: Vec<u8>,
}

/// The messages to come, in order, and how long the test takes.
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
            ensure!(limit.is_none_or(|limit| at <= limit), "{name} is at {} seconds, but the test ends at {}", at.as_secs_f64(), limit.unwrap_or(at).as_secs_f64());
            let (number, message) = bridge.get(name).with_context(|| format!("bridge.luau has no message {name}. {}", known(bridge)))?;
            let value = from_json(&message.shape, value, name).map_err(anyhow::Error::msg)?;
            let payload = encode(&message.shape, &value);
            check_size(name, &payload, MAX_SCRIPT_PAYLOAD_LEN).map_err(anyhow::Error::msg)?;
            messages.push_back(DueMessage { at, name: name.clone(), number, payload });
            before = at;
        }
        Ok(Self { messages, run_for: limit.unwrap_or(before) })
    }

    pub fn next_due(&mut self, now: Duration) -> Option<DueMessage> {
        self.messages.pop_front_if(|message| message.at <= now)
    }
}

fn known(bridge: &Messages) -> String {
    let names: Vec<&str> = bridge.0.iter().map(|message| message.name.as_str()).collect();
    if names.is_empty() { "It has none".to_owned() } else { format!("It has {}", names.join(", ")) }
}
