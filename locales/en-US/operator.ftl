### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = Operator commands against a region's admin server.
operator-cli-param-endpoint = `https://` uses TLS; plain `http://` only reaches a loopback address.
operator-cli-param-token = Prefer the variable: an argument shows up in process lists.
operator-cli-param-ca = A PEM certificate to trust besides the system roots, such as the server's `cert.pem`.
operator-cli-param-region = Another region than the admin server's own.
operator-cli-param-language = The language of this tool's help and messages, a BCP 47 tag such as `ja-JP`. Replies come in the admin server's `[admin] language`.
operator-cli-account-create-summary = The password is one line read from stdin, never an argument.
operator-cli-account-permissions-replace-summary = Every account holding exactly FROM gets TO.
operator-cli-account-ban-summary = Permanent without `--until`.
operator-cli-account-ban-param-reason = The 7.2 client shows only its own codes, such as `FORBID_CHEATING_PLUGINS`.
operator-cli-player-tp-param-scene = 0: the current scene.
operator-cli-player-quest-param-force = Accept past the startability gate; refused on a finish.
operator-cli-player-mail-param-item-limit-type = The item limit type the claim counts under; 0, none, as official muip mails.
operator-cli-player-audit-result-summary = A moderation verdict on the nickname or signature the player set.
operator-cli-player-rename-audit-result-summary = A moderation verdict on the item rename `rename_id` names, waiting as `name`.
operator-cli-player-rename-reset-summary = Clears the avatar's set name; the reason picks the mail.
operator-cli-player-charge-back-summary = `currency` is its item id; the balance may go below zero.
operator-cli-player-ban-summary = Permanent without `--until`.
operator-cli-player-ban-param-reason = The 7.2 client shows only its own codes, such as `FORBID_CHEATING_PLUGINS`.
operator-cli-player-export-summary = The last save; an online player's unsaved changes are not in it.
operator-cli-player-import-summary = Replaces the whole stored player; it must be offline.
operator-cli-server-list-param-kind = A server kind such as `game`; every kind when left out.
operator-cli-server-quest-report-summary = The live quest report of one game, the lowest live one without `--server`.
operator-cli-server-quest-report-param-main = One main quest; every one when left out.
operator-cli-mail-global-send-param-begin = The send time when left out.
operator-cli-mail-global-send-param-created-before = Accounts created at or after it never get the mail; the send time when left out.
operator-cli-activity-calendar-disable-banner-summary = Sets a banner entry that ended now; `remove banner` brings a permanent one's default back.
operator-cli-activity-calendar-enable-banner-summary = Sets a banner entry from now until `--end`, 2031-01-01 UTC when left out.
operator-cli-activity-calendar-remove-summary = Removes the entry of that kind and id; a permanent banner's schedule opens its default again.
operator-cli-activity-calendar-remove-param-id = The schedule id, or the season id of a `battle-pass` entry.
operator-cli-activity-calendar-set-summary = Adds an entry to the region's calendar, or replaces the one with the same kind and id.
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...`, a `NewActivityCondType` code and its params; every one must hold.
operator-cli-activity-calendar-set-banner-summary = Runs a `Server/GachaScheduleConfig.json` row under a schedule id from BEGIN until END.
operator-cli-activity-calendar-set-banner-param-schedule-id = The `gacha_schedule_id` the client sends; use a new one per run. A row's `permanentScheduleId` replaces its permanent banner.
operator-cli-activity-calendar-set-banner-param-banner-id = The row's `id` in the pack's `Server/GachaScheduleConfig.json`.
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339, as in `2026-11-20T18:00:00Z`; the banner opens at this time.
operator-cli-activity-calendar-set-banner-param-end = RFC 3339; the banner closes at this time. An end already past closes the schedule at once.
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...`: `14:LEVEL` for a player level, `4:QUEST` for a finished quest; every one must hold.
operator-cli-activity-calendar-set-banner-param-payload = The encoded `BannerOverridesBin`, sent as is; the row's lists without it.
operator-cli-offline-op-dead-list-param-limit = dbgate lists at most 100 a page.
operator-cli-offline-op-dead-list-param-after-uid = The cursor a full page prints last.
operator-cli-proto-remap-summary = `<Message>.<field>=<number>`, as in `SceneEntityInfo.entity_id=9`.
operator-cli-proto-load-summary = `dir` is a path on the gate hosts.
operator-cli-audit-list-summary = Newest first.
operator-cli-audit-list-param-caller = The audit form, such as `token ops` or `player 100000001`.
operator-cli-api-key-summary = Keys for the SDK's `/api/v1` routes.
operator-cli-api-key-create-summary = Prints the key once; the server keeps only its hash.
operator-cli-plugins-summary = Server plugins, asked of every server of the region.
operator-cli-plugins-disable-summary = Until it is enabled again or its server restarts.
operator-cli-plugins-reload-summary = Reads the plugin's folder again; a server whose new build fails keeps the old one.
operator-cli-plugins-send-summary = Delivered to the plugin as a message from `admin`.
operator-cli-plugins-send-param-kind = A server kind such as `game`; every kind that runs plugins when left out.
operator-cli-run-summary = Runs a command line on a game that registered it.
operator-cli-shell-summary = Types command lines with Tab completion until Ctrl-D; text only, so scripts use `run`.
operator-cli-shell-param-uid = The player lines aim at until `target` changes it.
operator-cli-param-sdk = The sdk's public URL that `login` and `logout` call, such as `https://example.com`.
operator-cli-param-operator-file = Where `login` keeps the operator token; `~/.config/open-shen/operator` when left out.
operator-cli-param-operator-token = An operator token as `<account id>:<token>`, sent instead of the file's.
operator-cli-login-summary = Signs in to the sdk with the password read from stdin, so a leaf region's admin can make account calls.
operator-cli-logout-summary = Ends the operator token at the sdk and removes its file.

## Arguments

operator-cli-language-invalid = "{ $text }" is not a language of this build. Pass a BCP 47 tag such as en-US or ja-JP.
operator-cli-item-invalid = "{ $text }" is not an item stack. Write it as ID:COUNT, as in 202:1000.
operator-cli-time-invalid = "{ $text }" is not an RFC 3339 time ({ $error }). Write it as in 2026-11-20T18:00:00Z.
operator-cli-condition-invalid = "{ $text }" is not a condition. Write it as KIND:P,..., as in 3:20,1.
operator-cli-remap-invalid = "{ $text }" is not a remap. Write it as <Message>.<field>=<number>, as in SceneEntityInfo.entity_id=9.
operator-cli-endpoint-unparsed = The endpoint "{ $endpoint }" is not a valid URL ({ $error }).
operator-cli-endpoint-userinfo = The endpoint carries a user name or password, which hides the real host. Pass the token with --token instead.
operator-cli-endpoint-clear = The endpoint "{ $endpoint }" would send the token in the clear. Use https:// for a remote host.
operator-cli-endpoint-scheme = The endpoint "{ $endpoint }" starts with neither http:// nor https://. Start it with https://.

## Errors

operator-cli-error = Error: { $message }
operator-cli-runtime-failed = The async runtime did not start: { $error }.
operator-cli-shell-text-only = The shell prints text only. Use run for JSON output.
operator-cli-token-not-ascii = The token must be printable ASCII. Check it for stray characters.
operator-cli-endpoint-invalid = The endpoint is not a valid URL: { $error }.
operator-cli-tls-failed = The TLS setup failed: { $error }.
operator-cli-connect-failed = Could not connect to { $endpoint }: { $error }. Check the endpoint and that the server is running.
operator-cli-password-unread = Could not read the password from stdin: { $error }.
operator-cli-password-missing = Standard input held no password. Pipe the password in on one line.
operator-cli-import-not-export = { $file } is not a player export ({ $error }). Pass a file that player export wrote.
operator-cli-time-before-1970 = The time { $time } is before 1970. Pass a later time.
operator-cli-read-failed = Could not read { $path }: { $error }.
operator-cli-write-failed = Could not write { $path }: { $error }.
operator-cli-sdk-missing = login and logout call the sdk. Set --sdk or OPEN_SHEN_SDK_URL to its public URL.
operator-cli-sdk-unreachable = Could not reach the sdk at { $url }: { $error }.
operator-cli-sdk-refused = The sdk refused: { $error }
operator-cli-sdk-garbled = The sdk's answer holds no operator token. Check that --sdk names the sdk.
operator-cli-operator-file-missing = There is nowhere to keep the operator token. Set --operator-file or HOME.
operator-cli-operator-expired = The operator token in { $path } has expired, so account calls go unsigned. Run open-shen-cli login again.

## Replies

operator-cli-logged-in = Signed in as account { $id } until { $until }. Account calls through a leaf region now carry its signature.
operator-cli-logged-out = Signed out. The operator token no longer signs anything.

operator-cli-global-mail-sent = Sent global mail { $id }.
operator-cli-global-mail-revoked = Global mail { $id } is no longer stored.
operator-cli-calendar-removed = The calendar holds no { $kind ->
        [banner] banner schedule
        [battle-pass] battle pass season
       *[activity] activity schedule
    } { $id }.
operator-cli-calendar-set-activity = Set activity schedule { $schedule } for activity { $activity } on the calendar, from { $begin } to { $end }.
operator-cli-calendar-set-banner = Set banner schedule { $schedule } for banner { $banner } on the calendar, from { $begin } to { $end }.
operator-cli-calendar-set-battle-pass = Set battle pass season { $season } with schedule { $schedule } on the calendar, from { $begin } to { $end }.
operator-cli-banner-disabled = Disabled banner { $banner } on banner schedule { $schedule }.
operator-cli-banner-enabled = Enabled banner { $banner } on banner schedule { $schedule } until { $until }.
operator-cli-dead-op-discarded = Discarded dead op { $seq } for player { $uid }.
operator-cli-maintenance-scheduled = Scheduled maintenance for region { $region } from { $begin } to { $end }.
operator-cli-maintenance-scheduled-own = Scheduled maintenance for the admin server's region from { $begin } to { $end }.
operator-cli-maintenance-cleared = Cleared the maintenance of region { $region }.
operator-cli-maintenance-cleared-own = Cleared the maintenance of the admin server's region.
operator-cli-imported = Imported player { $uid } with data version { $version }.
operator-cli-exported = Exported player { $uid } at data version { $version }, with { $blocks ->
        [one] { $blocks } block
       *[other] { $blocks } blocks
    }, to { $file }.
operator-cli-permissions-unchanged = No account held that permission set, so nothing changed.
operator-cli-permissions-replaced = Replaced the permission set on { $accounts ->
        [one] { $accounts } account
       *[other] { $accounts } accounts
    }.
operator-cli-account = { $id }  { $username }  [{ $permissions }]  banned until { $banned-until }  deleted at { $deleted-at }
operator-cli-standing = { $uid }  banned until { $banned-until }  deleted at { $deleted-at }  purge after { $purge-after }
operator-cli-presence = { $uid }  { $state ->
        [online] online
        [saving] saving
        [offline] offline
       *[logging-in] logging in
    }  game { $game }  gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  load { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  kind { $kind }  parked at { $parked-at }  { $reason }
operator-cli-dead-ops-none = No dead ops match.
operator-cli-dead-ops-more = There may be more dead ops. For the next page, run { $command } with the same global options.
operator-cli-dead-op-queued = Dead op { $seq } for player { $uid } is already queued as change { $change }.
operator-cli-dead-op-requeued = Queued dead op { $seq } again as change { $change } for player { $uid }.
operator-cli-audit-none = No audit rows match.
operator-cli-audit-typed = typed: { $line }
operator-cli-audit-ran = ran: { $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  no plugins
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] disabled
        [faulted] faulted
       *[running] running
    }  faults { $faults }  sha256 { $sha256 }  grants [{ $grants }]
operator-cli-plugin-sandbox = filesystem [{ $filesystem }]  network [{ $network }]  env [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id }: enabled { $plugin }.
operator-cli-plugin-disabled = { $kind } { $id }: disabled { $plugin }.
operator-cli-plugin-reloaded = { $kind } { $id }: reloaded { $plugin }.
operator-cli-plugin-failed = { $kind } { $id }: { $plugin } failed: { $error }
operator-cli-plugin-nowhere = No server in the region runs plugin { $plugin }.
operator-cli-plugin-sent = Sent the message to { $servers ->
        [one] { $servers } server
       *[other] { $servers } servers
    }.

## Shell

operator-cli-editor-failed = The line editor did not start: { $error }.
operator-cli-line-unread = Could not read a line: { $error }.
operator-cli-target = Commands aim at @{ $uid }.
operator-cli-target-none = Commands aim at no remembered player. Type target <uid> to remember one.
operator-cli-target-set = Commands now aim at @{ $uid }.
operator-cli-target-cleared = Commands no longer aim at a remembered player.
operator-cli-target-invalid = Expected a uid, @<uid> or off, but got "{ $word }".
operator-cli-wait-stopped = Stopped waiting for the server. It may still run the line.
operator-cli-no-commands = This token may run no commands in this region.
operator-cli-aliases = Aliases: { $aliases }.

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

# $name and $version are the plugin's own, from its manifest.
operator-plugin-enable = Enable plugin '{ $id }' ({ $name } { $version })? [y/N]
operator-plugin-requires = Plugin '{ $id }' needs these capabilities to run:
operator-plugin-grant-required = Grant all of them? [y/N]
# $node is a capability, such as `storage.kv`, typed as is.
operator-plugin-grant-optional = Also grant the optional capability { $node }? [y/N]
operator-plugin-sandbox = Filesystem, network and env access are not offered here; edit [plugins.{ $id }.sandbox] in { $path } to grant them.
operator-plugin-declined = Plugin '{ $id }' stays off. You are asked again at the next start.
operator-plugin-enabled = Enabled plugin '{ $id }' in { $path }.
# $error is the server's own account of the failure, in English.
operator-plugin-write-failed = Could not write { $path }: { $error }. Plugin '{ $id }' runs until the server stops, and you are asked again at the next start.

## The `plugin` console command, on the plugins of this process. $role is a server role such as game; $id, $version and $grants are shown as typed.

operator-plugin-console-summary = List, enable, disable or reload the server plugins of this process.
operator-plugin-console-list-summary = List each plugin of this process with its state, faults and grants.
operator-plugin-console-enable-summary = Turn a plugin of this process back on.
operator-plugin-console-disable-summary = Turn a plugin of this process off until it is enabled or the process restarts.
operator-plugin-console-reload-summary = Read the plugin's folder again and move it to the new build.
operator-plugin-console-entry = { $role }: { $id } { $version }, { $state }, { $faults ->
        [one] { $faults } fault
       *[other] { $faults } faults
    }, grants: { $grants }
operator-plugin-console-running = running
operator-plugin-console-off = disabled
operator-plugin-console-faulted = faulted
operator-plugin-console-no-grants = none
operator-plugin-console-none = No plugin is loaded in this process.
operator-plugin-console-enabled = Enabled plugin '{ $id }' on { $role }.
operator-plugin-console-disabled = Disabled plugin '{ $id }' on { $role }.
operator-plugin-console-reloaded = Reloaded plugin '{ $id }' on { $role }.
# $error is the server's own account of the failure, in English.
operator-plugin-console-failed = Plugin '{ $id }' on { $role } did not reload: { $error }
operator-plugin-console-not-loaded = Plugin '{ $id }' is not loaded in this process. List it under [plugins] enabled with its grants and restart; a server started on a terminal asks about it.
operator-plugin-console-not-running = No plugin '{ $id }' runs in this process.
operator-plugin-console-usage = Usage: plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
