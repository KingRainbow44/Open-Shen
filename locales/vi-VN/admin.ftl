### Machine draft translated from en-US; review it in Crowdin.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = Máy chủ game này không có lệnh nào tên { $command }.
admin-out-of-bounds = { $what } phải từ { $min } đến { $max }.
admin-bound-count = Số lượng
admin-bound-ahead = Khoảng cách phía trước
admin-bound-level = Cấp
admin-unknown-prop = Không có thuộc tính người chơi nào tên { $prop }.
admin-wrong-server = Thao tác này không chạy trên máy chủ game.
admin-spawn-failed = Lần tạo thứ { $nth } trên { $count } thất bại, nên không giữ lại cái nào: { $error }.
admin-spawn-unknown-kind = loại tạo { $kind } không xác định

admin-gave = Đã trao { $count } vật phẩm { $item } cho người chơi { $uid }.
admin-gave-capped = Đã trao { $count } vật phẩm { $item } cho người chơi { $uid }. Giới hạn đã giữ lại thêm { $cut }.
admin-teleport-unreachable-home = Cảnh { $scene } nằm trong nhà của người chơi { $owner }, nơi dịch chuyển không tới được.
admin-teleport-unreachable-world = Cảnh { $scene } nằm trong thế giới của người chơi { $owner }, nơi dịch chuyển không tới được.
admin-teleported-born = Đã dịch chuyển người chơi { $uid } đến điểm xuất hiện của cảnh { $scene }.
admin-teleported = Đã dịch chuyển người chơi { $uid } đến ({ $x }, { $y }, { $z }) trong cảnh { $scene }.
admin-teleport-target-away = Người chơi { $target } đang ngoại tuyến hoặc ở máy chủ game khác, nên không thể dịch chuyển người chơi { $uid } đến chỗ họ.
admin-teleport-target-loading = Người chơi { $target } vẫn đang tải vào cảnh, nên chưa thể dịch chuyển người chơi { $uid } đến chỗ họ. Hãy thử lại sau giây lát.
admin-teleport-target-no-spot = Người chơi { $target } không có vị trí mà máy chủ đọc được, nên không thể dịch chuyển người chơi { $uid } đến chỗ họ.
admin-spawned-monster = Đã tạo { $count } quái vật { $id }.
admin-spawned-gadget = Đã tạo { $count } vật thể { $id }.
admin-prop-set = Đã đặt { $prop } của người chơi { $uid } thành { $value }.
admin-godmode-on = Nhân vật của người chơi { $uid } giờ không nhận sát thương.
admin-godmode-off = Nhân vật của người chơi { $uid } nhận sát thương trở lại.
admin-healed = Đã hồi phục { $avatars } nhân vật.
admin-map-unlocked = Đã mở khóa { $points } điểm, { $areas } khu vực và { $map-areas } khu vực bản đồ.
admin-map-bad-category = Danh mục bản đồ phải là all, waypoints, statues, domains hoặc world.
admin-product-bad-kind = Loại sản phẩm phải là mcoin, card hoặc battle-pass.
admin-product-battle-pass = Đã trao Nhật Ký Hành Trình trả phí cho người chơi { $uid }.
admin-product-mcoin = Đã trao gói Đá Sáng Thế { $product } cho người chơi { $uid }.
admin-product-card = Đã trao gói thẻ { $product } cho người chơi { $uid }.
admin-product-no-shop = Máy chủ game này được build không có cửa hàng, nên không trao sản phẩm nào.
admin-world-failed = lệnh thất bại trong thế giới
admin-quest-report-stopped = báo cáo nhiệm vụ đã dừng trước khi trả lời

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = Không có nhiệm vụ nào có id { $quest }.
admin-quest-unknown-main = Không có nhiệm vụ chính nào có id { $main }.
admin-quest-blocked = Nhiệm vụ chính { $main } không thể bắt đầu trên máy chủ này ({ $reasons }). Thêm force để vẫn nhận nó.
admin-quest-exists = Nhiệm vụ { $quest } đã có trong nhật ký nhiệm vụ.
admin-quest-not-live = Nhiệm vụ { $quest } không đang chạy, nên không thể hoàn thành.
admin-quest-main-never-started = Nhiệm vụ chính { $main } chưa từng bắt đầu.
admin-quest-main-ended = Nhiệm vụ chính { $main } đã kết thúc.
admin-quest-conds-not-met = Điều kiện nhận của nhiệm vụ { $quest } không thỏa mãn.
admin-quest-start-rolled-back = Nhiệm vụ { $quest } bị hoàn tác khi bắt đầu; nó sẽ được thử lại khi vào cảnh.
admin-quest-single-mode = Nhiệm vụ { $quest } chỉ chạy ngoài chế độ nhiều người chơi. Hãy rời chế độ nhiều người chơi rồi thử lại.
admin-quest-main-done = Nhiệm vụ chính { $main } đã hoàn thành và không lặp lại.
admin-quest-coop-point = Nhiệm vụ { $quest } không thuộc điểm co-op hiện tại.
admin-quest-not-rewind = Nhiệm vụ { $quest } không phải là bước tua lại.
admin-quest-no-content = Nhiệm vụ { $quest } không có nội dung { $index }; danh sách đó có { $len }.
admin-quest-settled = Nhiệm vụ { $quest } tự chuyển sang { $state } khi bắt đầu.
admin-quest-block-no-steps = nó không có bước nào
admin-quest-block-no-accept-data = bước { $quest } không có dữ liệu nhận
admin-quest-block-no-finish-data = bước { $quest } không có dữ liệu hoàn thành
admin-quest-block-no-exhibition-data = mục trưng bày { $id } không có dữ liệu
admin-quest-block-unknown-type = máy chủ này không đọc được { $name }
admin-quest-block-unsupported = máy chủ này không chạy { $handler }
admin-quest-block-needs-plugin = { $handler } cần plugin { $plugin }
admin-quest-accepted = Đã nhận nhiệm vụ { $quest }.
admin-quest-rewind-no-row = Nhiệm vụ { $quest } là bước tua lại không có dòng nhận, nên đăng nhập lại hoặc hoàn tác sẽ bỏ nó.
admin-quest-rewind-conds-fail = Nhiệm vụ { $quest } là bước tua lại có điều kiện nhận không thỏa mãn, nên đăng nhập lại hoặc hoàn tác sẽ bỏ nó.
admin-quest-finished = Đã hoàn thành nhiệm vụ { $quest }.
admin-quest-not-running-fail = Nhiệm vụ { $quest } không đang chạy, nên không thể đánh thất bại.
admin-quest-failed = Đã đánh thất bại nhiệm vụ { $quest }.
admin-quest-main-cleared = Đã xóa nhiệm vụ chính { $main }.
admin-quest-main-finished = Đã hoàn thành nhiệm vụ chính { $main }.
admin-quest-main-already-finished = Nhiệm vụ chính { $main } đã hoàn thành từ trước.
admin-quest-main-not-finished = Nhiệm vụ chính { $main } chưa hoàn thành, vì một bước đã từ chối việc nhận hoặc hoàn thành.
admin-quest-main-ended-rollback = Nhiệm vụ chính { $main } đã kết thúc, nên chỉ quest clear mới khởi động lại được.
admin-quest-main-rolled-back = Đã hoàn tác nhiệm vụ chính { $main }.
admin-quest-main-rolled-back-dropped = Đã hoàn tác nhiệm vụ chính { $main }, rồi bỏ nó, vì không có bước nào được nhận lại.
admin-quest-bad-action = Hành động nhiệm vụ phải là accept, finish, fail, clear, finish-parent, rollback, var, global, state hoặc content.
admin-quest-bad-state = Trạng thái nhiệm vụ phải là unstarted, running, finished hoặc failed.
admin-quest-not-running-state = Nhiệm vụ { $quest } không đang chạy, nên không thể đặt thành { $state }.
admin-quest-state-set = Đã đặt nhiệm vụ { $quest } thành { $state }.
admin-quest-bad-list = Danh sách nội dung phải là finish hoặc fail.
admin-quest-negative-progress = Tiến độ phải từ 0 trở lên, không phải { $value }.
admin-quest-not-running-progress = Nhiệm vụ { $quest } không đang chạy, nên không thể đặt tiến độ.
admin-quest-no-list-content = Nhiệm vụ { $quest } không có nội dung { $list } { $index }; danh sách { $list } của nó có { $len }.
admin-quest-content-set = Đã đặt nội dung { $list } { $index } của nhiệm vụ { $quest } thành { $progress }.
admin-quest-no-var = Nhiệm vụ chính { $main } không có biến nhiệm vụ { $index }.
admin-quest-var-set = Đã đặt biến nhiệm vụ { $index } của nhiệm vụ chính { $main } thành { $value }.
admin-quest-unknown-global = Không có biến toàn cục nhiệm vụ nào có id { $key }.
admin-quest-global-set = Đã đặt biến toàn cục nhiệm vụ { $key } thành { $value }.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Token bị thiếu hoặc không hợp lệ. Gửi một trong các token trong [[admin.tokens]] làm bearer token.
admin-server-permission-denied = Bạn không có quyền { $node } mà yêu cầu này cần.
admin-server-region-needed = Yêu cầu này cần một khu vực máy chủ. Hãy chỉ định một khu vực.
admin-server-bad-region = { $region } không phải là tên khu vực. Tên khu vực có tối đa { $max } chữ thường, chữ số và dấu gạch dưới, bắt đầu bằng một chữ cái và không phải là "global".
admin-server-no-op = Yêu cầu không chỉ định thao tác nào.
admin-server-spawn-kind = Việc tạo cần loại quái vật hoặc vật thể.
admin-server-product-kind = Loại sản phẩm phải là MCOIN, CARD hoặc BATTLE_PASS.
admin-server-map-category = Danh mục bản đồ phải là CATEGORY_ALL, WAYPOINTS, STATUES, DOMAINS hoặc WORLD.
admin-server-force-finish = Force chỉ áp dụng cho việc nhận nhiệm vụ. Hãy bỏ force khỏi yêu cầu.
admin-server-quest-action = Yêu cầu nhiệm vụ cần hành động accept hoặc finish.
admin-server-audit-kind = Kết quả kiểm duyệt cần loại biệt danh hoặc chữ ký.
admin-server-rename-reason = Việc đặt lại tên cần lý do danh sách đen IP, kiểm duyệt nhiệm vụ hoặc lý do đang hoạt động.
admin-server-bad-server-kind = Không có loại máy chủ nào tên { $kind }. Các loại là { $kinds }.
admin-server-export-format = Bản xuất có định dạng { $format }, nhưng máy chủ này đọc định dạng { $wanted }. Hãy xuất lại người chơi từ máy chủ ghi định dạng { $wanted }.
admin-server-bad-ip = { $ip } không phải là địa chỉ IP. Hãy viết địa chỉ IPv4 hoặc IPv6, ví dụ 203.0.113.7.
