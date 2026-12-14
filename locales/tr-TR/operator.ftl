### Machine draft. Review it in Crowdin before trusting it.

### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = Bir bölgenin yönetim sunucusuna karşı operatör komutları.
operator-cli-param-endpoint = `https://` TLS kullanır; düz `http://` yalnızca bir loopback adresine ulaşır.
operator-cli-param-token = Değişkeni tercih edin: argüman süreç listelerinde görünür.
operator-cli-param-ca = Sistem köklerine ek olarak güvenilecek bir PEM sertifikası, örneğin sunucunun `cert.pem` dosyası.
operator-cli-param-region = Yönetim sunucusunun kendi bölgesi dışında başka bir bölge.
operator-cli-param-language = Bu aracın yardım ve iletilerinin dili, `ja-JP` gibi bir BCP 47 etiketi. Yanıtlar yönetim sunucusunun `[admin] language` ayarıyla gelir.
operator-cli-account-create-summary = Parola stdin'den tek satır olarak okunur, asla argüman olarak verilmez.
operator-cli-account-permissions-replace-summary = Tam olarak FROM tutan her hesap TO alır.
operator-cli-account-ban-summary = `--until` olmadan kalıcıdır.
operator-cli-account-ban-param-reason = 7.2 istemcisi yalnızca kendi kodlarını gösterir, örneğin `FORBID_CHEATING_PLUGINS`.
operator-cli-player-tp-param-scene = 0: geçerli sahne.
operator-cli-player-quest-param-force = Başlatılabilirlik denetimini aşarak kabul et; bitirmede reddedilir.
operator-cli-player-mail-param-item-limit-type = Alımın sayıldığı eşya sınırı türü; resmî muip postalarındaki gibi 0, yok.
operator-cli-player-audit-result-summary = Oyuncunun belirlediği takma ad veya imza hakkında bir moderasyon kararı.
operator-cli-player-rename-audit-result-summary = `rename_id` ile belirtilen ve `name` olarak bekleyen eşya yeniden adlandırması hakkında bir moderasyon kararı.
operator-cli-player-rename-reset-summary = Karakterin verilen adını siler; neden, postayı seçer.
operator-cli-player-charge-back-summary = `currency` onun eşya ID'sidir; bakiye sıfırın altına inebilir.
operator-cli-player-ban-summary = `--until` olmadan kalıcıdır.
operator-cli-player-ban-param-reason = 7.2 istemcisi yalnızca kendi kodlarını gösterir, örneğin `FORBID_CHEATING_PLUGINS`.
operator-cli-player-export-summary = Son kayıt; çevrim içi bir oyuncunun kaydedilmemiş değişiklikleri içinde yoktur.
operator-cli-player-import-summary = Saklanan oyuncunun tamamını değiştirir; oyuncu çevrim dışı olmalıdır.
operator-cli-server-list-param-kind = `game` gibi bir sunucu türü; verilmezse tüm türler.
operator-cli-server-quest-report-summary = Bir oyun sunucusunun canlı görev raporu; `--server` olmadan en düşük numaralı canlı sunucu.
operator-cli-server-quest-report-param-main = Tek bir ana görev; verilmezse tümü.
operator-cli-mail-global-send-param-begin = Verilmezse gönderim zamanı.
operator-cli-mail-global-send-param-created-before = Bu andan itibaren oluşturulan hesaplar postayı hiç almaz; verilmezse gönderim zamanı.
operator-cli-activity-calendar-disable-banner-summary = Şu anda sona eren bir afiş kaydı ayarlar; `remove banner` kalıcı bir afişin varsayılanını geri getirir.
operator-cli-activity-calendar-enable-banner-summary = Şu andan `--end` zamanına kadar bir afiş kaydı ayarlar; verilmezse 2031-01-01 UTC.
operator-cli-activity-calendar-remove-summary = O tür ve kimlikteki kaydı kaldırır; kalıcı bir afişin takvimi yeniden varsayılanını açar.
operator-cli-activity-calendar-remove-param-id = Takvim kimliği; bir `battle-pass` kaydında sezon kimliği.
operator-cli-activity-calendar-set-summary = Bölgenin takvimine bir kayıt ekler ya da aynı tür ve kimlikteki kaydı değiştirir.
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...`, bir `NewActivityCondType` kodu ve parametreleri; hepsi sağlanmalıdır.
operator-cli-activity-calendar-set-banner-summary = `Server/GachaScheduleConfig.json` içindeki bir satırı bir takvim kimliğiyle BEGIN zamanından END zamanına kadar açar.
operator-cli-activity-calendar-set-banner-param-schedule-id = İstemcinin gönderdiği `gacha_schedule_id`; her dönem için yenisini kullanın. Bir satırın `permanentScheduleId` değeri onun kalıcı afişinin yerini alır.
operator-cli-activity-calendar-set-banner-param-banner-id = Paketin `Server/GachaScheduleConfig.json` dosyasındaki satırın `id` değeri.
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339, örneğin `2026-11-20T18:00:00Z`; afiş bu saatte açılır.
operator-cli-activity-calendar-set-banner-param-end = RFC 3339; afiş bu saatte kapanır. Geçmiş bir bitiş takvimi hemen kapatır.
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...`: oyuncu seviyesi için `14:LEVEL`, tamamlanmış görev için `4:QUEST`; hepsi sağlanmalıdır.
operator-cli-activity-calendar-set-banner-param-payload = Kodlanmış `BannerOverridesBin`, olduğu gibi gönderilir; o olmadan satırın listeleri kullanılır.
operator-cli-offline-op-dead-list-param-limit = dbgate sayfa başına en fazla 100 listeler.
operator-cli-offline-op-dead-list-param-after-uid = Dolu bir sayfanın en son yazdırdığı imleç.
operator-cli-proto-remap-summary = `<Message>.<field>=<number>`, örneğin `SceneEntityInfo.entity_id=9`.
operator-cli-proto-load-summary = `dir`, ağ geçidi sunucularındaki bir yoldur.
operator-cli-audit-list-summary = En yeniler önce.
operator-cli-audit-list-param-caller = Denetimdeki biçim, örneğin `token ops` veya `player 100000001`.
operator-cli-plugins-summary = Sunucu eklentileri; bölgedeki her sunucuya sorulur.
operator-cli-plugins-disable-summary = Yeniden etkinleştirilene ya da sunucusu yeniden başlayana kadar.
operator-cli-plugins-reload-summary = Eklentinin klasörünü yeniden okur; yeni derlemesi başarısız olan sunucu eskisini korur.
operator-cli-plugins-send-summary = Eklentiye `admin` kaynaklı bir mesaj olarak iletilir.
operator-cli-plugins-send-param-kind = `game` gibi bir sunucu türü; boş bırakılırsa eklenti çalıştıran her tür.
operator-cli-run-summary = Bir komut satırını onu kaydetmiş bir oyun sunucusunda çalıştırır.
operator-cli-shell-summary = Ctrl-D'ye kadar Tab tamamlamalı komut satırları yazmanızı sağlar; yalnızca metin, bu yüzden betikler `run` kullanır.
operator-cli-shell-param-uid = `target` değiştirene kadar satırların hedeflediği oyuncu.
operator-cli-param-sdk = `login` ve `logout` komutlarının çağırdığı sdk'nin herkese açık URL'si, örneğin `https://example.com`.
operator-cli-param-operator-file = `login` komutunun operatör belirtecini sakladığı yer; verilmezse `~/.config/open-shen/operator`.
operator-cli-param-operator-token = Dosyadaki yerine gönderilen, `<hesap kimliği>:<belirteç>` biçiminde bir operatör belirteci.
operator-cli-login-summary = Leaf bölgesinin admin'i hesap çağrıları yapabilsin diye stdin'den okunan parolayla sdk'ye giriş yapar.
operator-cli-logout-summary = Operatör belirtecini sdk'de sonlandırır ve dosyasını siler.

## Arguments

operator-cli-language-invalid = "{ $text }" bu derlemenin bir dili değil. en-US veya ja-JP gibi bir BCP 47 etiketi verin.
operator-cli-item-invalid = "{ $text }" bir eşya yığını değil. 202:1000 örneğindeki gibi ID:COUNT olarak yazın.
operator-cli-time-invalid = "{ $text }" bir RFC 3339 zamanı değil ({ $error }). 2026-11-20T18:00:00Z örneğindeki gibi yazın.
operator-cli-condition-invalid = "{ $text }" bir koşul değil. 3:20,1 örneğindeki gibi KIND:P,... olarak yazın.
operator-cli-remap-invalid = "{ $text }" bir yeniden eşleme değil. SceneEntityInfo.entity_id=9 örneğindeki gibi <Message>.<field>=<number> olarak yazın.
operator-cli-endpoint-unparsed = "{ $endpoint }" uç noktası geçerli bir URL değil ({ $error }).
operator-cli-endpoint-userinfo = Uç nokta, gerçek sunucuyu gizleyen bir kullanıcı adı veya parola taşıyor. Belirteci bunun yerine --token ile verin.
operator-cli-endpoint-clear = "{ $endpoint }" uç noktası belirteci açık metin olarak gönderir. Uzak bir sunucu için https:// kullanın.
operator-cli-endpoint-scheme = "{ $endpoint }" uç noktası ne http:// ne de https:// ile başlıyor. https:// ile başlatın.

## Errors

operator-cli-error = Hata: { $message }
operator-cli-runtime-failed = Eşzamansız çalışma ortamı başlamadı: { $error }.
operator-cli-shell-text-only = Kabuk yalnızca metin yazdırır. JSON çıktısı için run kullanın.
operator-cli-token-not-ascii = Belirteç yazdırılabilir ASCII olmalıdır. Fazladan karakter olup olmadığını kontrol edin.
operator-cli-endpoint-invalid = Uç nokta geçerli bir URL değil: { $error }.
operator-cli-tls-failed = TLS kurulumu başarısız oldu: { $error }.
operator-cli-connect-failed = { $endpoint } adresine bağlanılamadı: { $error }. Uç noktayı ve sunucunun çalıştığını kontrol edin.
operator-cli-password-unread = Parola stdin'den okunamadı: { $error }.
operator-cli-password-missing = Standart girdide parola yoktu. Parolayı tek satırda boru ile verin.
operator-cli-import-not-export = { $file } bir oyuncu dışa aktarımı değil ({ $error }). player export komutunun yazdığı bir dosya verin.
operator-cli-time-before-1970 = { $time } zamanı 1970'ten önce. Daha geç bir zaman verin.
operator-cli-read-failed = { $path } okunamadı: { $error }.
operator-cli-write-failed = { $path } yazılamadı: { $error }.
operator-cli-sdk-missing = login ve logout sdk'yi çağırır. --sdk veya OPEN_SHEN_SDK_URL değerini herkese açık URL'sine ayarlayın.
operator-cli-sdk-unreachable = { $url } adresindeki sdk'ye ulaşılamadı: { $error }.
operator-cli-sdk-refused = sdk reddetti: { $error }
operator-cli-sdk-garbled = sdk'nin yanıtında operatör belirteci yok. --sdk değerinin sdk'yi gösterdiğini kontrol edin.
operator-cli-operator-file-missing = Operatör belirtecini saklayacak yer yok. --operator-file veya HOME ayarlayın.
operator-cli-operator-expired = { $path } içindeki operatör belirtecinin süresi doldu, bu yüzden hesap çağrıları imzasız gidiyor. open-shen-cli login komutunu yeniden çalıştırın.

## Replies

operator-cli-logged-in = { $until } tarihine kadar { $id } hesabı olarak giriş yapıldı. Leaf bölgesi üzerinden yapılan hesap çağrıları artık onun imzasını taşıyor.
operator-cli-logged-out = Çıkış yapıldı. Operatör belirteci artık hiçbir şey imzalamıyor.

operator-cli-global-mail-sent = Genel posta { $id } gönderildi.
operator-cli-global-mail-revoked = Genel posta { $id } artık saklanmıyor.
operator-cli-calendar-removed = Takvimde { $kind ->
        [banner] afiş programı
        [battle-pass] Savaş Bileti sezonu
       *[activity] etkinlik programı
    } { $id } yok.
operator-cli-calendar-set-activity = Takvimde etkinlik { $activity } için etkinlik programı { $schedule }, { $begin } ile { $end } arasına ayarlandı.
operator-cli-calendar-set-banner = Takvimde afiş { $banner } için afiş programı { $schedule }, { $begin } ile { $end } arasına ayarlandı.
operator-cli-calendar-set-battle-pass = Takvimde program { $schedule } ile Savaş Bileti sezonu { $season }, { $begin } ile { $end } arasına ayarlandı.
operator-cli-banner-disabled = Afiş programı { $schedule } üzerindeki afiş { $banner } devre dışı bırakıldı.
operator-cli-banner-enabled = Afiş programı { $schedule } üzerindeki afiş { $banner }, { $until } zamanına kadar etkinleştirildi.
operator-cli-dead-op-discarded = Oyuncu { $uid } için ölü işlem { $seq } atıldı.
operator-cli-maintenance-scheduled = Bölge { $region } için { $begin } ile { $end } arasında bakım planlandı.
operator-cli-maintenance-scheduled-own = Yönetim sunucusunun bölgesi için { $begin } ile { $end } arasında bakım planlandı.
operator-cli-maintenance-cleared = Bölge { $region } için bakım kaldırıldı.
operator-cli-maintenance-cleared-own = Yönetim sunucusunun bölgesi için bakım kaldırıldı.
operator-cli-imported = Oyuncu { $uid }, veri sürümü { $version } ile içe aktarıldı.
operator-cli-exported = Oyuncu { $uid }, veri sürümü { $version } ile { $blocks } blok olarak { $file } dosyasına dışa aktarıldı.
operator-cli-permissions-unchanged = Hiçbir hesap bu izin kümesine sahip değildi, bu yüzden hiçbir şey değişmedi.
operator-cli-permissions-replaced = { $accounts } hesaptaki izin kümesi değiştirildi.
operator-cli-account = { $id }  { $username }  [{ $permissions }]  yasak bitişi { $banned-until }  silinme { $deleted-at }
operator-cli-standing = { $uid }  yasak bitişi { $banned-until }  silinme { $deleted-at }  temizleme sonrası { $purge-after }
operator-cli-presence = { $uid }  { $state ->
        [online] çevrim içi
        [saving] kaydediliyor
        [offline] çevrim dışı
       *[logging-in] giriş yapıyor
    }  game { $game }  gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  yük { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  tür { $kind }  bekletilme { $parked-at }  { $reason }
operator-cli-dead-ops-none = Eşleşen ölü işlem yok.
operator-cli-dead-ops-more = Daha fazla ölü işlem olabilir. Sonraki sayfa için aynı genel seçeneklerle { $command } çalıştırın.
operator-cli-dead-op-queued = Oyuncu { $uid } için ölü işlem { $seq } zaten değişiklik { $change } olarak kuyrukta.
operator-cli-dead-op-requeued = Oyuncu { $uid } için ölü işlem { $seq }, değişiklik { $change } olarak yeniden kuyruğa alındı.
operator-cli-audit-none = Eşleşen denetim satırı yok.
operator-cli-audit-typed = yazılan: { $line }
operator-cli-audit-ran = çalıştırılan: { $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  eklenti yok
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] devre dışı
        [faulted] arızalı
       *[running] çalışıyor
    }  hata { $faults }  sha256 { $sha256 }  izinler [{ $grants }]
operator-cli-plugin-sandbox = dosya sistemi [{ $filesystem }]  ağ [{ $network }]  ortam [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id }: { $plugin } etkinleştirildi.
operator-cli-plugin-disabled = { $kind } { $id }: { $plugin } devre dışı bırakıldı.
operator-cli-plugin-reloaded = { $kind } { $id }: { $plugin } yeniden yüklendi.
operator-cli-plugin-failed = { $kind } { $id }: { $plugin } başarısız: { $error }
operator-cli-plugin-nowhere = Bölgedeki hiçbir sunucu { $plugin } eklentisini çalıştırmıyor.
operator-cli-plugin-sent = Mesaj { $servers ->
        [one] { $servers } sunucuya
       *[other] { $servers } sunucuya
    } gönderildi.

## Shell

operator-cli-editor-failed = Satır düzenleyici başlamadı: { $error }.
operator-cli-line-unread = Bir satır okunamadı: { $error }.
operator-cli-target = Komutlar @{ $uid } hedefini alıyor.
operator-cli-target-none = Komutlar hatırlanan bir oyuncuyu hedeflemiyor. Birini hatırlamak için target <uid> yazın.
operator-cli-target-set = Komutlar artık @{ $uid } hedefini alıyor.
operator-cli-target-cleared = Komutlar artık hatırlanan bir oyuncuyu hedeflemiyor.
operator-cli-target-invalid = Bir uid, @<uid> veya off bekleniyordu, ama "{ $word }" geldi.
operator-cli-wait-stopped = Sunucu artık beklenmiyor. Sunucu satırı yine de çalıştırabilir.
operator-cli-no-commands = Bu belirteç bu bölgede hiçbir komut çalıştıramaz.
operator-cli-aliases = Takma adlar: { $aliases }.

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

operator-plugin-enable = '{ $id }' eklentisi ({ $name } { $version }) etkinleştirilsin mi? [y/N]
operator-plugin-requires = '{ $id }' eklentisinin çalışması için şu izinler gerekiyor:
operator-plugin-grant-required = Hepsi verilsin mi? [y/N]
operator-plugin-grant-optional = İsteğe bağlı { $node } izni de verilsin mi? [y/N]
operator-plugin-sandbox = Dosya sistemi, ağ ve ortam (filesystem, network, env) erişimi burada sunulmaz; vermek için { $path } içindeki [plugins.{ $id }.sandbox] bölümünü düzenleyin.
operator-plugin-declined = '{ $id }' eklentisi kapalı kalıyor. Bir sonraki başlatmada yeniden sorulacak.
operator-plugin-enabled = '{ $id }' eklentisi { $path } içinde etkinleştirildi.
operator-plugin-write-failed = { $path } yazılamadı: { $error }. '{ $id }' eklentisi sunucu durana kadar çalışır ve bir sonraki başlatmada yeniden sorulur.

## The `plugin` console command, on the plugins of this process.

operator-plugin-console-summary = Bu sürecin sunucu eklentilerini listeler, etkinleştirir, devre dışı bırakır veya yeniden yükler.
operator-plugin-console-list-summary = Bu sürecin her eklentisini durumu, hataları ve izinleriyle listeler.
operator-plugin-console-enable-summary = Bu sürecin bir eklentisini yeniden açar.
operator-plugin-console-disable-summary = Bu sürecin bir eklentisini, etkinleştirilene veya süreç yeniden başlayana kadar kapatır.
operator-plugin-console-reload-summary = Eklentinin klasörünü yeniden okur ve onu yeni derlemeye geçirir.
operator-plugin-console-entry = { $role }: { $id } { $version }, { $state }, { $faults } hata, izinler: { $grants }
operator-plugin-console-running = çalışıyor
operator-plugin-console-off = devre dışı
operator-plugin-console-faulted = hatalı
operator-plugin-console-no-grants = yok
operator-plugin-console-none = Bu süreçte yüklü eklenti yok.
operator-plugin-console-enabled = '{ $id }' eklentisi { $role } üzerinde etkinleştirildi.
operator-plugin-console-disabled = '{ $id }' eklentisi { $role } üzerinde devre dışı bırakıldı.
operator-plugin-console-reloaded = '{ $id }' eklentisi { $role } üzerinde yeniden yüklendi.
operator-plugin-console-failed = { $role } üzerindeki '{ $id }' eklentisi yeniden yüklenmedi: { $error }
operator-plugin-console-not-loaded = '{ $id }' eklentisi bu süreçte yüklü değil. İzinleriyle birlikte [plugins] enabled listesine ekleyip yeniden başlatın; terminalde başlatılan bir sunucu bunu sorar.
operator-plugin-console-not-running = Bu süreçte '{ $id }' adlı bir eklenti çalışmıyor.
operator-plugin-console-usage = Kullanım: plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
