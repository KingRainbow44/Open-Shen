### Machine draft. Review it in Crowdin before trusting it.

## Built-in commands

commands-help-summary = 列出你可以執行的指令，或說明其中一個。
commands-target-summary = 為之後的指令記住一個目標，或忘掉它。

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest }或{ $last }
commands-list-and = { $rest }和{ $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {"、"}
commands-did-you-mean = 你是不是想輸入 { $names }？
commands-type-help = 輸入 help 列出指令。
commands-usage = 用法：
commands-expected-parameter = 一個具名參數
commands-and-more = { $shown }，以及另外 { $more } 個
commands-none = 無
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = 此回覆的其餘部分在第 { $messages } 則訊息處被截斷。

## Parse errors

commands-error-unclosed-quote = 從這裡開始的引號沒有閉合。
commands-error-unknown-command = 沒有名為「{ $name }」的指令。
commands-error-expected = 應為{ $expected }，但得到「{ $got }」。
commands-error-expected-at-end = 行尾應為{ $expected }。
commands-error-missing-target = 此指令需要一個目標。輸入 @s、uid 或暱稱，或用 target 記住一個。
commands-error-not-a-number = { $name } 應為整數，但得到「{ $got }」。
commands-error-not-a-float = { $name } 應為數字，但得到「{ $got }」。
commands-error-not-a-duration = { $name } 應為時長，例如 { $examples }，但得到「{ $got }」。
commands-error-duration-too-long = 「{ $got }」超過了允許的 { $max } 秒。
commands-error-out-of-range = { $name } 必須介於 { $min } 到 { $max } 之間，但得到 { $got }。
commands-error-unknown-choice = 「{ $got }」不是有效的{ $name }。
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = 「{ $got }」不是有效的{ $noun } id。
commands-error-no-such-id = 沒有 id 為 { $id } 的{ $noun }。
commands-error-no-such-name = 沒有名為「{ $name }」的{ $noun }。
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = 「{ $name }」對應 { $count } 個{ $things }：{ $candidates }。請輸入 id。
commands-error-bad-selector = 「{ $got }」不是目標。輸入 @s、@a、@w、@<uid>、uid 或暱稱。
commands-error-self-needs-player = 只有玩家才能以 @s 為目標。請改為輸入 uid 或暱稱。
commands-error-unknown-uid = 沒有已知玩家的 uid 為 { $uid }。寫成 @{ $uid } 仍可將其作為目標。
commands-error-ambiguous-target = 「{ $word }」既可讀作目標，也可讀作已記住目標的 <{ $argument }>。請將目標寫成 @<uid> 或 @s。
commands-error-target-past-unknown = 此伺服器無法讀取 <{ $name }>，因此無法在這一行中找到目標。請用 target 或請求的目標指定目標，並將其從這一行中移除。
commands-error-player-past-unknown = 「{ $word }」位於此伺服器無法讀取的 <{ $name }> 之後，因此不能作為目標。如果它不是玩家，請加上引號；否則將其移除，並用 target 或請求的目標指定目標。
commands-error-bad-uid = 「{ $got }」不是有效的 uid。
commands-error-no-such-player = 沒有名為「{ $name }」的線上玩家。
commands-error-ambiguous-player = 「{ $name }」對應 { $count } 名線上玩家：{ $uids }。請改為輸入 uid。
commands-error-not-a-coordinate = { $axis } 應為座標，例如 120、~ 或 ~-5，但得到「{ $got }」。
commands-error-short-position = 位置是一名玩家或三個座標 x y z，但得到 { $got } 個座標。
commands-error-many-as-position = 「{ $got }」指向多名玩家，而位置只能指向一名。請輸入 @<uid> 或暱稱。
commands-error-scene-after-player = 場景只能接在三個座標 x y z 之後，因此「{ $got }」不能接在玩家之後。
commands-error-too-long = { $name } 長 { $chars } 個字元，超過了上限 { $max }。
commands-error-too-few = { $name } 至少需要 { $min } 個值，但得到 { $got } 個。
commands-error-incomplete = 指令不完整。
commands-error-unexpected = 指令在「{ $got }」之前就應結束。
commands-error-unknown-parameter = 沒有名為「{ $got }」的參數。此指令接受 { $params }。
commands-error-parameter-shaped = 「{ $got }」會被讀作具名參數。若要將其用作 <{ $name }>，請加上引號。
commands-error-not-one-word = { $name } 無法從單一字詞中讀出。
commands-error-repeated-parameter = 參數 { $name } 被給了兩次，分別為「{ $first }」和「{ $second }」。
commands-error-no-such-page = 沒有第 { $page } 頁。輸入 help { $pages } 查看最後一頁。

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = 帶 ~ 的位置以你自己的位置為起點，而主控台、CLI 和管理 API 都沒有位置。請以 X Y Z 輸入位置。
commands-unresolved-unread = 無法讀取你的位置來解析 ~。請以 X Y Z 輸入位置。
commands-unresolved-other-scene = 帶 ~ 的位置在你所在的場景 { $current } 中讀取，因此不能指定場景 { $scene }。請移除場景，或以 X Y Z 輸入位置。
commands-unresolved-too-far = 帶 ~ 的座標超出了座標所能容納的最大值。
commands-unresolved-other-world = 玩家 { $uid } 不在你的世界中，因此 ~ 無法放置該玩家。使用 tp @{ $uid } @s 將其帶到你身邊。
commands-unresolved-offline = 玩家 { $uid } 已離線。此指令需要一名線上玩家。

## A command reading an argument its own tree never gave it

commands-argument-missing = 指令讀取了參數 { $name }，但從未取得它。
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = 指令將參數 { $name } 讀作{ $wanted }，但它並不是。
commands-argument-as-int = 整數
commands-argument-as-u32 = 從 0 起的整數
commands-argument-as-float = 數字
commands-argument-as-id = id
commands-argument-as-ids = id 清單
commands-argument-as-text = 文字
commands-argument-as-words = 字詞清單
commands-argument-as-position = 位置
commands-argument-as-list = 清單

## Completion hints, shown after <name> in parentheses

commands-hint-range = { $min } 到 { $max }
commands-hint-float = 數字
commands-hint-duration-open = { $min } 秒或更長，例如 90 或 2h
commands-hint-duration = { $min } 到 { $max } 秒，例如 90 或 1m30s
commands-hint-lookup = { $noun }名稱或 id
commands-hint-player = @s、@a、@w、uid 或暱稱

## Help

commands-help-commands-page = 指令（第 { $page } 頁，共 { $pages } 頁）
commands-help-permissions-page = 權限（第 { $page } 頁，共 { $pages } 頁）
commands-help-next-page = 輸入 help { $next } 查看下一頁，或輸入 help <command> 查看詳情。
commands-help-details = 輸入 help <command> 查看詳情。
commands-help-aliases = 別名：{ $aliases }。
commands-help-showing = 顯示 { $paths } 條路徑中的 { $shown } 條。
commands-help-narrow = 輸入 { $help } <subcommand> 縮小範圍。
commands-help-permission = 權限：{ $node }
commands-help-parameter = 參數：
commands-help-targets-player = 以一名玩家為目標，線上或離線皆可。
commands-help-targets-online = 以一名線上玩家為目標。

## Running a line

commands-denied = 你沒有此指令所需的權限 { $node }。
commands-no-command = 沒有名為 { $name } 的指令。
commands-target-set = 指令現在指向 { $player }。
commands-target-cleared = 指令不再指向已記住的玩家。
commands-no-memory = 這裡不會記住目標。請改為在每一行加上 @<uid>。
commands-no-world = 管理員沒有可供 @w 使用的世界。用 target 記住一名玩家後，@w 即指該玩家的世界。
commands-no-world-typed = 管理員沒有可供 @w 使用的世界。請改為在這一行加上 @<uid>。
commands-self-needs-player = 只有玩家才能以 @s 為目標。請改為在這一行加上 @<uid>。
commands-needs-target = 此指令需要一個目標。請在這一行加上 @<uid>。
commands-needs-target-remember = 此指令需要一個目標。請在這一行加上 @<uid>，或用 target 記住一個。
commands-nobody-online = 沒有線上玩家。
commands-ran = 指令已執行。
commands-failed = 指令失敗。

## A line run for several players

commands-fan-ran-all = 指令已為 { $total } 名玩家執行。
commands-fan-ran-some = 指令已為 { $total } 名玩家中的 { $ran } 名執行。
commands-fan-failed-all = 指令對全部 { $total } 名玩家都失敗了。
commands-fan-none-in-time = 沒有玩家及時確認指令。
commands-fan-late = 玩家 { $uid } 未及時回應。指令可能仍會在那裡完成；再次執行前請先確認。
commands-fan-unsent = 指令在送達玩家 { $uid } 之前就逾時了。請為該玩家再次執行。
commands-fan-player = 玩家 { $uid }：
commands-fan-more = ……另有 { $more } 名。

## Permission changes

commands-account-set = 帳號 { $id } 現在擁有 { $set }。
commands-account-gap = 節點 { $node } 不授予其任何子指令。加入 { $grant } 即可只授予這些子指令。
commands-account-replaced = 已取代 { $count } 個帳號的權限集。

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
   *[other] 深淵戰役關卡
}
commands-noun-activity = { $count ->
   *[other] 活動
}
commands-noun-amusement-stage = { $count ->
   *[other] 遊樂關卡
}
commands-noun-avatar = { $count ->
   *[other] 角色
}
commands-noun-catchable-monster = { $count ->
   *[other] 魔物
}
commands-noun-chess-map = { $count ->
   *[other] 機關棋譚地圖
}
commands-noun-daily-task = { $count ->
   *[other] 每日委託
}
commands-noun-drop-tag = { $count ->
   *[other] 掉落標籤
}
commands-noun-dungeon = { $count ->
   *[other] 秘境
}
commands-noun-effigy2-level = { $count ->
   *[other] 幻影關卡
}
commands-noun-effigy-challenge = { $count ->
   *[other] 幻影挑戰
}
commands-noun-expedition-path = { $count ->
   *[other] 探索派遣路線
}
commands-noun-explore-area = { $count ->
   *[other] 探索區域
}
commands-noun-fish-bait = { $count ->
   *[other] 魚餌
}
commands-noun-fungus = { $count ->
   *[other] 蕈獸
}
commands-noun-fungus-cultivate = { $count ->
   *[other] 蕈獸培育
}
commands-noun-fungus-plot-dungeon = { $count ->
   *[other] 蕈獸劇情秘境
}
commands-noun-fungus-training-dungeon = { $count ->
   *[other] 蕈獸訓練秘境
}
commands-noun-gadget = { $count ->
   *[other] 物件
}
commands-noun-gallery = { $count ->
   *[other] 玩法場
}
commands-noun-gcg-card = { $count ->
   *[other] 卡牌
}
commands-noun-gcg-char = { $count ->
   *[other] 角色牌
}
commands-noun-gcg-guest = { $count ->
   *[other] 七聖召喚客人
}
commands-noun-gcg-level = { $count ->
   *[other] 七聖召喚關卡
}
commands-noun-group = { $count ->
   *[other] 組
}
commands-noun-group-config = { $count ->
   *[other] 組設定
}
commands-noun-group-link = { $count ->
   *[other] 組連結
}
commands-noun-group-var = { $count ->
   *[other] 組變數
}
commands-noun-hide-and-seek-map = { $count ->
   *[other] 風行迷蹤地圖
}
commands-noun-home-module = { $count ->
   *[other] 塵歌壺模組
}
commands-noun-irodori-level = { $count ->
   *[other] 容彩祭關卡
}
commands-noun-irodori-theme = { $count ->
   *[other] 容彩祭主題
}
commands-noun-item = { $count ->
   *[other] 道具
}
commands-noun-level-tag = { $count ->
   *[other] 關卡標籤
}
commands-noun-main-quest = { $count ->
   *[other] 主任務
}
commands-noun-monster = { $count ->
   *[other] 魔物
}
commands-noun-monster-affix = { $count ->
   *[other] 魔物詞綴
}
commands-noun-mp-play = { $count ->
   *[other] 連線玩法
}
commands-noun-open-state = { $count ->
   *[other] 開放狀態
}
commands-noun-point = { $count ->
   *[other] 點位
}
commands-noun-product-card = { $count ->
   *[other] 空月祝福商品
}
commands-noun-product-mcoin = { $count ->
   *[other] 創世結晶商品
}
commands-noun-quest = { $count ->
   *[other] 任務
}
commands-noun-rand-task = { $count ->
   *[other] 隨機任務
}
commands-noun-ranked-gallery = { $count ->
   *[other] 排位賽玩法場
}
commands-noun-running-quest = { $count ->
   *[other] 任務
}
commands-noun-scene = { $count ->
   *[other] 場景
}
commands-noun-server-buff = { $count ->
   *[other] 伺服器增益
}
commands-noun-slab-dungeon = { $count ->
   *[other] 石板秘境
}
commands-noun-spawnable-gadget = { $count ->
   *[other] 物件
}
commands-noun-suite = { $count ->
   *[other] 套組
}
commands-noun-talk = { $count ->
   *[other] 對話
}
commands-noun-vintage-hunt = { $count ->
   *[other] 古物狩獵
}
commands-noun-unknown = { $count ->
   *[other] 值
}
