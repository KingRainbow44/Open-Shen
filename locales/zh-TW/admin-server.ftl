### Machine draft. Review it in Crowdin before trusting it.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = 權杖遺失或無效。請將 [[admin.tokens]] 中的某個權杖作為 bearer 權杖傳送。
admin-server-bad-operator-token = 操作員權杖不是帳號 ID 加登入權杖的格式。請重新執行 open-shen-cli login。
admin-server-permission-denied = 你沒有此請求所需的權限 { $node }。
admin-server-region-needed = 此請求需要一個區域。請指定一個。
admin-server-bad-region = { $region } 不是區域名稱。區域名稱最多 { $max } 個小寫字母、數字和底線，以字母開頭，且不能是「global」。
admin-server-no-op = 請求沒有指定任何操作。
admin-server-spawn-kind = 生成需要指定魔物或物件種類。
admin-server-product-kind = 商品種類必須是 MCOIN、CARD 或 BATTLE_PASS。
admin-server-map-category = 地圖類別必須是 CATEGORY_ALL、WAYPOINTS、STATUES、DOMAINS 或 WORLD。
admin-server-force-finish = 強制只適用於接取任務。請從請求中移除 force。
admin-server-quest-action = 任務請求需要 accept 或 finish 操作。
admin-server-audit-kind = 審核結果需要暱稱或簽名種類。
admin-server-rename-reason = 改名重設需要 IP 黑名單、任務審核或主動原因。
admin-server-bad-server-kind = 沒有名為 { $kind } 的伺服器種類。可用種類為 { $kinds }。
admin-server-export-format = 匯出檔的格式為 { $format }，但此伺服器讀取的格式為 { $wanted }。請從寫入格式 { $wanted } 的伺服器重新匯出該玩家。
admin-server-bad-ip = { $ip } 不是 IP 位址。請寫 IPv4 或 IPv6 位址，例如 203.0.113.7。
admin-server-plugin-message-size = 外掛訊息的頻道最多 { $channel } 位元組，內容最多 { $payload } 位元組。請傳送更短的訊息。
