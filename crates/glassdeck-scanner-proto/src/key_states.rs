//! Key state from whichever firmware runs the key scanner: Flux's own (Oates), or Keyglass's, which
//! ours speaks too. Both use message type 2; only the length tells them apart.

use crate::flux::{FLUX_KEY_STATE_LEN, FluxKeyState};
use crate::serial::{KeyState, MessageType, ParseError, Response};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScannerKeyState {
    /// Oates's 111 bytes: HID usages and modifiers
    Stock(FluxKeyState),
    /// Keyglass's 139 bytes: physical keys
    Keyglass(KeyState),
}

impl ScannerKeyState {
    pub fn parse(payload: &[u8]) -> Result<Self, ParseError> {
        match payload.len() {
            FLUX_KEY_STATE_LEN => FluxKeyState::parse(payload).map(Self::Stock),
            _ => KeyState::parse(payload).map(Self::Keyglass),
        }
    }

    /// Keyglass's firmware expects its bridge to answer every key state. Oates has never been
    /// answered by Glassdeck, and what an answer would do to it isn't known.
    pub fn answer(&self) -> Option<Response> {
        match self {
            Self::Stock(_) => None,
            Self::Keyglass(_) => Some(Response {
                answering: MessageType::KeyState,
                rejected: false,
                sensor_mode: false,
                stress_test: false,
            }),
        }
    }

    pub fn sequence(&self) -> u32 {
        match self {
            Self::Stock(state) => state.sequence,
            Self::Keyglass(state) => state.seq,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::serial::{KEY_STATE_LEN, KeyframePhase};

    fn keyglass(seq: u32) -> KeyState {
        let mut pressed = [0; 32];
        pressed[1] = 0b100;
        KeyState {
            seq,
            pressed,
            uptime_ms: 1234,
            keyframe_layout: None,
            keyframe_attached: false,
            switch_feel: 0,
            active_layers: 1,
            actuation_mode: 0,
            function_events: None,
            host_leds: 0,
            language_code: 0,
            platform_code: 0,
            active_profile: 0,
            keyframe_phase: KeyframePhase::Absent,
            module_types: 0,
            module_buttons: 0,
        }
    }

    #[test]
    fn the_length_says_which_firmware_sent_it() {
        let mut stock = [0u8; FLUX_KEY_STATE_LEN];
        stock[0] = MessageType::KeyState as u8;
        stock[1] = 7;
        let stock = ScannerKeyState::parse(&stock).unwrap();
        assert!(matches!(stock, ScannerKeyState::Stock(_)));
        assert_eq!(stock.sequence(), 7);

        let state = keyglass(9);
        let parsed = ScannerKeyState::parse(&state.encode()).unwrap();
        assert_eq!(parsed, ScannerKeyState::Keyglass(state));
        assert_eq!(parsed.sequence(), 9);
    }

    #[test]
    fn other_lengths_are_refused() {
        let mut payload = [0u8; KEY_STATE_LEN + 1];
        payload[0] = MessageType::KeyState as u8;
        assert_eq!(
            ScannerKeyState::parse(&payload),
            Err(ParseError::WrongLength { expected: KEY_STATE_LEN, got: KEY_STATE_LEN + 1 })
        );
        assert_eq!(ScannerKeyState::parse(&[]), Err(ParseError::Empty));
    }

    #[test]
    fn only_keyglass_key_states_are_answered() {
        let answer = ScannerKeyState::Keyglass(keyglass(1)).answer().unwrap();
        assert_eq!(answer.encode(), [MessageType::KeyState as u8, 0, 0, 0]);
        let mut stock = [0u8; FLUX_KEY_STATE_LEN];
        stock[0] = MessageType::KeyState as u8;
        assert_eq!(ScannerKeyState::parse(&stock).unwrap().answer(), None);
    }
}
