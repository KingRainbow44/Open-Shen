#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    Clean = 0,
    Failed = 1,
    BadConfig = 2,
    Forced = 130,
}

/// A server returning `Ok` before shutdown was asked for has stopped serving, so it failed.
// Its caller is `main`, which waits on the transport crate.
#[cfg_attr(not(test), expect(dead_code))]
pub(crate) fn classify<E>(result: Result<(), E>, shutdown_requested: bool) -> Exit {
    match result {
        Ok(()) if shutdown_requested => Exit::Clean,
        _ => Exit::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ok_before_shutdown_is_classified_as_failed() {
        assert_eq!(classify::<String>(Ok(()), false), Exit::Failed);
    }

    #[test]
    fn ok_after_shutdown_is_classified_as_clean() {
        assert_eq!(classify::<String>(Ok(()), true), Exit::Clean);
    }

    #[test]
    fn an_error_is_classified_as_failed() {
        assert_eq!(classify(Err("broker closed"), true), Exit::Failed);
        assert_eq!(classify(Err("broker closed"), false), Exit::Failed);
    }
}
