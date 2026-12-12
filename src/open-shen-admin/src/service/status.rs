use open_shen_i18n::Locale;
use open_shen_transport::admin::AdminError;
use tonic::{Code, Status};

/// The gRPC status of a router error, carrying the error's text in `locale`.
pub fn status(error: &AdminError, locale: Locale) -> Status {
    let code = match error {
        AdminError::PermissionDenied(_) => Code::PermissionDenied,
        AdminError::PlayerOffline(_) | AdminError::Rejected(_) => Code::FailedPrecondition,
        AdminError::NotFound(_) => Code::NotFound,
        AdminError::BadArgument(_) | AdminError::UnknownCommand(_) => Code::InvalidArgument,
        AdminError::Unavailable(_) => Code::Unavailable,
        AdminError::Timeout(_) => Code::DeadlineExceeded,
        AdminError::NotHere | AdminError::WrongServer | AdminError::Internal(_) => Code::Internal,
    };

    Status::new(code, error.message(locale))
}

#[cfg(test)]
mod tests {
    use open_shen_types::{Retcode, Uid};

    use super::*;

    #[test]
    fn every_admin_error_maps_to_its_grpc_code() {
        let cases = [
            (
                AdminError::PermissionDenied("command.give".to_owned()),
                Code::PermissionDenied,
            ),
            (AdminError::PlayerOffline(Uid(1)), Code::FailedPrecondition),
            (AdminError::NotFound("account 7".to_owned()), Code::NotFound),
            (
                AdminError::BadArgument("bad".to_owned()),
                Code::InvalidArgument,
            ),
            (
                AdminError::UnknownCommand("rain".to_owned()),
                Code::InvalidArgument,
            ),
            (
                AdminError::Rejected(Retcode::MAIL_EXPIRED),
                Code::FailedPrecondition,
            ),
            (
                AdminError::Unavailable("node".to_owned()),
                Code::Unavailable,
            ),
            (
                AdminError::Timeout("node".to_owned()),
                Code::DeadlineExceeded,
            ),
            (AdminError::NotHere, Code::Internal),
            (AdminError::WrongServer, Code::Internal),
            (AdminError::Internal("gone".to_owned()), Code::Internal),
        ];
        for (error, code) in cases {
            let status = status(&error, Locale::EnUs);
            assert_eq!(status.code(), code, "{error:?}");
            assert_eq!(status.message(), error.to_string());
        }
    }

    #[test]
    fn a_rejection_names_its_retcode() {
        let status = status(&AdminError::Rejected(Retcode::MAIL_EXPIRED), Locale::EnUs);

        assert!(status.message().contains("628"), "{}", status.message());
    }
}
