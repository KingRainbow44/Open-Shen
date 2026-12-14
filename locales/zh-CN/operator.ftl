### Machine draft. Review it in Crowdin before trusting it.
### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = 针对某个区域管理服务器的操作员命令。
operator-cli-param-endpoint = `https://` 使用 TLS；普通的 `http://` 只能连接回环地址。
operator-cli-param-token = 优先使用环境变量：参数会出现在进程列表中。
operator-cli-param-ca = 除系统根证书外额外信任的 PEM 证书，例如服务器的 `cert.pem`。
operator-cli-param-region = 管理服务器自身区域以外的另一个区域。
operator-cli-param-language = 此工具帮助和消息的语言，为 BCP 47 标签，例如 `ja-JP`。回复使用管理服务器的 `[admin] language`。
operator-cli-account-create-summary = 密码是从 stdin 读取的一行，绝不作为参数。
operator-cli-account-permissions-replace-summary = 每个恰好拥有 FROM 的账号都改为 TO。
operator-cli-account-ban-summary = 不带 `--until` 即为永久。
operator-cli-account-ban-param-reason = 7.2 客户端只显示其自带的代码，例如 `FORBID_CHEATING_PLUGINS`。
operator-cli-player-tp-param-scene = 0：当前场景。
operator-cli-player-quest-param-force = 越过可开始检查强制接取；完成时会被拒绝。
operator-cli-player-mail-param-item-limit-type = 领取时计入的道具限制类型；0 表示无，与官方 muip 邮件相同。
operator-cli-player-audit-result-summary = 对玩家所设昵称或签名的审核结果。
operator-cli-player-rename-audit-result-summary = 对 `rename_id` 所指道具改名的审核结果，该名称以 `name` 等待审核。
operator-cli-player-rename-reset-summary = 清除角色已设置的名称；原因决定发送哪封邮件。
operator-cli-player-charge-back-summary = `currency` 是其道具 id；余额可以低于零。
operator-cli-player-ban-summary = 不带 `--until` 即为永久。
operator-cli-player-ban-param-reason = 7.2 客户端只显示其自带的代码，例如 `FORBID_CHEATING_PLUGINS`。
operator-cli-player-export-summary = 最后一次存档；在线玩家未保存的改动不包含在内。
operator-cli-player-import-summary = 替换整个已存储的玩家；该玩家必须离线。
operator-cli-server-list-param-kind = 服务器种类，例如 `game`；省略时为所有种类。
operator-cli-server-quest-report-summary = 某个游戏服的实时任务报告；不带 `--server` 时为编号最小的在线游戏服。
operator-cli-server-quest-report-param-main = 单个主任务；省略时为全部。
operator-cli-mail-global-send-param-begin = 省略时为发送时间。
operator-cli-mail-global-send-param-created-before = 在此时间或之后创建的账号永远收不到这封邮件；省略时为发送时间。
operator-cli-activity-calendar-disable-banner-summary = 设置一个当前即结束的卡池条目；`remove banner` 会恢复常驻卡池的默认设置。
operator-cli-activity-calendar-enable-banner-summary = 设置一个从现在到 `--end` 的卡池条目，省略时到 2031-01-01 UTC。
operator-cli-activity-calendar-remove-summary = 删除该类型和 ID 的条目；常驻卡池的日程恢复默认设置。
operator-cli-activity-calendar-remove-param-id = 日程 ID；`battle-pass` 条目则是赛季 ID。
operator-cli-activity-calendar-set-summary = 向本区域的日历添加条目，或替换类型和 ID 相同的条目。
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...`，即一个 `NewActivityCondType` 代码及其参数；每一条都必须满足。
operator-cli-activity-calendar-set-banner-summary = 以日程 ID 开放 `Server/GachaScheduleConfig.json` 中的一行，从 BEGIN 到 END。
operator-cli-activity-calendar-set-banner-param-schedule-id = 客户端发送的 `gacha_schedule_id`；每期使用新的 ID。使用某行的 `permanentScheduleId` 会替换其常驻卡池。
operator-cli-activity-calendar-set-banner-param-banner-id = 资源包 `Server/GachaScheduleConfig.json` 中该行的 `id`。
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339 格式，例如 `2026-11-20T18:00:00Z`；卡池在此时开放。
operator-cli-activity-calendar-set-banner-param-end = RFC 3339 格式；卡池在此时关闭。已过去的结束时间会立即关闭该日程。
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...`：`14:LEVEL` 表示玩家等级，`4:QUEST` 表示已完成的任务；每一条都必须满足。
operator-cli-activity-calendar-set-banner-param-payload = 编码后的 `BannerOverridesBin`，原样发送；不带时使用该行的列表。
operator-cli-offline-op-dead-list-param-limit = dbgate 每页最多列出 100 条。
operator-cli-offline-op-dead-list-param-after-uid = 满页最后打印的游标。
operator-cli-proto-remap-summary = `<Message>.<field>=<number>`，例如 `SceneEntityInfo.entity_id=9`。
operator-cli-proto-load-summary = `dir` 是 gate 主机上的路径。
operator-cli-audit-list-summary = 最新的在前。
operator-cli-audit-list-param-caller = 审计形式，例如 `token ops` 或 `player 100000001`。
operator-cli-plugins-summary = 服务器插件，向区域内每台服务器查询。
operator-cli-plugins-disable-summary = 直到再次启用或其服务器重启。
operator-cli-plugins-reload-summary = 重新读取插件文件夹；新构建失败的服务器保留旧构建。
operator-cli-plugins-send-summary = 作为来自 `admin` 的消息投递给插件。
operator-cli-plugins-send-param-kind = 服务器类型，例如 `game`；省略时为所有运行插件的类型。
operator-cli-run-summary = 在注册了该命令的游戏服上运行一行命令。
operator-cli-shell-summary = 支持 Tab 补全地输入命令行，直到按下 Ctrl-D；仅输出文本，因此脚本请使用 `run`。
operator-cli-shell-param-uid = 命令行所指向的玩家，直到 `target` 更改为止。
operator-cli-param-sdk = `login` 和 `logout` 调用的 sdk 公开 URL，例如 `https://example.com`。
operator-cli-param-operator-file = `login` 保存操作员令牌的位置；省略时为 `~/.config/open-shen/operator`。
operator-cli-param-operator-token = 格式为 `<账号 ID>:<令牌>` 的操作员令牌，代替文件中的令牌发送。
operator-cli-login-summary = 用从 stdin 读取的密码登录 sdk，使叶子区域的 admin 能执行账号操作。
operator-cli-logout-summary = 在 sdk 处结束操作员令牌并删除其文件。

## Arguments

operator-cli-language-invalid = “{ $text }”不是此构建支持的语言。请传入 BCP 47 标签，例如 en-US 或 ja-JP。
operator-cli-item-invalid = “{ $text }”不是道具堆叠。请写成 ID:COUNT，例如 202:1000。
operator-cli-time-invalid = “{ $text }”不是 RFC 3339 时间（{ $error }）。请写成 2026-11-20T18:00:00Z 这样的格式。
operator-cli-condition-invalid = “{ $text }”不是条件。请写成 KIND:P,...，例如 3:20,1。
operator-cli-remap-invalid = “{ $text }”不是重映射。请写成 <Message>.<field>=<number>，例如 SceneEntityInfo.entity_id=9。
operator-cli-endpoint-unparsed = 端点“{ $endpoint }”不是有效的 URL（{ $error }）。
operator-cli-endpoint-userinfo = 端点中带有用户名或密码，这会隐藏真实主机。请改用 --token 传入令牌。
operator-cli-endpoint-clear = 端点“{ $endpoint }”会以明文发送令牌。远程主机请使用 https://。
operator-cli-endpoint-scheme = 端点“{ $endpoint }”既不以 http:// 也不以 https:// 开头。请以 https:// 开头。

## Errors

operator-cli-error = 错误：{ $message }
operator-cli-runtime-failed = 异步运行时未能启动：{ $error }。
operator-cli-shell-text-only = shell 仅输出文本。如需 JSON 输出请使用 run。
operator-cli-token-not-ascii = 令牌必须是可打印的 ASCII 字符。请检查其中是否有多余字符。
operator-cli-endpoint-invalid = 端点不是有效的 URL：{ $error }。
operator-cli-tls-failed = TLS 设置失败：{ $error }。
operator-cli-connect-failed = 无法连接到 { $endpoint }：{ $error }。请检查端点以及服务器是否在运行。
operator-cli-password-unread = 无法从 stdin 读取密码：{ $error }。
operator-cli-password-missing = 标准输入中没有密码。请将密码以一行的形式通过管道传入。
operator-cli-import-not-export = { $file } 不是玩家导出文件（{ $error }）。请传入由 player export 写出的文件。
operator-cli-time-before-1970 = 时间 { $time } 早于 1970 年。请传入更晚的时间。
operator-cli-read-failed = 无法读取 { $path }：{ $error }。
operator-cli-write-failed = 无法写入 { $path }：{ $error }。
operator-cli-sdk-missing = login 和 logout 会调用 sdk。请把 --sdk 或 OPEN_SHEN_SDK_URL 设为它的公开 URL。
operator-cli-sdk-unreachable = 无法连接 { $url } 的 sdk：{ $error }。
operator-cli-sdk-refused = sdk 拒绝了：{ $error }
operator-cli-sdk-garbled = sdk 的应答中没有操作员令牌。请检查 --sdk 是否指向 sdk。
operator-cli-operator-file-missing = 没有保存操作员令牌的位置。请设置 --operator-file 或 HOME。
operator-cli-operator-expired = { $path } 中的操作员令牌已过期，账号操作将不带签名发送。请重新运行 open-shen-cli login。

## Replies

operator-cli-logged-in = 已作为账号 { $id } 登录，有效至 { $until }。经叶子区域的账号操作现在会带上它的签名。
operator-cli-logged-out = 已登出。操作员令牌不再签名任何内容。

operator-cli-global-mail-sent = 已发送全服邮件 { $id }。
operator-cli-global-mail-revoked = 全服邮件 { $id } 已不再存储。
operator-cli-calendar-removed = 日程中没有{ $kind ->
        [banner] 卡池日程
        [battle-pass] 纪行赛季
       *[activity] 活动日程
    } { $id }。
operator-cli-calendar-set-activity = 已在日程中为活动 { $activity } 设置活动日程 { $schedule }，从 { $begin } 到 { $end }。
operator-cli-calendar-set-banner = 已在日程中为卡池 { $banner } 设置卡池日程 { $schedule }，从 { $begin } 到 { $end }。
operator-cli-calendar-set-battle-pass = 已在日程中设置纪行赛季 { $season }，日程 { $schedule }，从 { $begin } 到 { $end }。
operator-cli-banner-disabled = 已在卡池日程 { $schedule } 上停用卡池 { $banner }。
operator-cli-banner-enabled = 已在卡池日程 { $schedule } 上启用卡池 { $banner }，直到 { $until }。
operator-cli-dead-op-discarded = 已丢弃玩家 { $uid } 的死信操作 { $seq }。
operator-cli-maintenance-scheduled = 已为区域 { $region } 安排维护，从 { $begin } 到 { $end }。
operator-cli-maintenance-scheduled-own = 已为管理服务器所在区域安排维护，从 { $begin } 到 { $end }。
operator-cli-maintenance-cleared = 已清除区域 { $region } 的维护。
operator-cli-maintenance-cleared-own = 已清除管理服务器所在区域的维护。
operator-cli-imported = 已导入玩家 { $uid }，数据版本 { $version }。
operator-cli-exported = 已导出玩家 { $uid }（数据版本 { $version }，共 { $blocks } 个数据块）到 { $file }。
operator-cli-permissions-unchanged = 没有账号拥有该权限集，因此没有任何改动。
operator-cli-permissions-replaced = 已替换 { $accounts } 个账号的权限集。
operator-cli-account = { $id }  { $username }  [{ $permissions }]  封禁至 { $banned-until }  删除于 { $deleted-at }
operator-cli-standing = { $uid }  封禁至 { $banned-until }  删除于 { $deleted-at }  清除于 { $purge-after } 之后
operator-cli-presence = { $uid }  { $state ->
        [online] 在线
        [saving] 保存中
        [offline] 离线
       *[logging-in] 登录中
    }  game { $game }  gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  负载 { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  种类 { $kind }  搁置于 { $parked-at }  { $reason }
operator-cli-dead-ops-none = 没有匹配的死信操作。
operator-cli-dead-ops-more = 可能还有更多死信操作。如需下一页，请使用相同的全局选项运行 { $command }。
operator-cli-dead-op-queued = 玩家 { $uid } 的死信操作 { $seq } 已作为变更 { $change } 排入队列。
operator-cli-dead-op-requeued = 已将玩家 { $uid } 的死信操作 { $seq } 作为变更 { $change } 重新排入队列。
operator-cli-audit-none = 没有匹配的审计记录。
operator-cli-audit-typed = 输入：{ $line }
operator-cli-audit-ran = 运行：{ $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  没有插件
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] 已停用
        [faulted] 故障
       *[running] 运行中
    }  故障次数 { $faults }  sha256 { $sha256 }  权限 [{ $grants }]
operator-cli-plugin-sandbox = 文件系统 [{ $filesystem }]  网络 [{ $network }]  环境变量 [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id }：已启用 { $plugin }。
operator-cli-plugin-disabled = { $kind } { $id }：已停用 { $plugin }。
operator-cli-plugin-reloaded = { $kind } { $id }：已重新加载 { $plugin }。
operator-cli-plugin-failed = { $kind } { $id }：{ $plugin } 失败：{ $error }
operator-cli-plugin-nowhere = 区域内没有服务器运行插件 { $plugin }。
operator-cli-plugin-sent = 已将消息发送到 { $servers ->
       *[other] { $servers } 台服务器
    }。

## Shell

operator-cli-editor-failed = 行编辑器未能启动：{ $error }。
operator-cli-line-unread = 无法读取一行：{ $error }。
operator-cli-target = 命令指向 @{ $uid }。
operator-cli-target-none = 命令未指向任何已记住的玩家。输入 target <uid> 记住一个。
operator-cli-target-set = 命令现在指向 @{ $uid }。
operator-cli-target-cleared = 命令不再指向已记住的玩家。
operator-cli-target-invalid = 应为 uid、@<uid> 或 off，但得到“{ $word }”。
operator-cli-wait-stopped = 已停止等待服务器。它可能仍会运行这一行。
operator-cli-no-commands = 此令牌在此区域中不能运行任何命令。
operator-cli-aliases = 别名：{ $aliases }。

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

operator-plugin-enable = 启用插件 '{ $id }'（{ $name } { $version }）？[y/N]
operator-plugin-requires = 插件 '{ $id }' 需要以下权限才能运行：
operator-plugin-grant-required = 全部授予？[y/N]
operator-plugin-grant-optional = 也授予可选权限 { $node }？[y/N]
operator-plugin-sandbox = 这里不提供文件系统、网络和环境变量（filesystem、network、env）访问；如需授予，请编辑 { $path } 中的 [plugins.{ $id }.sandbox]。
operator-plugin-declined = 插件 '{ $id }' 保持关闭。下次启动时会再次询问。
operator-plugin-enabled = 已在 { $path } 中启用插件 '{ $id }'。
operator-plugin-write-failed = 无法写入 { $path }：{ $error }。插件 '{ $id }' 会运行到服务器停止，下次启动时会再次询问。

## The `plugin` console command, on the plugins of this process.

operator-plugin-console-summary = 列出、启用、禁用或重新加载此进程的服务器插件。
operator-plugin-console-list-summary = 列出此进程的每个插件及其状态、故障次数和权限。
operator-plugin-console-enable-summary = 重新启用此进程的插件。
operator-plugin-console-disable-summary = 禁用此进程的插件，直到再次启用或进程重启。
operator-plugin-console-reload-summary = 重新读取插件文件夹并切换到新构建。
operator-plugin-console-entry = { $role }：{ $id } { $version }，{ $state }，故障 { $faults } 次，权限：{ $grants }
operator-plugin-console-running = 运行中
operator-plugin-console-off = 已禁用
operator-plugin-console-faulted = 因故障停止
operator-plugin-console-no-grants = 无
operator-plugin-console-none = 此进程未加载任何插件。
operator-plugin-console-enabled = 已在 { $role } 上启用插件 '{ $id }'。
operator-plugin-console-disabled = 已在 { $role } 上禁用插件 '{ $id }'。
operator-plugin-console-reloaded = 已在 { $role } 上重新加载插件 '{ $id }'。
operator-plugin-console-failed = { $role } 上的插件 '{ $id }' 未能重新加载：{ $error }
operator-plugin-console-not-loaded = 插件 '{ $id }' 未在此进程中加载。请将其连同权限加入 [plugins] enabled 并重启；在终端中启动的服务器会询问是否启用它。
operator-plugin-console-not-running = 此进程中没有运行插件 '{ $id }'。
operator-plugin-console-usage = 用法：plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
