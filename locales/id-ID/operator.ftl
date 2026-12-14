### Machine draft. Review it in Crowdin before trusting it.

### open-shen-cli. Words in backticks, flags and `target`, `off` and `help` are typed as is.

## Help

operator-cli-summary = Perintah operator untuk server admin sebuah region.
operator-cli-param-endpoint = `https://` memakai TLS; `http://` biasa hanya menjangkau alamat loopback.
operator-cli-param-token = Lebih baik pakai variabel: argumen terlihat di daftar proses.
operator-cli-param-ca = Sertifikat PEM yang dipercaya selain root sistem, seperti `cert.pem` milik server.
operator-cli-param-region = Region lain selain region milik server admin.
operator-cli-param-language = Bahasa bantuan dan pesan alat ini, tag BCP 47 seperti `ja-JP`. Balasan datang dalam `[admin] language` server admin.
operator-cli-account-create-summary = Kata sandi dibaca sebagai satu baris dari stdin, tidak pernah sebagai argumen.
operator-cli-account-permissions-replace-summary = Setiap akun yang memegang tepat FROM mendapat TO.
operator-cli-account-ban-summary = Permanen tanpa `--until`.
operator-cli-account-ban-param-reason = Klien 7.2 hanya menampilkan kodenya sendiri, seperti `FORBID_CHEATING_PLUGINS`.
operator-cli-player-tp-param-scene = 0: scene saat ini.
operator-cli-player-quest-param-force = Terima melewati pemeriksaan bisa-dimulai; ditolak untuk penyelesaian.
operator-cli-player-mail-param-item-limit-type = Jenis batas item tempat klaim dihitung; 0, tidak ada, seperti surat muip resmi.
operator-cli-player-audit-result-summary = Keputusan moderasi atas nickname atau tanda tangan yang diatur pemain.
operator-cli-player-rename-audit-result-summary = Keputusan moderasi atas penggantian nama item yang ditunjuk `rename_id`, yang menunggu sebagai `name`.
operator-cli-player-rename-reset-summary = Menghapus nama karakter yang diatur; alasannya memilih surat.
operator-cli-player-charge-back-summary = `currency` adalah id item-nya; saldo bisa turun di bawah nol.
operator-cli-player-ban-summary = Permanen tanpa `--until`.
operator-cli-player-ban-param-reason = Klien 7.2 hanya menampilkan kodenya sendiri, seperti `FORBID_CHEATING_PLUGINS`.
operator-cli-player-export-summary = Simpanan terakhir; perubahan pemain online yang belum disimpan tidak ada di dalamnya.
operator-cli-player-import-summary = Mengganti seluruh data pemain yang tersimpan; pemain harus offline.
operator-cli-server-list-param-kind = Jenis server seperti `game`; semua jenis jika dikosongkan.
operator-cli-server-quest-report-summary = Laporan quest langsung dari satu server game, yang aktif dengan nomor terendah tanpa `--server`.
operator-cli-server-quest-report-param-main = Satu quest utama; semuanya jika dikosongkan.
operator-cli-mail-global-send-param-begin = Waktu kirim jika dikosongkan.
operator-cli-mail-global-send-param-created-before = Akun yang dibuat pada atau setelah waktu ini tidak pernah mendapat surat; waktu kirim jika dikosongkan.
operator-cli-activity-calendar-disable-banner-summary = Mengatur entri banner yang berakhir sekarang; `remove banner` mengembalikan bawaan banner permanen.
operator-cli-activity-calendar-enable-banner-summary = Mengatur entri banner dari sekarang sampai `--end`, 2031-01-01 UTC jika dikosongkan.
operator-cli-activity-calendar-remove-summary = Menghapus entri dengan jenis dan id itu; jadwal banner permanen kembali membuka bawaannya.
operator-cli-activity-calendar-remove-param-id = Id jadwal, atau id musim untuk entri `battle-pass`.
operator-cli-activity-calendar-set-summary = Menambahkan entri ke kalender region, atau mengganti entri dengan jenis dan id yang sama.
operator-cli-activity-calendar-set-activity-param-conditions = `KIND:P,...`, kode `NewActivityCondType` dan parameternya; semuanya harus terpenuhi.
operator-cli-activity-calendar-set-banner-summary = Menjalankan baris `Server/GachaScheduleConfig.json` di bawah id jadwal dari BEGIN sampai END.
operator-cli-activity-calendar-set-banner-param-schedule-id = `gacha_schedule_id` yang dikirim klien; gunakan yang baru untuk setiap periode. `permanentScheduleId` sebuah baris menggantikan banner permanennya.
operator-cli-activity-calendar-set-banner-param-banner-id = `id` baris di `Server/GachaScheduleConfig.json` milik paket.
operator-cli-activity-calendar-set-banner-param-begin = RFC 3339, seperti `2026-11-20T18:00:00Z`; banner dibuka pada waktu ini.
operator-cli-activity-calendar-set-banner-param-end = RFC 3339; banner ditutup pada waktu ini. Akhir yang sudah lewat langsung menutup jadwal.
operator-cli-activity-calendar-set-banner-param-conditions = `KIND:P,...`: `14:LEVEL` untuk level pemain, `4:QUEST` untuk quest yang selesai; semuanya harus terpenuhi.
operator-cli-activity-calendar-set-banner-param-payload = `BannerOverridesBin` yang dienkode, dikirim apa adanya; daftar baris dipakai tanpanya.
operator-cli-offline-op-dead-list-param-limit = dbgate menampilkan paling banyak 100 per halaman.
operator-cli-offline-op-dead-list-param-after-uid = Kursor yang dicetak terakhir oleh halaman penuh.
operator-cli-proto-remap-summary = `<Message>.<field>=<number>`, seperti `SceneEntityInfo.entity_id=9`.
operator-cli-proto-load-summary = `dir` adalah path di host gate.
operator-cli-audit-list-summary = Terbaru lebih dulu.
operator-cli-audit-list-param-caller = Bentuk audit, seperti `token ops` atau `player 100000001`.
operator-cli-plugins-summary = Plugin server, ditanyakan ke setiap server di region.
operator-cli-plugins-disable-summary = Sampai diaktifkan lagi atau servernya dimulai ulang.
operator-cli-plugins-reload-summary = Membaca ulang folder plugin; server yang build barunya gagal tetap memakai yang lama.
operator-cli-plugins-send-summary = Dikirim ke plugin sebagai pesan dari `admin`.
operator-cli-plugins-send-param-kind = Jenis server seperti `game`; semua jenis yang menjalankan plugin bila dikosongkan.
operator-cli-run-summary = Menjalankan baris perintah di server game yang mendaftarkannya.
operator-cli-shell-summary = Mengetik baris perintah dengan pelengkapan Tab sampai Ctrl-D; hanya teks, jadi skrip memakai `run`.
operator-cli-shell-param-uid = Pemain yang dituju baris perintah sampai `target` mengubahnya.
operator-cli-param-sdk = URL publik sdk yang dipanggil `login` dan `logout`, misalnya `https://example.com`.
operator-cli-param-operator-file = Tempat `login` menyimpan token operator; `~/.config/open-shen/operator` jika tidak diisi.
operator-cli-param-operator-token = Token operator sebagai `<id akun>:<token>`, dikirim sebagai pengganti token di berkas.
operator-cli-login-summary = Masuk ke sdk dengan kata sandi dari stdin, agar admin region leaf bisa melakukan panggilan akun.
operator-cli-logout-summary = Mengakhiri token operator di sdk dan menghapus berkasnya.

## Arguments

operator-cli-language-invalid = "{ $text }" bukan bahasa di build ini. Berikan tag BCP 47 seperti en-US atau ja-JP.
operator-cli-item-invalid = "{ $text }" bukan tumpukan item. Tulis sebagai ID:COUNT, seperti 202:1000.
operator-cli-time-invalid = "{ $text }" bukan waktu RFC 3339 ({ $error }). Tulis seperti 2026-11-20T18:00:00Z.
operator-cli-condition-invalid = "{ $text }" bukan syarat. Tulis sebagai KIND:P,..., seperti 3:20,1.
operator-cli-remap-invalid = "{ $text }" bukan pemetaan ulang. Tulis sebagai <Message>.<field>=<number>, seperti SceneEntityInfo.entity_id=9.
operator-cli-endpoint-unparsed = Endpoint "{ $endpoint }" bukan URL yang valid ({ $error }).
operator-cli-endpoint-userinfo = Endpoint membawa nama pengguna atau kata sandi, yang menyembunyikan host sebenarnya. Berikan token dengan --token.
operator-cli-endpoint-clear = Endpoint "{ $endpoint }" akan mengirim token tanpa enkripsi. Gunakan https:// untuk host jarak jauh.
operator-cli-endpoint-scheme = Endpoint "{ $endpoint }" tidak diawali http:// maupun https://. Awali dengan https://.

## Errors

operator-cli-error = Error: { $message }
operator-cli-runtime-failed = Runtime async tidak bisa dimulai: { $error }.
operator-cli-shell-text-only = Shell hanya mencetak teks. Gunakan run untuk output JSON.
operator-cli-token-not-ascii = Token harus berupa ASCII yang dapat dicetak. Periksa apakah ada karakter nyasar.
operator-cli-endpoint-invalid = Endpoint bukan URL yang valid: { $error }.
operator-cli-tls-failed = Penyiapan TLS gagal: { $error }.
operator-cli-connect-failed = Tidak bisa terhubung ke { $endpoint }: { $error }. Periksa endpoint dan pastikan server berjalan.
operator-cli-password-unread = Tidak bisa membaca kata sandi dari stdin: { $error }.
operator-cli-password-missing = Input standar tidak berisi kata sandi. Salurkan kata sandi dalam satu baris.
operator-cli-import-not-export = { $file } bukan ekspor pemain ({ $error }). Berikan file yang ditulis oleh player export.
operator-cli-time-before-1970 = Waktu { $time } sebelum 1970. Berikan waktu yang lebih baru.
operator-cli-read-failed = Tidak bisa membaca { $path }: { $error }.
operator-cli-write-failed = Tidak bisa menulis { $path }: { $error }.
operator-cli-sdk-missing = login dan logout memanggil sdk. Atur --sdk atau OPEN_SHEN_SDK_URL ke URL publiknya.
operator-cli-sdk-unreachable = Tidak bisa menghubungi sdk di { $url }: { $error }.
operator-cli-sdk-refused = sdk menolak: { $error }
operator-cli-sdk-garbled = Jawaban sdk tidak berisi token operator. Periksa apakah --sdk menunjuk ke sdk.
operator-cli-operator-file-missing = Tidak ada tempat untuk menyimpan token operator. Atur --operator-file atau HOME.
operator-cli-operator-expired = Token operator di { $path } sudah kedaluwarsa, jadi panggilan akun dikirim tanpa tanda tangan. Jalankan open-shen-cli login lagi.

## Replies

operator-cli-logged-in = Masuk sebagai akun { $id } sampai { $until }. Panggilan akun melalui region leaf kini membawa tanda tangannya.
operator-cli-logged-out = Keluar. Token operator tidak lagi menandatangani apa pun.

operator-cli-global-mail-sent = Mengirim surat global { $id }.
operator-cli-global-mail-revoked = Surat global { $id } tidak lagi disimpan.
operator-cli-calendar-removed = Kalender tidak berisi { $kind ->
        [banner] jadwal banner
        [battle-pass] musim Battle Pass
       *[activity] jadwal event
    } { $id }.
operator-cli-calendar-set-activity = Mengatur jadwal event { $schedule } untuk event { $activity } di kalender, dari { $begin } sampai { $end }.
operator-cli-calendar-set-banner = Mengatur jadwal banner { $schedule } untuk banner { $banner } di kalender, dari { $begin } sampai { $end }.
operator-cli-calendar-set-battle-pass = Mengatur musim Battle Pass { $season } dengan jadwal { $schedule } di kalender, dari { $begin } sampai { $end }.
operator-cli-banner-disabled = Menonaktifkan banner { $banner } pada jadwal banner { $schedule }.
operator-cli-banner-enabled = Mengaktifkan banner { $banner } pada jadwal banner { $schedule } sampai { $until }.
operator-cli-dead-op-discarded = Membuang op mati { $seq } untuk pemain { $uid }.
operator-cli-maintenance-scheduled = Menjadwalkan pemeliharaan untuk region { $region } dari { $begin } sampai { $end }.
operator-cli-maintenance-scheduled-own = Menjadwalkan pemeliharaan untuk region server admin dari { $begin } sampai { $end }.
operator-cli-maintenance-cleared = Menghapus pemeliharaan region { $region }.
operator-cli-maintenance-cleared-own = Menghapus pemeliharaan region server admin.
operator-cli-imported = Mengimpor pemain { $uid } dengan versi data { $version }.
operator-cli-exported = Mengekspor pemain { $uid } pada versi data { $version }, dengan { $blocks } blok, ke { $file }.
operator-cli-permissions-unchanged = Tidak ada akun yang memegang set izin itu, jadi tidak ada yang berubah.
operator-cli-permissions-replaced = Mengganti set izin pada { $accounts } akun.
operator-cli-account = { $id }  { $username }  [{ $permissions }]  diblokir sampai { $banned-until }  dihapus pada { $deleted-at }
operator-cli-standing = { $uid }  diblokir sampai { $banned-until }  dihapus pada { $deleted-at }  dibersihkan setelah { $purge-after }
operator-cli-presence = { $uid }  { $state ->
        [online] online
        [saving] menyimpan
        [offline] offline
       *[logging-in] sedang masuk
    }  game { $game }  gate { $gate }
operator-cli-server = { $kind } { $id }  { $state }  beban { $load }/{ $max-load }
operator-cli-dead-op = { $uid }  { $seq }  jenis { $kind }  diparkir pada { $parked-at }  { $reason }
operator-cli-dead-ops-none = Tidak ada op mati yang cocok.
operator-cli-dead-ops-more = Mungkin masih ada op mati lain. Untuk halaman berikutnya, jalankan { $command } dengan opsi global yang sama.
operator-cli-dead-op-queued = Op mati { $seq } untuk pemain { $uid } sudah masuk antrean sebagai perubahan { $change }.
operator-cli-dead-op-requeued = Memasukkan lagi op mati { $seq } ke antrean sebagai perubahan { $change } untuk pemain { $uid }.
operator-cli-audit-none = Tidak ada baris audit yang cocok.
operator-cli-audit-typed = diketik: { $line }
operator-cli-audit-ran = dijalankan: { $line }
operator-cli-plugins-server = { $kind } { $id }
operator-cli-plugins-server-none = { $kind } { $id }  tidak ada plugin
operator-cli-plugins-server-error = { $kind } { $id }  { $error }
operator-cli-plugin = { $id } { $version }  { $state ->
        [disabled] nonaktif
        [faulted] bermasalah
       *[running] berjalan
    }  kesalahan { $faults }  sha256 { $sha256 }  izin [{ $grants }]
operator-cli-plugin-sandbox = sistem berkas [{ $filesystem }]  jaringan [{ $network }]  lingkungan [{ $env }]
operator-cli-plugin-enabled = { $kind } { $id }: { $plugin } diaktifkan.
operator-cli-plugin-disabled = { $kind } { $id }: { $plugin } dinonaktifkan.
operator-cli-plugin-reloaded = { $kind } { $id }: { $plugin } dimuat ulang.
operator-cli-plugin-failed = { $kind } { $id }: { $plugin } gagal: { $error }
operator-cli-plugin-nowhere = Tidak ada server di region yang menjalankan plugin { $plugin }.
operator-cli-plugin-sent = Pesan dikirim ke { $servers ->
       *[other] { $servers } server
    }.

## Shell

operator-cli-editor-failed = Editor baris tidak bisa dimulai: { $error }.
operator-cli-line-unread = Tidak bisa membaca baris: { $error }.
operator-cli-target = Perintah ditujukan ke @{ $uid }.
operator-cli-target-none = Perintah tidak ditujukan ke pemain yang diingat. Ketik target <uid> untuk mengingat satu.
operator-cli-target-set = Perintah sekarang ditujukan ke @{ $uid }.
operator-cli-target-cleared = Perintah tidak lagi ditujukan ke pemain yang diingat.
operator-cli-target-invalid = Diharapkan uid, @<uid>, atau off, tetapi mendapat "{ $word }".
operator-cli-wait-stopped = Berhenti menunggu server. Server mungkin masih menjalankan baris itu.
operator-cli-no-commands = Token ini tidak boleh menjalankan perintah apa pun di region ini.
operator-cli-aliases = Alias: { $aliases }.

## Plugin prompts at start. Keep `[y/N]` as is: only y or yes answers yes.

operator-plugin-enable = Aktifkan plugin '{ $id }' ({ $name } { $version })? [y/N]
operator-plugin-requires = Plugin '{ $id }' membutuhkan izin berikut untuk berjalan:
operator-plugin-grant-required = Berikan semuanya? [y/N]
operator-plugin-grant-optional = Berikan juga izin opsional { $node }? [y/N]
operator-plugin-sandbox = Akses sistem berkas, jaringan, dan lingkungan (filesystem, network, env) tidak ditawarkan di sini; sunting [plugins.{ $id }.sandbox] di { $path } untuk memberikannya.
operator-plugin-declined = Plugin '{ $id }' tetap nonaktif. Anda akan ditanya lagi pada start berikutnya.
operator-plugin-enabled = Plugin '{ $id }' diaktifkan di { $path }.
operator-plugin-write-failed = Tidak dapat menulis { $path }: { $error }. Plugin '{ $id }' berjalan sampai server berhenti, dan Anda akan ditanya lagi pada start berikutnya.

## The `plugin` console command, on the plugins of this process.

operator-plugin-console-summary = Daftar, aktifkan, nonaktifkan, atau muat ulang plugin server pada proses ini.
operator-plugin-console-list-summary = Daftar setiap plugin pada proses ini beserta status, kegagalan, dan izinnya.
operator-plugin-console-enable-summary = Aktifkan kembali plugin pada proses ini.
operator-plugin-console-disable-summary = Nonaktifkan plugin pada proses ini sampai diaktifkan lagi atau proses dimulai ulang.
operator-plugin-console-reload-summary = Baca ulang folder plugin dan pindahkan ke build baru.
operator-plugin-console-entry = { $role }: { $id } { $version }, { $state }, { $faults } kegagalan, izin: { $grants }
operator-plugin-console-running = berjalan
operator-plugin-console-off = nonaktif
operator-plugin-console-faulted = gagal
operator-plugin-console-no-grants = tidak ada
operator-plugin-console-none = Tidak ada plugin yang dimuat pada proses ini.
operator-plugin-console-enabled = Plugin '{ $id }' diaktifkan di { $role }.
operator-plugin-console-disabled = Plugin '{ $id }' dinonaktifkan di { $role }.
operator-plugin-console-reloaded = Plugin '{ $id }' dimuat ulang di { $role }.
operator-plugin-console-failed = Plugin '{ $id }' di { $role } tidak dimuat ulang: { $error }
operator-plugin-console-not-loaded = Plugin '{ $id }' tidak dimuat pada proses ini. Tambahkan ke [plugins] enabled beserta izinnya lalu mulai ulang; server yang dijalankan di terminal akan menanyakannya.
operator-plugin-console-not-running = Tidak ada plugin '{ $id }' yang berjalan pada proses ini.
operator-plugin-console-usage = Penggunaan: plugin list | plugin enable <id> | plugin disable <id> | plugin reload <id>
