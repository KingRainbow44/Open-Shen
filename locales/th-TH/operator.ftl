### Machine draft. Review it in Crowdin before trusting it.
### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = คำสั่งผู้ดูแลระบบสำหรับเซิร์ฟเวอร์ผู้ดูแลของภูมิภาค
operator-cli-param-endpoint = `https://` ใช้ TLS ส่วน `http://` ธรรมดาเข้าถึงได้เฉพาะที่อยู่ loopback
operator-cli-param-token = ควรใช้ตัวแปรสภาพแวดล้อม เพราะอาร์กิวเมนต์จะปรากฏในรายการโปรเซส
operator-cli-param-ca = ใบรับรอง PEM ที่เชื่อถือเพิ่มจากใบรับรองรากของระบบ เช่น `cert.pem` ของเซิร์ฟเวอร์
operator-cli-param-region = ภูมิภาคอื่นที่ไม่ใช่ภูมิภาคของเซิร์ฟเวอร์ผู้ดูแลเอง
operator-cli-param-language = ภาษาของความช่วยเหลือและข้อความของเครื่องมือนี้ เป็นแท็ก BCP 47 เช่น `ja-JP` คำตอบจะมาในภาษา `[admin] language` ของเซิร์ฟเวอร์ผู้ดูแล
operator-cli-account-create-summary = รหัสผ่านคือหนึ่งบรรทัดที่อ่านจาก stdin ไม่ใช่อาร์กิวเมนต์
operator-cli-account-permissions-replace-summary = ทุกบัญชีที่มี FROM ตรงทุกประการจะได้ TO
operator-cli-account-ban-summary = ถาวรหากไม่มี `--until`
operator-cli-account-ban-param-reason = ไคลเอนต์ 7.2 แสดงเฉพาะรหัสของตัวเอง เช่น `FORBID_CHEATING_PLUGINS`
operator-cli-player-tp-param-scene = 0: ฉากปัจจุบัน
operator-cli-player-quest-param-force = รับโดยข้ามการตรวจว่าเริ่มได้หรือไม่ ถูกปฏิเสธเมื่อทำให้สำเร็จ
operator-cli-player-mail-param-item-limit-type = ประเภทขีดจำกัดไอเทมที่ใช้นับตอนรับ 0 คือไม่มี เหมือนจดหมาย muip ทางการ
operator-cli-player-audit-result-summary = ผลการตรวจสอบชื่อเล่นหรือลายเซ็นที่ผู้เล่นตั้ง
operator-cli-player-rename-audit-result-summary = ผลการตรวจสอบการเปลี่ยนชื่อไอเทมที่ `rename_id` ระบุ ซึ่งรออยู่เป็น `name`
operator-cli-player-rename-reset-summary = ล้างชื่อที่ตั้งให้ตัวละคร เหตุผลเป็นตัวเลือกจดหมาย
operator-cli-player-charge-back-summary = `currency` คือ id ไอเทมของสกุลเงิน ยอดคงเหลืออาจติดลบได้
operator-cli-player-ban-summary = ถาวรหากไม่มี `--until`
operator-cli-player-ban-param-reason = ไคลเอนต์ 7.2 แสดงเฉพาะรหัสของตัวเอง เช่น `FORBID_CHEATING_PLUGINS`
operator-cli-player-export-summary = การบันทึกครั้งล่าสุด การเปลี่ยนแปลงที่ยังไม่บันทึกของผู้เล่นออนไลน์จะไม่อยู่ในนั้น
operator-cli-player-import-summary = แทนที่ผู้เล่นที่เก็บไว้ทั้งหมด ผู้เล่นต้องออฟไลน์
operator-cli-server-list-param-kind = ชนิดเซิร์ฟเวอร์ เช่น `game` ทุกชนิดหากเว้นไว้
operator-cli-server-quest-report-summary = รายงานเควสต์สดของเกมหนึ่ง หากไม่มี `--server` คือเกมที่ทำงานอยู่ซึ่งมีหมายเลขต่ำสุด
operator-cli-server-quest-report-param-main = เควสต์หลักหนึ่งเควสต์ ทั้งหมดหากเว้นไว้
operator-cli-mail-global-send-param-begin = เวลาส่งหากเว้นไว้
operator-cli-mail-global-send-param-created-before = บัญชีที่สร้างตั้งแต่เวลานี้เป็นต้นไปจะไม่ได้รับจดหมาย เวลาส่งหากเว้นไว้
operator-cli-activity-calendar-disable-banner-summary = ตั้งรายการแบนเนอร์ที่สิ้นสุดตอนนี้ `remove banner` จะคืนค่าเริ่มต้นของแบนเนอร์ถาวร
operator-cli-activity-calendar-enable-banner-summary = ตั้งรายการแบนเนอร์ตั้งแต่ตอนนี้จนถึง `--end` หรือถึง 2031-01-01 UTC หากเว้นไว้
operator-cli-activity-calendar-remove-summary = ลบรายการของประเภทและ ID นั้น ตารางของแบนเนอร์ถาวรจะกลับไปใช้ค่าเริ่มต้น
operator-cli-activity-calendar-remove-param-id = ID ตาราง หรือ ID ซีซันสำหรับรายการ `battle-pass`
operator-cli-activity-calendar-set-summary = เพิ่มรายการลงในปฏิทินของภูมิภาค หรือแทนที่รายการที่มีประเภทและ ID เดียวกัน
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...` คือรหัส `NewActivityCondType` และพารามิเตอร์ ทุกข้อต้องเป็นจริง
operator-cli-activity-calendar-set-banner-summary = เปิดแถวของ `Server/GachaScheduleConfig.json` ภายใต้ ID ตาราง ตั้งแต่ BEGIN ถึง END
operator-cli-activity-calendar-set-banner-param-schedule-id = `gacha_schedule_id` ที่ไคลเอนต์ส่งมา ใช้ ID ใหม่ทุกรอบ `permanentScheduleId` ของแถวจะแทนที่แบนเนอร์ถาวรของแถวนั้น
operator-cli-activity-calendar-set-banner-param-banner-id = `id` ของแถวใน `Server/GachaScheduleConfig.json` ของแพ็ก
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339 เช่น `2026-11-20T18:00:00Z` แบนเนอร์เปิดในเวลานี้
operator-cli-activity-calendar-set-banner-param-end = RFC 3339 แบนเนอร์ปิดในเวลานี้ เวลาสิ้นสุดที่ผ่านไปแล้วจะปิดตารางทันที
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...` `14:LEVEL` สำหรับเลเวลผู้เล่น `4:QUEST` สำหรับเควสต์ที่ทำเสร็จ ทุกข้อต้องเป็นจริง
operator-cli-activity-calendar-set-banner-param-payload = `BannerOverridesBin` ที่เข้ารหัสแล้ว ส่งไปตามเดิม หากไม่มีจะใช้รายการของแถวนั้น
operator-cli-offline-op-dead-list-param-limit = dbgate แสดงได้สูงสุด 100 รายการต่อหน้า
operator-cli-offline-op-dead-list-param-after-uid = เคอร์เซอร์ที่หน้าเต็มพิมพ์ไว้ท้ายสุด
operator-cli-proto-remap-summary = `<Message>.<field>=<number>` เช่น `SceneEntityInfo.entity_id=9`
operator-cli-proto-load-summary = `dir` คือพาธบนโฮสต์ gate
operator-cli-audit-list-summary = ใหม่สุดก่อน
operator-cli-audit-list-param-caller = รูปแบบในบันทึกตรวจสอบ เช่น `token ops` หรือ `player 100000001`
operator-cli-plugins-summary = ปลั๊กอินเซิร์ฟเวอร์ ถามจากทุกเซิร์ฟเวอร์ในภูมิภาค
operator-cli-plugins-disable-summary = จนกว่าจะเปิดใช้อีกครั้งหรือเซิร์ฟเวอร์ของมันรีสตาร์ต
operator-cli-plugins-reload-summary = อ่านโฟลเดอร์ของปลั๊กอินใหม่ เซิร์ฟเวอร์ที่บิลด์ใหม่ล้มเหลวจะใช้บิลด์เดิมต่อ
operator-cli-plugins-send-summary = ส่งถึงปลั๊กอินเป็นข้อความจาก `admin`
operator-cli-plugins-send-param-kind = ประเภทเซิร์ฟเวอร์ เช่น `game` หากเว้นไว้คือทุกประเภทที่รันปลั๊กอิน
operator-cli-run-summary = เรียกใช้บรรทัดคำสั่งบนเกมที่ลงทะเบียนคำสั่งนั้นไว้
operator-cli-shell-summary = พิมพ์บรรทัดคำสั่งพร้อมการเติมด้วย Tab จนกว่าจะกด Ctrl-D แสดงผลเป็นข้อความเท่านั้น สคริปต์จึงควรใช้ `run`
operator-cli-shell-param-uid = ผู้เล่นที่บรรทัดคำสั่งมุ่งไปจนกว่า `target` จะเปลี่ยน
operator-cli-param-sdk = URL สาธารณะของ sdk ที่ `login` และ `logout` เรียก เช่น `https://example.com`
operator-cli-param-operator-file = ที่ที่ `login` เก็บโทเคนผู้ดูแล ถ้าไม่ระบุจะเป็น `~/.config/open-shen/operator`
operator-cli-param-operator-token = โทเคนผู้ดูแลในรูป `<id บัญชี>:<โทเคน>` ส่งแทนโทเคนในไฟล์
operator-cli-login-summary = เข้าสู่ sdk ด้วยรหัสผ่านที่อ่านจาก stdin เพื่อให้ admin ของรีเจียน leaf เรียกคำสั่งบัญชีได้
operator-cli-logout-summary = ยุติโทเคนผู้ดูแลที่ sdk และลบไฟล์ของมัน

## Arguments

operator-cli-language-invalid = "{ $text }" ไม่ใช่ภาษาของบิลด์นี้ ส่งแท็ก BCP 47 เช่น en-US หรือ ja-JP
operator-cli-item-invalid = "{ $text }" ไม่ใช่กองไอเทม เขียนเป็น ID:COUNT เช่น 202:1000
operator-cli-time-invalid = "{ $text }" ไม่ใช่เวลาแบบ RFC 3339 ({ $error }) เขียนแบบ 2026-11-20T18:00:00Z
operator-cli-condition-invalid = "{ $text }" ไม่ใช่เงื่อนไข เขียนเป็น KIND:P,... เช่น 3:20,1
operator-cli-remap-invalid = "{ $text }" ไม่ใช่การแมปใหม่ เขียนเป็น <Message>.<field>=<number> เช่น SceneEntityInfo.entity_id=9
operator-cli-endpoint-unparsed = ปลายทาง "{ $endpoint }" ไม่ใช่ URL ที่ถูกต้อง ({ $error })
operator-cli-endpoint-userinfo = ปลายทางมีชื่อผู้ใช้หรือรหัสผ่าน ซึ่งซ่อนโฮสต์จริงไว้ ส่งโทเคนด้วย --token แทน
operator-cli-endpoint-clear = ปลายทาง "{ $endpoint }" จะส่งโทเคนแบบไม่เข้ารหัส ใช้ https:// สำหรับโฮสต์ระยะไกล
operator-cli-endpoint-scheme = ปลายทาง "{ $endpoint }" ไม่ได้ขึ้นต้นด้วย http:// หรือ https:// ให้ขึ้นต้นด้วย https://

## Errors

operator-cli-error = ข้อผิดพลาด: { $message }
operator-cli-runtime-failed = รันไทม์แบบ async ไม่เริ่มทำงาน: { $error }
operator-cli-shell-text-only = เชลล์แสดงผลเป็นข้อความเท่านั้น ใช้ run สำหรับผลลัพธ์ JSON
operator-cli-token-not-ascii = โทเคนต้องเป็น ASCII ที่พิมพ์ได้ ตรวจดูว่ามีอักขระแปลกปลอมหรือไม่
operator-cli-endpoint-invalid = ปลายทางไม่ใช่ URL ที่ถูกต้อง: { $error }
operator-cli-tls-failed = การตั้งค่า TLS ล้มเหลว: { $error }
operator-cli-connect-failed = เชื่อมต่อ { $endpoint } ไม่ได้: { $error } ตรวจสอบปลายทางและดูว่าเซิร์ฟเวอร์ทำงานอยู่
operator-cli-password-unread = อ่านรหัสผ่านจาก stdin ไม่ได้: { $error }
operator-cli-password-missing = อินพุตมาตรฐานไม่มีรหัสผ่าน ส่งรหัสผ่านผ่านไปป์เป็นหนึ่งบรรทัด
operator-cli-import-not-export = { $file } ไม่ใช่ไฟล์ส่งออกผู้เล่น ({ $error }) ส่งไฟล์ที่ player export เขียนไว้
operator-cli-time-before-1970 = เวลา { $time } อยู่ก่อนปี 1970 ส่งเวลาที่ช้ากว่านั้น
operator-cli-read-failed = อ่าน { $path } ไม่ได้: { $error }
operator-cli-write-failed = เขียน { $path } ไม่ได้: { $error }
operator-cli-sdk-missing = login และ logout เรียก sdk ให้ตั้ง --sdk หรือ OPEN_SHEN_SDK_URL เป็น URL สาธารณะของมัน
operator-cli-sdk-unreachable = ติดต่อ sdk ที่ { $url } ไม่ได้: { $error }
operator-cli-sdk-refused = sdk ปฏิเสธ: { $error }
operator-cli-sdk-garbled = คำตอบของ sdk ไม่มีโทเคนผู้ดูแล ตรวจดูว่า --sdk ชี้ไปที่ sdk
operator-cli-operator-file-missing = ไม่มีที่เก็บโทเคนผู้ดูแล ให้ตั้ง --operator-file หรือ HOME
operator-cli-operator-expired = โทเคนผู้ดูแลใน { $path } หมดอายุแล้ว คำสั่งบัญชีจึงถูกส่งโดยไม่มีลายเซ็น ให้รัน open-shen-cli login อีกครั้ง

## Replies

operator-cli-logged-in = เข้าสู่ระบบเป็นบัญชี { $id } จนถึง { $until } คำสั่งบัญชีที่ผ่านรีเจียน leaf จะมีลายเซ็นของบัญชีนี้
operator-cli-logged-out = ออกจากระบบแล้ว โทเคนผู้ดูแลไม่ลงนามอะไรอีก

operator-cli-global-mail-sent = ส่งจดหมายส่วนกลาง { $id } แล้ว
operator-cli-global-mail-revoked = ไม่ได้เก็บจดหมายส่วนกลาง { $id } อีกต่อไป
operator-cli-calendar-removed = ปฏิทินไม่มี{ $kind ->
        [banner] กำหนดการแบนเนอร์
        [battle-pass] ซีซัน Battle Pass
       *[activity] กำหนดการกิจกรรม
    } { $id }
operator-cli-calendar-set-activity = ตั้งกำหนดการกิจกรรม { $schedule } สำหรับกิจกรรม { $activity } บนปฏิทินแล้ว ตั้งแต่ { $begin } ถึง { $end }
operator-cli-calendar-set-banner = ตั้งกำหนดการแบนเนอร์ { $schedule } สำหรับแบนเนอร์ { $banner } บนปฏิทินแล้ว ตั้งแต่ { $begin } ถึง { $end }
operator-cli-calendar-set-battle-pass = ตั้งซีซัน Battle Pass { $season } ด้วยกำหนดการ { $schedule } บนปฏิทินแล้ว ตั้งแต่ { $begin } ถึง { $end }
operator-cli-banner-disabled = ปิดแบนเนอร์ { $banner } บนกำหนดการแบนเนอร์ { $schedule } แล้ว
operator-cli-banner-enabled = เปิดแบนเนอร์ { $banner } บนกำหนดการแบนเนอร์ { $schedule } จนถึง { $until } แล้ว
operator-cli-dead-op-discarded = ทิ้งงานค้าง { $seq } ของผู้เล่น { $uid } แล้ว
operator-cli-maintenance-scheduled = กำหนดการปิดปรับปรุงสำหรับภูมิภาค { $region } ตั้งแต่ { $begin } ถึง { $end } แล้ว
operator-cli-maintenance-scheduled-own = กำหนดการปิดปรับปรุงสำหรับภูมิภาคของเซิร์ฟเวอร์ผู้ดูแล ตั้งแต่ { $begin } ถึง { $end } แล้ว
operator-cli-maintenance-cleared = ล้างการปิดปรับปรุงของภูมิภาค { $region } แล้ว
operator-cli-maintenance-cleared-own = ล้างการปิดปรับปรุงของภูมิภาคของเซิร์ฟเวอร์ผู้ดูแลแล้ว
operator-cli-imported = นำเข้าผู้เล่น { $uid } ด้วยข้อมูลเวอร์ชัน { $version } แล้ว
operator-cli-exported = ส่งออกผู้เล่น { $uid } ที่ข้อมูลเวอร์ชัน { $version } จำนวน { $blocks } บล็อก ไปยัง { $file } แล้ว
operator-cli-permissions-unchanged = ไม่มีบัญชีใดมีชุดสิทธิ์นั้น จึงไม่มีอะไรเปลี่ยน
operator-cli-permissions-replaced = แทนที่ชุดสิทธิ์ของบัญชี { $accounts } บัญชีแล้ว
operator-cli-account = { $id }  { $username }  [{ $permissions }]  แบนถึง { $banned-until }  ลบเมื่อ { $deleted-at }
operator-cli-standing = { $uid }  แบนถึง { $banned-until }  ลบเมื่อ { $deleted-at }  ล้างถาวรหลัง { $purge-after }
operator-cli-presence = { $uid }  { $state ->
        [online] ออนไลน์
        [saving] กำลังบันทึก
        [offline] ออฟไลน์
       *[logging-in] กำลังล็อกอิน
    }  game { $game }  gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  โหลด { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  ชนิด { $kind }  พักไว้เมื่อ { $parked-at }  { $reason }
operator-cli-dead-ops-none = ไม่มีงานค้างที่ตรงกัน
operator-cli-dead-ops-more = อาจมีงานค้างอีก สำหรับหน้าถัดไป ให้เรียก { $command } ด้วยตัวเลือกส่วนกลางชุดเดิม
operator-cli-dead-op-queued = งานค้าง { $seq } ของผู้เล่น { $uid } อยู่ในคิวแล้วเป็นการเปลี่ยนแปลง { $change }
operator-cli-dead-op-requeued = นำงานค้าง { $seq } ของผู้เล่น { $uid } เข้าคิวอีกครั้งเป็นการเปลี่ยนแปลง { $change } แล้ว
operator-cli-audit-none = ไม่มีแถวบันทึกตรวจสอบที่ตรงกัน
operator-cli-audit-typed = พิมพ์: { $line }
operator-cli-audit-ran = เรียกใช้: { $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  ไม่มีปลั๊กอิน
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] ปิดใช้
        [faulted] ขัดข้อง
       *[running] ทำงานอยู่
    }  ข้อผิดพลาด { $faults }  sha256 { $sha256 }  สิทธิ์ [{ $grants }]
operator-cli-plugin-sandbox = ระบบไฟล์ [{ $filesystem }]  เครือข่าย [{ $network }]  ตัวแปรสภาพแวดล้อม [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id }: เปิดใช้ { $plugin } แล้ว
operator-cli-plugin-disabled = { $kind } { $id }: ปิดใช้ { $plugin } แล้ว
operator-cli-plugin-reloaded = { $kind } { $id }: โหลด { $plugin } ใหม่แล้ว
operator-cli-plugin-failed = { $kind } { $id }: { $plugin } ล้มเหลว: { $error }
operator-cli-plugin-nowhere = ไม่มีเซิร์ฟเวอร์ในภูมิภาคที่รันปลั๊กอิน { $plugin }
operator-cli-plugin-sent = ส่งข้อความไปยัง { $servers ->
       *[other] { $servers } เซิร์ฟเวอร์
    } แล้ว

## Shell

operator-cli-editor-failed = ตัวแก้ไขบรรทัดไม่เริ่มทำงาน: { $error }
operator-cli-line-unread = อ่านบรรทัดไม่ได้: { $error }
operator-cli-target = คำสั่งมุ่งไปที่ @{ $uid }
operator-cli-target-none = คำสั่งไม่ได้มุ่งไปที่ผู้เล่นที่จดจำไว้ พิมพ์ target <uid> เพื่อจดจำ
operator-cli-target-set = ตอนนี้คำสั่งมุ่งไปที่ @{ $uid }
operator-cli-target-cleared = คำสั่งไม่ได้มุ่งไปที่ผู้เล่นที่จดจำไว้อีกต่อไป
operator-cli-target-invalid = ต้องการ uid, @<uid> หรือ off แต่ได้รับ "{ $word }"
operator-cli-wait-stopped = หยุดรอเซิร์ฟเวอร์แล้ว เซิร์ฟเวอร์อาจยังเรียกใช้บรรทัดนั้นอยู่
operator-cli-no-commands = โทเคนนี้เรียกใช้คำสั่งใดในภูมิภาคนี้ไม่ได้
operator-cli-aliases = ชื่อแทน: { $aliases }

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

operator-plugin-enable = เปิดใช้ปลั๊กอิน '{ $id }' ({ $name } { $version }) หรือไม่? [y/N]
operator-plugin-requires = ปลั๊กอิน '{ $id }' ต้องใช้สิทธิ์เหล่านี้จึงจะทำงานได้:
operator-plugin-grant-required = ให้สิทธิ์ทั้งหมดหรือไม่? [y/N]
operator-plugin-grant-optional = ให้สิทธิ์เสริม { $node } ด้วยหรือไม่? [y/N]
operator-plugin-sandbox = การเข้าถึงระบบไฟล์ เครือข่าย และสภาพแวดล้อม (filesystem, network, env) ไม่มีให้เลือกที่นี่ แก้ไข [plugins.{ $id }.sandbox] ใน { $path } เพื่อให้สิทธิ์
operator-plugin-declined = ปลั๊กอิน '{ $id }' ยังคงปิดอยู่ จะถามอีกครั้งเมื่อเริ่มครั้งถัดไป
operator-plugin-enabled = เปิดใช้ปลั๊กอิน '{ $id }' ใน { $path } แล้ว
operator-plugin-write-failed = เขียน { $path } ไม่ได้: { $error } ปลั๊กอิน '{ $id }' ทำงานจนกว่าเซิร์ฟเวอร์จะหยุด และจะถามอีกครั้งเมื่อเริ่มครั้งถัดไป

## The `plugin` console command, on the plugins of this process.

operator-plugin-console-summary = แสดงรายการ เปิดใช้ ปิดใช้ หรือโหลดปลั๊กอินเซิร์ฟเวอร์ของโปรเซสนี้ใหม่
operator-plugin-console-list-summary = แสดงปลั๊กอินแต่ละตัวของโปรเซสนี้พร้อมสถานะ จำนวนข้อผิดพลาด และสิทธิ์
operator-plugin-console-enable-summary = เปิดใช้ปลั๊กอินของโปรเซสนี้อีกครั้ง
operator-plugin-console-disable-summary = ปิดใช้ปลั๊กอินของโปรเซสนี้จนกว่าจะเปิดใช้อีกครั้งหรือโปรเซสเริ่มใหม่
operator-plugin-console-reload-summary = อ่านโฟลเดอร์ของปลั๊กอินอีกครั้งและย้ายไปใช้บิลด์ใหม่
operator-plugin-console-entry = { $role }: { $id } { $version }, { $state }, ข้อผิดพลาด { $faults } ครั้ง, สิทธิ์: { $grants }
operator-plugin-console-running = กำลังทำงาน
operator-plugin-console-off = ปิดใช้
operator-plugin-console-faulted = หยุดเพราะข้อผิดพลาด
operator-plugin-console-no-grants = ไม่มี
operator-plugin-console-none = ไม่มีปลั๊กอินที่โหลดอยู่ในโปรเซสนี้
operator-plugin-console-enabled = เปิดใช้ปลั๊กอิน '{ $id }' บน { $role } แล้ว
operator-plugin-console-disabled = ปิดใช้ปลั๊กอิน '{ $id }' บน { $role } แล้ว
operator-plugin-console-reloaded = โหลดปลั๊กอิน '{ $id }' บน { $role } ใหม่แล้ว
operator-plugin-console-failed = โหลดปลั๊กอิน '{ $id }' บน { $role } ใหม่ไม่สำเร็จ: { $error }
operator-plugin-console-not-loaded = ปลั๊กอิน '{ $id }' ไม่ได้โหลดอยู่ในโปรเซสนี้ ให้เพิ่มลงใน [plugins] enabled พร้อมสิทธิ์แล้วเริ่มใหม่ เซิร์ฟเวอร์ที่เริ่มในเทอร์มินัลจะถามถึงปลั๊กอินนี้
operator-plugin-console-not-running = ไม่มีปลั๊กอิน '{ $id }' ทำงานอยู่ในโปรเซสนี้
operator-plugin-console-usage = วิธีใช้: plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
