//! What the scripts on the keyboard printed and why they stopped, for the host to show. Lines wait here
//! until a host is connected, and go to it a little at a time.

use std::collections::VecDeque;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use std::{io, thread};

use glassdeck_luau::Print;
use glassdeck_package::Board;
use glassdeck_proto as proto;
use glassdeck_proto::{LineText, MOST_TEXT_BYTES, Message, ScriptLine, ScriptLineKind};

use glassdeck_widget::keys::DroppedOptions;

use crate::upstream::Upstream;

const MOST_WAITING: usize = 200;
const SEND_EVERY: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct ScriptLog {
    waiting: Mutex<Waiting>,
    changed: Condvar,
}

/// The lines not sent yet, oldest first.
#[derive(Default)]
struct Waiting {
    lines: VecDeque<Line>,
    /// How many older ones were dropped since the last message
    left_out: u32,
    /// A host is connected, and has heard the greeting that has to come first
    host_listens: bool,
}

struct Line {
    from: String,
    at: Instant,
    kind: ScriptLineKind,
    text: LineText,
}

impl Waiting {
    fn add(&mut self, line: Line) {
        self.lines.push_back(line);
        if self.lines.len() > MOST_WAITING {
            self.lines.pop_front();
            self.left_out = self.left_out.saturating_add(1);
        }
    }

    /// One message for each package, with as many of its lines as fit. The rest wait for the next time.
    fn take_messages(&mut self, now: Instant) -> Vec<proto::ScriptLog> {
        let mut by_package: Vec<(String, VecDeque<Line>)> = Vec::new();
        for line in self.lines.drain(..) {
            match by_package.iter_mut().find(|(from, _)| *from == line.from) {
                Some((_, lines)) => lines.push_back(line),
                None => by_package.push((line.from.clone(), VecDeque::from([line]))),
            }
        }
        let mut messages = Vec::new();
        for (from, mut lines) in by_package {
            let fitting = fitting(&lines);
            let lines_now = lines.drain(..fitting).map(|line| line.on_the_way(now)).collect();
            messages.push(proto::ScriptLog { from, lines: lines_now, left_out: std::mem::take(&mut self.left_out) });
            self.lines.extend(lines);
        }
        self.lines.make_contiguous().sort_by_key(|line| line.at);
        messages
    }
}

/// How many of these lines fit in one message.
fn fitting(lines: &VecDeque<Line>) -> usize {
    let mut bytes = 0;
    lines
        .iter()
        .take_while(|line| {
            bytes += line.text.as_str().len();
            bytes <= MOST_TEXT_BYTES
        })
        .count()
}

impl Line {
    fn on_the_way(self, now: Instant) -> ScriptLine {
        let ago_ms = u32::try_from(now.saturating_duration_since(self.at).as_millis()).unwrap_or(u32::MAX);
        ScriptLine { kind: self.kind, ago_ms, text: self.text }
    }
}

impl ScriptLog {
    /// Starts the thread that sends.
    pub fn start(upstream: Arc<Upstream>) -> io::Result<Arc<Self>> {
        let log = Arc::new(Self::default());
        let sending = Arc::clone(&log);
        thread::Builder::new().name("script log".into()).spawn(move || {
            loop {
                sending.send_waiting(&upstream);
                thread::sleep(SEND_EVERY);
            }
        })?;
        Ok(log)
    }

    /// The part of the log that the `keyboard.luau` of one package writes to.
    pub fn of(self: &Arc<Self>, package: &str) -> PackageLog {
        PackageLog { log: Arc::clone(self), package: package.to_owned(), error_kind: ScriptLineKind::Error }
    }

    /// The same for the package at `board`, or a built-in one without a board. It may have no `keyboard.luau`,
    /// and then what goes wrong with it isn't a script's error.
    pub fn of_board(self: &Arc<Self>, package: &str, board: Option<&Path>) -> PackageLog {
        let script_of = |board| Board::open(board).and_then(|board| board.keyboard_script());
        let has_script = board.is_some_and(|board| script_of(board).is_ok_and(|script| script.is_some()));
        let error_kind = if has_script { ScriptLineKind::Error } else { ScriptLineKind::Failure };
        PackageLog { error_kind, ..self.of(package) }
    }

    /// Whether a host is there to read the log, and has heard the keyboard's greeting.
    pub fn set_host_listens(&self, listens: bool) {
        self.lock().host_listens = listens;
        self.changed.notify_one();
    }

    fn send_waiting(&self, upstream: &Upstream) {
        let quiet = |waiting: &mut Waiting| !waiting.host_listens || waiting.lines.is_empty();
        let mut waiting = self.changed.wait_while(self.lock(), quiet).unwrap_or_else(PoisonError::into_inner);
        for message in waiting.take_messages(Instant::now()) {
            let lost = u32::try_from(message.lines.len()).unwrap_or(u32::MAX).saturating_add(message.left_out);
            if let Err(e) = upstream.send(&Message::ScriptLog(message)) {
                eprintln!("error: sending what scripts printed to the host: {e:#}");
                waiting.left_out = waiting.left_out.saturating_add(lost);
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Clone)]
pub struct PackageLog {
    log: Arc<ScriptLog>,
    package: String,
    /// What an error of this package is
    error_kind: ScriptLineKind,
}

impl PackageLog {
    /// Goes to the keyboard's own log too.
    pub fn print(&self, text: String) {
        println!("{}: {text}", self.package);
        self.add(ScriptLineKind::Print, text);
    }

    /// Why the package's script stopped. Goes to the keyboard's own log too.
    pub fn stopped(&self, error: String) {
        eprintln!("error: {}: {error}", self.package);
        self.error(error);
    }

    /// Stored options that no longer fit the package. Only the keyboard's own log gets them.
    pub fn dropped_options(&self, dropped: &DroppedOptions) {
        for why in &dropped.0 {
            eprintln!("Options: {}: {why}; the default applies", self.package);
        }
    }

    /// Why the package stopped. Whoever saw it stop puts that in the keyboard's own log.
    pub fn error(&self, error: String) {
        self.add(self.error_kind, error);
    }

    pub fn printer(&self) -> Print {
        let log = self.clone();
        Rc::new(move |text| log.print(text))
    }

    fn add(&self, kind: ScriptLineKind, text: String) {
        self.log.lock().add(Line { from: self.package.clone(), at: Instant::now(), kind, text: LineText::new(text) });
        self.log.changed.notify_one();
    }
}

#[cfg(test)]
impl PackageLog {
    /// Every waiting line of any package, as `package kind text`, for tests of what writes them.
    pub fn waiting_lines(&self) -> Vec<String> {
        self.log.lock().lines.iter().map(|line| format!("{} {:?} {}", line.from, line.kind, line.text.as_str())).collect()
    }
}

#[cfg(test)]
mod tests {
    use glassdeck_proto::connection::Connection;
    use std::sync::mpsc;

    use super::*;

    const CLOCK: &str = "widget.local.user.clock";
    const RING: &str = "effect.local.user.ring";
    const SOON: Duration = Duration::from_secs(5);

    fn take_all(log: &ScriptLog) -> Vec<proto::ScriptLog> {
        log.lock().take_messages(Instant::now())
    }

    fn take(log: &ScriptLog) -> proto::ScriptLog {
        let [message] = take_all(log).try_into().expect("one package's lines are waiting");
        message
    }

    fn texts(message: &proto::ScriptLog) -> Vec<&str> {
        message.lines.iter().map(|line| line.text.as_str()).collect()
    }

    #[test]
    fn only_a_package_with_a_keyboard_script_has_script_errors() {
        use glassdeck_package::{BoardPictures, NothingToCompile, pack_folder};
        let folder = std::env::temp_dir().join(format!("glassdeck-script-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("source")).unwrap();
        let manifest = r#"{ "format": 1, "api": "0.3.0", "id": "local.user.keys", "title": "Keys", "version": "1.0.0", "type": "controller", "details": { "format": 1 } }"#;
        std::fs::write(folder.join("source/manifest.json"), manifest).unwrap();
        std::fs::write(folder.join("source/keyboard.luau"), "print('started')").unwrap();
        let (deck, scripted) = (folder.join("keys.deck"), folder.join("keys.board"));
        pack_folder(&folder.join("source"), &deck).unwrap().write_board(&scripted, NothingToCompile, BoardPictures::AsTheyAre).unwrap();

        let log = Arc::<ScriptLog>::default();
        for board in [Some(&*scripted), Some(&*folder.join("gone.board")), None] {
            log.of_board("a", board).error("stopped".into());
        }
        assert_eq!(log.of("a").waiting_lines(), ["a Error stopped", "a Failure stopped", "a Failure stopped"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_lines_of_every_waiting_package_go_together_each_in_its_own_message() {
        let log = Arc::new(ScriptLog::default());
        log.of(CLOCK).print("one".into());
        log.of(RING).error("keyboard.luau:1: broke".into());
        log.of(CLOCK).print("two".into());
        let messages = take_all(&log);
        let said: Vec<_> = messages.iter().map(|message| (message.from.as_str(), texts(message), message.lines[0].kind)).collect();
        assert_eq!(said, [(CLOCK, vec!["one", "two"], ScriptLineKind::Print), (RING, vec!["keyboard.luau:1: broke"], ScriptLineKind::Error)]);
        assert!(take_all(&log).is_empty());
    }

    #[test]
    fn the_oldest_lines_go_when_too_many_wait_and_are_counted_once() {
        let log = Arc::new(ScriptLog::default());
        (0..205).for_each(|n| log.of(CLOCK).print(n.to_string()));
        let message = take(&log);
        assert_eq!((message.lines.len(), message.left_out, message.lines[0].text.as_str()), (200, 5, "5"));
        log.of(CLOCK).print("later".into());
        assert_eq!(take(&log).left_out, 0);
    }

    #[test]
    fn what_doesnt_fit_in_one_message_goes_in_the_next_in_order() {
        let log = Arc::new(ScriptLog::default());
        let long = "x".repeat(1000);
        for _ in 0..5 {
            log.of(CLOCK).print(long.clone());
        }
        log.of(CLOCK).print("short".into());
        assert_eq!(texts(&take(&log)).len(), 4, "4 KB of text");
        assert_eq!(texts(&take(&log)), [long.as_str(), "short"], "a short line never overtakes a long one");
    }

    struct Sent(mpsc::Sender<Vec<u8>>);

    impl Connection for Sent {
        fn read(&self, _: &mut [u8]) -> io::Result<usize> {
            unreachable!("only sending is tested")
        }
        fn wait_for_room(&self) -> io::Result<()> {
            Ok(())
        }
        fn send(&self, bytes: &[u8]) -> io::Result<()> {
            self.0.send(bytes.to_vec()).map_err(io::Error::other)
        }
        fn close(&self) {}
    }

    #[test]
    fn lines_wait_for_the_greeting_and_then_go_once_a_second() {
        let upstream = Upstream::start().unwrap();
        let log = ScriptLog::start(Arc::clone(&upstream)).unwrap();
        let (sent, sends) = mpsc::channel();
        upstream.connected(Arc::new(Sent(sent)));
        log.of(CLOCK).print("one".into());
        assert!(sends.recv_timeout(Duration::from_millis(200)).is_err(), "the PC drops a keyboard that doesn't greet it first");

        log.set_host_listens(true);
        let next = || match Message::read_from(&mut &sends.recv_timeout(SOON).unwrap()[..]).unwrap() {
            Some(Message::ScriptLog(message)) => message,
            other => panic!("{other:?}"),
        };
        assert_eq!(texts(&next()), ["one"]);
        let sent_at = Instant::now();
        log.of(CLOCK).print("two".into());
        log.of(CLOCK).print("three".into());
        log.of(RING).print("four".into());
        assert_eq!(texts(&next()), ["two", "three"]);
        assert_eq!(texts(&next()), ["four"]);
        assert!(sent_at.elapsed() > Duration::from_millis(900), "{:?}", sent_at.elapsed());
        assert!(sent_at.elapsed() < Duration::from_millis(1900), "another package doesn't wait another second: {:?}", sent_at.elapsed());
    }
}
