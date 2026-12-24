### Machine draft. Review it in Crowdin before trusting it.
### Most variables here arrive as text already written out, uids and counts too.
### Only the ones a message here already selects on (such as $avatars) can pick a plural.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = เกมนี้ไม่มีคำสั่งชื่อ { $command }
admin-out-of-bounds = { $what }ต้องอยู่ระหว่าง { $min } ถึง { $max }
admin-bound-count = จำนวน
admin-bound-ahead = ระยะทางข้างหน้า
admin-bound-level = เลเวล
admin-unknown-prop = ไม่มีคุณสมบัติผู้เล่นชื่อ { $prop }
admin-wrong-server = การดำเนินการนี้ไม่ได้ทำงานบนเซิร์ฟเวอร์เกม
admin-spawn-failed = การเสกครั้งที่ { $nth } จาก { $count } ล้มเหลว จึงไม่เก็บไว้เลย: { $error }
admin-spawn-unknown-kind = ไม่รู้จักชนิดการเสก { $kind }

admin-gave = มอบไอเทม { $item } จำนวน { $count } ให้ผู้เล่น { $uid } แล้ว
admin-gave-capped = มอบไอเทม { $item } จำนวน { $count } ให้ผู้เล่น { $uid } แล้ว ขีดจำกัดกันไว้อีก { $cut }
admin-teleport-unreachable-home = ฉาก { $scene } อยู่ใน Serenitea Pot ของผู้เล่น { $owner } ซึ่งเทเลพอร์ตไปไม่ถึง
admin-teleport-unreachable-world = ฉาก { $scene } อยู่ในโลกของผู้เล่น { $owner } ซึ่งเทเลพอร์ตไปไม่ถึง
admin-teleport-guest-scene = ผู้เล่น { $uid } เป็นแขกในโลกของผู้เล่น { $owner } เทเลพอร์ตจึงย้ายได้เฉพาะภายในฉาก { $scene }
admin-teleported-born = เทเลพอร์ตผู้เล่น { $uid } ไปยังจุดเกิดของฉาก { $scene } แล้ว
admin-teleported = เทเลพอร์ตผู้เล่น { $uid } ไปยัง ({ $x }, { $y }, { $z }) ในฉาก { $scene } แล้ว
admin-teleport-target-away = ผู้เล่น { $target } ออฟไลน์หรืออยู่บนเซิร์ฟเวอร์เกมอื่น จึงเทเลพอร์ตผู้เล่น { $uid } ไปหาไม่ได้
admin-teleport-target-loading = ผู้เล่น { $target } ยังโหลดเข้าฉากอยู่ จึงยังเทเลพอร์ตผู้เล่น { $uid } ไปหาไม่ได้ ลองอีกครั้งในอีกสักครู่
admin-teleport-target-no-spot = เซิร์ฟเวอร์อ่านตำแหน่งของผู้เล่น { $target } ไม่ได้ จึงเทเลพอร์ตผู้เล่น { $uid } ไปหาไม่ได้
admin-spawned-monster = เสกมอนสเตอร์ { $id } จำนวน { $count } ตัวแล้ว
admin-spawned-gadget = เสกอุปกรณ์ { $id } จำนวน { $count } ชิ้นแล้ว
admin-prop-set = ตั้ง { $prop } ของผู้เล่น { $uid } เป็น { $value } แล้ว
admin-godmode-on = ตอนนี้ตัวละครของผู้เล่น { $uid } ไม่ได้รับความเสียหาย
admin-godmode-off = ตัวละครของผู้เล่น { $uid } ได้รับความเสียหายอีกครั้ง
admin-healed = ฟื้นฟูตัวละคร { $avatars } ตัวแล้ว
admin-heal-revive-failed = ชุบชีวิตตัวละครที่หมดสติไม่ได้ การฟื้นฟูจึงหยุดกลางคัน ดูรายละเอียดในบันทึกของเซิร์ฟเวอร์
admin-map-unlocked = ปลดล็อก { $points } จุด, { $areas } พื้นที่ และ { $map-areas } พื้นที่แผนที่แล้ว
admin-map-bad-category = หมวดแผนที่ต้องเป็น all, waypoints, statues, domains หรือ world
admin-product-bad-kind = ชนิดสินค้าต้องเป็น mcoin, card หรือ battle-pass
admin-product-battle-pass = มอบ Battle Pass แบบเสียเงินให้ผู้เล่น { $uid } แล้ว
admin-product-mcoin = มอบสินค้า Genesis Crystal { $product } ให้ผู้เล่น { $uid } แล้ว
admin-product-card = มอบสินค้า Blessing of the Welkin Moon { $product } ให้ผู้เล่น { $uid } แล้ว
admin-product-no-shop = เกมนี้บิลด์โดยไม่มีร้านค้า จึงไม่มอบสินค้าใด ๆ
admin-world-failed = คำสั่งล้มเหลวในโลก
admin-quest-report-stopped = รายงานเควสต์หยุดก่อนตอบกลับ

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = ไม่มีเควสต์ที่มี id { $quest }
admin-quest-unknown-main = ไม่มีเควสต์หลักที่มี id { $main }
admin-quest-blocked = เควสต์หลัก { $main } เริ่มบนเซิร์ฟเวอร์นี้ไม่ได้ ({ $reasons }) เพิ่ม force เพื่อรับอยู่ดี
admin-quest-exists = เควสต์ { $quest } อยู่ในรายการเควสต์แล้ว
admin-quest-not-live = เควสต์ { $quest } ไม่ได้ดำเนินอยู่ จึงทำให้สำเร็จไม่ได้
admin-quest-main-never-started = เควสต์หลัก { $main } ไม่เคยเริ่ม
admin-quest-main-ended = เควสต์หลัก { $main } จบแล้ว
admin-quest-conds-not-met = เงื่อนไขการรับเควสต์ { $quest } ไม่เป็นจริง
admin-quest-start-rolled-back = เควสต์ { $quest } ย้อนกลับตอนเริ่ม จะลองอีกครั้งเมื่อเข้าฉาก
admin-quest-single-mode = เควสต์ { $quest } ทำได้เฉพาะนอกโหมดเล่นหลายคน ออกจากโหมดเล่นหลายคนแล้วลองอีกครั้ง
admin-quest-main-done = เควสต์หลัก { $main } สำเร็จแล้วและไม่วนซ้ำ
admin-quest-coop-point = เควสต์ { $quest } ไม่ได้อยู่ใต้จุดเล่นหลายคนปัจจุบัน
admin-quest-not-rewind = เควสต์ { $quest } ไม่ใช่ขั้นย้อนกลับ
admin-quest-no-content = เควสต์ { $quest } ไม่มีเนื้อหา { $index } รายการนั้นมี { $len } รายการ
admin-quest-settled = เควสต์ { $quest } กลายเป็น { $state } เองตอนเริ่ม
admin-quest-block-no-steps = ไม่มีขั้นใดเลย
admin-quest-block-no-accept-data = ขั้น { $quest } ไม่มีข้อมูลการรับ
admin-quest-block-no-finish-data = ขั้น { $quest } ไม่มีข้อมูลการสำเร็จ
admin-quest-block-no-exhibition-data = นิทรรศการ { $id } ไม่มีข้อมูล
admin-quest-block-unknown-type = เซิร์ฟเวอร์นี้อ่าน { $name } ไม่ได้
admin-quest-block-unsupported = เซิร์ฟเวอร์นี้ไม่รัน { $handler }
admin-quest-block-needs-plugin = { $handler } ต้องใช้ปลั๊กอิน { $plugin }
admin-quest-block-holds-player = ขั้นตอน { $quest } ไม่มีข้อมูลการรับ และขั้นตอนก่อนหน้าล็อกบางอย่างไว้โดยไม่ปลดคืน
admin-quest-accepted = รับเควสต์ { $quest } แล้ว
admin-quest-rewind-no-row = เควสต์ { $quest } เป็นขั้นย้อนกลับที่ไม่มีแถวการรับ การล็อกอินใหม่หรือการย้อนกลับจึงทำให้หายไป
admin-quest-rewind-conds-fail = เควสต์ { $quest } เป็นขั้นย้อนกลับที่เงื่อนไขการรับไม่เป็นจริง การล็อกอินใหม่หรือการย้อนกลับจึงทำให้หายไป
admin-quest-finished = ทำเควสต์ { $quest } สำเร็จแล้ว
admin-quest-not-running-fail = เควสต์ { $quest } ไม่ได้ดำเนินอยู่ จึงทำให้ล้มเหลวไม่ได้
admin-quest-failed = ทำให้เควสต์ { $quest } ล้มเหลวแล้ว
admin-quest-main-cleared = ล้างเควสต์หลัก { $main } แล้ว
admin-quest-main-finished = ทำเควสต์หลัก { $main } สำเร็จแล้ว
admin-quest-main-already-finished = เควสต์หลัก { $main } สำเร็จไปแล้ว
admin-quest-main-not-finished = เควสต์หลัก { $main } ไม่สำเร็จ เพราะมีขั้นหนึ่งปฏิเสธการรับหรือการสำเร็จ
admin-quest-main-ended-rollback = เควสต์หลัก { $main } จบแล้ว มีเพียง quest clear ที่เริ่มใหม่ได้
admin-quest-main-rolled-back = ย้อนกลับเควสต์หลัก { $main } แล้ว
admin-quest-main-rolled-back-dropped = ย้อนกลับเควสต์หลัก { $main } แล้วทิ้งไป เพราะไม่มีขั้นใดถูกรับอีก
admin-quest-bad-action = การดำเนินการเควสต์ต้องเป็น accept, finish, fail, clear, finish-parent, rollback, var, global, state หรือ content
admin-quest-bad-state = สถานะเควสต์ต้องเป็น unstarted, running, finished หรือ failed
admin-quest-not-running-state = เควสต์ { $quest } ไม่ได้ดำเนินอยู่ จึงตั้งเป็น { $state } ไม่ได้
admin-quest-state-set = ตั้งเควสต์ { $quest } เป็น { $state } แล้ว
admin-quest-bad-list = รายการเนื้อหาต้องเป็น finish หรือ fail
admin-quest-negative-progress = ความคืบหน้าต้องเป็น 0 ขึ้นไป ไม่ใช่ { $value }
admin-quest-not-running-progress = เควสต์ { $quest } ไม่ได้ดำเนินอยู่ จึงตั้งความคืบหน้าไม่ได้
admin-quest-no-list-content = เควสต์ { $quest } ไม่มีเนื้อหา { $list } { $index } รายการ { $list } ของเควสต์มี { $len } รายการ
admin-quest-content-set = ตั้งเนื้อหา { $list } { $index } ของเควสต์ { $quest } เป็น { $progress } แล้ว
admin-quest-no-var = เควสต์หลัก { $main } ไม่มีตัวแปรเควสต์ { $index }
admin-quest-var-set = ตั้งตัวแปรเควสต์ { $index } ของเควสต์หลัก { $main } เป็น { $value } แล้ว
admin-quest-unknown-global = ไม่มีตัวแปรส่วนกลางของเควสต์ที่มี id { $key }
admin-quest-global-set = ตั้งตัวแปรส่วนกลางของเควสต์ { $key } เป็น { $value } แล้ว
