### Machine draft. Review it in Crowdin before trusting it.

## Built-in commands

commands-help-summary = Liệt kê các lệnh bạn được phép chạy, hoặc mô tả một lệnh.
commands-target-summary = Ghi nhớ một mục tiêu cho các lệnh tiếp theo, hoặc quên nó đi.

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest } hoặc { $last }
commands-list-and = { $rest } và { $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {", "}
commands-did-you-mean = Có phải ý bạn là { $names }?
commands-type-help = Gõ help để liệt kê các lệnh.
commands-usage = Cách dùng:
commands-expected-parameter = một tham số có tên
commands-and-more = { $shown }, và { $more } mục khác
commands-none = không có
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = Phần còn lại của phản hồi này đã bị cắt sau { $messages } tin nhắn.

## Parse errors

commands-error-unclosed-quote = Dấu ngoặc kép bắt đầu ở đây không bao giờ được đóng.
commands-error-unknown-command = Không có lệnh nào tên "{ $name }".
commands-error-expected = Cần { $expected }, nhưng nhận được "{ $got }".
commands-error-expected-at-end = Cần { $expected } ở cuối dòng.
commands-error-missing-target = Lệnh này cần một mục tiêu. Gõ @s, một uid hoặc một biệt danh, hoặc ghi nhớ một mục tiêu bằng target.
commands-error-not-a-number = Cần một số nguyên cho { $name }, nhưng nhận được "{ $got }".
commands-error-not-a-float = Cần một số cho { $name }, nhưng nhận được "{ $got }".
commands-error-not-a-duration = Cần một khoảng thời gian cho { $name }, ví dụ { $examples }, nhưng nhận được "{ $got }".
commands-error-duration-too-long = "{ $got }" dài hơn mức cho phép { $max } giây.
commands-error-out-of-range = { $name } phải từ { $min } đến { $max }, nhưng nhận được { $got }.
commands-error-unknown-choice = "{ $got }" không phải là { $name } hợp lệ.
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = "{ $got }" không phải là id { $noun } hợp lệ.
commands-error-no-such-id = Không có { $noun } nào có id { $id }.
commands-error-no-such-name = Không có { $noun } nào tên "{ $name }".
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = "{ $name }" khớp với { $count } { $things }: { $candidates }. Hãy gõ id.
commands-error-bad-selector = "{ $got }" không phải là mục tiêu. Gõ @s, @a, @w, @<uid>, một uid hoặc một biệt danh.
commands-error-self-needs-player = Chỉ người chơi mới có thể nhắm @s. Hãy gõ uid hoặc biệt danh.
commands-error-unknown-uid = Không có người chơi đã biết nào có uid { $uid }. Viết @{ $uid } để vẫn nhắm đến họ.
commands-error-ambiguous-target = "{ $word }" vừa được đọc là mục tiêu, vừa là <{ $argument }> cho mục tiêu đã ghi nhớ. Hãy viết mục tiêu dạng @<uid> hoặc @s.
commands-error-target-past-unknown = Máy chủ này không đọc được <{ $name }>, nên không tìm được mục tiêu trong dòng này. Hãy chỉ định mục tiêu bằng target, hoặc mục tiêu của yêu cầu, và bỏ nó khỏi dòng.
commands-error-player-past-unknown = "{ $word }" đứng sau <{ $name }>, thứ máy chủ này không đọc được, nên không thể là mục tiêu. Hãy đặt nó trong ngoặc kép nếu không phải người chơi, hoặc bỏ nó đi và chỉ định mục tiêu bằng target hoặc mục tiêu của yêu cầu.
commands-error-bad-uid = "{ $got }" không phải là uid hợp lệ.
commands-error-no-such-player = Không có người chơi trực tuyến nào tên "{ $name }".
commands-error-ambiguous-player = "{ $name }" khớp với { $count } người chơi trực tuyến: { $uids }. Hãy gõ uid.
commands-error-not-a-coordinate = Cần một tọa độ cho { $axis }, ví dụ 120, ~ hoặc ~-5, nhưng nhận được "{ $got }".
commands-error-short-position = Một vị trí là một người chơi hoặc ba tọa độ x y z, nhưng nhận được { $got } tọa độ.
commands-error-many-as-position = "{ $got }" chỉ nhiều hơn một người chơi, còn vị trí chỉ một người. Hãy gõ @<uid> hoặc biệt danh.
commands-error-scene-after-player = Cảnh chỉ có thể đứng sau ba tọa độ x y z, nên "{ $got }" không thể đứng sau người chơi.
commands-error-too-long = { $name } dài { $chars } ký tự, vượt giới hạn { $max }.
commands-error-too-few = { $name } cần ít nhất { $min } giá trị, nhưng nhận được { $got }.
commands-error-incomplete = Lệnh chưa đầy đủ.
commands-error-unexpected = Lệnh kết thúc trước "{ $got }".
commands-error-unknown-parameter = Không có tham số nào tên "{ $got }". Lệnh này nhận { $params }.
commands-error-parameter-shaped = "{ $got }" được đọc như một tham số có tên. Để dùng nó làm <{ $name }>, hãy đặt trong ngoặc kép.
commands-error-not-one-word = Không thể đọc { $name } từ một từ duy nhất.
commands-error-repeated-parameter = Tham số { $name } được đưa hai lần, là "{ $first }" và "{ $second }".
commands-error-no-such-page = Không có trang { $page }. Gõ help { $pages } để xem trang cuối.

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = Vị trí có ~ tính từ vị trí của bạn, mà console, CLI và API quản trị không có vị trí. Hãy gõ vị trí dạng X Y Z.
commands-unresolved-unread = Không đọc được vị trí của bạn cho ~. Hãy gõ vị trí dạng X Y Z.
commands-unresolved-other-scene = Vị trí có ~ được đọc trong cảnh { $current } của bạn, nên không thể chỉ cảnh { $scene }. Hãy bỏ cảnh đi, hoặc gõ vị trí dạng X Y Z.
commands-unresolved-too-far = Tọa độ có ~ vượt quá giá trị lớn nhất mà một tọa độ có thể chứa.
commands-unresolved-other-world = Người chơi { $uid } không ở trong thế giới của bạn, nên ~ không thể đặt họ. Dùng tp @{ $uid } @s để đưa họ đến chỗ bạn.
commands-unresolved-offline = Người chơi { $uid } đang ngoại tuyến. Lệnh này cần người chơi trực tuyến.

## A command reading an argument its own tree never gave it

commands-argument-missing = Lệnh đã đọc đối số { $name }, thứ nó chưa từng nhận được.
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = Lệnh đã đọc đối số { $name } dưới dạng { $wanted }, nhưng nó không phải vậy.
commands-argument-as-int = một số nguyên
commands-argument-as-u32 = một số nguyên từ 0
commands-argument-as-float = một số
commands-argument-as-id = một id
commands-argument-as-ids = một danh sách id
commands-argument-as-text = văn bản
commands-argument-as-words = một danh sách từ
commands-argument-as-position = một vị trí
commands-argument-as-list = một danh sách

## Completion hints, shown after <name> in parentheses

commands-hint-range = { $min } đến { $max }
commands-hint-float = một số
commands-hint-duration-open = { $min } giây trở lên, ví dụ 90 hoặc 2h
commands-hint-duration = { $min } đến { $max } giây, ví dụ 90 hoặc 1m30s
commands-hint-lookup = tên hoặc id { $noun }
commands-hint-player = @s, @a, @w, một uid hoặc một biệt danh

## Help

commands-help-commands-page = Lệnh (trang { $page }/{ $pages })
commands-help-permissions-page = Quyền (trang { $page }/{ $pages })
commands-help-next-page = Gõ help { $next } để xem trang tiếp theo, hoặc help <command> để xem chi tiết.
commands-help-details = Gõ help <command> để xem chi tiết.
commands-help-aliases = Bí danh: { $aliases }.
commands-help-showing = Đang hiển thị { $shown } trên { $paths } đường dẫn.
commands-help-narrow = Gõ { $help } <subcommand> để thu hẹp danh sách.
commands-help-permission = Quyền: { $node }
commands-help-parameter = Tham số:
commands-help-targets-player = Nhắm đến một người chơi, trực tuyến hoặc ngoại tuyến.
commands-help-targets-online = Nhắm đến một người chơi đang trực tuyến.

## Running a line

commands-denied = Bạn không có quyền { $node } mà lệnh này cần.
commands-no-command = Không có lệnh nào tên { $name }.
commands-target-set = Các lệnh giờ nhắm đến { $player }.
commands-target-cleared = Các lệnh không còn nhắm đến người chơi được ghi nhớ.
commands-no-memory = Ở đây không có gì ghi nhớ mục tiêu. Hãy thêm @<uid> vào mỗi dòng.
commands-no-world = Người vận hành không có thế giới cho @w. Hãy ghi nhớ một người chơi bằng target, khi đó @w là thế giới của họ.
commands-no-world-typed = Người vận hành không có thế giới cho @w. Hãy thêm @<uid> vào dòng.
commands-self-needs-player = Chỉ người chơi mới có thể nhắm @s. Hãy thêm @<uid> vào dòng.
commands-needs-target = Lệnh này cần một mục tiêu. Hãy thêm @<uid> vào dòng.
commands-needs-target-remember = Lệnh này cần một mục tiêu. Hãy thêm @<uid> vào dòng, hoặc ghi nhớ một mục tiêu bằng target.
commands-nobody-online = Không có người chơi nào trực tuyến.
commands-ran = Lệnh đã chạy.
commands-failed = Lệnh thất bại.

## A line run for several players

commands-fan-ran-all = Lệnh đã chạy cho { $total } người chơi.
commands-fan-ran-some = Lệnh đã chạy cho { $ran } trên { $total } người chơi.
commands-fan-failed-all = Lệnh thất bại với cả { $total } người chơi.
commands-fan-none-in-time = Không có người chơi nào xác nhận lệnh kịp thời.
commands-fan-late = Người chơi { $uid } không trả lời kịp thời. Lệnh có thể vẫn hoàn tất ở đó; hãy kiểm tra trước khi chạy lại.
commands-fan-unsent = Lệnh hết thời gian trước khi đến được người chơi { $uid }. Hãy chạy lại cho người chơi đó.
commands-fan-player = Người chơi { $uid }:
commands-fan-more = ...và { $more } người khác.

## Permission changes

commands-account-set = Tài khoản { $id } giờ giữ { $set }.
commands-account-gap = Nút { $node } không cấp lệnh con nào của nó. Thêm { $grant } để chỉ cấp các lệnh con đó.
commands-account-replaced = Đã thay bộ quyền trên { $count } tài khoản.

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
   *[other] cấp chiến trường Vực Sâu
}
commands-noun-activity = { $count ->
   *[other] hoạt động
}
commands-noun-amusement-stage = { $count ->
   *[other] màn giải trí
}
commands-noun-avatar = { $count ->
   *[other] nhân vật
}
commands-noun-catchable-monster = { $count ->
   *[other] quái vật
}
commands-noun-chess-map = { $count ->
   *[other] bản đồ cờ
}
commands-noun-daily-task = { $count ->
   *[other] ủy thác hằng ngày
}
commands-noun-drop-tag = { $count ->
   *[other] nhãn rơi đồ
}
commands-noun-dungeon = { $count ->
   *[other] bí cảnh
}
commands-noun-effigy2-level = { $count ->
   *[other] cấp hình nộm
}
commands-noun-effigy-challenge = { $count ->
   *[other] thử thách hình nộm
}
commands-noun-expedition-path = { $count ->
   *[other] tuyến thám hiểm
}
commands-noun-explore-area = { $count ->
   *[other] khu vực thám hiểm
}
commands-noun-fish-bait = { $count ->
   *[other] mồi câu
}
commands-noun-fungus = { $count ->
   *[other] nấm linh
}
commands-noun-fungus-cultivate = { $count ->
   *[other] nuôi dưỡng nấm linh
}
commands-noun-fungus-plot-dungeon = { $count ->
   *[other] bí cảnh cốt truyện nấm linh
}
commands-noun-fungus-training-dungeon = { $count ->
   *[other] bí cảnh huấn luyện nấm linh
}
commands-noun-gadget = { $count ->
   *[other] vật thể
}
commands-noun-gallery = { $count ->
   *[other] phòng trưng bày
}
commands-noun-gcg-card = { $count ->
   *[other] lá bài
}
commands-noun-gcg-char = { $count ->
   *[other] bài nhân vật
}
commands-noun-gcg-guest = { $count ->
   *[other] khách mời đánh bài
}
commands-noun-gcg-level = { $count ->
   *[other] màn đánh bài
}
commands-noun-group = { $count ->
   *[other] nhóm
}
commands-noun-group-config = { $count ->
   *[other] cấu hình nhóm
}
commands-noun-group-link = { $count ->
   *[other] liên kết nhóm
}
commands-noun-group-var = { $count ->
   *[other] biến nhóm
}
commands-noun-hide-and-seek-map = { $count ->
   *[other] bản đồ trốn tìm
}
commands-noun-home-module = { $count ->
   *[other] mô-đun nhà
}
commands-noun-irodori-level = { $count ->
   *[other] màn Irodori
}
commands-noun-irodori-theme = { $count ->
   *[other] chủ đề Irodori
}
commands-noun-item = { $count ->
   *[other] vật phẩm
}
commands-noun-level-tag = { $count ->
   *[other] nhãn màn
}
commands-noun-main-quest = { $count ->
   *[other] nhiệm vụ chính
}
commands-noun-monster = { $count ->
   *[other] quái vật
}
commands-noun-monster-affix = { $count ->
   *[other] thuộc tính quái vật
}
commands-noun-mp-play = { $count ->
   *[other] lối chơi nhiều người
}
commands-noun-open-state = { $count ->
   *[other] trạng thái mở
}
commands-noun-point = { $count ->
   *[other] điểm
}
commands-noun-product-card = { $count ->
   *[other] gói thẻ
}
commands-noun-product-mcoin = { $count ->
   *[other] gói Đá Sáng Thế
}
commands-noun-quest = { $count ->
   *[other] nhiệm vụ
}
commands-noun-rand-task = { $count ->
   *[other] nhiệm vụ ngẫu nhiên
}
commands-noun-ranked-gallery = { $count ->
   *[other] phòng trưng bày đấu hạng
}
commands-noun-running-quest = { $count ->
   *[other] nhiệm vụ
}
commands-noun-scene = { $count ->
   *[other] cảnh
}
commands-noun-server-buff = { $count ->
   *[other] buff máy chủ
}
commands-noun-slab-dungeon = { $count ->
   *[other] bí cảnh phiến đá
}
commands-noun-spawnable-gadget = { $count ->
   *[other] vật thể
}
commands-noun-suite = { $count ->
   *[other] bộ
}
commands-noun-talk = { $count ->
   *[other] hội thoại
}
commands-noun-vintage-hunt = { $count ->
   *[other] săn đồ cổ
}
commands-noun-unknown = { $count ->
   *[other] giá trị
}
