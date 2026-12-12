//! A plugin that does nothing: every export keeps the SDK's default.

use open_shen_plugin_sdk::prelude::*;

struct Noop;

impl Plugin for Noop {}

export_plugin!(Noop);
