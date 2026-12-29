//! A worker's video for the Link, which skips frames instead of waiting when the Link falls behind.

use glassdeck_proto::Message;

use super::{LinkDown, Room, StreamSession, Uplink};

/// How the Link is keeping up with the frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pace {
    KeepingUp,
    /// Skipping frames, as the next one it can use is a keyframe
    Behind,
    /// Caught up, and waiting for the keyframe it asked for
    KeyframeAsked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Take {
    Send,
    Skip,
    SkipAndAskKeyframe,
}

/// What happens to each frame; the test walks the table.
fn step_pace(pace: Pace, keyframe: bool, room: Room) -> (Pace, Take) {
    use Pace::{Behind, KeepingUp, KeyframeAsked};
    match (pace, keyframe, room) {
        (KeepingUp, _, Room::Full) | (_, true, Room::Full) => (Behind, Take::Skip),
        (KeepingUp, _, _) | (_, true, _) => (KeepingUp, Take::Send),
        (Behind, false, Room::Empty) => (KeyframeAsked, Take::SkipAndAskKeyframe),
        (Behind | KeyframeAsked, false, _) => (pace, Take::Skip),
    }
}

/// The Link's side of a worker's stream. It never waits for the Link, as viewers share the frames.
pub struct LinkFeed<'a> {
    uplink: &'a Uplink,
    pace: Pace,
    stream: StreamSession,
}

impl<'a> LinkFeed<'a> {
    pub fn new(uplink: &'a Uplink) -> Self {
        Self { uplink, pace: Pace::KeepingUp, stream: StreamSession::default() }
    }

    pub fn offer(&mut self, message: Message, ask_keyframe: impl FnOnce()) -> Result<(), LinkDown> {
        let take = match &message {
            Message::Frame(frame) => {
                let (next, take) = step_pace(self.pace, frame.keyframe, self.uplink.stream_room(&mut self.stream)?);
                self.pace = next;
                take
            }
            _ => Take::Send,
        };
        match take {
            Take::Send => self.uplink.push_stream_now(message, &mut self.stream),
            Take::Skip => Ok(()),
            Take::SkipAndAskKeyframe => {
                ask_keyframe();
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::Duration;

    use super::*;

    #[test]
    fn walks_the_whole_pace_table() {
        use Pace::{Behind, KeepingUp, KeyframeAsked};
        use Take::{Send, Skip, SkipAndAskKeyframe};
        let on_keyframe = [(KeepingUp, Send), (KeepingUp, Send), (Behind, Skip)];
        let table = [
            (KeepingUp, [(KeepingUp, Send), (KeepingUp, Send), (Behind, Skip)]),
            (Behind, [(KeyframeAsked, SkipAndAskKeyframe), (Behind, Skip), (Behind, Skip)]),
            (KeyframeAsked, [(KeyframeAsked, Skip), (KeyframeAsked, Skip), (KeyframeAsked, Skip)]),
        ];
        for (from, otherwise) in table {
            for (at, room) in [Room::Empty, Room::Some, Room::Full].into_iter().enumerate() {
                assert_eq!(step_pace(from, false, room), otherwise[at], "{from:?}, {room:?}");
                assert_eq!(step_pace(from, true, room), on_keyframe[at], "{from:?} on a keyframe, {room:?}");
            }
        }
    }

    fn frame_numbers(messages: &[Message]) -> Vec<u32> {
        messages.iter().filter_map(|m| if let Message::Frame(frame) = m { Some(frame.seq) } else { None }).collect()
    }

    #[test]
    fn a_link_that_isnt_sending_never_holds_up_a_monitors_frames() {
        let frame = |seq, keyframe| Message::Frame(glassdeck_proto::Frame { stream_id: 1, seq, time_us: 0, keyframe, payload: vec![] });
        let (done, finished) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let uplink = Uplink::new(|_| {}, || {}, |_, _| {}, |_| {}, |_| {}, |_| {});
            uplink.connect_for_test();
            let mut link = LinkFeed::new(&uplink);
            for seq in 0..100 {
                link.offer(frame(seq, seq % 10 == 0), || panic!("a keyframe wouldn't fit")).unwrap();
            }
            link.offer(Message::StreamEnd { stream_id: 1 }, || {}).unwrap();
            let stalled = uplink.take_stream_for_test();
            assert!(matches!(stalled.last(), Some(Message::StreamEnd { .. })), "the end is never skipped");
            let mut asked = 0;
            for (seq, keyframe) in [(101, false), (102, false), (103, true), (104, false)] {
                link.offer(frame(seq, keyframe), || asked += 1).unwrap();
            }
            done.send((frame_numbers(&stalled), asked, frame_numbers(&uplink.take_stream_for_test()))).unwrap();
        });
        let (stalled, asked, after) = finished.recv_timeout(Duration::from_secs(5)).expect("it waited for the Link");
        assert_eq!(stalled, (0..16).collect::<Vec<u32>>());
        assert_eq!((asked, after), (1, vec![103, 104]), "it asks once, and goes on from the keyframe");
    }
}
