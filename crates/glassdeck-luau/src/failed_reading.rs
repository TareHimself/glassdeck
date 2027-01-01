//! Tells a script's author why a reading such as `system.gpu()` is nil.

use std::cell::RefCell;

use crate::Print;

pub struct FailedReadings {
    print: Print,
    /// The last error, so one that stays is printed once
    last: RefCell<Option<String>>,
}

impl FailedReadings {
    pub fn new(print: Print) -> Self {
        Self { print, last: RefCell::default() }
    }

    /// The reading, or nothing once its error is printed. `call` is what the script called.
    pub fn value<T, E: std::fmt::Display>(&self, call: &str, reading: Result<Option<T>, E>) -> Option<T> {
        let (value, error) = match reading {
            Ok(value) => (value, None),
            Err(e) => (None, Some(format!("{call}: {e:#}"))),
        };
        if let Some(error) = error.as_ref().filter(|error| self.last.borrow().as_ref() != Some(*error)) {
            (self.print)(error.clone());
        }
        self.last.replace(error);
        value
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    #[test]
    fn an_error_is_printed_when_it_starts_and_not_while_it_stays() {
        let printed = Rc::new(RefCell::new(Vec::new()));
        let lines = Rc::clone(&printed);
        let readings = FailedReadings::new(Rc::new(move |line| lines.borrow_mut().push(line)));
        let broken = || Err::<Option<u32>, _>("no counters");
        assert_eq!((readings.value("system.gpu", broken()), readings.value("system.gpu", broken())), (None, None));
        assert_eq!(readings.value("system.gpu", Ok::<_, String>(Some(3))), Some(3));
        assert_eq!(readings.value("system.gpu", broken()), None);
        assert_eq!(*printed.borrow(), ["system.gpu: no counters", "system.gpu: no counters"]);
    }
}
