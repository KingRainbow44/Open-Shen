use open_shen_types::Retcode;

use crate::accounts::AccountError;

/// The reply retcode for a `G.sdk.*` rpc; `None` is `FailStatus::Internal`.
pub fn retcode(error: &AccountError) -> Option<Retcode> {
    let code = match error {
        AccountError::Store(_) => return None,
        AccountError::TokenRejected => Retcode::TOKEN_ERROR,
        AccountError::UnknownAccount | AccountError::Deleted => Retcode::ACCOUNT_NOT_EXIST,
        AccountError::Banned { .. } => Retcode::ACCOUNT_FREEZE,
        _ => Retcode::FAIL,
    };
    Some(code)
}
