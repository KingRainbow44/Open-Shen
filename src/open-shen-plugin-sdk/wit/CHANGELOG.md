# Changelog of `open-shen:plugin`

While the API is `0.x`, a host loads a plugin only when the minor versions match. A change to a
bridged event's shape bumps the minor and adds its line here in the same change.

## 0.1.0

- The first surface: `host`, `metrics`, `game`, `packets`, `messages`, `storage`, `commands`,
  `script` and `http` imports; `init`, `on-event`, `on-check`, `on-packet`, `on-message`,
  `on-request`, `on-reply`, `on-timer`, `on-command`, `on-script-call`, `on-http`, `on-snapshot`,
  `on-restore` and `on-unload` exports.
