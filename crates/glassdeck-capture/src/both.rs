use anyhow::{Error, Result};

/// The error of `done`, of `closed`, or of both: closing something can fail after its work already has.
pub fn both(done: Result<()>, closed: Result<()>) -> Result<()> {
    match (done, closed) {
        (Err(done), Err(closed)) => Err(also(done, &closed)),
        (done, closed) => done.and(closed),
    }
}

fn also(done: Error, closed: &Error) -> Error {
    done.context(format!("two things failed, the second one: {closed:#}"))
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;

    use super::*;

    #[test]
    fn neither_error_is_lost() {
        assert!(both(Ok(()), Ok(())).is_ok());
        assert_eq!(both(Err(anyhow!("a")), Ok(())).unwrap_err().to_string(), "a");
        assert_eq!(both(Ok(()), Err(anyhow!("b"))).unwrap_err().to_string(), "b");
        let two = format!("{:#}", both(Err(anyhow!("a")), Err(anyhow!("b"))).unwrap_err());
        assert!(two.contains('a') && two.ends_with("b: a"), "{two}");
    }
}
