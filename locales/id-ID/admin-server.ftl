### Machine draft. Review it in Crowdin before trusting it.

## The admin server's own refusals, in its `[admin] language`.

admin-server-bad-token = Token tidak ada atau tidak valid. Kirim salah satu token di [[admin.tokens]] sebagai bearer token.
admin-server-bad-operator-token = Token operator bukan id akun dan token login. Jalankan open-shen-cli login lagi.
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
admin-server-plugin-message-size = Pesan plugin memuat paling banyak { $channel } byte kanal dan { $payload } byte muatan. Kirim yang lebih pendek.
