//! The key layer's back buffer is drawn as soon as widgets or labels change and it's free, and handed to the
//! scanout only once the GPU has finished, so a commit never waits for the GPU. `F` is what says the GPU is done.

#[derive(Debug, PartialEq, Eq)]
pub enum BackBuffer<F> {
    /// Nothing changed since the last draw
    Drawn,
    /// Looks changed since the last draw
    Behind,
    /// The GPU is drawing into it until `done` signals; `behind`: looks changed since it started
    Drawing { done: F, behind: bool },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event<F> {
    LooksChanged,
    /// The looks were handed to the GPU, which is done when `F` signals, or was done at once
    DrawStarted(Option<F>),
    DrawFinished,
}

/// The back buffer has every look as of its draw, ready to go up.
#[derive(Debug, PartialEq, Eq)]
pub struct ShowIt;

#[derive(Debug, PartialEq, Eq)]
pub struct Refused(&'static str);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the key layer's back buffer can't take that: {}", self.0)
    }
}

impl std::error::Error for Refused {}

/// Every move goes through here; the test walks the full table.
pub fn step<F>(state: BackBuffer<F>, event: Event<F>) -> Result<(BackBuffer<F>, Option<ShowIt>), Refused> {
    use BackBuffer::{Behind, Drawing, Drawn};
    match (state, event) {
        (Drawn | Behind, Event::LooksChanged) => Ok((Behind, None)),
        (Drawing { done, .. }, Event::LooksChanged) => Ok((Drawing { done, behind: true }, None)),
        (Behind, Event::DrawStarted(None)) => Ok((Drawn, Some(ShowIt))),
        (Behind, Event::DrawStarted(Some(done))) => Ok((Drawing { done, behind: false }, None)),
        (Drawing { behind, .. }, Event::DrawFinished) => Ok((if behind { Behind } else { Drawn }, Some(ShowIt))),
        (Drawn, Event::DrawStarted(_)) => Err(Refused("nothing changed to draw")),
        (Drawing { .. }, Event::DrawStarted(_)) => Err(Refused("the GPU is still drawing into it")),
        (Drawn | Behind, Event::DrawFinished) => Err(Refused("nothing was drawing")),
    }
}

impl<F> BackBuffer<F> {
    pub fn is_behind(&self) -> bool {
        matches!(self, BackBuffer::Behind)
    }

    /// What says the GPU is done, while it draws
    pub fn drawing(&self) -> Option<&F> {
        match self {
            BackBuffer::Drawing { done, .. } => Some(done),
            BackBuffer::Drawn | BackBuffer::Behind => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::BackBuffer::{Behind, Drawing, Drawn};
    use super::*;

    #[test]
    fn walks_the_whole_transition_table() {
        type Move = (BackBuffer<u8>, Event<u8>, Result<(BackBuffer<u8>, Option<ShowIt>), Refused>);
        let table: Vec<Move> = vec![
            (Drawn, Event::LooksChanged, Ok((Behind, None))),
            (Behind, Event::LooksChanged, Ok((Behind, None))),
            (Drawing { done: 1, behind: false }, Event::LooksChanged, Ok((Drawing { done: 1, behind: true }, None))),
            (Drawing { done: 1, behind: true }, Event::LooksChanged, Ok((Drawing { done: 1, behind: true }, None))),
            (Behind, Event::DrawStarted(None), Ok((Drawn, Some(ShowIt)))),
            (Behind, Event::DrawStarted(Some(1)), Ok((Drawing { done: 1, behind: false }, None))),
            (Drawing { done: 1, behind: false }, Event::DrawFinished, Ok((Drawn, Some(ShowIt)))),
            (Drawing { done: 1, behind: true }, Event::DrawFinished, Ok((Behind, Some(ShowIt)))),
            (Drawn, Event::DrawStarted(Some(1)), Err(Refused("nothing changed to draw"))),
            (Drawn, Event::DrawStarted(None), Err(Refused("nothing changed to draw"))),
            (Drawing { done: 1, behind: true }, Event::DrawStarted(Some(2)), Err(Refused("the GPU is still drawing into it"))),
            (Drawing { done: 1, behind: false }, Event::DrawStarted(None), Err(Refused("the GPU is still drawing into it"))),
            (Drawn, Event::DrawFinished, Err(Refused("nothing was drawing"))),
            (Behind, Event::DrawFinished, Err(Refused("nothing was drawing"))),
        ];
        for (from, event, expected) in table {
            let label = format!("from {from:?} on {event:?}");
            assert_eq!(step(from, event), expected, "{label}");
        }
    }
}
