use std::fmt;

use crate::{Frame, LineText, ScriptKind, Message, PutFile, RunsOn, ScriptTarget, StreamInfo};

/// Where a receiver is in a connection's sequence of streams.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    Idle,
    Streaming(StreamInfo),
}

/// What the receiver must do in response to a message.
#[derive(Debug, PartialEq, Eq)]
pub enum Action<'a> {
    /// Reset the decoder for a new stream (first stream, or a source switch).
    Begin(StreamInfo),
    Decode(&'a Frame),
    End,
    /// Reply to a clock probe at once with `ClockReply`, stamped with the probe's arrival time.
    AnswerProbe {
        probe_sent_us: u64,
    },
    /// Make this the background shown when no stream is open, drawn where it runs; the session itself
    /// doesn't change.
    SelectBackground { name: &'a str, runs_on: RunsOn },
    /// Draw this key effect for key presses, or none, and remember it; the session doesn't change.
    SelectEffect(Option<&'a str>),
    /// Run these widgets, in order, and remember them.
    SetWidgets(&'a [crate::WidgetSlot]),
    /// Don't run these packages any more.
    Blocked(&'a [crate::BlockedPackage]),
    /// Delete these packages from the keyboard.
    RemovePackages(&'a [String]),
    /// Hand a widget instance what its host half sent; widgets run whether or not a stream is open.
    WidgetData {
        instance: u16,
        payload: &'a [u8],
    },
    /// Give a widget instance a resource its host half made; empty `data` removes it.
    WidgetResource {
        instance: u16,
        name: &'a str,
        data: &'a [u8],
    },
    BackgroundData(&'a [u8]),
    EffectData(&'a [u8]),
    /// Show these key layers and remember them; the session doesn't change.
    SetKeyLayers(&'a [u8]),
    /// Hand a script a message from its host half; scripts run whether or not a stream is open.
    ScriptMessage {
        to: ScriptTarget,
        kind: ScriptKind,
        message: u16,
        payload: &'a [u8],
    },
    /// Turn off the layer with that run, as its host half failed.
    LayerFailed { run: u32, error: &'a LineText },
    /// Write a piece of a file; files arrive whether or not a stream is open.
    PutFile(&'a PutFile),
    /// Keep the host's time: its wall clock in Unix milliseconds and its offset from UTC.
    HostTime { unix_ms: u64, utc_offset_s: i32 },
    /// Follow the PC user's regional settings.
    HostLocale { language: &'a str, hour24: bool, fahrenheit: bool, decimal: &'a str },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionError {
    FrameWithoutStream,
    EndWithoutStream,
    WrongStream { current: u32, got: u32 },
    ProbeWhileStreaming,
    UnexpectedReply,
    /// A `HostEvent` only travels from the keyboard to the host.
    HostEventToKeyboard,
    /// A canvas frame only travels from the keyboard to the host.
    CanvasFrameToKeyboard,
    /// What scripts printed only travels from the keyboard to the host.
    ScriptLogToKeyboard,
    /// Which layers run only travels from the keyboard to the host.
    LayersRunningToKeyboard,
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FrameWithoutStream => write!(f, "frame received before StreamStart"),
            Self::EndWithoutStream => write!(f, "StreamEnd received with no stream open"),
            Self::WrongStream { current, got } => write!(f, "message for stream {got} while stream {current} is open"),
            Self::ProbeWhileStreaming => write!(f, "clock probe received while a stream is open"),
            Self::UnexpectedReply => write!(f, "replies only travel from receiver to sender"),
            Self::HostEventToKeyboard => write!(f, "a HostEvent only travels from the keyboard to the host"),
            Self::CanvasFrameToKeyboard => write!(f, "a canvas frame only travels from the keyboard to the host"),
            Self::ScriptLogToKeyboard => write!(f, "a script log only travels from the keyboard to the host"),
            Self::LayersRunningToKeyboard => write!(f, "which layers run only travels from the keyboard to the host"),
        }
    }
}

impl std::error::Error for SessionError {}

/// Every move between session states goes through here; the test walks the full table.
pub fn step<'a>(state: SessionState, message: &'a Message) -> Result<(SessionState, Action<'a>), SessionError> {
    match (state, message) {
        (_, Message::StreamStart(info)) => Ok((SessionState::Streaming(*info), Action::Begin(*info))),
        (_, Message::Hello { .. } | Message::ClockReply { .. } | Message::PutDone { .. } | Message::PutRefused { .. } | Message::Inventory { .. }) => {
            Err(SessionError::UnexpectedReply)
        }
        (_, Message::PutFile(put)) => Ok((state, Action::PutFile(put))),
        (_, Message::WidgetResource { instance, name, data }) => Ok((state, Action::WidgetResource { instance: *instance, name, data })),
        (_, Message::BackgroundData { payload }) => Ok((state, Action::BackgroundData(payload))),
        (_, Message::EffectData { payload }) => Ok((state, Action::EffectData(payload))),
        (_, Message::SetKeyLayers { payload }) => Ok((state, Action::SetKeyLayers(payload))),
        (_, Message::ScriptMessage { kind: ScriptKind::HostEvent, .. }) => Err(SessionError::HostEventToKeyboard),
        (_, Message::ScriptMessage { to, kind, message, payload }) => {
            Ok((state, Action::ScriptMessage { to: *to, kind: *kind, message: *message, payload }))
        }
        (_, Message::CanvasFrame(_)) => Err(SessionError::CanvasFrameToKeyboard),
        (_, Message::ScriptLog(_)) => Err(SessionError::ScriptLogToKeyboard),
        (_, Message::LayersRunning { .. }) => Err(SessionError::LayersRunningToKeyboard),
        (_, Message::LayerFailed { run, error }) => Ok((state, Action::LayerFailed { run: *run, error })),
        (_, Message::SelectBackground { name, runs_on }) => Ok((state, Action::SelectBackground { name, runs_on: *runs_on })),
        (_, Message::SelectEffect { name }) => Ok((state, Action::SelectEffect(name.as_deref()))),
        (_, Message::SetWidgets { widgets }) => Ok((state, Action::SetWidgets(widgets))),
        (_, Message::Blocked { packages }) => Ok((state, Action::Blocked(packages))),
        (_, Message::RemovePackages { names }) => Ok((state, Action::RemovePackages(names))),
        (_, Message::WidgetData { instance, payload }) => Ok((state, Action::WidgetData { instance: *instance, payload })),
        (_, Message::HostTime { unix_ms, utc_offset_s }) => Ok((state, Action::HostTime { unix_ms: *unix_ms, utc_offset_s: *utc_offset_s })),
        (_, Message::HostLocale { language, hour24, fahrenheit, decimal }) => {
            Ok((state, Action::HostLocale { language, hour24: *hour24, fahrenheit: *fahrenheit, decimal }))
        }
        (SessionState::Idle, Message::ClockProbe { sent_us }) => Ok((state, Action::AnswerProbe { probe_sent_us: *sent_us })),
        (SessionState::Streaming(_), Message::ClockProbe { .. }) => Err(SessionError::ProbeWhileStreaming),
        (SessionState::Idle, Message::Frame(_)) => Err(SessionError::FrameWithoutStream),
        (SessionState::Idle, Message::StreamEnd { .. }) => Err(SessionError::EndWithoutStream),
        (SessionState::Streaming(info), Message::Frame(frame)) => {
            check_stream(info, frame.stream_id)?;
            Ok((state, Action::Decode(frame)))
        }
        (SessionState::Streaming(info), Message::StreamEnd { stream_id }) => {
            check_stream(info, *stream_id)?;
            Ok((SessionState::Idle, Action::End))
        }
    }
}

fn check_stream(info: StreamInfo, got: u32) -> Result<(), SessionError> {
    match info.stream_id == got {
        true => Ok(()),
        false => Err(SessionError::WrongStream { current: info.stream_id, got }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Codec, FileTarget, Mode};

    fn info(stream_id: u32) -> StreamInfo {
        StreamInfo { stream_id, codec: Codec::H264, mode: Mode::Live { clock_offset_us: 0 }, width: 2, height: 2, background: false }
    }

    fn frame(stream_id: u32) -> Message {
        Message::Frame(Frame { stream_id, seq: 0, time_us: 0, keyframe: false, payload: vec![] })
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Expect {
        Moves(SessionState, &'static str),
        Refused(SessionError),
    }

    fn outcome(state: SessionState, message: &Message) -> Expect {
        match step(state, message) {
            Ok((next, Action::Begin(_))) => Expect::Moves(next, "begin"),
            Ok((next, Action::Decode(_))) => Expect::Moves(next, "decode"),
            Ok((next, Action::End)) => Expect::Moves(next, "end"),
            Ok((next, Action::AnswerProbe { .. })) => Expect::Moves(next, "answer probe"),
            Ok((next, Action::SelectBackground { .. })) => Expect::Moves(next, "select background"),
            Ok((next, Action::SelectEffect(_))) => Expect::Moves(next, "select effect"),
            Ok((next, Action::SetWidgets(_))) => Expect::Moves(next, "set widgets"),
            Ok((next, Action::Blocked(_))) => Expect::Moves(next, "blocked"),
            Ok((next, Action::RemovePackages(_))) => Expect::Moves(next, "remove packages"),
            Ok((next, Action::WidgetData { .. })) => Expect::Moves(next, "widget data"),
            Ok((next, Action::PutFile(_))) => Expect::Moves(next, "put file"),
            Ok((next, Action::WidgetResource { .. })) => Expect::Moves(next, "widget resource"),
            Ok((next, Action::BackgroundData(_))) => Expect::Moves(next, "background data"),
            Ok((next, Action::EffectData(_))) => Expect::Moves(next, "effect data"),
            Ok((next, Action::SetKeyLayers(_))) => Expect::Moves(next, "key layers"),
            Ok((next, Action::LayerFailed { .. })) => Expect::Moves(next, "layer failed"),
            Ok((next, Action::ScriptMessage { .. })) => Expect::Moves(next, "script message"),
            Ok((next, Action::HostTime { .. })) => Expect::Moves(next, "host time"),
            Ok((next, Action::HostLocale { .. })) => Expect::Moves(next, "host locale"),
            Err(e) => Expect::Refused(e),
        }
    }

    #[test]
    fn walks_the_whole_transition_table() {
        use SessionState::{Idle, Streaming};
        let a = info(1);
        let b = info(2);
        let probe = Message::ClockProbe { sent_us: 5 };
        let reply = Message::ClockReply { probe_sent_us: 5, received_us: 6 };
        let select = Message::SelectBackground { name: "a.b".into(), runs_on: RunsOn::Host };
        let canvas_frame = Message::CanvasFrame(crate::CanvasFrame { seconds: 0.0, delta: 0.0, index: 0, inputs: vec![] });
        let effect = Message::SelectEffect { name: Some("effect.a.b".into()) };
        let data = Message::WidgetData { instance: 0, payload: vec![0xc0] };
        let put = Message::PutFile(PutFile { target: FileTarget::Package("a.b.board".into()), offset: 0, total: 1, data: vec![b'{'] });
        let done = Message::PutDone { target: FileTarget::Package("a.b.board".into()) };
        let resource = Message::WidgetResource { instance: 0, name: "cover".into(), data: vec![1] };
        let refused = Message::PutRefused { target: FileTarget::Package("a.b.board".into()), reason: "full".into() };
        let script = Message::ScriptMessage { to: ScriptTarget::Widget(0), kind: ScriptKind::KeyboardEvent, message: 1, payload: vec![2] };
        let for_host = Message::ScriptMessage { to: ScriptTarget::Background, kind: ScriptKind::HostEvent, message: 1, payload: vec![2] };
        let log = Message::ScriptLog(crate::ScriptLog { from: String::new(), lines: Vec::new(), left_out: 0 });
        assert_eq!(step(SessionState::Idle, &log), Err(SessionError::ScriptLogToKeyboard));
        assert_eq!(step(SessionState::Idle, &Message::LayersRunning { running: vec![], stopped: vec![] }), Err(SessionError::LayersRunningToKeyboard));
        let failed = Message::LayerFailed { run: 1, error: LineText::new("no".into()) };
        let time = Message::HostTime { unix_ms: 1, utc_offset_s: 3600 };
        let blocked = Message::Blocked { packages: vec![] };
        let table = [
            (Idle, canvas_frame.clone(), Expect::Refused(SessionError::CanvasFrameToKeyboard)),
            (Streaming(a), canvas_frame, Expect::Refused(SessionError::CanvasFrameToKeyboard)),
            (Idle, blocked.clone(), Expect::Moves(Idle, "blocked")),
            (Streaming(a), blocked, Expect::Moves(Streaming(a), "blocked")),
            (Idle, failed.clone(), Expect::Moves(Idle, "layer failed")),
            (Streaming(a), failed, Expect::Moves(Streaming(a), "layer failed")),
            (Idle, time.clone(), Expect::Moves(Idle, "host time")),
            (Streaming(a), time, Expect::Moves(Streaming(a), "host time")),
            (Idle, script.clone(), Expect::Moves(Idle, "script message")),
            (Streaming(a), script, Expect::Moves(Streaming(a), "script message")),
            (Idle, for_host.clone(), Expect::Refused(SessionError::HostEventToKeyboard)),
            (Streaming(a), for_host, Expect::Refused(SessionError::HostEventToKeyboard)),
            (Idle, put.clone(), Expect::Moves(Idle, "put file")),
            (Idle, resource.clone(), Expect::Moves(Idle, "widget resource")),
            (Streaming(a), resource, Expect::Moves(Streaming(a), "widget resource")),
            (Streaming(a), put, Expect::Moves(Streaming(a), "put file")),
            (Idle, done.clone(), Expect::Refused(SessionError::UnexpectedReply)),
            (Streaming(a), done, Expect::Refused(SessionError::UnexpectedReply)),
            (Idle, refused.clone(), Expect::Refused(SessionError::UnexpectedReply)),
            (Streaming(a), refused, Expect::Refused(SessionError::UnexpectedReply)),
            (Idle, data.clone(), Expect::Moves(Idle, "widget data")),
            (Streaming(a), data, Expect::Moves(Streaming(a), "widget data")),
            (Idle, select.clone(), Expect::Moves(Idle, "select background")),
            (Streaming(a), select, Expect::Moves(Streaming(a), "select background")),
            (Idle, effect.clone(), Expect::Moves(Idle, "select effect")),
            (Streaming(a), effect, Expect::Moves(Streaming(a), "select effect")),
            (Idle, probe.clone(), Expect::Moves(Idle, "answer probe")),
            (Idle, reply.clone(), Expect::Refused(SessionError::UnexpectedReply)),
            (Streaming(a), probe, Expect::Refused(SessionError::ProbeWhileStreaming)),
            (Streaming(a), reply, Expect::Refused(SessionError::UnexpectedReply)),
            (Idle, Message::StreamStart(b), Expect::Moves(Streaming(b), "begin")),
            (Idle, frame(1), Expect::Refused(SessionError::FrameWithoutStream)),
            (Idle, Message::StreamEnd { stream_id: 1 }, Expect::Refused(SessionError::EndWithoutStream)),
            (Streaming(a), Message::StreamStart(b), Expect::Moves(Streaming(b), "begin")),
            (Streaming(a), frame(1), Expect::Moves(Streaming(a), "decode")),
            (Streaming(a), frame(2), Expect::Refused(SessionError::WrongStream { current: 1, got: 2 })),
            (Streaming(a), Message::StreamEnd { stream_id: 1 }, Expect::Moves(Idle, "end")),
            (Streaming(a), Message::StreamEnd { stream_id: 2 }, Expect::Refused(SessionError::WrongStream { current: 1, got: 2 })),
        ];
        for (from, message, expected) in table {
            assert_eq!(outcome(from, &message), expected, "from {from:?} on {message:?}");
        }
    }
}
