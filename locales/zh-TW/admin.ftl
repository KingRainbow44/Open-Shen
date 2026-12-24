### Machine draft. Review it in Crowdin before trusting it.
### Most variables here arrive as text already written out, uids and counts too.
### Only the ones a message here already selects on (such as $avatars) can pick a plural.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = 此遊戲服沒有名為 { $command } 的指令。
admin-out-of-bounds = { $what }必須介於 { $min } 到 { $max } 之間。
admin-bound-count = 數量
admin-bound-ahead = 前方距離
admin-bound-level = 等級
admin-unknown-prop = 沒有名為 { $prop } 的玩家屬性。
admin-wrong-server = 此操作不在遊戲伺服器上執行。
admin-spawn-failed = 第 { $nth } 次生成（共 { $count } 次）失敗，因此一個都未保留：{ $error }。
admin-spawn-unknown-kind = 未知的生成種類 { $kind }

admin-gave = 已向玩家 { $uid } 發放 { $count } 個道具 { $item }。
admin-gave-capped = 已向玩家 { $uid } 發放 { $count } 個道具 { $item }。另有 { $cut } 個因上限未能發放。
admin-teleport-unreachable-home = 場景 { $scene } 位於玩家 { $owner } 的塵歌壺中，傳送無法抵達。
admin-teleport-unreachable-world = 場景 { $scene } 位於玩家 { $owner } 的世界中，傳送無法抵達。
admin-teleport-guest-scene = 玩家 { $uid } 是玩家 { $owner } 世界中的訪客，傳送只能在場景 { $scene } 內移動。
admin-teleported-born = 已將玩家 { $uid } 傳送到場景 { $scene } 的出生點。
admin-teleported = 已將玩家 { $uid } 傳送到場景 { $scene } 中的 ({ $x }, { $y }, { $z })。
admin-teleport-target-away = 玩家 { $target } 已離線或位於另一台遊戲伺服器上，因此無法將玩家 { $uid } 傳送到其身邊。
admin-teleport-target-loading = 玩家 { $target } 仍在載入場景，因此暫時無法將玩家 { $uid } 傳送到其身邊。請稍後重試。
admin-teleport-target-no-spot = 伺服器無法讀取玩家 { $target } 的位置，因此無法將玩家 { $uid } 傳送到其身邊。
admin-spawned-monster = 已生成 { $count } 個魔物 { $id }。
admin-spawned-gadget = 已生成 { $count } 個物件 { $id }。
admin-prop-set = 已將玩家 { $uid } 的 { $prop } 設為 { $value }。
admin-godmode-on = 玩家 { $uid } 的角色現在不會受到傷害。
admin-godmode-off = 玩家 { $uid } 的角色會再次受到傷害。
admin-healed = 已治療 { $avatars } 名角色。
admin-heal-revive-failed = 有一名倒下的角色無法復甦，因此治療中途停止。詳情請見伺服器日誌。
admin-map-unlocked = 已解鎖 { $points } 個點位、{ $areas } 個區域和 { $map-areas } 個地圖區域。
admin-map-bad-category = 地圖類別必須是 all、waypoints、statues、domains 或 world。
admin-product-bad-kind = 商品種類必須是 mcoin、card 或 battle-pass。
admin-product-battle-pass = 已向玩家 { $uid } 發放付費紀行。
admin-product-mcoin = 已向玩家 { $uid } 發放創世結晶商品 { $product }。
admin-product-card = 已向玩家 { $uid } 發放空月祝福商品 { $product }。
admin-product-no-shop = 此遊戲服建置時未包含商城，因此不發放任何商品。
admin-world-failed = 指令在世界中失敗
admin-quest-report-stopped = 任務報告在回應前就停止了

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = 沒有 id 為 { $quest } 的任務。
admin-quest-unknown-main = 沒有 id 為 { $main } 的主任務。
admin-quest-blocked = 主任務 { $main } 無法在此伺服器上開始（{ $reasons }）。加入 force 可強制接取。
admin-quest-exists = 任務 { $quest } 已在任務清單中。
admin-quest-not-live = 任務 { $quest } 未在進行中，因此無法完成。
admin-quest-main-never-started = 主任務 { $main } 從未開始。
admin-quest-main-ended = 主任務 { $main } 已結束。
admin-quest-conds-not-met = 任務 { $quest } 的接取條件不成立。
admin-quest-start-rolled-back = 任務 { $quest } 在開始時回溯了；進入場景時會再次嘗試。
admin-quest-single-mode = 任務 { $quest } 只能在多人連線之外進行。請退出連線後重試。
admin-quest-main-done = 主任務 { $main } 已完成，且不會重複。
admin-quest-coop-point = 任務 { $quest } 不在目前的連線節點下。
admin-quest-not-rewind = 任務 { $quest } 不是回溯步驟。
admin-quest-no-content = 任務 { $quest } 沒有內容 { $index }；該清單共有 { $len } 項。
admin-quest-settled = 任務 { $quest } 在開始時自行變為了 { $state }。
admin-quest-block-no-steps = 它沒有任何步驟
admin-quest-block-no-accept-data = 步驟 { $quest } 沒有接取資料
admin-quest-block-no-finish-data = 步驟 { $quest } 沒有完成資料
admin-quest-block-no-exhibition-data = 展示 { $id } 沒有資料
admin-quest-block-unknown-type = 此伺服器無法讀取 { $name }
admin-quest-block-unsupported = 此伺服器不執行 { $handler }
admin-quest-block-needs-plugin = { $handler } 需要 { $plugin } 外掛
admin-quest-block-holds-player = 步驟 { $quest } 沒有接取資料，而之前的步驟鎖定的內容不會再解除
admin-quest-accepted = 已接取任務 { $quest }。
admin-quest-rewind-no-row = 任務 { $quest } 是沒有接取資料列的回溯步驟，因此重新登入或回溯會將其捨棄。
admin-quest-rewind-conds-fail = 任務 { $quest } 是接取條件不成立的回溯步驟，因此重新登入或回溯會將其捨棄。
admin-quest-finished = 已完成任務 { $quest }。
admin-quest-not-running-fail = 任務 { $quest } 未在進行中，因此無法使其失敗。
admin-quest-failed = 已使任務 { $quest } 失敗。
admin-quest-main-cleared = 已清除主任務 { $main }。
admin-quest-main-finished = 已完成主任務 { $main }。
admin-quest-main-already-finished = 主任務 { $main } 早已完成。
admin-quest-main-not-finished = 主任務 { $main } 未能完成，因為某個步驟拒絕了接取或完成。
admin-quest-main-ended-rollback = 主任務 { $main } 已結束，因此只有 quest clear 能讓它重新開始。
admin-quest-main-rolled-back = 已回溯主任務 { $main }。
admin-quest-main-rolled-back-dropped = 已回溯主任務 { $main }，隨後將其捨棄，因為沒有步驟再次被接取。
admin-quest-bad-action = 任務操作必須是 accept、finish、fail、clear、finish-parent、rollback、var、global、state 或 content。
admin-quest-bad-state = 任務狀態必須是 unstarted、running、finished 或 failed。
admin-quest-not-running-state = 任務 { $quest } 未在進行中，因此無法設為 { $state }。
admin-quest-state-set = 已將任務 { $quest } 設為 { $state }。
admin-quest-bad-list = 內容清單必須是 finish 或 fail。
admin-quest-negative-progress = 進度必須為 0 或以上，而不是 { $value }。
admin-quest-not-running-progress = 任務 { $quest } 未在進行中，因此無法設定其進度。
admin-quest-no-list-content = 任務 { $quest } 沒有 { $list } 內容 { $index }；其 { $list } 清單共有 { $len } 項。
admin-quest-content-set = 已將任務 { $quest } 的 { $list } 內容 { $index } 設為 { $progress }。
admin-quest-no-var = 主任務 { $main } 沒有任務變數 { $index }。
admin-quest-var-set = 已將主任務 { $main } 的任務變數 { $index } 設為 { $value }。
admin-quest-unknown-global = 沒有 id 為 { $key } 的任務全域變數。
admin-quest-global-set = 已將任務全域變數 { $key } 設為 { $value }。
