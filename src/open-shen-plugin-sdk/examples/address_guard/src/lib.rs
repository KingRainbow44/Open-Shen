//! Refuses the gate's token check for each client address its config lists, one per line.

use std::sync::OnceLock;

use open_shen_plugin_sdk::prelude::*;

const REFUSAL: &str = "this address may not log in";

static BLOCKED: OnceLock<Vec<String>> = OnceLock::new();

struct AddressGuard;

impl Plugin for AddressGuard {
    fn init(cx: &Init) -> Result<(), String> {
        let addresses = cx.config().lines().map(str::trim);
        let blocked = addresses.filter(|address| !address.is_empty());
        let _ = BLOCKED.set(blocked.map(str::to_owned).collect());
        cx.check(CheckKind::SessionToken)?;
        Ok(())
    }

    fn on_check(check: Check) -> Verdict {
        let Check::SessionToken(token) = check else {
            return Verdict::Allow;
        };

        let blocked = BLOCKED.get().is_some_and(|list| list.contains(&token.address));
        match blocked {
            true => Verdict::deny(REFUSAL),
            false => Verdict::Allow,
        }
    }
}

export_plugin!(AddressGuard);
