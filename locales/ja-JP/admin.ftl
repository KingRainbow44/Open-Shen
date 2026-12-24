### Machine draft. Review it in Crowdin before trusting it.
### Most variables here arrive as text already written out, uids and counts too.
### Only the ones a message here already selects on (such as $avatars) can pick a plural.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = このゲームには { $command } というコマンドはありません。
admin-out-of-bounds = { $what }は { $min } から { $max } の範囲にしてください。
admin-bound-count = 数
admin-bound-ahead = 前方の距離
admin-bound-level = レベル
admin-unknown-prop = { $prop } というプレイヤープロパティはありません。
admin-wrong-server = この操作はゲームサーバーでは実行されません。
admin-spawn-failed = { $count } 回中 { $nth } 回目のスポーンに失敗したため、何も残していません：{ $error }。
admin-spawn-unknown-kind = スポーンの種類 { $kind } は不明です

admin-gave = プレイヤー { $uid } にアイテム { $item } を { $count } 個付与しました。
admin-gave-capped = プレイヤー { $uid } にアイテム { $item } を { $count } 個付与しました。上限により、さらに { $cut } 個は付与されていません。
admin-teleport-unreachable-home = シーン { $scene } はプレイヤー { $owner } の塵歌壺の中にあり、テレポートでは到達できません。
admin-teleport-unreachable-world = シーン { $scene } はプレイヤー { $owner } のワールドの中にあり、テレポートでは到達できません。
admin-teleport-guest-scene = プレイヤー { $uid } はプレイヤー { $owner } のワールドのゲストのため、テレポートで移動できるのはシーン { $scene } の中だけです。
admin-teleported-born = プレイヤー { $uid } をシーン { $scene } の出現地点にテレポートしました。
admin-teleported = プレイヤー { $uid } をシーン { $scene } の ({ $x }, { $y }, { $z }) にテレポートしました。
admin-teleport-target-away = プレイヤー { $target } はオフラインか別のゲームサーバーにいるため、プレイヤー { $uid } をそこへテレポートできません。
admin-teleport-target-loading = プレイヤー { $target } はまだシーンを読み込み中のため、プレイヤー { $uid } をそこへテレポートできません。少し待ってから再試行してください。
admin-teleport-target-no-spot = サーバーがプレイヤー { $target } の位置を読み取れないため、プレイヤー { $uid } をそこへテレポートできません。
admin-spawned-monster = 魔物 { $id } を { $count } 体スポーンしました。
admin-spawned-gadget = ギミック { $id } を { $count } 個スポーンしました。
admin-prop-set = プレイヤー { $uid } の { $prop } を { $value } に設定しました。
admin-godmode-on = プレイヤー { $uid } のキャラクターはダメージを受けなくなりました。
admin-godmode-off = プレイヤー { $uid } のキャラクターは再びダメージを受けるようになりました。
admin-healed = キャラクター { $avatars } 人を回復しました。
admin-heal-revive-failed = 戦闘不能のキャラクターを復活できなかったため、回復は途中で止まりました。詳細はサーバーログを確認してください。
admin-map-unlocked = ポイント { $points } 件、エリア { $areas } 件、マップエリア { $map-areas } 件を開放しました。
admin-map-bad-category = マップのカテゴリーは all、waypoints、statues、domains、world のいずれかにしてください。
admin-product-bad-kind = 商品の種類は mcoin、card、battle-pass のいずれかにしてください。
admin-product-battle-pass = プレイヤー { $uid } に有料紀行を付与しました。
admin-product-mcoin = プレイヤー { $uid } に創世結晶商品 { $product } を付与しました。
admin-product-card = プレイヤー { $uid } に空月の祝福商品 { $product } を付与しました。
admin-product-no-shop = このゲームはショップなしでビルドされているため、商品を付与しません。
admin-world-failed = ワールドでコマンドが失敗しました
admin-quest-report-stopped = 任務レポートは応答する前に停止しました

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = ID が { $quest } の任務はありません。
admin-quest-unknown-main = ID が { $main } のメイン任務はありません。
admin-quest-blocked = メイン任務 { $main } はこのサーバーでは開始できません（{ $reasons }）。それでも受注するには force を付けてください。
admin-quest-exists = 任務 { $quest } はすでに任務一覧にあります。
admin-quest-not-live = 任務 { $quest } は進行中ではないため、完了できません。
admin-quest-main-never-started = メイン任務 { $main } は一度も開始されていません。
admin-quest-main-ended = メイン任務 { $main } は終了しています。
admin-quest-conds-not-met = 任務 { $quest } の受注条件を満たしていません。
admin-quest-start-rolled-back = 任務 { $quest } は開始時にロールバックされました。シーンに入る際に再試行されます。
admin-quest-single-mode = 任務 { $quest } はマルチプレイ外でのみ進行できます。マルチプレイを抜けてから再試行してください。
admin-quest-main-done = メイン任務 { $main } はすでに完了しており、繰り返しません。
admin-quest-coop-point = 任務 { $quest } は現在のマルチプレイポイントの下にありません。
admin-quest-not-rewind = 任務 { $quest } は巻き戻しステップではありません。
admin-quest-no-content = 任務 { $quest } に内容 { $index } はありません。そのリストには { $len } 件あります。
admin-quest-settled = 任務 { $quest } は開始時に自動的に { $state } になりました。
admin-quest-block-no-steps = ステップがありません
admin-quest-block-no-accept-data = ステップ { $quest } に受注データがありません
admin-quest-block-no-finish-data = ステップ { $quest } に完了データがありません
admin-quest-block-no-exhibition-data = 展示 { $id } にデータがありません
admin-quest-block-unknown-type = このサーバーは { $name } を読み取れません
admin-quest-block-unsupported = このサーバーは { $handler } を実行しません
admin-quest-block-needs-plugin = { $handler } には { $plugin } プラグインが必要です
admin-quest-block-holds-player = ステップ { $quest } に受注データがなく、それより前のステップがロックしたものは解除されません
admin-quest-accepted = 任務 { $quest } を受注しました。
admin-quest-rewind-no-row = 任務 { $quest } は受注データ行のない巻き戻しステップのため、再ログインかロールバックで消えます。
admin-quest-rewind-conds-fail = 任務 { $quest } は受注条件を満たさない巻き戻しステップのため、再ログインかロールバックで消えます。
admin-quest-finished = 任務 { $quest } を完了しました。
admin-quest-not-running-fail = 任務 { $quest } は進行中ではないため、失敗にできません。
admin-quest-failed = 任務 { $quest } を失敗にしました。
admin-quest-main-cleared = メイン任務 { $main } をクリアしました。
admin-quest-main-finished = メイン任務 { $main } を完了しました。
admin-quest-main-already-finished = メイン任務 { $main } はすでに完了しています。
admin-quest-main-not-finished = ステップが受注または完了を拒否したため、メイン任務 { $main } は完了しませんでした。
admin-quest-main-ended-rollback = メイン任務 { $main } は終了しているため、再開できるのは quest clear だけです。
admin-quest-main-rolled-back = メイン任務 { $main } をロールバックしました。
admin-quest-main-rolled-back-dropped = メイン任務 { $main } をロールバックしましたが、再び受注されたステップがなかったため破棄しました。
admin-quest-bad-action = 任務の操作は accept、finish、fail、clear、finish-parent、rollback、var、global、state、content のいずれかにしてください。
admin-quest-bad-state = 任務の状態は unstarted、running、finished、failed のいずれかにしてください。
admin-quest-not-running-state = 任務 { $quest } は進行中ではないため、{ $state } に設定できません。
admin-quest-state-set = 任務 { $quest } を { $state } に設定しました。
admin-quest-bad-list = 内容リストは finish または fail にしてください。
admin-quest-negative-progress = 進捗は 0 以上にしてください。{ $value } は使えません。
admin-quest-not-running-progress = 任務 { $quest } は進行中ではないため、進捗を設定できません。
admin-quest-no-list-content = 任務 { $quest } に { $list } 内容 { $index } はありません。{ $list } リストには { $len } 件あります。
admin-quest-content-set = 任務 { $quest } の { $list } 内容 { $index } を { $progress } に設定しました。
admin-quest-no-var = メイン任務 { $main } に任務変数 { $index } はありません。
admin-quest-var-set = メイン任務 { $main } の任務変数 { $index } を { $value } に設定しました。
admin-quest-unknown-global = ID が { $key } の任務グローバル変数はありません。
admin-quest-global-set = 任務グローバル変数 { $key } を { $value } に設定しました。
