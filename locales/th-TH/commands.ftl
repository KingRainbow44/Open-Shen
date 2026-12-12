### Machine draft. Review it in Crowdin before trusting it.

## Built-in commands

commands-help-summary = แสดงรายการคำสั่งที่คุณเรียกใช้ได้ หรืออธิบายคำสั่งหนึ่ง
commands-target-summary = จดจำเป้าหมายสำหรับคำสั่งถัดไป หรือลืมเป้าหมายนั้น

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest } หรือ { $last }
commands-list-and = { $rest } และ { $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {", "}
commands-did-you-mean = คุณหมายถึง { $names } หรือเปล่า?
commands-type-help = พิมพ์ help เพื่อดูรายการคำสั่ง
commands-usage = วิธีใช้:
commands-expected-parameter = พารามิเตอร์แบบระบุชื่อ
commands-and-more = { $shown } และอีก { $more } รายการ
commands-none = ไม่มี
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = ส่วนที่เหลือของคำตอบนี้ถูกตัดที่ข้อความที่ { $messages }

## Parse errors

commands-error-unclosed-quote = เครื่องหมายคำพูดที่เริ่มตรงนี้ไม่ได้ปิด
commands-error-unknown-command = ไม่มีคำสั่งชื่อ "{ $name }"
commands-error-expected = ต้องการ{ $expected } แต่ได้รับ "{ $got }"
commands-error-expected-at-end = ต้องการ{ $expected }ที่ท้ายบรรทัด
commands-error-missing-target = คำสั่งนี้ต้องมีเป้าหมาย พิมพ์ @s, uid หรือชื่อเล่น หรือจดจำเป้าหมายด้วย target
commands-error-not-a-number = { $name } ต้องเป็นจำนวนเต็ม แต่ได้รับ "{ $got }"
commands-error-not-a-float = { $name } ต้องเป็นตัวเลข แต่ได้รับ "{ $got }"
commands-error-not-a-duration = { $name } ต้องเป็นระยะเวลา เช่น { $examples } แต่ได้รับ "{ $got }"
commands-error-duration-too-long = "{ $got }" ยาวเกินกว่าที่อนุญาต { $max } วินาที
commands-error-out-of-range = { $name } ต้องอยู่ระหว่าง { $min } ถึง { $max } แต่ได้รับ { $got }
commands-error-unknown-choice = "{ $got }" ไม่ใช่{ $name }ที่ถูกต้อง
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = "{ $got }" ไม่ใช่ id ของ{ $noun }ที่ถูกต้อง
commands-error-no-such-id = ไม่มี{ $noun }ที่มี id { $id }
commands-error-no-such-name = ไม่มี{ $noun }ชื่อ "{ $name }"
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = "{ $name }" ตรงกับ{ $things } { $count } รายการ: { $candidates } พิมพ์ id แทน
commands-error-bad-selector = "{ $got }" ไม่ใช่เป้าหมาย พิมพ์ @s, @a, @w, @<uid>, uid หรือชื่อเล่น
commands-error-self-needs-player = มีเพียงผู้เล่นที่ใช้ @s เป็นเป้าหมายได้ พิมพ์ uid หรือชื่อเล่นแทน
commands-error-unknown-uid = ไม่มีผู้เล่นที่รู้จักซึ่งมี uid { $uid } เขียน @{ $uid } เพื่อใช้เป็นเป้าหมายอยู่ดี
commands-error-ambiguous-target = "{ $word }" อ่านได้ทั้งเป็นเป้าหมายและเป็น <{ $argument }> ของเป้าหมายที่จดจำไว้ เขียนเป้าหมายเป็น @<uid> หรือ @s
commands-error-target-past-unknown = เซิร์ฟเวอร์นี้อ่าน <{ $name }> ไม่ได้ จึงหาเป้าหมายในบรรทัดนี้ไม่ได้ ระบุเป้าหมายด้วย target หรือเป้าหมายของคำขอ และนำออกจากบรรทัด
commands-error-player-past-unknown = "{ $word }" อยู่หลัง <{ $name }> ซึ่งเซิร์ฟเวอร์นี้อ่านไม่ได้ จึงเป็นเป้าหมายไม่ได้ ใส่เครื่องหมายคำพูดหากไม่ใช่ผู้เล่น หรือนำออกแล้วระบุเป้าหมายด้วย target หรือเป้าหมายของคำขอ
commands-error-bad-uid = "{ $got }" ไม่ใช่ uid ที่ถูกต้อง
commands-error-no-such-player = ไม่มีผู้เล่นออนไลน์ชื่อ "{ $name }"
commands-error-ambiguous-player = "{ $name }" ตรงกับผู้เล่นออนไลน์ { $count } คน: { $uids } พิมพ์ uid แทน
commands-error-not-a-coordinate = { $axis } ต้องเป็นพิกัด เช่น 120, ~ หรือ ~-5 แต่ได้รับ "{ $got }"
commands-error-short-position = ตำแหน่งคือผู้เล่นหนึ่งคนหรือพิกัดสามค่า x y z แต่ได้รับพิกัด { $got } ค่า
commands-error-many-as-position = "{ $got }" หมายถึงผู้เล่นมากกว่าหนึ่งคน แต่ตำแหน่งหมายถึงได้เพียงคนเดียว พิมพ์ @<uid> หรือชื่อเล่น
commands-error-scene-after-player = ฉากตามหลังได้เฉพาะพิกัดสามค่า x y z ดังนั้น "{ $got }" จึงตามหลังผู้เล่นไม่ได้
commands-error-too-long = { $name } ยาว { $chars } ตัวอักษร เกินขีดจำกัด { $max }
commands-error-too-few = { $name } ต้องมีอย่างน้อย { $min } ค่า แต่ได้รับ { $got } ค่า
commands-error-incomplete = คำสั่งไม่สมบูรณ์
commands-error-unexpected = คำสั่งควรจบก่อน "{ $got }"
commands-error-unknown-parameter = ไม่มีพารามิเตอร์ชื่อ "{ $got }" คำสั่งนี้รับ { $params }
commands-error-parameter-shaped = "{ $got }" จะถูกอ่านเป็นพารามิเตอร์แบบระบุชื่อ หากต้องการใช้เป็น <{ $name }> ให้ใส่เครื่องหมายคำพูด
commands-error-not-one-word = อ่าน { $name } จากคำเดียวไม่ได้
commands-error-repeated-parameter = พารามิเตอร์ { $name } ถูกระบุสองครั้ง เป็น "{ $first }" และ "{ $second }"
commands-error-no-such-page = ไม่มีหน้า { $page } พิมพ์ help { $pages } เพื่อดูหน้าสุดท้าย

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = ตำแหน่งที่มี ~ เริ่มจากตำแหน่งของคุณเอง แต่คอนโซล, CLI และ API ผู้ดูแลไม่มีตำแหน่ง พิมพ์ตำแหน่งเป็น X Y Z
commands-unresolved-unread = อ่านตำแหน่งของคุณสำหรับ ~ ไม่ได้ พิมพ์ตำแหน่งเป็น X Y Z
commands-unresolved-other-scene = ตำแหน่งที่มี ~ อ่านในฉาก { $current } ของคุณ จึงระบุฉาก { $scene } ไม่ได้ นำฉากออก หรือพิมพ์ตำแหน่งเป็น X Y Z
commands-unresolved-too-far = พิกัดที่มี ~ เกินค่าสูงสุดที่พิกัดรองรับได้
commands-unresolved-other-world = ผู้เล่น { $uid } ไม่ได้อยู่ในโลกของคุณ ~ จึงวางตำแหน่งให้ไม่ได้ ใช้ tp @{ $uid } @s เพื่อพาเขามาหาคุณ
commands-unresolved-offline = ผู้เล่น { $uid } ออฟไลน์อยู่ คำสั่งนี้ต้องใช้ผู้เล่นที่ออนไลน์

## A command reading an argument its own tree never gave it

commands-argument-missing = คำสั่งอ่านอาร์กิวเมนต์ { $name } ซึ่งไม่เคยได้รับ
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = คำสั่งอ่านอาร์กิวเมนต์ { $name } เป็น{ $wanted } ซึ่งไม่ใช่
commands-argument-as-int = จำนวนเต็ม
commands-argument-as-u32 = จำนวนเต็มตั้งแต่ 0
commands-argument-as-float = ตัวเลข
commands-argument-as-id = id
commands-argument-as-ids = รายการ id
commands-argument-as-text = ข้อความ
commands-argument-as-words = รายการคำ
commands-argument-as-position = ตำแหน่ง
commands-argument-as-list = รายการ

## Completion hints, shown after <name> in parentheses

commands-hint-range = { $min } ถึง { $max }
commands-hint-float = ตัวเลข
commands-hint-duration-open = { $min } วินาทีขึ้นไป เช่น 90 หรือ 2h
commands-hint-duration = { $min } ถึง { $max } วินาที เช่น 90 หรือ 1m30s
commands-hint-lookup = ชื่อหรือ id ของ{ $noun }
commands-hint-player = @s, @a, @w, uid หรือชื่อเล่น

## Help

commands-help-commands-page = คำสั่ง (หน้า { $page } จาก { $pages })
commands-help-permissions-page = สิทธิ์ (หน้า { $page } จาก { $pages })
commands-help-next-page = พิมพ์ help { $next } เพื่อดูหน้าถัดไป หรือ help <command> เพื่อดูรายละเอียด
commands-help-details = พิมพ์ help <command> เพื่อดูรายละเอียด
commands-help-aliases = ชื่อแทน: { $aliases }
commands-help-showing = แสดง { $shown } จาก { $paths } เส้นทาง
commands-help-narrow = พิมพ์ { $help } <subcommand> เพื่อจำกัดให้แคบลง
commands-help-permission = สิทธิ์: { $node }
commands-help-parameter = พารามิเตอร์:
commands-help-targets-player = ใช้ผู้เล่นเป็นเป้าหมาย ทั้งออนไลน์และออฟไลน์
commands-help-targets-online = ใช้ผู้เล่นที่ออนไลน์เป็นเป้าหมาย

## Running a line

commands-denied = คุณไม่มีสิทธิ์ { $node } ที่คำสั่งนี้ต้องใช้
commands-no-command = ไม่มีคำสั่งชื่อ { $name }
commands-target-set = ตอนนี้คำสั่งมุ่งไปที่ { $player }
commands-target-cleared = คำสั่งไม่ได้มุ่งไปที่ผู้เล่นที่จดจำไว้อีกต่อไป
commands-no-memory = ที่นี่ไม่จดจำเป้าหมาย เพิ่ม @<uid> ในแต่ละบรรทัดแทน
commands-no-world = ผู้ดูแลระบบไม่มีโลกสำหรับ @w จดจำผู้เล่นด้วย target แล้ว @w จะหมายถึงโลกของผู้เล่นนั้น
commands-no-world-typed = ผู้ดูแลระบบไม่มีโลกสำหรับ @w เพิ่ม @<uid> ในบรรทัดแทน
commands-self-needs-player = มีเพียงผู้เล่นที่ใช้ @s เป็นเป้าหมายได้ เพิ่ม @<uid> ในบรรทัดแทน
commands-needs-target = คำสั่งนี้ต้องมีเป้าหมาย เพิ่ม @<uid> ในบรรทัด
commands-needs-target-remember = คำสั่งนี้ต้องมีเป้าหมาย เพิ่ม @<uid> ในบรรทัด หรือจดจำเป้าหมายด้วย target
commands-nobody-online = ไม่มีผู้เล่นออนไลน์
commands-ran = เรียกใช้คำสั่งแล้ว
commands-failed = คำสั่งล้มเหลว

## A line run for several players

commands-fan-ran-all = เรียกใช้คำสั่งกับผู้เล่น { $total } คนแล้ว
commands-fan-ran-some = เรียกใช้คำสั่งกับผู้เล่น { $ran } จาก { $total } คนแล้ว
commands-fan-failed-all = คำสั่งล้มเหลวกับผู้เล่นทั้ง { $total } คน
commands-fan-none-in-time = ไม่มีผู้เล่นยืนยันคำสั่งทันเวลา
commands-fan-late = ผู้เล่น { $uid } ไม่ตอบกลับทันเวลา คำสั่งอาจยังทำงานเสร็จที่นั่น ตรวจสอบก่อนเรียกใช้อีกครั้ง
commands-fan-unsent = คำสั่งหมดเวลาก่อนไปถึงผู้เล่น { $uid } เรียกใช้อีกครั้งสำหรับผู้เล่นนั้น
commands-fan-player = ผู้เล่น { $uid }:
commands-fan-more = ...และอีก { $more } คน

## Permission changes

commands-account-set = ตอนนี้บัญชี { $id } มี { $set }
commands-account-gap = โหนด { $node } ไม่ให้สิทธิ์คำสั่งย่อยใดเลย เพิ่ม { $grant } เพื่อให้สิทธิ์เฉพาะคำสั่งย่อยเหล่านั้น
commands-account-replaced = แทนที่ชุดสิทธิ์ของบัญชี { $count } บัญชีแล้ว

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
   *[other] ด่านสงครามห้วงลึก
}
commands-noun-activity = { $count ->
   *[other] กิจกรรม
}
commands-noun-amusement-stage = { $count ->
   *[other] ด่านสวนสนุก
}
commands-noun-avatar = { $count ->
   *[other] ตัวละคร
}
commands-noun-catchable-monster = { $count ->
   *[other] มอนสเตอร์
}
commands-noun-chess-map = { $count ->
   *[other] แผนที่ Theater Mechanicus
}
commands-noun-daily-task = { $count ->
   *[other] คำขอประจำวัน
}
commands-noun-drop-tag = { $count ->
   *[other] แท็กของดรอป
}
commands-noun-dungeon = { $count ->
   *[other] ดันเจี้ยน
}
commands-noun-effigy2-level = { $count ->
   *[other] ด่านภาพลวง
}
commands-noun-effigy-challenge = { $count ->
   *[other] ความท้าทายภาพลวง
}
commands-noun-expedition-path = { $count ->
   *[other] เส้นทางส่งสำรวจ
}
commands-noun-explore-area = { $count ->
   *[other] พื้นที่สำรวจ
}
commands-noun-fish-bait = { $count ->
   *[other] เหยื่อตกปลา
}
commands-noun-fungus = { $count ->
   *[other] Fungus
}
commands-noun-fungus-cultivate = { $count ->
   *[other] การเลี้ยง Fungus
}
commands-noun-fungus-plot-dungeon = { $count ->
   *[other] ดันเจี้ยนเนื้อเรื่อง Fungus
}
commands-noun-fungus-training-dungeon = { $count ->
   *[other] ดันเจี้ยนฝึก Fungus
}
commands-noun-gadget = { $count ->
   *[other] อุปกรณ์
}
commands-noun-gallery = { $count ->
   *[other] แกลเลอรี
}
commands-noun-gcg-card = { $count ->
   *[other] การ์ด
}
commands-noun-gcg-char = { $count ->
   *[other] การ์ดตัวละคร
}
commands-noun-gcg-guest = { $count ->
   *[other] แขกเกมกลเจ็ดอัจฉริยะ
}
commands-noun-gcg-level = { $count ->
   *[other] ด่านเกมกลเจ็ดอัจฉริยะ
}
commands-noun-group = { $count ->
   *[other] กลุ่ม
}
commands-noun-group-config = { $count ->
   *[other] การตั้งค่ากลุ่ม
}
commands-noun-group-link = { $count ->
   *[other] ลิงก์กลุ่ม
}
commands-noun-group-var = { $count ->
   *[other] ตัวแปรกลุ่ม
}
commands-noun-hide-and-seek-map = { $count ->
   *[other] แผนที่เส้นทางแห่งสายลม
}
commands-noun-home-module = { $count ->
   *[other] โมดูล Serenitea Pot
}
commands-noun-irodori-level = { $count ->
   *[other] ด่านเทศกาล Irodori
}
commands-noun-irodori-theme = { $count ->
   *[other] ธีมเทศกาล Irodori
}
commands-noun-item = { $count ->
   *[other] ไอเทม
}
commands-noun-level-tag = { $count ->
   *[other] แท็กด่าน
}
commands-noun-main-quest = { $count ->
   *[other] เควสต์หลัก
}
commands-noun-monster = { $count ->
   *[other] มอนสเตอร์
}
commands-noun-monster-affix = { $count ->
   *[other] คุณสมบัติพิเศษมอนสเตอร์
}
commands-noun-mp-play = { $count ->
   *[other] การเล่นหลายคน
}
commands-noun-open-state = { $count ->
   *[other] สถานะการเปิด
}
commands-noun-point = { $count ->
   *[other] จุด
}
commands-noun-product-card = { $count ->
   *[other] สินค้า Blessing of the Welkin Moon
}
commands-noun-product-mcoin = { $count ->
   *[other] สินค้า Genesis Crystal
}
commands-noun-quest = { $count ->
   *[other] เควสต์
}
commands-noun-rand-task = { $count ->
   *[other] ภารกิจสุ่ม
}
commands-noun-ranked-gallery = { $count ->
   *[other] แกลเลอรีแรงก์
}
commands-noun-running-quest = { $count ->
   *[other] เควสต์
}
commands-noun-scene = { $count ->
   *[other] ฉาก
}
commands-noun-server-buff = { $count ->
   *[other] บัฟเซิร์ฟเวอร์
}
commands-noun-slab-dungeon = { $count ->
   *[other] ดันเจี้ยนแผ่นศิลา
}
commands-noun-spawnable-gadget = { $count ->
   *[other] อุปกรณ์
}
commands-noun-suite = { $count ->
   *[other] ชุด
}
commands-noun-talk = { $count ->
   *[other] บทสนทนา
}
commands-noun-vintage-hunt = { $count ->
   *[other] การล่าวินเทจ
}
commands-noun-unknown = { $count ->
   *[other] ค่า
}
