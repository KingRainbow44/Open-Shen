### Machine draft. Review it in Crowdin before trusting it.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = ไม่มีโทเคนหรือโทเคนไม่ถูกต้อง ส่งโทเคนหนึ่งจาก [[admin.tokens]] เป็น bearer token
admin-server-bad-operator-token = โทเคนผู้ดูแลไม่ใช่ id บัญชีและโทเคนเข้าสู่ระบบ ให้รัน open-shen-cli login อีกครั้ง
admin-server-permission-denied = คุณไม่มีสิทธิ์ { $node } ที่คำขอนี้ต้องใช้
admin-server-region-needed = คำขอนี้ต้องระบุภูมิภาค ระบุมาหนึ่งภูมิภาค
admin-server-bad-region = { $region } ไม่ใช่ชื่อภูมิภาค ชื่อภูมิภาคมีได้สูงสุด { $max } ตัว ประกอบด้วยอักษรตัวพิมพ์เล็ก ตัวเลข และขีดล่าง ขึ้นต้นด้วยตัวอักษร และต้องไม่ใช่ "global"
admin-server-no-op = คำขอไม่ได้ระบุการดำเนินการ
admin-server-spawn-kind = การเสกต้องระบุชนิดมอนสเตอร์หรืออุปกรณ์
admin-server-product-kind = ชนิดสินค้าต้องเป็น MCOIN, CARD หรือ BATTLE_PASS
admin-server-map-category = หมวดแผนที่ต้องเป็น CATEGORY_ALL, WAYPOINTS, STATUES, DOMAINS หรือ WORLD
admin-server-force-finish = force ใช้ได้กับการรับเควสต์เท่านั้น นำ force ออกจากคำขอ
admin-server-quest-action = คำขอเควสต์ต้องมีการดำเนินการ accept หรือ finish
admin-server-audit-kind = ผลการตรวจสอบต้องระบุชนิดเป็นชื่อเล่นหรือลายเซ็น
admin-server-rename-reason = การรีเซ็ตชื่อต้องมีเหตุผลเป็นบัญชีดำ IP, การตรวจสอบเควสต์ หรือเหตุผลโดยตรง
admin-server-bad-server-kind = ไม่มีชนิดเซิร์ฟเวอร์ชื่อ { $kind } ชนิดที่มีคือ { $kinds }
admin-server-export-format = ไฟล์ส่งออกอยู่ในรูปแบบ { $format } แต่เซิร์ฟเวอร์นี้อ่านรูปแบบ { $wanted } ส่งออกผู้เล่นใหม่จากเซิร์ฟเวอร์ที่เขียนรูปแบบ { $wanted }
admin-server-bad-ip = { $ip } ไม่ใช่ที่อยู่ IP เขียนที่อยู่ IPv4 หรือ IPv6 เช่น 203.0.113.7
admin-server-plugin-message-size = ข้อความปลั๊กอินมีช่องได้ไม่เกิน { $channel } ไบต์ และเนื้อหาไม่เกิน { $payload } ไบต์ ส่งข้อความที่สั้นกว่านี้
