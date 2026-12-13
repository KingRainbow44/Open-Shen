## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = The token is missing or not valid. Send one of the tokens in [[admin.tokens]] as the bearer token.
admin-server-bad-operator-token = The operator token is not an account id and a login token. Run open-shen-cli login again.
admin-server-permission-denied = You do not have the permission { $node }, which this request needs.
admin-server-region-needed = This request needs a region. Name one.
admin-server-bad-region = { $region } is not a region name. A region name is at most { $max } lowercase letters, digits and underscores, starts with a letter and is not "global".
admin-server-no-op = The request names no operation.
admin-server-spawn-kind = A spawn needs a monster or gadget kind.
admin-server-product-kind = The product kind must be MCOIN, CARD or BATTLE_PASS.
admin-server-map-category = The map category must be CATEGORY_ALL, WAYPOINTS, STATUES, DOMAINS or WORLD.
admin-server-force-finish = Force applies only to a quest accept. Drop force from the request.
admin-server-quest-action = A quest request needs an accept or finish action.
admin-server-audit-kind = An audit result needs a nickname or signature kind.
admin-server-rename-reason = A rename reset needs an IP black list, quest audit or active reason.
admin-server-bad-server-kind = No server kind is called { $kind }. The kinds are { $kinds }.
admin-server-export-format = The export is in format { $format }, but this server reads format { $wanted }. Export the player again from a server that writes format { $wanted }.
admin-server-bad-ip = { $ip } is not an IP address. Write an IPv4 or IPv6 address, such as 203.0.113.7.
admin-server-plugin-message-size = A plugin message holds at most { $channel } bytes of channel and { $payload } bytes of payload. Send a shorter one.
