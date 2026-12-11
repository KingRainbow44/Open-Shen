### Machine draft translated from en-US; review it in Crowdin.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = Bu oyun sunucusunda { $command } adlı bir komut yok.
admin-out-of-bounds = { $what } { $min } ile { $max } arasında olmalıdır.
admin-bound-count = Sayı
admin-bound-ahead = İleri mesafe
admin-bound-level = Seviye
admin-unknown-prop = { $prop } adlı bir oyuncu özelliği yok.
admin-wrong-server = Bu işlem bir oyun sunucusunda çalışmaz.
admin-spawn-failed = { $count } oluşturmadan { $nth }. başarısız oldu, bu yüzden hiçbiri tutulmadı: { $error }.
admin-spawn-unknown-kind = oluşturma türü { $kind } bilinmiyor

admin-gave = Oyuncu { $uid } için { $item } eşyasından { $count } adet verildi.
admin-gave-capped = Oyuncu { $uid } için { $item } eşyasından { $count } adet verildi. Bir sınır nedeniyle { $cut } adet daha verilmedi.
admin-teleport-unreachable-home = Sahne { $scene }, oyuncu { $owner } kullanıcısının evinde; ışınlanma oraya ulaşamaz.
admin-teleport-unreachable-world = Sahne { $scene }, oyuncu { $owner } kullanıcısının dünyasında; ışınlanma oraya ulaşamaz.
admin-teleported-born = Oyuncu { $uid }, sahne { $scene } doğuş noktasına ışınlandı.
admin-teleported = Oyuncu { $uid }, sahne { $scene } içinde ({ $x }, { $y }, { $z }) konumuna ışınlandı.
admin-teleport-target-away = Oyuncu { $target } çevrim dışı ya da başka bir oyun sunucusunda, bu yüzden oyuncu { $uid } yanına ışınlanamaz.
admin-teleport-target-loading = Oyuncu { $target } hâlâ bir sahneye yükleniyor, bu yüzden oyuncu { $uid } henüz yanına ışınlanamaz. Biraz sonra tekrar deneyin.
admin-teleport-target-no-spot = Oyuncu { $target } için sunucunun okuyabildiği bir konum yok, bu yüzden oyuncu { $uid } yanına ışınlanamaz.
admin-spawned-monster = Canavar { $id } için { $count } adet oluşturuldu.
admin-spawned-gadget = Aygıt { $id } için { $count } adet oluşturuldu.
admin-prop-set = Oyuncu { $uid } için { $prop } değeri { $value } olarak ayarlandı.
admin-godmode-on = Oyuncu { $uid }: karakterler artık hasar almıyor.
admin-godmode-off = Oyuncu { $uid }: karakterler yeniden hasar alıyor.
admin-healed = { $avatars } karakter iyileştirildi.
admin-map-unlocked = { $points } nokta, { $areas } bölge ve { $map-areas } harita bölgesi açıldı.
admin-map-bad-category = Harita kategorisi all, waypoints, statues, domains veya world olmalıdır.
admin-product-bad-kind = Ürün türü mcoin, card veya battle-pass olmalıdır.
admin-product-battle-pass = Oyuncu { $uid } için ücretli Savaş Bileti verildi.
admin-product-mcoin = Oyuncu { $uid } için Başlangıç Kristali ürünü { $product } verildi.
admin-product-card = Oyuncu { $uid } için kart ürünü { $product } verildi.
admin-product-no-shop = Bu oyun sunucusu mağaza olmadan derlendi, bu yüzden ürün vermez.
admin-world-failed = komut dünyada başarısız oldu
admin-quest-report-stopped = görev raporu yanıt vermeden durdu

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = ID'si { $quest } olan bir görev yok.
admin-quest-unknown-main = ID'si { $main } olan bir ana görev yok.
admin-quest-blocked = Ana görev { $main } bu sunucuda başlayamaz ({ $reasons }). Yine de kabul etmek için force ekleyin.
admin-quest-exists = Görev { $quest } zaten görev günlüğünde.
admin-quest-not-live = Görev { $quest } çalışmıyor, bu yüzden bitirilemez.
admin-quest-main-never-started = Ana görev { $main } hiç başlatılmadı.
admin-quest-main-ended = Ana görev { $main } sona erdi.
admin-quest-conds-not-met = Görev { $quest } için kabul koşulları sağlanmıyor.
admin-quest-start-rolled-back = Görev { $quest } başlarken geri alındı; bir sahneye girişte yeniden denenecek.
admin-quest-single-mode = Görev { $quest } yalnızca Eşli Mod dışında çalışır. Eşli Mod'dan çıkıp tekrar deneyin.
admin-quest-main-done = Ana görev { $main } zaten bitti ve tekrarlanmaz.
admin-quest-coop-point = Görev { $quest } geçerli Eşli Mod noktasının altında değil.
admin-quest-not-rewind = Görev { $quest } bir geri sarma adımı değil.
admin-quest-no-content = Görev { $quest } için { $index } numaralı içerik yok; o liste { $len } öğe tutuyor.
admin-quest-settled = Görev { $quest } başlarken kendiliğinden { $state } durumuna geçti.
admin-quest-block-no-steps = hiç adımı yok
admin-quest-block-no-accept-data = adım { $quest } için kabul verisi yok
admin-quest-block-no-finish-data = adım { $quest } için bitirme verisi yok
admin-quest-block-no-exhibition-data = sergi { $id } için veri yok
admin-quest-block-unknown-type = bu sunucu { $name } okuyamıyor
admin-quest-block-unsupported = bu sunucu { $handler } çalıştırmıyor
admin-quest-block-needs-plugin = { $handler } için { $plugin } eklentisi gerekiyor
admin-quest-accepted = Görev { $quest } kabul edildi.
admin-quest-rewind-no-row = Görev { $quest } kabul satırı olmayan bir geri sarma adımı, bu yüzden yeniden giriş veya geri alma onu düşürür.
admin-quest-rewind-conds-fail = Görev { $quest } kabul koşulları sağlanmayan bir geri sarma adımı, bu yüzden yeniden giriş veya geri alma onu düşürür.
admin-quest-finished = Görev { $quest } bitirildi.
admin-quest-not-running-fail = Görev { $quest } çalışmıyor, bu yüzden başarısız sayılamaz.
admin-quest-failed = Görev { $quest } başarısız sayıldı.
admin-quest-main-cleared = Ana görev { $main } temizlendi.
admin-quest-main-finished = Ana görev { $main } bitirildi.
admin-quest-main-already-finished = Ana görev { $main } zaten bitmişti.
admin-quest-main-not-finished = Ana görev { $main } bitmedi, çünkü bir adım kabulü veya bitirmeyi reddetti.
admin-quest-main-ended-rollback = Ana görev { $main } sona erdi, bu yüzden onu yalnızca quest clear yeniden başlatır.
admin-quest-main-rolled-back = Ana görev { $main } geri alındı.
admin-quest-main-rolled-back-dropped = Ana görev { $main } geri alındı, ardından düşürüldü, çünkü hiçbir adım yeniden kabul edilmedi.
admin-quest-bad-action = Görev eylemi accept, finish, fail, clear, finish-parent, rollback, var, global, state veya content olmalıdır.
admin-quest-bad-state = Görev durumu unstarted, running, finished veya failed olmalıdır.
admin-quest-not-running-state = Görev { $quest } çalışmıyor, bu yüzden { $state } durumuna ayarlanamaz.
admin-quest-state-set = Görev { $quest } { $state } durumuna ayarlandı.
admin-quest-bad-list = İçerik listesi finish veya fail olmalıdır.
admin-quest-negative-progress = İlerleme { $value } değil, 0 veya daha fazla olmalıdır.
admin-quest-not-running-progress = Görev { $quest } çalışmıyor, bu yüzden ilerlemesi ayarlanamaz.
admin-quest-no-list-content = Görev { $quest } için { $list } içeriği { $index } yok; { $list } listesi { $len } öğe tutuyor.
admin-quest-content-set = Görev { $quest } için { $list } içeriği { $index }, { $progress } olarak ayarlandı.
admin-quest-no-var = Ana görev { $main } için { $index } numaralı görev değişkeni yok.
admin-quest-var-set = Ana görev { $main } için görev değişkeni { $index }, { $value } olarak ayarlandı.
admin-quest-unknown-global = ID'si { $key } olan bir genel görev değişkeni yok.
admin-quest-global-set = Genel görev değişkeni { $key }, { $value } olarak ayarlandı.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Belirteç eksik veya geçersiz. Bearer belirteci olarak [[admin.tokens]] içindeki belirteçlerden birini gönderin.
admin-server-permission-denied = Bu isteğin gerektirdiği { $node } iznine sahip değilsiniz.
admin-server-region-needed = Bu istek bir bölge gerektiriyor. Bir bölge belirtin.
admin-server-bad-region = { $region } bir bölge adı değil. Bölge adı en fazla { $max } küçük harf, rakam ve alt çizgiden oluşur, bir harfle başlar ve "global" değildir.
admin-server-no-op = İstek hiçbir işlem belirtmiyor.
admin-server-spawn-kind = Oluşturma için bir canavar veya aygıt türü gerekir.
admin-server-product-kind = Ürün türü MCOIN, CARD veya BATTLE_PASS olmalıdır.
admin-server-map-category = Harita kategorisi CATEGORY_ALL, WAYPOINTS, STATUES, DOMAINS veya WORLD olmalıdır.
admin-server-force-finish = Force yalnızca görev kabulünde geçerlidir. İstekten force kaldırın.
admin-server-quest-action = Görev isteği bir accept veya finish eylemi gerektirir.
admin-server-audit-kind = Denetim sonucu bir takma ad veya imza türü gerektirir.
admin-server-rename-reason = Ad sıfırlama bir IP kara listesi, görev denetimi veya etkin bir neden gerektirir.
admin-server-bad-server-kind = { $kind } adlı bir sunucu türü yok. Türler: { $kinds }.
admin-server-export-format = Dışa aktarım { $format } biçiminde, ama bu sunucu { $wanted } biçimini okuyor. Oyuncuyu { $wanted } biçiminde yazan bir sunucudan yeniden dışa aktarın.
admin-server-bad-ip = { $ip } bir IP adresi değil. 203.0.113.7 gibi bir IPv4 veya IPv6 adresi yazın.
