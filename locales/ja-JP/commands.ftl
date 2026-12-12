### Machine draft. Review it in Crowdin before trusting it.

## Built-in commands

commands-help-summary = 実行できるコマンドを一覧表示するか、そのうちの一つを説明します。
commands-target-summary = 以降のコマンドのターゲットを記憶するか、記憶を消去します。

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest }または{ $last }
commands-list-and = { $rest }と{ $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {"、"}
commands-did-you-mean = { $names } のことですか？
commands-type-help = help と入力するとコマンドを一覧表示します。
commands-usage = 使い方：
commands-expected-parameter = 名前付きパラメーター
commands-and-more = { $shown }、ほか { $more } 件
commands-none = なし
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = この返信の残りは { $messages } 件目のメッセージで切り捨てられました。

## Parse errors

commands-error-unclosed-quote = ここから始まる引用符が閉じられていません。
commands-error-unknown-command = 「{ $name }」というコマンドはありません。
commands-error-expected = { $expected }が必要ですが、「{ $got }」が入力されました。
commands-error-expected-at-end = 行末に{ $expected }が必要です。
commands-error-missing-target = このコマンドにはターゲットが必要です。@s、uid、ニックネームを入力するか、target で記憶させてください。
commands-error-not-a-number = { $name } には整数が必要ですが、「{ $got }」が入力されました。
commands-error-not-a-float = { $name } には数値が必要ですが、「{ $got }」が入力されました。
commands-error-not-a-duration = { $name } には { $examples } のような時間が必要ですが、「{ $got }」が入力されました。
commands-error-duration-too-long = 「{ $got }」は上限の { $max } 秒を超えています。
commands-error-out-of-range = { $name } は { $min } から { $max } の範囲で指定してください。入力値は { $got } です。
commands-error-unknown-choice = 「{ $got }」は有効な{ $name }ではありません。
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = 「{ $got }」は有効な{ $noun } ID ではありません。
commands-error-no-such-id = ID が { $id } の{ $noun }はありません。
commands-error-no-such-name = 「{ $name }」という名前の{ $noun }はありません。
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = 「{ $name }」に該当する{ $things }が { $count } 件あります：{ $candidates }。ID を入力してください。
commands-error-bad-selector = 「{ $got }」はターゲットではありません。@s、@a、@w、@<uid>、uid、ニックネームのいずれかを入力してください。
commands-error-self-needs-player = @s をターゲットにできるのはプレイヤーだけです。代わりに uid かニックネームを入力してください。
commands-error-unknown-uid = uid が { $uid } の既知のプレイヤーはいません。それでもターゲットにするには @{ $uid } と書いてください。
commands-error-ambiguous-target = 「{ $word }」はターゲットとしても、記憶したターゲットの <{ $argument }> としても読めます。ターゲットは @<uid> または @s と書いてください。
commands-error-target-past-unknown = このサーバーは <{ $name }> を読み取れないため、この行からターゲットを見つけられません。target かリクエストのターゲットで指定し、この行からは外してください。
commands-error-player-past-unknown = 「{ $word }」はこのサーバーが読み取れない <{ $name }> の後にあるため、ターゲットにはなりません。プレイヤーでなければ引用符で囲み、そうでなければ外して target かリクエストのターゲットで指定してください。
commands-error-bad-uid = 「{ $got }」は有効な uid ではありません。
commands-error-no-such-player = 「{ $name }」という名前のオンラインプレイヤーはいません。
commands-error-ambiguous-player = 「{ $name }」に該当するオンラインプレイヤーが { $count } 人います：{ $uids }。代わりに uid を入力してください。
commands-error-not-a-coordinate = { $axis } には 120、~、~-5 のような座標が必要ですが、「{ $got }」が入力されました。
commands-error-short-position = 位置はプレイヤー 1 人か座標 3 つ（x y z）ですが、座標が { $got } つしかありません。
commands-error-many-as-position = 「{ $got }」は複数のプレイヤーを指しますが、位置が指せるのは 1 人だけです。@<uid> かニックネームを入力してください。
commands-error-scene-after-player = シーンは座標 3 つ（x y z）の後にしか置けないため、「{ $got }」をプレイヤーの後に置くことはできません。
commands-error-too-long = { $name } は { $chars } 文字あり、上限の { $max } を超えています。
commands-error-too-few = { $name } には少なくとも { $min } 個の値が必要ですが、{ $got } 個しかありません。
commands-error-incomplete = コマンドが不完全です。
commands-error-unexpected = コマンドは「{ $got }」の前で終わるはずです。
commands-error-unknown-parameter = 「{ $got }」というパラメーターはありません。このコマンドが受け付けるのは { $params } です。
commands-error-parameter-shaped = 「{ $got }」は名前付きパラメーターとして読まれます。<{ $name }> として使うには引用符で囲んでください。
commands-error-not-one-word = { $name } は 1 語からは読み取れません。
commands-error-repeated-parameter = パラメーター { $name } が「{ $first }」と「{ $second }」の 2 回指定されています。
commands-error-no-such-page = { $page } ページはありません。最後のページは help { $pages } と入力してください。

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = ~ を使う位置は自分の位置が起点ですが、コンソール、CLI、管理 API には位置がありません。位置を X Y Z で入力してください。
commands-unresolved-unread = ~ のためにあなたの位置を読み取れませんでした。位置を X Y Z で入力してください。
commands-unresolved-other-scene = ~ を使う位置は現在のシーン { $current } で読み取られるため、シーン { $scene } は指定できません。シーンを外すか、位置を X Y Z で入力してください。
commands-unresolved-too-far = ~ を使う座標が、座標の最大値を超えています。
commands-unresolved-other-world = プレイヤー { $uid } はあなたのワールドにいないため、~ では配置できません。tp @{ $uid } @s で呼び寄せてください。
commands-unresolved-offline = プレイヤー { $uid } はオフラインです。このコマンドにはオンラインのプレイヤーが必要です。

## A command reading an argument its own tree never gave it

commands-argument-missing = コマンドが引数 { $name } を読み取ろうとしましたが、その引数は渡されていません。
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = コマンドが引数 { $name } を{ $wanted }として読み取ろうとしましたが、そうではありません。
commands-argument-as-int = 整数
commands-argument-as-u32 = 0 以上の整数
commands-argument-as-float = 数値
commands-argument-as-id = ID
commands-argument-as-ids = ID のリスト
commands-argument-as-text = テキスト
commands-argument-as-words = 単語のリスト
commands-argument-as-position = 位置
commands-argument-as-list = リスト

## Completion hints, shown after <name> in parentheses

commands-hint-range = { $min }～{ $max }
commands-hint-float = 数値
commands-hint-duration-open = { $min } 秒以上（例：90、2h）
commands-hint-duration = { $min }～{ $max } 秒（例：90、1m30s）
commands-hint-lookup = { $noun }の名前または ID
commands-hint-player = @s、@a、@w、uid、ニックネーム

## Help

commands-help-commands-page = コマンド（{ $page }/{ $pages } ページ）
commands-help-permissions-page = 権限（{ $page }/{ $pages } ページ）
commands-help-next-page = 次のページは help { $next }、詳細は help <command> と入力してください。
commands-help-details = 詳細は help <command> と入力してください。
commands-help-aliases = エイリアス：{ $aliases }。
commands-help-showing = { $paths } 件のパスのうち { $shown } 件を表示しています。
commands-help-narrow = 絞り込むには { $help } <subcommand> と入力してください。
commands-help-permission = 権限：{ $node }
commands-help-parameter = パラメーター：
commands-help-targets-player = オンラインまたはオフラインのプレイヤーをターゲットにします。
commands-help-targets-online = オンラインのプレイヤーをターゲットにします。

## Running a line

commands-denied = このコマンドに必要な権限 { $node } がありません。
commands-no-command = { $name } というコマンドはありません。
commands-target-set = コマンドのターゲットを { $player } にしました。
commands-target-cleared = コマンドは記憶したプレイヤーをターゲットにしなくなりました。
commands-no-memory = ここではターゲットを記憶できません。代わりに各行に @<uid> を付けてください。
commands-no-world = オペレーターには @w が指すワールドがありません。target でプレイヤーを記憶すると、@w はそのプレイヤーのワールドを指します。
commands-no-world-typed = オペレーターには @w が指すワールドがありません。代わりにこの行に @<uid> を付けてください。
commands-self-needs-player = @s をターゲットにできるのはプレイヤーだけです。代わりにこの行に @<uid> を付けてください。
commands-needs-target = このコマンドにはターゲットが必要です。この行に @<uid> を付けてください。
commands-needs-target-remember = このコマンドにはターゲットが必要です。この行に @<uid> を付けるか、target で記憶させてください。
commands-nobody-online = オンラインのプレイヤーはいません。
commands-ran = コマンドを実行しました。
commands-failed = コマンドが失敗しました。

## A line run for several players

commands-fan-ran-all = { $total } 人のプレイヤーに対してコマンドを実行しました。
commands-fan-ran-some = { $total } 人中 { $ran } 人のプレイヤーに対してコマンドを実行しました。
commands-fan-failed-all = { $total } 人全員に対してコマンドが失敗しました。
commands-fan-none-in-time = 時間内にコマンドを確認したプレイヤーはいません。
commands-fan-late = プレイヤー { $uid } が時間内に応答しませんでした。コマンドはそちらでまだ完了する可能性があります。再実行する前に確認してください。
commands-fan-unsent = プレイヤー { $uid } に届く前にコマンドがタイムアウトしました。そのプレイヤーに対してもう一度実行してください。
commands-fan-player = プレイヤー { $uid }：
commands-fan-more = …ほか { $more } 人。

## Permission changes

commands-account-set = アカウント { $id } は { $set } を持つようになりました。
commands-account-gap = ノード { $node } はどのサブコマンドも許可しません。それらだけを許可するには { $grant } を追加してください。
commands-account-replaced = { $count } 件のアカウントの権限セットを置き換えました。

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
   *[other] アビス戦役ステージ
}
commands-noun-activity = { $count ->
   *[other] イベント
}
commands-noun-amusement-stage = { $count ->
   *[other] アミューズメントステージ
}
commands-noun-avatar = { $count ->
   *[other] キャラクター
}
commands-noun-catchable-monster = { $count ->
   *[other] 魔物
}
commands-noun-chess-map = { $count ->
   *[other] 機関棋譚マップ
}
commands-noun-daily-task = { $count ->
   *[other] デイリー依頼
}
commands-noun-drop-tag = { $count ->
   *[other] ドロップタグ
}
commands-noun-dungeon = { $count ->
   *[other] 秘境
}
commands-noun-effigy2-level = { $count ->
   *[other] 幻影ステージ
}
commands-noun-effigy-challenge = { $count ->
   *[other] 幻影チャレンジ
}
commands-noun-expedition-path = { $count ->
   *[other] 探索派遣ルート
}
commands-noun-explore-area = { $count ->
   *[other] 探索エリア
}
commands-noun-fish-bait = { $count ->
   *[other] 釣り餌
}
commands-noun-fungus = { $count ->
   *[other] キノコン
}
commands-noun-fungus-cultivate = { $count ->
   *[other] キノコン育成
}
commands-noun-fungus-plot-dungeon = { $count ->
   *[other] キノコンストーリー秘境
}
commands-noun-fungus-training-dungeon = { $count ->
   *[other] キノコン訓練秘境
}
commands-noun-gadget = { $count ->
   *[other] ギミック
}
commands-noun-gallery = { $count ->
   *[other] ギャラリー
}
commands-noun-gcg-card = { $count ->
   *[other] カード
}
commands-noun-gcg-char = { $count ->
   *[other] キャラカード
}
commands-noun-gcg-guest = { $count ->
   *[other] 七聖召喚のゲスト
}
commands-noun-gcg-level = { $count ->
   *[other] 七聖召喚ステージ
}
commands-noun-group = { $count ->
   *[other] グループ
}
commands-noun-group-config = { $count ->
   *[other] グループ設定
}
commands-noun-group-link = { $count ->
   *[other] グループリンク
}
commands-noun-group-var = { $count ->
   *[other] グループ変数
}
commands-noun-hide-and-seek-map = { $count ->
   *[other] 風の行方マップ
}
commands-noun-home-module = { $count ->
   *[other] 塵歌壺モジュール
}
commands-noun-irodori-level = { $count ->
   *[other] 容彩祭ステージ
}
commands-noun-irodori-theme = { $count ->
   *[other] 容彩祭テーマ
}
commands-noun-item = { $count ->
   *[other] アイテム
}
commands-noun-level-tag = { $count ->
   *[other] ステージタグ
}
commands-noun-main-quest = { $count ->
   *[other] メイン任務
}
commands-noun-monster = { $count ->
   *[other] 魔物
}
commands-noun-monster-affix = { $count ->
   *[other] 魔物の詞条
}
commands-noun-mp-play = { $count ->
   *[other] マルチプレイ
}
commands-noun-open-state = { $count ->
   *[other] 開放状態
}
commands-noun-point = { $count ->
   *[other] ポイント
}
commands-noun-product-card = { $count ->
   *[other] 空月の祝福商品
}
commands-noun-product-mcoin = { $count ->
   *[other] 創世結晶商品
}
commands-noun-quest = { $count ->
   *[other] 任務
}
commands-noun-rand-task = { $count ->
   *[other] ランダム任務
}
commands-noun-ranked-gallery = { $count ->
   *[other] ランクマッチギャラリー
}
commands-noun-running-quest = { $count ->
   *[other] 任務
}
commands-noun-scene = { $count ->
   *[other] シーン
}
commands-noun-server-buff = { $count ->
   *[other] サーバーバフ
}
commands-noun-slab-dungeon = { $count ->
   *[other] 石板秘境
}
commands-noun-spawnable-gadget = { $count ->
   *[other] ギミック
}
commands-noun-suite = { $count ->
   *[other] スイート
}
commands-noun-talk = { $count ->
   *[other] 会話
}
commands-noun-vintage-hunt = { $count ->
   *[other] ヴィンテージハント
}
commands-noun-unknown = { $count ->
   *[other] 値
}
