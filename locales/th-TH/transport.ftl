### Machine draft. Review it in Crowdin before trusting it.

## Admin errors, the reply to a request that did not run

transport-admin-permission-denied = คุณไม่มีสิทธิ์ { $node } ที่คำขอนี้ต้องใช้
transport-admin-player-offline = ผู้เล่น { $uid } ออฟไลน์อยู่ คำสั่งนี้ต้องใช้ผู้เล่นที่ออนไลน์
# $what is a kind and an id, such as "player 100000002" or "account 7".
transport-admin-not-found = ไม่มี { $what }
# $retcode is the game's code and name, such as "retcode -1, RET_FAIL".
transport-admin-rejected = เกมปฏิเสธคำขอ ({ $retcode })
transport-admin-not-here = เซิร์ฟเวอร์เกมนี้ไม่ได้ถือผู้เล่นนั้น ลองอีกครั้ง
transport-admin-wrong-server = คำขอนี้ไม่ได้ทำงานบนเซิร์ฟเวอร์นี้
# $what names a server kind, such as "gate" or "node or dbgate".
transport-admin-unavailable = { $what } ใช้งานไม่ได้ ลองอีกครั้งภายหลัง
# $what names a server kind or "command".
transport-admin-timeout = { $what } ไม่ตอบกลับทันเวลา ลองอีกครั้งภายหลัง
transport-admin-internal = เซิร์ฟเวอร์ทำคำขอไม่สำเร็จ: { $what }
