### Machine draft. Review it in Crowdin before trusting it.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Token bị thiếu hoặc không hợp lệ. Gửi một trong các token trong [[admin.tokens]] làm bearer token.
admin-server-bad-operator-token = Token người vận hành không phải là id tài khoản và token đăng nhập. Hãy chạy lại open-shen-cli login.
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
admin-server-plugin-message-size = Tin nhắn plugin chứa tối đa { $channel } byte kênh và { $payload } byte nội dung. Hãy gửi tin ngắn hơn.
