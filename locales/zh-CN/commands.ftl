### Machine draft. Review it in Crowdin before trusting it.

## Built-in commands

commands-help-summary = 列出你可以运行的命令，或说明其中一个。
commands-target-summary = 为之后的命令记住一个目标，或忘掉它。

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest }或{ $last }
commands-list-and = { $rest }和{ $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {"、"}
commands-did-you-mean = 你是不是想输入 { $names }？
commands-type-help = 输入 help 列出命令。
commands-usage = 用法：
commands-expected-parameter = 一个命名参数
commands-and-more = { $shown }，以及另外 { $more } 个
commands-none = 无
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = 此回复的其余部分在第 { $messages } 条消息处被截断。

## Parse errors

commands-error-unclosed-quote = 从这里开始的引号没有闭合。
commands-error-unknown-command = 没有名为“{ $name }”的命令。
commands-error-expected = 应为{ $expected }，但得到“{ $got }”。
commands-error-expected-at-end = 行尾应为{ $expected }。
commands-error-missing-target = 此命令需要一个目标。输入 @s、uid 或昵称，或用 target 记住一个。
commands-error-not-a-number = { $name } 应为整数，但得到“{ $got }”。
commands-error-not-a-float = { $name } 应为数字，但得到“{ $got }”。
commands-error-not-a-duration = { $name } 应为时长，例如 { $examples }，但得到“{ $got }”。
commands-error-duration-too-long = “{ $got }”超过了允许的 { $max } 秒。
commands-error-out-of-range = { $name } 必须在 { $min } 到 { $max } 之间，但得到 { $got }。
commands-error-unknown-choice = “{ $got }”不是有效的{ $name }。
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = “{ $got }”不是有效的{ $noun } id。
commands-error-no-such-id = 没有 id 为 { $id } 的{ $noun }。
commands-error-no-such-name = 没有名为“{ $name }”的{ $noun }。
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = “{ $name }”对应 { $count } 个{ $things }：{ $candidates }。请输入 id。
commands-error-bad-selector = “{ $got }”不是目标。输入 @s、@a、@w、@<uid>、uid 或昵称。
commands-error-self-needs-player = 只有玩家才能以 @s 为目标。请改为输入 uid 或昵称。
commands-error-unknown-uid = 没有已知玩家的 uid 为 { $uid }。写成 @{ $uid } 仍可将其作为目标。
commands-error-ambiguous-target = “{ $word }”既可读作目标，也可读作已记住目标的 <{ $argument }>。请将目标写成 @<uid> 或 @s。
commands-error-target-past-unknown = 此服务器无法读取 <{ $name }>，因此无法在这一行中找到目标。请用 target 或请求的目标指定目标，并将其从这一行中去掉。
commands-error-player-past-unknown = “{ $word }”位于此服务器无法读取的 <{ $name }> 之后，因此不能作为目标。如果它不是玩家，请加上引号；否则将其去掉，并用 target 或请求的目标指定目标。
commands-error-bad-uid = “{ $got }”不是有效的 uid。
commands-error-no-such-player = 没有名为“{ $name }”的在线玩家。
commands-error-ambiguous-player = “{ $name }”对应 { $count } 名在线玩家：{ $uids }。请改为输入 uid。
commands-error-not-a-coordinate = { $axis } 应为坐标，例如 120、~ 或 ~-5，但得到“{ $got }”。
commands-error-short-position = 位置是一名玩家或三个坐标 x y z，但得到 { $got } 个坐标。
commands-error-many-as-position = “{ $got }”指向多名玩家，而位置只能指向一名。请输入 @<uid> 或昵称。
commands-error-scene-after-player = 场景只能跟在三个坐标 x y z 之后，因此“{ $got }”不能跟在玩家之后。
commands-error-too-long = { $name } 长 { $chars } 个字符，超过了上限 { $max }。
commands-error-too-few = { $name } 至少需要 { $min } 个值，但得到 { $got } 个。
commands-error-incomplete = 命令不完整。
commands-error-unexpected = 命令在“{ $got }”之前就应结束。
commands-error-unknown-parameter = 没有名为“{ $got }”的参数。此命令接受 { $params }。
commands-error-parameter-shaped = “{ $got }”会被读作命名参数。若要将其用作 <{ $name }>，请加上引号。
commands-error-not-one-word = { $name } 无法从单个词中读出。
commands-error-repeated-parameter = 参数 { $name } 被给出了两次，分别为“{ $first }”和“{ $second }”。
commands-error-no-such-page = 没有第 { $page } 页。输入 help { $pages } 查看最后一页。

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = 带 ~ 的位置以你自己的位置为起点，而控制台、CLI 和管理 API 都没有位置。请以 X Y Z 输入位置。
commands-unresolved-unread = 无法读取你的位置来解析 ~。请以 X Y Z 输入位置。
commands-unresolved-other-scene = 带 ~ 的位置在你所在的场景 { $current } 中读取，因此不能指定场景 { $scene }。请去掉场景，或以 X Y Z 输入位置。
commands-unresolved-too-far = 带 ~ 的坐标超出了坐标所能容纳的最大值。
commands-unresolved-other-world = 玩家 { $uid } 不在你的世界中，因此 ~ 无法放置该玩家。使用 tp @{ $uid } @s 将其带到你身边。
commands-unresolved-offline = 玩家 { $uid } 已离线。此命令需要一名在线玩家。

## A command reading an argument its own tree never gave it

commands-argument-missing = 命令读取了参数 { $name }，但从未得到它。
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = 命令将参数 { $name } 读作{ $wanted }，但它并不是。
commands-argument-as-int = 整数
commands-argument-as-u32 = 从 0 起的整数
commands-argument-as-float = 数字
commands-argument-as-id = id
commands-argument-as-ids = id 列表
commands-argument-as-text = 文本
commands-argument-as-words = 词列表
commands-argument-as-position = 位置
commands-argument-as-list = 列表

## Completion hints, shown after <name> in parentheses

commands-hint-range = { $min } 到 { $max }
commands-hint-float = 数字
commands-hint-duration-open = { $min } 秒或更长，例如 90 或 2h
commands-hint-duration = { $min } 到 { $max } 秒，例如 90 或 1m30s
commands-hint-lookup = { $noun }名称或 id
commands-hint-player = @s、@a、@w、uid 或昵称

## Help

commands-help-commands-page = 命令（第 { $page } 页，共 { $pages } 页）
commands-help-permissions-page = 权限（第 { $page } 页，共 { $pages } 页）
commands-help-next-page = 输入 help { $next } 查看下一页，或输入 help <command> 查看详情。
commands-help-details = 输入 help <command> 查看详情。
commands-help-aliases = 别名：{ $aliases }。
commands-help-showing = 显示 { $paths } 条路径中的 { $shown } 条。
commands-help-narrow = 输入 { $help } <subcommand> 缩小范围。
commands-help-permission = 权限：{ $node }
commands-help-parameter = 参数：
commands-help-targets-player = 以一名玩家为目标，在线或离线均可。
commands-help-targets-online = 以一名在线玩家为目标。

## Running a line

commands-denied = 你没有此命令所需的权限 { $node }。
commands-no-command = 没有名为 { $name } 的命令。
commands-target-set = 命令现在指向 { $player }。
commands-target-cleared = 命令不再指向已记住的玩家。
commands-no-memory = 这里不会记住目标。请改为在每一行加上 @<uid>。
commands-no-world = 操作员没有可供 @w 使用的世界。用 target 记住一名玩家后，@w 即指该玩家的世界。
commands-no-world-typed = 操作员没有可供 @w 使用的世界。请改为在这一行加上 @<uid>。
commands-self-needs-player = 只有玩家才能以 @s 为目标。请改为在这一行加上 @<uid>。
commands-needs-target = 此命令需要一个目标。请在这一行加上 @<uid>。
commands-needs-target-remember = 此命令需要一个目标。请在这一行加上 @<uid>，或用 target 记住一个。
commands-nobody-online = 没有在线玩家。
commands-ran = 命令已运行。
commands-failed = 命令失败。

## A line run for several players

commands-fan-ran-all = 命令已为 { $total } 名玩家运行。
commands-fan-ran-some = 命令已为 { $total } 名玩家中的 { $ran } 名运行。
commands-fan-failed-all = 命令对全部 { $total } 名玩家都失败了。
commands-fan-none-in-time = 没有玩家及时确认命令。
commands-fan-late = 玩家 { $uid } 未及时应答。命令可能仍会在那里完成；再次运行前请先确认。
commands-fan-unsent = 命令在送达玩家 { $uid } 之前就超时了。请为该玩家再次运行。
commands-fan-player = 玩家 { $uid }：
commands-fan-more = ……另有 { $more } 名。

## Permission changes

commands-account-set = 账号 { $id } 现在拥有 { $set }。
commands-account-gap = 节点 { $node } 不授予其任何子命令。添加 { $grant } 即可只授予这些子命令。
commands-account-replaced = 已替换 { $count } 个账号的权限集。

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
   *[other] 深渊战役关卡
}
commands-noun-activity = { $count ->
   *[other] 活动
}
commands-noun-amusement-stage = { $count ->
   *[other] 游乐关卡
}
commands-noun-avatar = { $count ->
   *[other] 角色
}
commands-noun-catchable-monster = { $count ->
   *[other] 魔物
}
commands-noun-chess-map = { $count ->
   *[other] 机关棋谭地图
}
commands-noun-daily-task = { $count ->
   *[other] 每日委托
}
commands-noun-drop-tag = { $count ->
   *[other] 掉落标签
}
commands-noun-dungeon = { $count ->
   *[other] 秘境
}
commands-noun-effigy2-level = { $count ->
   *[other] 幻影关卡
}
commands-noun-effigy-challenge = { $count ->
   *[other] 幻影挑战
}
commands-noun-expedition-path = { $count ->
   *[other] 探索派遣路线
}
commands-noun-explore-area = { $count ->
   *[other] 探索区域
}
commands-noun-fish-bait = { $count ->
   *[other] 鱼饵
}
commands-noun-fungus = { $count ->
   *[other] 蕈兽
}
commands-noun-fungus-cultivate = { $count ->
   *[other] 蕈兽培育
}
commands-noun-fungus-plot-dungeon = { $count ->
   *[other] 蕈兽剧情秘境
}
commands-noun-fungus-training-dungeon = { $count ->
   *[other] 蕈兽训练秘境
}
commands-noun-gadget = { $count ->
   *[other] 物件
}
commands-noun-gallery = { $count ->
   *[other] 玩法场
}
commands-noun-gcg-card = { $count ->
   *[other] 卡牌
}
commands-noun-gcg-char = { $count ->
   *[other] 角色牌
}
commands-noun-gcg-guest = { $count ->
   *[other] 七圣召唤客人
}
commands-noun-gcg-level = { $count ->
   *[other] 七圣召唤关卡
}
commands-noun-group = { $count ->
   *[other] 组
}
commands-noun-group-config = { $count ->
   *[other] 组配置
}
commands-noun-group-link = { $count ->
   *[other] 组链接
}
commands-noun-group-var = { $count ->
   *[other] 组变量
}
commands-noun-hide-and-seek-map = { $count ->
   *[other] 风行迷踪地图
}
commands-noun-home-module = { $count ->
   *[other] 尘歌壶模块
}
commands-noun-irodori-level = { $count ->
   *[other] 容彩祭关卡
}
commands-noun-irodori-theme = { $count ->
   *[other] 容彩祭主题
}
commands-noun-item = { $count ->
   *[other] 道具
}
commands-noun-level-tag = { $count ->
   *[other] 关卡标签
}
commands-noun-main-quest = { $count ->
   *[other] 主任务
}
commands-noun-monster = { $count ->
   *[other] 魔物
}
commands-noun-monster-affix = { $count ->
   *[other] 魔物词缀
}
commands-noun-mp-play = { $count ->
   *[other] 联机玩法
}
commands-noun-open-state = { $count ->
   *[other] 开放状态
}
commands-noun-point = { $count ->
   *[other] 点位
}
commands-noun-product-card = { $count ->
   *[other] 空月祝福商品
}
commands-noun-product-mcoin = { $count ->
   *[other] 创世结晶商品
}
commands-noun-quest = { $count ->
   *[other] 任务
}
commands-noun-rand-task = { $count ->
   *[other] 随机任务
}
commands-noun-ranked-gallery = { $count ->
   *[other] 排位赛玩法场
}
commands-noun-running-quest = { $count ->
   *[other] 任务
}
commands-noun-scene = { $count ->
   *[other] 场景
}
commands-noun-server-buff = { $count ->
   *[other] 服务器增益
}
commands-noun-slab-dungeon = { $count ->
   *[other] 石板秘境
}
commands-noun-spawnable-gadget = { $count ->
   *[other] 物件
}
commands-noun-suite = { $count ->
   *[other] 套组
}
commands-noun-talk = { $count ->
   *[other] 对话
}
commands-noun-vintage-hunt = { $count ->
   *[other] 古物狩猎
}
commands-noun-unknown = { $count ->
   *[other] 值
}
