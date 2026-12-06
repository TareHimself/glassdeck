//! Whether the key scanner can send on USB, and when the PC starts over with it.

/// The keyboard's report format, as the PC chose with SET_PROTOCOL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Protocol {
    /// The 8-byte boot report, for BIOS and UEFI menus.
    Boot = 0,
    /// Every key and the media keys, as the report descriptor lays them out.
    Report = 1,
}

/// Where the USB stack left the device after a poll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusState {
    Unconfigured,
    Configured,
    Suspended,
}

/// Whether the PC is awake on a configured link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Awake,
    /// The PC suspended the bus, so nothing goes out.
    Asleep,
    /// We asked the PC to wake up once and wait for it to resume the bus.
    Waking,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Down,
    Up { power: Power, protocol: Protocol },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A poll left the bus in this state, with the keyboard on this protocol.
    Polled(BusState, Protocol),
    /// A key changed and the PC allows remote wakeup.
    Wake,
}

impl Link {
    /// The link after `event`, or `None` if that can't happen now: only a sleeping PC is woken,
    /// and only once each time it sleeps. A suspend keeps the configuration it interrupted.
    pub fn after(self, event: Event) -> Option<Self> {
        use Power::*;
        Some(match (self, event) {
            (_, Event::Polled(BusState::Unconfigured, _)) => Link::Down,
            (_, Event::Polled(BusState::Configured, protocol)) => Link::Up {
                power: Awake,
                protocol,
            },
            (Link::Down, Event::Polled(BusState::Suspended, _)) => Link::Down,
            (Link::Up { power: Awake, .. }, Event::Polled(BusState::Suspended, protocol)) => {
                Link::Up {
                    power: Asleep,
                    protocol,
                }
            }
            (Link::Up { power, .. }, Event::Polled(BusState::Suspended, protocol)) => {
                Link::Up { power, protocol }
            }
            (
                Link::Up {
                    power: Asleep,
                    protocol,
                },
                Event::Wake,
            ) => Link::Up {
                power: Waking,
                protocol,
            },
            (_, Event::Wake) => return None,
        })
    }

    /// Whether going to `next` starts a new session: the PC configured the device afresh or
    /// switched the keyboard's report format, so earlier reports and half-received commands mean
    /// nothing to it any more.
    pub fn starts_session(self, next: Self) -> bool {
        match (self, next) {
            (Link::Up { protocol: was, .. }, Link::Up { protocol: now, .. }) => was != now,
            (was, now) => was != now,
        }
    }

    /// Whether reports and answers can go out.
    pub fn sending(self) -> bool {
        matches!(
            self,
            Link::Up {
                power: Power::Awake,
                ..
            }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROTOCOLS: [Protocol; 2] = [Protocol::Boot, Protocol::Report];

    fn links() -> Vec<Link> {
        let mut links = vec![Link::Down];
        for power in [Power::Awake, Power::Asleep, Power::Waking] {
            for protocol in PROTOCOLS {
                links.push(Link::Up { power, protocol });
            }
        }
        links
    }

    fn up(power: Power, protocol: Protocol) -> Link {
        Link::Up { power, protocol }
    }

    #[test]
    fn every_poll_moves_the_link_as_the_bus_says() {
        for link in links() {
            for protocol in PROTOCOLS {
                assert_eq!(
                    link.after(Event::Polled(BusState::Unconfigured, protocol)),
                    Some(Link::Down)
                );
                assert_eq!(
                    link.after(Event::Polled(BusState::Configured, protocol)),
                    Some(up(Power::Awake, protocol))
                );
                let suspended = match link {
                    Link::Down => Link::Down,
                    Link::Up {
                        power: Power::Awake,
                        ..
                    } => up(Power::Asleep, protocol),
                    Link::Up { power, .. } => up(power, protocol),
                };
                assert_eq!(
                    link.after(Event::Polled(BusState::Suspended, protocol)),
                    Some(suspended)
                );
            }
        }
    }

    #[test]
    fn only_a_sleeping_pc_is_woken() {
        for link in links() {
            let woken = match link {
                Link::Up {
                    power: Power::Asleep,
                    protocol,
                } => Some(up(Power::Waking, protocol)),
                _ => None,
            };
            assert_eq!(link.after(Event::Wake), woken, "{link:?}");
        }
    }

    #[test]
    fn a_new_configuration_or_report_format_starts_a_session_but_sleep_does_not() {
        let awake = up(Power::Awake, Protocol::Report);
        assert!(Link::Down.starts_session(awake));
        assert!(awake.starts_session(Link::Down));
        assert!(awake.starts_session(up(Power::Awake, Protocol::Boot)));
        assert!(!awake.starts_session(up(Power::Asleep, Protocol::Report)));
        assert!(!up(Power::Waking, Protocol::Report).starts_session(awake));
        assert!(!Link::Down.starts_session(Link::Down));
    }
}
