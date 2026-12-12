### Machine draft. Review it in Crowdin before trusting it.

## Built-in commands

commands-help-summary = Çalıştırabileceğiniz komutları listeler veya birini açıklar.
commands-target-summary = Sonraki komutlar için bir hedef hatırlar veya onu unutur.

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest } veya { $last }
commands-list-and = { $rest } ve { $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {", "}
commands-did-you-mean = Şunu mu demek istediniz: { $names }?
commands-type-help = Komutları listelemek için help yazın.
commands-usage = Kullanım:
commands-expected-parameter = adlandırılmış bir parametre
commands-and-more = { $shown } ve { $more } tane daha
commands-none = yok
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = Bu yanıtın geri kalanı { $messages } mesajdan sonra kesildi.

## Parse errors

commands-error-unclosed-quote = Burada başlayan tırnak hiç kapatılmıyor.
commands-error-unknown-command = "{ $name }" adlı bir komut yok.
commands-error-expected = Beklenen: { $expected }, ama "{ $got }" geldi.
commands-error-expected-at-end = Satırın sonunda beklenen: { $expected }.
commands-error-missing-target = Bu komut bir hedef gerektiriyor. @s, bir uid veya bir takma ad yazın ya da target ile bir hedef hatırlayın.
commands-error-not-a-number = { $name } için bir tam sayı bekleniyordu, ama "{ $got }" geldi.
commands-error-not-a-float = { $name } için bir sayı bekleniyordu, ama "{ $got }" geldi.
commands-error-not-a-duration = { $name } için { $examples } gibi bir süre bekleniyordu, ama "{ $got }" geldi.
commands-error-duration-too-long = "{ $got }", izin verilen { $max } saniyeden uzun.
commands-error-out-of-range = { $name } { $min } ile { $max } arasında olmalı, ama { $got } geldi.
commands-error-unknown-choice = "{ $got }" geçerli bir { $name } değil.
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = "{ $got }" geçerli bir { $noun } ID'si değil.
commands-error-no-such-id = ID'si { $id } olan bir { $noun } yok.
commands-error-no-such-name = "{ $name }" adında bir { $noun } yok.
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = "{ $name }" { $count } { $things } ile eşleşiyor: { $candidates }. ID'yi yazın.
commands-error-bad-selector = "{ $got }" bir hedef değil. @s, @a, @w, @<uid>, bir uid veya bir takma ad yazın.
commands-error-self-needs-player = Yalnızca bir oyuncu @s hedefleyebilir. Bunun yerine bir uid veya bir takma ad yazın.
commands-error-unknown-uid = uid'i { $uid } olan bilinen bir oyuncu yok. Yine de hedeflemek için @{ $uid } yazın.
commands-error-ambiguous-target = "{ $word }" hem hedef hem de hatırlanan hedef için <{ $argument }> olarak okunuyor. Hedefi @<uid> veya @s olarak yazın.
commands-error-target-past-unknown = Bu sunucu <{ $name }> okuyamıyor, bu yüzden bu satırdaki hedefi bulamıyor. Hedefi target ile veya isteğin hedefiyle belirtin ve satırdan çıkarın.
commands-error-player-past-unknown = "{ $word }", bu sunucunun okuyamadığı <{ $name }> sonrasında geliyor, bu yüzden hedef olamaz. Bir oyuncu değilse tırnak içine alın ya da çıkarıp hedefi target ile veya isteğin hedefiyle belirtin.
commands-error-bad-uid = "{ $got }" geçerli bir uid değil.
commands-error-no-such-player = "{ $name }" adında çevrim içi bir oyuncu yok.
commands-error-ambiguous-player = "{ $name }" { $count } çevrim içi oyuncuyla eşleşiyor: { $uids }. Bunun yerine uid'i yazın.
commands-error-not-a-coordinate = { $axis } için 120, ~ veya ~-5 gibi bir koordinat bekleniyordu, ama "{ $got }" geldi.
commands-error-short-position = Bir konum bir oyuncu veya üç koordinattır (x y z), ama { $got } koordinat geldi.
commands-error-many-as-position = "{ $got }" birden fazla oyuncuyu belirtiyor, bir konum ise tek bir oyuncuyu belirtir. @<uid> veya bir takma ad yazın.
commands-error-scene-after-player = Bir sahne yalnızca üç koordinattan (x y z) sonra gelebilir, bu yüzden "{ $got }" bir oyuncudan sonra gelemez.
commands-error-too-long = { $name } { $chars } karakter uzunluğunda, { $max } sınırını aşıyor.
commands-error-too-few = { $name } en az { $min } değer gerektiriyor, ama { $got } geldi.
commands-error-incomplete = Komut eksik.
commands-error-unexpected = Komut "{ $got }" öncesinde bitiyor.
commands-error-unknown-parameter = "{ $got }" adlı bir parametre yok. Bu komut şunları alır: { $params }.
commands-error-parameter-shaped = "{ $got }" adlandırılmış bir parametre olarak okunuyor. <{ $name }> olarak kullanmak için tırnak içine alın.
commands-error-not-one-word = { $name } tek bir kelimeden okunamaz.
commands-error-repeated-parameter = { $name } parametresi iki kez verildi: "{ $first }" ve "{ $second }".
commands-error-no-such-page = Sayfa { $page } yok. Son sayfa için help { $pages } yazın.

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = ~ içeren bir konum sizin konumunuzdan başlar; konsolun, CLI'ın ve yönetim API'sinin konumu yoktur. Konumu X Y Z olarak yazın.
commands-unresolved-unread = ~ için konumunuz okunamadı. Konumu X Y Z olarak yazın.
commands-unresolved-other-scene = ~ içeren bir konum, bulunduğunuz sahne { $current } içinde okunur, bu yüzden sahne { $scene } belirtemez. Sahneyi çıkarın veya konumu X Y Z olarak yazın.
commands-unresolved-too-far = ~ içeren bir koordinat, bir koordinatın tutabileceği en büyük değeri aşıyor.
commands-unresolved-other-world = Oyuncu { $uid } sizin dünyanızda değil, bu yüzden ~ onu yerleştiremez. Onu yanınıza getirmek için tp @{ $uid } @s kullanın.
commands-unresolved-offline = Oyuncu { $uid } çevrim dışı. Bu komut çevrim içi bir oyuncu gerektirir.

## A command reading an argument its own tree never gave it

commands-argument-missing = Komut, hiç almadığı { $name } argümanını okudu.
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = Komut { $name } argümanını { $wanted } olarak okudu, ama öyle değil.
commands-argument-as-int = bir tam sayı
commands-argument-as-u32 = 0'dan başlayan bir tam sayı
commands-argument-as-float = bir sayı
commands-argument-as-id = bir ID
commands-argument-as-ids = bir ID listesi
commands-argument-as-text = metin
commands-argument-as-words = bir kelime listesi
commands-argument-as-position = bir konum
commands-argument-as-list = bir liste

## Completion hints, shown after <name> in parentheses

commands-hint-range = { $min } ile { $max } arası
commands-hint-float = bir sayı
commands-hint-duration-open = { $min } saniye veya daha fazla, örneğin 90 veya 2h
commands-hint-duration = { $min } ile { $max } saniye arası, örneğin 90 veya 1m30s
commands-hint-lookup = { $noun } adı veya ID'si
commands-hint-player = @s, @a, @w, bir uid veya bir takma ad

## Help

commands-help-commands-page = Komutlar (sayfa { $page } / { $pages })
commands-help-permissions-page = İzinler (sayfa { $page } / { $pages })
commands-help-next-page = Sonraki sayfa için help { $next }, ayrıntılar için help <command> yazın.
commands-help-details = Ayrıntılar için help <command> yazın.
commands-help-aliases = Takma adlar: { $aliases }.
commands-help-showing = { $paths } yoldan { $shown } tanesi gösteriliyor.
commands-help-narrow = Daraltmak için { $help } <subcommand> yazın.
commands-help-permission = İzin: { $node }
commands-help-parameter = Parametre:
commands-help-targets-player = Çevrim içi veya çevrim dışı bir oyuncuyu hedefler.
commands-help-targets-online = Çevrim içi bir oyuncuyu hedefler.

## Running a line

commands-denied = Bu komutun gerektirdiği { $node } iznine sahip değilsiniz.
commands-no-command = { $name } adlı bir komut yok.
commands-target-set = Komutlar artık { $player } hedefini alıyor.
commands-target-cleared = Komutlar artık hatırlanan bir oyuncuyu hedeflemiyor.
commands-no-memory = Burada hiçbir şey bir hedefi hatırlamıyor. Bunun yerine her satıra @<uid> ekleyin.
commands-no-world = Bir operatörün @w için bir dünyası yok. target ile bir oyuncu hatırlayın, o zaman @w onun dünyası olur.
commands-no-world-typed = Bir operatörün @w için bir dünyası yok. Bunun yerine satıra @<uid> ekleyin.
commands-self-needs-player = Yalnızca bir oyuncu @s hedefleyebilir. Bunun yerine satıra @<uid> ekleyin.
commands-needs-target = Bu komut bir hedef gerektiriyor. Satıra @<uid> ekleyin.
commands-needs-target-remember = Bu komut bir hedef gerektiriyor. Satıra @<uid> ekleyin veya target ile bir hedef hatırlayın.
commands-nobody-online = Çevrim içi oyuncu yok.
commands-ran = Komut çalıştı.
commands-failed = Komut başarısız oldu.

## A line run for several players

commands-fan-ran-all = Komut { $total } oyuncu için çalıştı.
commands-fan-ran-some = Komut { $total } oyuncudan { $ran } tanesi için çalıştı.
commands-fan-failed-all = Komut { $total } oyuncunun tamamı için başarısız oldu.
commands-fan-none-in-time = Hiçbir oyuncu komutu zamanında onaylamadı.
commands-fan-late = Oyuncu { $uid } zamanında yanıt vermedi. Komut orada yine de tamamlanabilir; yeniden çalıştırmadan önce kontrol edin.
commands-fan-unsent = Komut, oyuncu { $uid } için ulaşmadan önce zaman aşımına uğradı. O oyuncu için yeniden çalıştırın.
commands-fan-player = Oyuncu { $uid }:
commands-fan-more = ...ve { $more } tane daha.

## Permission changes

commands-account-set = Hesap { $id } artık { $set } tutuyor.
commands-account-gap = { $node } düğümü alt komutlarının hiçbirini vermiyor. Yalnızca onları vermek için { $grant } ekleyin.
commands-account-replaced = { $count } hesaptaki izin kümesi değiştirildi.

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
   *[other] Hiçlik savaşı seviyesi
}
commands-noun-activity = { $count ->
   *[other] etkinlik
}
commands-noun-amusement-stage = { $count ->
   *[other] eğlence aşaması
}
commands-noun-avatar = { $count ->
   *[other] karakter
}
commands-noun-catchable-monster = { $count ->
   *[other] canavar
}
commands-noun-chess-map = { $count ->
   *[other] satranç haritası
}
commands-noun-daily-task = { $count ->
   *[other] günlük görev
}
commands-noun-drop-tag = { $count ->
   *[other] ganimet etiketi
}
commands-noun-dungeon = { $count ->
   *[other] zindan
}
commands-noun-effigy2-level = { $count ->
   *[other] heykel seviyesi
}
commands-noun-effigy-challenge = { $count ->
   *[other] heykel meydan okuması
}
commands-noun-expedition-path = { $count ->
   *[other] keşif rotası
}
commands-noun-explore-area = { $count ->
   *[other] keşif bölgesi
}
commands-noun-fish-bait = { $count ->
   *[other] balık yemi
}
commands-noun-fungus = { $count ->
   *[other] mantar
}
commands-noun-fungus-cultivate = { $count ->
   *[other] mantar yetiştirme
}
commands-noun-fungus-plot-dungeon = { $count ->
   *[other] mantar hikâye zindanı
}
commands-noun-fungus-training-dungeon = { $count ->
   *[other] mantar eğitim zindanı
}
commands-noun-gadget = { $count ->
   *[other] aygıt
}
commands-noun-gallery = { $count ->
   *[other] galeri
}
commands-noun-gcg-card = { $count ->
   *[other] kart
}
commands-noun-gcg-char = { $count ->
   *[other] karakter kartı
}
commands-noun-gcg-guest = { $count ->
   *[other] kart oyunu konuğu
}
commands-noun-gcg-level = { $count ->
   *[other] kart oyunu seviyesi
}
commands-noun-group = { $count ->
   *[other] grup
}
commands-noun-group-config = { $count ->
   *[other] grup yapılandırması
}
commands-noun-group-link = { $count ->
   *[other] grup bağlantısı
}
commands-noun-group-var = { $count ->
   *[other] grup değişkeni
}
commands-noun-hide-and-seek-map = { $count ->
   *[other] saklambaç haritası
}
commands-noun-home-module = { $count ->
   *[other] ev modülü
}
commands-noun-irodori-level = { $count ->
   *[other] Irodori seviyesi
}
commands-noun-irodori-theme = { $count ->
   *[other] Irodori teması
}
commands-noun-item = { $count ->
   *[other] eşya
}
commands-noun-level-tag = { $count ->
   *[other] seviye etiketi
}
commands-noun-main-quest = { $count ->
   *[other] ana görev
}
commands-noun-monster = { $count ->
   *[other] canavar
}
commands-noun-monster-affix = { $count ->
   *[other] canavar özelliği
}
commands-noun-mp-play = { $count ->
   *[other] çok oyunculu oyun
}
commands-noun-open-state = { $count ->
   *[other] açılış durumu
}
commands-noun-point = { $count ->
   *[other] nokta
}
commands-noun-product-card = { $count ->
   *[other] kart ürünü
}
commands-noun-product-mcoin = { $count ->
   *[other] Başlangıç Kristali ürünü
}
commands-noun-quest = { $count ->
   *[other] görev
}
commands-noun-rand-task = { $count ->
   *[other] rastgele görev
}
commands-noun-ranked-gallery = { $count ->
   *[other] dereceli maç galerisi
}
commands-noun-running-quest = { $count ->
   *[other] görev
}
commands-noun-scene = { $count ->
   *[other] sahne
}
commands-noun-server-buff = { $count ->
   *[other] sunucu güçlendirmesi
}
commands-noun-slab-dungeon = { $count ->
   *[other] levha zindanı
}
commands-noun-spawnable-gadget = { $count ->
   *[other] aygıt
}
commands-noun-suite = { $count ->
   *[other] set
}
commands-noun-talk = { $count ->
   *[other] konuşma
}
commands-noun-vintage-hunt = { $count ->
   *[other] antika avı
}
commands-noun-unknown = { $count ->
   *[other] değer
}
