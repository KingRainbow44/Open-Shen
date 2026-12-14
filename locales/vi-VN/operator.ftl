### Machine draft. Review it in Crowdin before trusting it.

### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = Các lệnh vận hành đối với máy chủ quản trị của một khu vực.
operator-cli-param-endpoint = `https://` dùng TLS; `http://` thường chỉ tới được địa chỉ loopback.
operator-cli-param-token = Nên dùng biến môi trường: đối số sẽ hiện trong danh sách tiến trình.
operator-cli-param-ca = Chứng chỉ PEM được tin cậy ngoài các gốc của hệ thống, ví dụ `cert.pem` của máy chủ.
operator-cli-param-region = Một khu vực khác với khu vực của chính máy chủ quản trị.
operator-cli-param-language = Ngôn ngữ của trợ giúp và thông báo của công cụ này, một thẻ BCP 47 như `ja-JP`. Phản hồi đến bằng `[admin] language` của máy chủ quản trị.
operator-cli-account-create-summary = Mật khẩu được đọc thành một dòng từ stdin, không bao giờ là đối số.
operator-cli-account-permissions-replace-summary = Mọi tài khoản giữ đúng FROM sẽ nhận TO.
operator-cli-account-ban-summary = Vĩnh viễn nếu không có `--until`.
operator-cli-account-ban-param-reason = Client 7.2 chỉ hiển thị mã của riêng nó, ví dụ `FORBID_CHEATING_PLUGINS`.
operator-cli-player-tp-param-scene = 0: cảnh hiện tại.
operator-cli-player-quest-param-force = Nhận bất chấp kiểm tra điều kiện bắt đầu; bị từ chối khi hoàn thành.
operator-cli-player-mail-param-item-limit-type = Loại giới hạn vật phẩm mà lần nhận được tính vào; 0, không có, như thư muip chính thức.
operator-cli-player-audit-result-summary = Phán quyết kiểm duyệt đối với biệt danh hoặc chữ ký người chơi đã đặt.
operator-cli-player-rename-audit-result-summary = Phán quyết kiểm duyệt đối với việc đổi tên vật phẩm mà `rename_id` chỉ đến, đang chờ dưới dạng `name`.
operator-cli-player-rename-reset-summary = Xóa tên đã đặt của nhân vật; lý do quyết định thư được gửi.
operator-cli-player-charge-back-summary = `currency` là id vật phẩm của nó; số dư có thể xuống dưới không.
operator-cli-player-ban-summary = Vĩnh viễn nếu không có `--until`.
operator-cli-player-ban-param-reason = Client 7.2 chỉ hiển thị mã của riêng nó, ví dụ `FORBID_CHEATING_PLUGINS`.
operator-cli-player-export-summary = Bản lưu gần nhất; các thay đổi chưa lưu của người chơi đang trực tuyến không có trong đó.
operator-cli-player-import-summary = Thay toàn bộ dữ liệu người chơi đã lưu; người chơi phải ngoại tuyến.
operator-cli-server-list-param-kind = Một loại máy chủ như `game`; mọi loại nếu bỏ trống.
operator-cli-server-quest-report-summary = Báo cáo nhiệm vụ trực tiếp của một máy chủ game, máy chủ đang chạy có số thấp nhất nếu không có `--server`.
operator-cli-server-quest-report-param-main = Một nhiệm vụ chính; tất cả nếu bỏ trống.
operator-cli-mail-global-send-param-begin = Thời điểm gửi nếu bỏ trống.
operator-cli-mail-global-send-param-created-before = Tài khoản tạo vào hoặc sau thời điểm này sẽ không nhận thư; thời điểm gửi nếu bỏ trống.
operator-cli-activity-calendar-disable-banner-summary = Đặt một mục banner đã kết thúc ngay bây giờ; `remove banner` khôi phục mặc định của banner thường trực.
operator-cli-activity-calendar-enable-banner-summary = Đặt một mục banner từ bây giờ đến `--end`, 2031-01-01 UTC nếu bỏ trống.
operator-cli-activity-calendar-remove-summary = Xóa mục có loại và id đó; lịch của banner thường trực mở lại mặc định của nó.
operator-cli-activity-calendar-remove-param-id = Id lịch, hoặc id mùa của một mục `battle-pass`.
operator-cli-activity-calendar-set-summary = Thêm một mục vào lịch của khu vực, hoặc thay mục có cùng loại và id.
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...`, một mã `NewActivityCondType` và các tham số của nó; tất cả đều phải thỏa mãn.
operator-cli-activity-calendar-set-banner-summary = Mở một dòng của `Server/GachaScheduleConfig.json` dưới một id lịch từ BEGIN đến END.
operator-cli-activity-calendar-set-banner-param-schedule-id = `gacha_schedule_id` mà client gửi; dùng id mới cho mỗi đợt. `permanentScheduleId` của một dòng thay banner thường trực của nó.
operator-cli-activity-calendar-set-banner-param-banner-id = `id` của dòng trong `Server/GachaScheduleConfig.json` của gói.
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339, như `2026-11-20T18:00:00Z`; banner mở vào lúc này.
operator-cli-activity-calendar-set-banner-param-end = RFC 3339; banner đóng vào lúc này. Thời điểm kết thúc đã qua sẽ đóng lịch ngay.
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...`: `14:LEVEL` cho cấp người chơi, `4:QUEST` cho nhiệm vụ đã hoàn thành; tất cả đều phải thỏa mãn.
operator-cli-activity-calendar-set-banner-param-payload = `BannerOverridesBin` đã mã hóa, gửi nguyên trạng; không có nó thì dùng các danh sách của dòng.
operator-cli-offline-op-dead-list-param-limit = dbgate liệt kê tối đa 100 mục mỗi trang.
operator-cli-offline-op-dead-list-param-after-uid = Con trỏ mà một trang đầy in ra cuối cùng.
operator-cli-proto-remap-summary = `<Message>.<field>=<number>`, ví dụ `SceneEntityInfo.entity_id=9`.
operator-cli-proto-load-summary = `dir` là đường dẫn trên các máy gate.
operator-cli-audit-list-summary = Mới nhất trước.
operator-cli-audit-list-param-caller = Dạng ghi trong kiểm tra, ví dụ `token ops` hoặc `player 100000001`.
operator-cli-plugins-summary = Plugin máy chủ, hỏi từng máy chủ trong khu vực.
operator-cli-plugins-disable-summary = Cho đến khi được bật lại hoặc máy chủ của nó khởi động lại.
operator-cli-plugins-reload-summary = Đọc lại thư mục của plugin; máy chủ nào có bản dựng mới bị lỗi sẽ giữ bản cũ.
operator-cli-plugins-send-summary = Được gửi tới plugin dưới dạng tin nhắn từ `admin`.
operator-cli-plugins-send-param-kind = Một loại máy chủ như `game`; bỏ trống là mọi loại có chạy plugin.
operator-cli-run-summary = Chạy một dòng lệnh trên máy chủ game đã đăng ký nó.
operator-cli-shell-summary = Gõ các dòng lệnh với tự hoàn thành bằng Tab cho đến Ctrl-D; chỉ văn bản, nên script dùng `run`.
operator-cli-shell-param-uid = Người chơi mà các dòng lệnh nhắm đến cho đến khi `target` thay đổi.
operator-cli-param-sdk = URL công khai của sdk mà `login` và `logout` gọi tới, ví dụ `https://example.com`.
operator-cli-param-operator-file = Nơi `login` lưu token người vận hành; mặc định là `~/.config/open-shen/operator`.
operator-cli-param-operator-token = Token người vận hành dạng `<id tài khoản>:<token>`, được gửi thay cho token trong tệp.
operator-cli-login-summary = Đăng nhập vào sdk bằng mật khẩu đọc từ stdin, để admin của vùng leaf có thể thực hiện lệnh tài khoản.
operator-cli-logout-summary = Kết thúc token người vận hành tại sdk và xóa tệp của nó.

## Arguments

operator-cli-language-invalid = "{ $text }" không phải là ngôn ngữ của bản build này. Hãy truyền một thẻ BCP 47 như en-US hoặc ja-JP.
operator-cli-item-invalid = "{ $text }" không phải là chồng vật phẩm. Hãy viết dạng ID:COUNT, ví dụ 202:1000.
operator-cli-time-invalid = "{ $text }" không phải là thời gian RFC 3339 ({ $error }). Hãy viết như 2026-11-20T18:00:00Z.
operator-cli-condition-invalid = "{ $text }" không phải là điều kiện. Hãy viết dạng KIND:P,..., ví dụ 3:20,1.
operator-cli-remap-invalid = "{ $text }" không phải là ánh xạ lại. Hãy viết dạng <Message>.<field>=<number>, ví dụ SceneEntityInfo.entity_id=9.
operator-cli-endpoint-unparsed = Endpoint "{ $endpoint }" không phải là URL hợp lệ ({ $error }).
operator-cli-endpoint-userinfo = Endpoint chứa tên người dùng hoặc mật khẩu, làm ẩn máy chủ thật. Hãy truyền token bằng --token.
operator-cli-endpoint-clear = Endpoint "{ $endpoint }" sẽ gửi token dưới dạng văn bản thuần. Hãy dùng https:// cho máy chủ từ xa.
operator-cli-endpoint-scheme = Endpoint "{ $endpoint }" không bắt đầu bằng http:// hay https://. Hãy bắt đầu bằng https://.

## Errors

operator-cli-error = Lỗi: { $message }
operator-cli-runtime-failed = Runtime bất đồng bộ không khởi động được: { $error }.
operator-cli-shell-text-only = Shell chỉ in văn bản. Hãy dùng run để có đầu ra JSON.
operator-cli-token-not-ascii = Token phải là ký tự ASCII in được. Hãy kiểm tra ký tự thừa.
operator-cli-endpoint-invalid = Endpoint không phải là URL hợp lệ: { $error }.
operator-cli-tls-failed = Thiết lập TLS thất bại: { $error }.
operator-cli-connect-failed = Không thể kết nối tới { $endpoint }: { $error }. Hãy kiểm tra endpoint và máy chủ có đang chạy không.
operator-cli-password-unread = Không thể đọc mật khẩu từ stdin: { $error }.
operator-cli-password-missing = Đầu vào chuẩn không chứa mật khẩu. Hãy truyền mật khẩu qua pipe trên một dòng.
operator-cli-import-not-export = { $file } không phải là bản xuất người chơi ({ $error }). Hãy truyền tệp do player export ghi ra.
operator-cli-time-before-1970 = Thời gian { $time } trước năm 1970. Hãy truyền thời gian muộn hơn.
operator-cli-read-failed = Không thể đọc { $path }: { $error }.
operator-cli-write-failed = Không thể ghi { $path }: { $error }.
operator-cli-sdk-missing = login và logout gọi sdk. Hãy đặt --sdk hoặc OPEN_SHEN_SDK_URL thành URL công khai của nó.
operator-cli-sdk-unreachable = Không thể kết nối sdk tại { $url }: { $error }.
operator-cli-sdk-refused = sdk đã từ chối: { $error }
operator-cli-sdk-garbled = Phản hồi của sdk không có token người vận hành. Hãy kiểm tra --sdk có trỏ tới sdk không.
operator-cli-operator-file-missing = Không có nơi lưu token người vận hành. Hãy đặt --operator-file hoặc HOME.
operator-cli-operator-expired = Token người vận hành trong { $path } đã hết hạn, nên lệnh tài khoản được gửi không có chữ ký. Hãy chạy lại open-shen-cli login.

## Replies

operator-cli-logged-in = Đã đăng nhập bằng tài khoản { $id } đến { $until }. Lệnh tài khoản qua vùng leaf giờ mang chữ ký của nó.
operator-cli-logged-out = Đã đăng xuất. Token người vận hành không còn ký gì nữa.

operator-cli-global-mail-sent = Đã gửi thư toàn cục { $id }.
operator-cli-global-mail-revoked = Thư toàn cục { $id } không còn được lưu.
operator-cli-calendar-removed = Lịch không có { $kind ->
        [banner] lịch banner
        [battle-pass] mùa Nhật Ký Hành Trình
       *[activity] lịch hoạt động
    } { $id }.
operator-cli-calendar-set-activity = Đã đặt lịch hoạt động { $schedule } cho hoạt động { $activity } trên lịch, từ { $begin } đến { $end }.
operator-cli-calendar-set-banner = Đã đặt lịch banner { $schedule } cho banner { $banner } trên lịch, từ { $begin } đến { $end }.
operator-cli-calendar-set-battle-pass = Đã đặt mùa Nhật Ký Hành Trình { $season } với lịch { $schedule } trên lịch, từ { $begin } đến { $end }.
operator-cli-banner-disabled = Đã tắt banner { $banner } trên lịch banner { $schedule }.
operator-cli-banner-enabled = Đã bật banner { $banner } trên lịch banner { $schedule } đến { $until }.
operator-cli-dead-op-discarded = Đã loại bỏ thao tác chết { $seq } của người chơi { $uid }.
operator-cli-maintenance-scheduled = Đã lên lịch bảo trì cho khu vực { $region } từ { $begin } đến { $end }.
operator-cli-maintenance-scheduled-own = Đã lên lịch bảo trì cho khu vực của máy chủ quản trị từ { $begin } đến { $end }.
operator-cli-maintenance-cleared = Đã xóa lịch bảo trì của khu vực { $region }.
operator-cli-maintenance-cleared-own = Đã xóa lịch bảo trì của khu vực máy chủ quản trị.
operator-cli-imported = Đã nhập người chơi { $uid } với phiên bản dữ liệu { $version }.
operator-cli-exported = Đã xuất người chơi { $uid } ở phiên bản dữ liệu { $version }, gồm { $blocks } khối, vào { $file }.
operator-cli-permissions-unchanged = Không tài khoản nào giữ bộ quyền đó, nên không có gì thay đổi.
operator-cli-permissions-replaced = Đã thay bộ quyền trên { $accounts } tài khoản.
operator-cli-account = { $id }  { $username }  [{ $permissions }]  bị cấm đến { $banned-until }  bị xóa lúc { $deleted-at }
operator-cli-standing = { $uid }  bị cấm đến { $banned-until }  bị xóa lúc { $deleted-at }  dọn sạch sau { $purge-after }
operator-cli-presence = { $uid }  { $state ->
        [online] trực tuyến
        [saving] đang lưu
        [offline] ngoại tuyến
       *[logging-in] đang đăng nhập
    }  game { $game }  gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  tải { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  loại { $kind }  tạm giữ lúc { $parked-at }  { $reason }
operator-cli-dead-ops-none = Không có thao tác chết nào khớp.
operator-cli-dead-ops-more = Có thể còn thêm thao tác chết. Để xem trang tiếp theo, hãy chạy { $command } với cùng các tùy chọn toàn cục.
operator-cli-dead-op-queued = Thao tác chết { $seq } của người chơi { $uid } đã nằm trong hàng đợi dưới dạng thay đổi { $change }.
operator-cli-dead-op-requeued = Đã đưa lại thao tác chết { $seq } vào hàng đợi dưới dạng thay đổi { $change } cho người chơi { $uid }.
operator-cli-audit-none = Không có dòng kiểm tra nào khớp.
operator-cli-audit-typed = đã gõ: { $line }
operator-cli-audit-ran = đã chạy: { $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  không có plugin
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] đã tắt
        [faulted] bị lỗi
       *[running] đang chạy
    }  lỗi { $faults }  sha256 { $sha256 }  quyền [{ $grants }]
operator-cli-plugin-sandbox = hệ thống tệp [{ $filesystem }]  mạng [{ $network }]  biến môi trường [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id }: đã bật { $plugin }.
operator-cli-plugin-disabled = { $kind } { $id }: đã tắt { $plugin }.
operator-cli-plugin-reloaded = { $kind } { $id }: đã tải lại { $plugin }.
operator-cli-plugin-failed = { $kind } { $id }: { $plugin } thất bại: { $error }
operator-cli-plugin-nowhere = Không máy chủ nào trong khu vực chạy plugin { $plugin }.
operator-cli-plugin-sent = Đã gửi tin nhắn tới { $servers ->
       *[other] { $servers } máy chủ
    }.

## Shell

operator-cli-editor-failed = Trình soạn dòng không khởi động được: { $error }.
operator-cli-line-unread = Không thể đọc một dòng: { $error }.
operator-cli-target = Các lệnh nhắm đến @{ $uid }.
operator-cli-target-none = Các lệnh không nhắm đến người chơi nào được ghi nhớ. Gõ target <uid> để ghi nhớ một người.
operator-cli-target-set = Các lệnh giờ nhắm đến @{ $uid }.
operator-cli-target-cleared = Các lệnh không còn nhắm đến người chơi được ghi nhớ.
operator-cli-target-invalid = Cần một uid, @<uid> hoặc off, nhưng nhận được "{ $word }".
operator-cli-wait-stopped = Đã ngừng chờ máy chủ. Máy chủ có thể vẫn chạy dòng lệnh đó.
operator-cli-no-commands = Token này không được chạy lệnh nào ở khu vực này.
operator-cli-aliases = Bí danh: { $aliases }.

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

operator-plugin-enable = Bật plugin '{ $id }' ({ $name } { $version })? [y/N]
operator-plugin-requires = Plugin '{ $id }' cần các quyền này để chạy:
operator-plugin-grant-required = Cấp tất cả? [y/N]
operator-plugin-grant-optional = Cấp cả quyền tùy chọn { $node }? [y/N]
operator-plugin-sandbox = Quyền truy cập hệ thống tệp, mạng và môi trường (filesystem, network, env) không được đưa ra ở đây; hãy sửa [plugins.{ $id }.sandbox] trong { $path } để cấp.
operator-plugin-declined = Plugin '{ $id }' vẫn tắt. Bạn sẽ được hỏi lại ở lần khởi động tiếp theo.
operator-plugin-enabled = Đã bật plugin '{ $id }' trong { $path }.
operator-plugin-write-failed = Không thể ghi { $path }: { $error }. Plugin '{ $id }' chạy đến khi máy chủ dừng, và bạn sẽ được hỏi lại ở lần khởi động tiếp theo.

## The `plugin` console command, on the plugins of this process.

operator-plugin-console-summary = Liệt kê, bật, tắt hoặc tải lại các plugin máy chủ của tiến trình này.
operator-plugin-console-list-summary = Liệt kê từng plugin của tiến trình này cùng trạng thái, số lỗi và quyền.
operator-plugin-console-enable-summary = Bật lại một plugin của tiến trình này.
operator-plugin-console-disable-summary = Tắt một plugin của tiến trình này cho đến khi được bật lại hoặc tiến trình khởi động lại.
operator-plugin-console-reload-summary = Đọc lại thư mục của plugin và chuyển nó sang bản dựng mới.
operator-plugin-console-entry = { $role }: { $id } { $version }, { $state }, { $faults } lỗi, quyền: { $grants }
operator-plugin-console-running = đang chạy
operator-plugin-console-off = đã tắt
operator-plugin-console-faulted = dừng do lỗi
operator-plugin-console-no-grants = không có
operator-plugin-console-none = Không có plugin nào được tải trong tiến trình này.
operator-plugin-console-enabled = Đã bật plugin '{ $id }' trên { $role }.
operator-plugin-console-disabled = Đã tắt plugin '{ $id }' trên { $role }.
operator-plugin-console-reloaded = Đã tải lại plugin '{ $id }' trên { $role }.
operator-plugin-console-failed = Plugin '{ $id }' trên { $role } không tải lại được: { $error }
operator-plugin-console-not-loaded = Plugin '{ $id }' chưa được tải trong tiến trình này. Thêm nó vào [plugins] enabled cùng các quyền rồi khởi động lại; máy chủ khởi động trong terminal sẽ hỏi về nó.
operator-plugin-console-not-running = Không có plugin '{ $id }' nào chạy trong tiến trình này.
operator-plugin-console-usage = Cách dùng: plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
