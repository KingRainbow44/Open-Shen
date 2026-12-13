### Machine draft. Review it in Crowdin before trusting it.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = 令牌缺失或无效。请将 [[admin.tokens]] 中的某个令牌作为 bearer 令牌发送。
admin-server-bad-operator-token = 操作员令牌不是账号 ID 加登录令牌的格式。请重新运行 open-shen-cli login。
admin-server-permission-denied = 你没有此请求所需的权限 { $node }。
admin-server-region-needed = 此请求需要一个区域。请指定一个。
admin-server-bad-region = { $region } 不是区域名。区域名最多 { $max } 个小写字母、数字和下划线，以字母开头，且不能是“global”。
admin-server-no-op = 请求没有指定任何操作。
admin-server-spawn-kind = 生成需要指定魔物或物件种类。
admin-server-product-kind = 商品种类必须是 MCOIN、CARD 或 BATTLE_PASS。
admin-server-map-category = 地图类别必须是 CATEGORY_ALL、WAYPOINTS、STATUES、DOMAINS 或 WORLD。
admin-server-force-finish = 强制只适用于接取任务。请从请求中去掉 force。
admin-server-quest-action = 任务请求需要 accept 或 finish 操作。
admin-server-audit-kind = 审核结果需要昵称或签名种类。
admin-server-rename-reason = 改名重置需要 IP 黑名单、任务审核或主动原因。
admin-server-bad-server-kind = 没有名为 { $kind } 的服务器种类。可用种类为 { $kinds }。
admin-server-export-format = 导出文件的格式为 { $format }，但此服务器读取的格式为 { $wanted }。请从写入格式 { $wanted } 的服务器重新导出该玩家。
admin-server-bad-ip = { $ip } 不是 IP 地址。请写 IPv4 或 IPv6 地址，例如 203.0.113.7。
admin-server-plugin-message-size = 插件消息的频道最多 { $channel } 字节，内容最多 { $payload } 字节。请发送更短的消息。
