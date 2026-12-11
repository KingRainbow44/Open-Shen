### Machine draft translated from en-US; review it in Crowdin.

## Admin op replies and refusals, as a game answers them.

admin-unknown-command = Server game ini tidak punya perintah bernama { $command }.
admin-out-of-bounds = { $what } harus dari { $min } sampai { $max }.
admin-bound-count = Jumlah
admin-bound-ahead = Jarak ke depan
admin-bound-level = Level
admin-unknown-prop = Tidak ada properti pemain bernama { $prop }.
admin-wrong-server = Operasi ini tidak berjalan di server game.
admin-spawn-failed = Spawn ke-{ $nth } dari { $count } gagal, jadi tidak ada yang disimpan: { $error }.
admin-spawn-unknown-kind = jenis spawn { $kind } tidak dikenal

admin-gave = Memberikan { $count } item { $item } kepada pemain { $uid }.
admin-gave-capped = Memberikan { $count } item { $item } kepada pemain { $uid }. Batas menahan { $cut } lagi.
admin-teleport-unreachable-home = Scene { $scene } ada di rumah pemain { $owner }, yang tidak bisa dijangkau teleport.
admin-teleport-unreachable-world = Scene { $scene } ada di dunia pemain { $owner }, yang tidak bisa dijangkau teleport.
admin-teleported-born = Pemain { $uid } diteleportasi ke titik lahir scene { $scene }.
admin-teleported = Pemain { $uid } diteleportasi ke ({ $x }, { $y }, { $z }) di scene { $scene }.
admin-teleport-target-away = Pemain { $target } sedang offline atau di server game lain, jadi pemain { $uid } tidak bisa diteleportasi ke sana.
admin-teleport-target-loading = Pemain { $target } masih memuat scene, jadi pemain { $uid } belum bisa diteleportasi ke sana. Coba lagi sebentar lagi.
admin-teleport-target-no-spot = Pemain { $target } tidak punya posisi yang bisa dibaca server, jadi pemain { $uid } tidak bisa diteleportasi ke sana.
admin-spawned-monster = Memunculkan { $count } monster { $id }.
admin-spawned-gadget = Memunculkan { $count } gadget { $id }.
admin-prop-set = Mengatur { $prop } pemain { $uid } menjadi { $value }.
admin-godmode-on = Karakter pemain { $uid } sekarang tidak menerima DMG.
admin-godmode-off = Karakter pemain { $uid } kembali menerima DMG.
admin-healed = Memulihkan { $avatars } karakter.
admin-map-unlocked = Membuka { $points } titik, { $areas } area, dan { $map-areas } area peta.
admin-map-bad-category = Kategori peta harus all, waypoints, statues, domains, atau world.
admin-product-bad-kind = Jenis produk harus mcoin, card, atau battle-pass.
admin-product-battle-pass = Memberikan Battle Pass berbayar kepada pemain { $uid }.
admin-product-mcoin = Memberikan produk Genesis Crystal { $product } kepada pemain { $uid }.
admin-product-card = Memberikan produk kartu { $product } kepada pemain { $uid }.
admin-product-no-shop = Server game ini dibangun tanpa toko, jadi tidak memberikan produk.
admin-world-failed = perintah gagal di dunia
admin-quest-report-stopped = laporan quest berhenti sebelum menjawab

## Quest ops. `unstarted`, `running`, `finished`, `failed`, `finish` and `fail` are typed words.

admin-quest-unknown = Tidak ada quest dengan id { $quest }.
admin-quest-unknown-main = Tidak ada quest utama dengan id { $main }.
admin-quest-blocked = Quest utama { $main } tidak bisa dimulai di server ini ({ $reasons }). Tambahkan force untuk tetap menerimanya.
admin-quest-exists = Quest { $quest } sudah ada di log quest.
admin-quest-not-live = Quest { $quest } tidak sedang berjalan, jadi tidak bisa diselesaikan.
admin-quest-main-never-started = Quest utama { $main } tidak pernah dimulai.
admin-quest-main-ended = Quest utama { $main } sudah berakhir.
admin-quest-conds-not-met = Syarat penerimaan quest { $quest } tidak terpenuhi.
admin-quest-start-rolled-back = Quest { $quest } dibatalkan saat dimulai; quest ini dicoba lagi saat memasuki scene.
admin-quest-single-mode = Quest { $quest } hanya berjalan di luar Mode Co-Op. Keluar dari Mode Co-Op lalu coba lagi.
admin-quest-main-done = Quest utama { $main } sudah selesai dan tidak berulang.
admin-quest-coop-point = Quest { $quest } tidak berada di bawah titik co-op saat ini.
admin-quest-not-rewind = Quest { $quest } bukan langkah putar ulang.
admin-quest-no-content = Quest { $quest } tidak punya konten { $index }; daftar itu berisi { $len }.
admin-quest-settled = Quest { $quest } berakhir { $state } dengan sendirinya saat dimulai.
admin-quest-block-no-steps = quest ini tidak punya langkah
admin-quest-block-no-accept-data = langkah { $quest } tidak punya data penerimaan
admin-quest-block-no-finish-data = langkah { $quest } tidak punya data penyelesaian
admin-quest-block-no-exhibition-data = pameran { $id } tidak punya data
admin-quest-block-unknown-type = server ini tidak bisa membaca { $name }
admin-quest-block-unsupported = server ini tidak menjalankan { $handler }
admin-quest-block-needs-plugin = { $handler } memerlukan plugin { $plugin }
admin-quest-accepted = Menerima quest { $quest }.
admin-quest-rewind-no-row = Quest { $quest } adalah langkah putar ulang tanpa baris penerimaan, jadi relog atau rollback akan membuangnya.
admin-quest-rewind-conds-fail = Quest { $quest } adalah langkah putar ulang yang syarat penerimaannya gagal, jadi relog atau rollback akan membuangnya.
admin-quest-finished = Menyelesaikan quest { $quest }.
admin-quest-not-running-fail = Quest { $quest } tidak sedang berjalan, jadi tidak bisa digagalkan.
admin-quest-failed = Menggagalkan quest { $quest }.
admin-quest-main-cleared = Menghapus quest utama { $main }.
admin-quest-main-finished = Menyelesaikan quest utama { $main }.
admin-quest-main-already-finished = Quest utama { $main } sudah selesai.
admin-quest-main-not-finished = Quest utama { $main } tidak selesai, karena sebuah langkah menolak penerimaan atau penyelesaiannya.
admin-quest-main-ended-rollback = Quest utama { $main } sudah berakhir, jadi hanya quest clear yang bisa memulainya ulang.
admin-quest-main-rolled-back = Melakukan rollback quest utama { $main }.
admin-quest-main-rolled-back-dropped = Melakukan rollback quest utama { $main }, lalu membuangnya, karena tidak ada langkah yang diterima lagi.
admin-quest-bad-action = Aksi quest harus accept, finish, fail, clear, finish-parent, rollback, var, global, state, atau content.
admin-quest-bad-state = Status quest harus unstarted, running, finished, atau failed.
admin-quest-not-running-state = Quest { $quest } tidak sedang berjalan, jadi tidak bisa diatur menjadi { $state }.
admin-quest-state-set = Mengatur quest { $quest } menjadi { $state }.
admin-quest-bad-list = Daftar konten harus finish atau fail.
admin-quest-negative-progress = Progres harus 0 atau lebih, bukan { $value }.
admin-quest-not-running-progress = Quest { $quest } tidak sedang berjalan, jadi progresnya tidak bisa diatur.
admin-quest-no-list-content = Quest { $quest } tidak punya konten { $list } { $index }; daftar { $list }-nya berisi { $len }.
admin-quest-content-set = Mengatur konten { $list } { $index } dari quest { $quest } menjadi { $progress }.
admin-quest-no-var = Quest utama { $main } tidak punya variabel quest { $index }.
admin-quest-var-set = Mengatur variabel quest { $index } dari quest utama { $main } menjadi { $value }.
admin-quest-unknown-global = Tidak ada variabel global quest dengan id { $key }.
admin-quest-global-set = Mengatur variabel global quest { $key } menjadi { $value }.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Token tidak ada atau tidak valid. Kirim salah satu token di [[admin.tokens]] sebagai bearer token.
admin-server-permission-denied = Anda tidak punya izin { $node }, yang diperlukan permintaan ini.
admin-server-region-needed = Permintaan ini memerlukan region. Sebutkan salah satu.
admin-server-bad-region = { $region } bukan nama region. Nama region paling banyak { $max } huruf kecil, angka, dan garis bawah, diawali huruf, dan bukan "global".
admin-server-no-op = Permintaan tidak menyebutkan operasi.
admin-server-spawn-kind = Spawn memerlukan jenis monster atau gadget.
admin-server-product-kind = Jenis produk harus MCOIN, CARD, atau BATTLE_PASS.
admin-server-map-category = Kategori peta harus CATEGORY_ALL, WAYPOINTS, STATUES, DOMAINS, atau WORLD.
admin-server-force-finish = Force hanya berlaku untuk penerimaan quest. Hapus force dari permintaan.
admin-server-quest-action = Permintaan quest memerlukan aksi accept atau finish.
admin-server-audit-kind = Hasil audit memerlukan jenis nickname atau tanda tangan.
admin-server-rename-reason = Reset nama memerlukan alasan daftar hitam IP, audit quest, atau alasan aktif.
admin-server-bad-server-kind = Tidak ada jenis server bernama { $kind }. Jenisnya adalah { $kinds }.
admin-server-export-format = Ekspor ini berformat { $format }, tetapi server ini membaca format { $wanted }. Ekspor ulang pemain dari server yang menulis format { $wanted }.
admin-server-bad-ip = { $ip } bukan alamat IP. Tulis alamat IPv4 atau IPv6, seperti 203.0.113.7.
