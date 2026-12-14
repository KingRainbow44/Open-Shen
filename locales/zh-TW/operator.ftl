### Machine draft. Review it in Crowdin before trusting it.
### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = 針對某個區域管理伺服器的管理員指令。
operator-cli-param-endpoint = `https://` 使用 TLS；一般的 `http://` 只能連到迴路位址。
operator-cli-param-token = 建議使用環境變數：參數會出現在處理程序清單中。
operator-cli-param-ca = 除系統根憑證外額外信任的 PEM 憑證，例如伺服器的 `cert.pem`。
operator-cli-param-region = 管理伺服器自身區域以外的另一個區域。
operator-cli-param-language = 此工具說明與訊息的語言，為 BCP 47 標籤，例如 `ja-JP`。回覆使用管理伺服器的 `[admin] language`。
operator-cli-account-create-summary = 密碼是從 stdin 讀取的一行，絕不作為參數。
operator-cli-account-permissions-replace-summary = 每個恰好擁有 FROM 的帳號都改為 TO。
operator-cli-account-ban-summary = 不帶 `--until` 即為永久。
operator-cli-account-ban-param-reason = 7.2 用戶端只顯示其自帶的代碼，例如 `FORBID_CHEATING_PLUGINS`。
operator-cli-player-tp-param-scene = 0：目前場景。
operator-cli-player-quest-param-force = 越過可開始檢查強制接取；完成時會被拒絕。
operator-cli-player-mail-param-item-limit-type = 領取時計入的道具限制類型；0 表示無，與官方 muip 郵件相同。
operator-cli-player-audit-result-summary = 對玩家所設暱稱或簽名的審核結果。
operator-cli-player-rename-audit-result-summary = 對 `rename_id` 所指道具改名的審核結果，該名稱以 `name` 等待審核。
operator-cli-player-rename-reset-summary = 清除角色已設定的名稱；原因決定寄送哪封郵件。
operator-cli-player-charge-back-summary = `currency` 是其道具 id；餘額可以低於零。
operator-cli-player-ban-summary = 不帶 `--until` 即為永久。
operator-cli-player-ban-param-reason = 7.2 用戶端只顯示其自帶的代碼，例如 `FORBID_CHEATING_PLUGINS`。
operator-cli-player-export-summary = 最後一次存檔；線上玩家未儲存的變更不包含在內。
operator-cli-player-import-summary = 取代整個已儲存的玩家；該玩家必須離線。
operator-cli-server-list-param-kind = 伺服器種類，例如 `game`；省略時為所有種類。
operator-cli-server-quest-report-summary = 某個遊戲服的即時任務報告；不帶 `--server` 時為編號最小的線上遊戲服。
operator-cli-server-quest-report-param-main = 單一主任務；省略時為全部。
operator-cli-mail-global-send-param-begin = 省略時為寄送時間。
operator-cli-mail-global-send-param-created-before = 在此時間或之後建立的帳號永遠收不到這封郵件；省略時為寄送時間。
operator-cli-activity-calendar-disable-banner-summary = 設定一個目前即結束的卡池項目；`remove banner` 會還原常駐卡池的預設設定。
operator-cli-activity-calendar-enable-banner-summary = 設定一個從現在到 `--end` 的卡池項目，省略時到 2031-01-01 UTC。
operator-cli-activity-calendar-remove-summary = 刪除該類型與 ID 的項目；常駐卡池的排程還原預設設定。
operator-cli-activity-calendar-remove-param-id = 排程 ID；`battle-pass` 項目則是賽季 ID。
operator-cli-activity-calendar-set-summary = 向本地區的行事曆新增項目，或取代類型與 ID 相同的項目。
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...`，即一個 `NewActivityCondType` 代碼及其參數；每一條都必須成立。
operator-cli-activity-calendar-set-banner-summary = 以排程 ID 開放 `Server/GachaScheduleConfig.json` 中的一列，從 BEGIN 到 END。
operator-cli-activity-calendar-set-banner-param-schedule-id = 用戶端傳送的 `gacha_schedule_id`；每期使用新的 ID。使用某列的 `permanentScheduleId` 會取代其常駐卡池。
operator-cli-activity-calendar-set-banner-param-banner-id = 資源包 `Server/GachaScheduleConfig.json` 中該列的 `id`。
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339 格式，例如 `2026-11-20T18:00:00Z`；卡池於此時開放。
operator-cli-activity-calendar-set-banner-param-end = RFC 3339 格式；卡池於此時關閉。已過去的結束時間會立即關閉該排程。
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...`：`14:LEVEL` 表示玩家等級，`4:QUEST` 表示已完成的任務；每一條都必須成立。
operator-cli-activity-calendar-set-banner-param-payload = 編碼後的 `BannerOverridesBin`，原樣傳送；不帶時使用該列的清單。
operator-cli-offline-op-dead-list-param-limit = dbgate 每頁最多列出 100 筆。
operator-cli-offline-op-dead-list-param-after-uid = 滿頁最後印出的游標。
operator-cli-proto-remap-summary = `<Message>.<field>=<number>`，例如 `SceneEntityInfo.entity_id=9`。
operator-cli-proto-load-summary = `dir` 是 gate 主機上的路徑。
operator-cli-audit-list-summary = 最新的在前。
operator-cli-audit-list-param-caller = 稽核形式，例如 `token ops` 或 `player 100000001`。
operator-cli-plugins-summary = 伺服器外掛，向區域內每台伺服器查詢。
operator-cli-plugins-disable-summary = 直到再次啟用或其伺服器重新啟動。
operator-cli-plugins-reload-summary = 重新讀取外掛資料夾；新建置失敗的伺服器保留舊建置。
operator-cli-plugins-send-summary = 作為來自 `admin` 的訊息傳送給外掛。
operator-cli-plugins-send-param-kind = 伺服器類型，例如 `game`；省略時為所有執行外掛的類型。
operator-cli-run-summary = 在註冊了該指令的遊戲服上執行一行指令。
operator-cli-shell-summary = 支援 Tab 自動完成地輸入指令列，直到按下 Ctrl-D；僅輸出文字，因此腳本請使用 `run`。
operator-cli-shell-param-uid = 指令列所指向的玩家，直到 `target` 變更為止。
operator-cli-param-sdk = `login` 與 `logout` 呼叫的 sdk 公開 URL，例如 `https://example.com`。
operator-cli-param-operator-file = `login` 儲存操作員權杖的位置；省略時為 `~/.config/open-shen/operator`。
operator-cli-param-operator-token = 格式為 `<帳號 ID>:<權杖>` 的操作員權杖，取代檔案中的權杖送出。
operator-cli-login-summary = 以從 stdin 讀取的密碼登入 sdk，讓葉節點區域的 admin 能執行帳號操作。
operator-cli-logout-summary = 在 sdk 結束操作員權杖並刪除其檔案。

## Arguments

operator-cli-language-invalid = 「{ $text }」不是此建置支援的語言。請傳入 BCP 47 標籤，例如 en-US 或 ja-JP。
operator-cli-item-invalid = 「{ $text }」不是道具堆疊。請寫成 ID:COUNT，例如 202:1000。
operator-cli-time-invalid = 「{ $text }」不是 RFC 3339 時間（{ $error }）。請寫成 2026-11-20T18:00:00Z 這樣的格式。
operator-cli-condition-invalid = 「{ $text }」不是條件。請寫成 KIND:P,...，例如 3:20,1。
operator-cli-remap-invalid = 「{ $text }」不是重新對應。請寫成 <Message>.<field>=<number>，例如 SceneEntityInfo.entity_id=9。
operator-cli-endpoint-unparsed = 端點「{ $endpoint }」不是有效的 URL（{ $error }）。
operator-cli-endpoint-userinfo = 端點中帶有使用者名稱或密碼，這會隱藏真正的主機。請改用 --token 傳入權杖。
operator-cli-endpoint-clear = 端點「{ $endpoint }」會以明文傳送權杖。遠端主機請使用 https://。
operator-cli-endpoint-scheme = 端點「{ $endpoint }」既不以 http:// 也不以 https:// 開頭。請以 https:// 開頭。

## Errors

operator-cli-error = 錯誤：{ $message }
operator-cli-runtime-failed = 非同步執行環境未能啟動：{ $error }。
operator-cli-shell-text-only = shell 僅輸出文字。如需 JSON 輸出請使用 run。
operator-cli-token-not-ascii = 權杖必須是可列印的 ASCII 字元。請檢查其中是否有多餘字元。
operator-cli-endpoint-invalid = 端點不是有效的 URL：{ $error }。
operator-cli-tls-failed = TLS 設定失敗：{ $error }。
operator-cli-connect-failed = 無法連線到 { $endpoint }：{ $error }。請檢查端點以及伺服器是否在執行。
operator-cli-password-unread = 無法從 stdin 讀取密碼：{ $error }。
operator-cli-password-missing = 標準輸入中沒有密碼。請將密碼以一行的形式透過管線傳入。
operator-cli-import-not-export = { $file } 不是玩家匯出檔（{ $error }）。請傳入由 player export 寫出的檔案。
operator-cli-time-before-1970 = 時間 { $time } 早於 1970 年。請傳入更晚的時間。
operator-cli-read-failed = 無法讀取 { $path }：{ $error }。
operator-cli-write-failed = 無法寫入 { $path }：{ $error }。
operator-cli-sdk-missing = login 與 logout 會呼叫 sdk。請將 --sdk 或 OPEN_SHEN_SDK_URL 設為它的公開 URL。
operator-cli-sdk-unreachable = 無法連線到 { $url } 的 sdk：{ $error }。
operator-cli-sdk-refused = sdk 拒絕了：{ $error }
operator-cli-sdk-garbled = sdk 的回應中沒有操作員權杖。請確認 --sdk 指向 sdk。
operator-cli-operator-file-missing = 沒有儲存操作員權杖的位置。請設定 --operator-file 或 HOME。
operator-cli-operator-expired = { $path } 中的操作員權杖已過期，帳號操作將不帶簽章送出。請重新執行 open-shen-cli login。

## Replies

operator-cli-logged-in = 已以帳號 { $id } 登入，有效至 { $until }。經葉節點區域的帳號操作現在會帶有它的簽章。
operator-cli-logged-out = 已登出。操作員權杖不再簽署任何內容。

operator-cli-global-mail-sent = 已寄送全服郵件 { $id }。
operator-cli-global-mail-revoked = 全服郵件 { $id } 已不再儲存。
operator-cli-calendar-removed = 行事曆中沒有{ $kind ->
        [banner] 卡池排程
        [battle-pass] 紀行賽季
       *[activity] 活動排程
    } { $id }。
operator-cli-calendar-set-activity = 已在行事曆中為活動 { $activity } 設定活動排程 { $schedule }，從 { $begin } 到 { $end }。
operator-cli-calendar-set-banner = 已在行事曆中為卡池 { $banner } 設定卡池排程 { $schedule }，從 { $begin } 到 { $end }。
operator-cli-calendar-set-battle-pass = 已在行事曆中設定紀行賽季 { $season }，排程 { $schedule }，從 { $begin } 到 { $end }。
operator-cli-banner-disabled = 已在卡池排程 { $schedule } 上停用卡池 { $banner }。
operator-cli-banner-enabled = 已在卡池排程 { $schedule } 上啟用卡池 { $banner }，直到 { $until }。
operator-cli-dead-op-discarded = 已捨棄玩家 { $uid } 的死信操作 { $seq }。
operator-cli-maintenance-scheduled = 已為區域 { $region } 排定維護，從 { $begin } 到 { $end }。
operator-cli-maintenance-scheduled-own = 已為管理伺服器所在區域排定維護，從 { $begin } 到 { $end }。
operator-cli-maintenance-cleared = 已清除區域 { $region } 的維護。
operator-cli-maintenance-cleared-own = 已清除管理伺服器所在區域的維護。
operator-cli-imported = 已匯入玩家 { $uid }，資料版本 { $version }。
operator-cli-exported = 已匯出玩家 { $uid }（資料版本 { $version }，共 { $blocks } 個資料區塊）到 { $file }。
operator-cli-permissions-unchanged = 沒有帳號擁有該權限集，因此沒有任何變更。
operator-cli-permissions-replaced = 已取代 { $accounts } 個帳號的權限集。
operator-cli-account = { $id }  { $username }  [{ $permissions }]  停權至 { $banned-until }  刪除於 { $deleted-at }
operator-cli-standing = { $uid }  停權至 { $banned-until }  刪除於 { $deleted-at }  清除於 { $purge-after } 之後
operator-cli-presence = { $uid }  { $state ->
        [online] 線上
        [saving] 儲存中
        [offline] 離線
       *[logging-in] 登入中
    }  game { $game }  gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  負載 { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  種類 { $kind }  擱置於 { $parked-at }  { $reason }
operator-cli-dead-ops-none = 沒有符合的死信操作。
operator-cli-dead-ops-more = 可能還有更多死信操作。如需下一頁，請使用相同的全域選項執行 { $command }。
operator-cli-dead-op-queued = 玩家 { $uid } 的死信操作 { $seq } 已作為變更 { $change } 排入佇列。
operator-cli-dead-op-requeued = 已將玩家 { $uid } 的死信操作 { $seq } 作為變更 { $change } 重新排入佇列。
operator-cli-audit-none = 沒有符合的稽核紀錄。
operator-cli-audit-typed = 輸入：{ $line }
operator-cli-audit-ran = 執行：{ $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  沒有外掛
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] 已停用
        [faulted] 故障
       *[running] 執行中
    }  故障次數 { $faults }  sha256 { $sha256 }  權限 [{ $grants }]
operator-cli-plugin-sandbox = 檔案系統 [{ $filesystem }]  網路 [{ $network }]  環境變數 [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id }：已啟用 { $plugin }。
operator-cli-plugin-disabled = { $kind } { $id }：已停用 { $plugin }。
operator-cli-plugin-reloaded = { $kind } { $id }：已重新載入 { $plugin }。
operator-cli-plugin-failed = { $kind } { $id }：{ $plugin } 失敗：{ $error }
operator-cli-plugin-nowhere = 區域內沒有伺服器執行外掛 { $plugin }。
operator-cli-plugin-sent = 已將訊息傳送到 { $servers ->
       *[other] { $servers } 台伺服器
    }。

## Shell

operator-cli-editor-failed = 行編輯器未能啟動：{ $error }。
operator-cli-line-unread = 無法讀取一行：{ $error }。
operator-cli-target = 指令指向 @{ $uid }。
operator-cli-target-none = 指令未指向任何已記住的玩家。輸入 target <uid> 記住一個。
operator-cli-target-set = 指令現在指向 @{ $uid }。
operator-cli-target-cleared = 指令不再指向已記住的玩家。
operator-cli-target-invalid = 應為 uid、@<uid> 或 off，但得到「{ $word }」。
operator-cli-wait-stopped = 已停止等待伺服器。它可能仍會執行這一行。
operator-cli-no-commands = 此權杖在此區域中不能執行任何指令。
operator-cli-aliases = 別名：{ $aliases }。

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

operator-plugin-enable = 啟用外掛 '{ $id }'（{ $name } { $version }）？[y/N]
operator-plugin-requires = 外掛 '{ $id }' 需要以下權限才能執行：
operator-plugin-grant-required = 全部授予？[y/N]
operator-plugin-grant-optional = 也授予選用權限 { $node }？[y/N]
operator-plugin-sandbox = 這裡不提供檔案系統、網路和環境變數（filesystem、network、env）存取；如需授予，請編輯 { $path } 中的 [plugins.{ $id }.sandbox]。
operator-plugin-declined = 外掛 '{ $id }' 維持關閉。下次啟動時會再次詢問。
operator-plugin-enabled = 已在 { $path } 中啟用外掛 '{ $id }'。
operator-plugin-write-failed = 無法寫入 { $path }：{ $error }。外掛 '{ $id }' 會執行到伺服器停止，下次啟動時會再次詢問。

## The `plugin` console command, on the plugins of this process.

operator-plugin-console-summary = 列出、啟用、停用或重新載入此程序的伺服器外掛。
operator-plugin-console-list-summary = 列出此程序的每個外掛及其狀態、故障次數和權限。
operator-plugin-console-enable-summary = 重新啟用此程序的外掛。
operator-plugin-console-disable-summary = 停用此程序的外掛，直到再次啟用或程序重新啟動。
operator-plugin-console-reload-summary = 重新讀取外掛資料夾並切換到新組建。
operator-plugin-console-entry = { $role }：{ $id } { $version }，{ $state }，故障 { $faults } 次，權限：{ $grants }
operator-plugin-console-running = 執行中
operator-plugin-console-off = 已停用
operator-plugin-console-faulted = 因故障停止
operator-plugin-console-no-grants = 無
operator-plugin-console-none = 此程序未載入任何外掛。
operator-plugin-console-enabled = 已在 { $role } 上啟用外掛 '{ $id }'。
operator-plugin-console-disabled = 已在 { $role } 上停用外掛 '{ $id }'。
operator-plugin-console-reloaded = 已在 { $role } 上重新載入外掛 '{ $id }'。
operator-plugin-console-failed = { $role } 上的外掛 '{ $id }' 未能重新載入：{ $error }
operator-plugin-console-not-loaded = 外掛 '{ $id }' 未在此程序中載入。請將其連同權限加入 [plugins] enabled 並重新啟動；在終端機中啟動的伺服器會詢問是否啟用它。
operator-plugin-console-not-running = 此程序中沒有執行外掛 '{ $id }'。
operator-plugin-console-usage = 用法：plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
