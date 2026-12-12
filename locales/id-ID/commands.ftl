### Machine draft. Review it in Crowdin before trusting it.

## Built-in commands

commands-help-summary = Menampilkan daftar perintah yang boleh Anda jalankan, atau menjelaskan salah satunya.
commands-target-summary = Mengingat target untuk perintah berikutnya, atau melupakannya.

## Lists and hints joined onto other messages

# $rest is every item but the last, joined with commands-list-separator.
commands-list-or = { $rest } atau { $last }
commands-list-and = { $rest } dan { $last }
# Quoted so its space survives; "、" in Chinese and Japanese.
commands-list-separator = {", "}
commands-did-you-mean = Maksud Anda { $names }?
commands-type-help = Ketik help untuk melihat daftar perintah.
commands-usage = Penggunaan:
commands-expected-parameter = parameter bernama
commands-and-more = { $shown }, dan { $more } lainnya
commands-none = tidak ada
# Ends a chat reply too long for the client, after its first messages.
commands-chat-cut = Sisa balasan ini dipotong setelah { $messages } pesan.

## Parse errors

commands-error-unclosed-quote = Tanda kutip yang dimulai di sini tidak pernah ditutup.
commands-error-unknown-command = Tidak ada perintah bernama "{ $name }".
commands-error-expected = Diharapkan { $expected }, tetapi mendapat "{ $got }".
commands-error-expected-at-end = Diharapkan { $expected } di akhir baris.
commands-error-missing-target = Perintah ini memerlukan target. Ketik @s, uid, atau nickname, atau ingat target dengan target.
commands-error-not-a-number = Diharapkan bilangan bulat untuk { $name }, tetapi mendapat "{ $got }".
commands-error-not-a-float = Diharapkan angka untuk { $name }, tetapi mendapat "{ $got }".
commands-error-not-a-duration = Diharapkan durasi untuk { $name }, seperti { $examples }, tetapi mendapat "{ $got }".
commands-error-duration-too-long = "{ $got }" lebih lama dari batas { $max } detik.
commands-error-out-of-range = { $name } harus dari { $min } sampai { $max }, tetapi mendapat { $got }.
commands-error-unknown-choice = "{ $got }" bukan { $name } yang valid.
# $noun is one of the commands-noun-* messages, such as "item".
commands-error-bad-id = "{ $got }" bukan id { $noun } yang valid.
commands-error-no-such-id = Tidak ada { $noun } dengan id { $id }.
commands-error-no-such-name = Tidak ada { $noun } bernama "{ $name }".
# $things is one of the commands-noun-* messages for $count, such as "avatars".
commands-error-ambiguous = "{ $name }" cocok dengan { $count } { $things }: { $candidates }. Ketik id-nya.
commands-error-bad-selector = "{ $got }" bukan target. Ketik @s, @a, @w, @<uid>, uid, atau nickname.
commands-error-self-needs-player = Hanya pemain yang bisa menargetkan @s. Ketik uid atau nickname sebagai gantinya.
commands-error-unknown-uid = Tidak ada pemain yang dikenal dengan uid { $uid }. Tulis @{ $uid } untuk tetap menargetkannya.
commands-error-ambiguous-target = "{ $word }" terbaca sebagai target sekaligus sebagai <{ $argument }> untuk target yang diingat. Tulis target sebagai @<uid> atau @s.
commands-error-target-past-unknown = Server ini tidak bisa membaca <{ $name }>, jadi tidak bisa menemukan target di baris ini. Sebutkan target dengan target, atau target permintaan, dan hapus dari baris.
commands-error-player-past-unknown = "{ $word }" muncul setelah <{ $name }>, yang tidak bisa dibaca server ini, jadi tidak bisa menjadi target. Beri tanda kutip jika bukan pemain, atau hapus dan sebutkan target dengan target atau target permintaan.
commands-error-bad-uid = "{ $got }" bukan uid yang valid.
commands-error-no-such-player = Tidak ada pemain online bernama "{ $name }".
commands-error-ambiguous-player = "{ $name }" cocok dengan { $count } pemain online: { $uids }. Ketik uid-nya sebagai gantinya.
commands-error-not-a-coordinate = Diharapkan koordinat untuk { $axis }, seperti 120, ~ atau ~-5, tetapi mendapat "{ $got }".
commands-error-short-position = Posisi adalah satu pemain atau tiga koordinat, x y z, tetapi mendapat { $got } koordinat.
commands-error-many-as-position = "{ $got }" menunjuk lebih dari satu pemain, sedangkan posisi menunjuk satu. Ketik @<uid> atau nickname.
commands-error-scene-after-player = Scene hanya boleh mengikuti tiga koordinat, x y z, jadi "{ $got }" tidak bisa mengikuti pemain.
commands-error-too-long = { $name } panjangnya { $chars } karakter, melebihi batas { $max }.
commands-error-too-few = { $name } memerlukan setidaknya { $min } nilai, tetapi mendapat { $got }.
commands-error-incomplete = Perintah belum lengkap.
commands-error-unexpected = Perintah berakhir sebelum "{ $got }".
commands-error-unknown-parameter = Tidak ada parameter bernama "{ $got }". Perintah ini menerima { $params }.
commands-error-parameter-shaped = "{ $got }" terbaca sebagai parameter bernama. Untuk memakainya sebagai <{ $name }>, beri tanda kutip.
commands-error-not-one-word = { $name } tidak bisa dibaca dari satu kata.
commands-error-repeated-parameter = Parameter { $name } diberikan dua kali, sebagai "{ $first }" dan "{ $second }".
commands-error-no-such-page = Tidak ada halaman { $page }. Ketik help { $pages } untuk halaman terakhir.

## A relative position (~) that could not be made absolute

commands-unresolved-no-position = Posisi dengan ~ dimulai dari posisi Anda, sedangkan konsol, CLI, dan API admin tidak punya posisi. Ketik posisi sebagai X Y Z.
commands-unresolved-unread = Posisi Anda tidak bisa dibaca untuk ~. Ketik posisi sebagai X Y Z.
commands-unresolved-other-scene = Posisi dengan ~ dibaca di scene Anda { $current }, jadi tidak bisa menunjuk scene { $scene }. Hapus scene-nya, atau ketik posisi sebagai X Y Z.
commands-unresolved-too-far = Koordinat dengan ~ melewati nilai terbesar yang bisa ditampung koordinat.
commands-unresolved-other-world = Pemain { $uid } tidak berada di dunia Anda, jadi ~ tidak bisa menempatkannya. Gunakan tp @{ $uid } @s untuk membawanya ke Anda.
commands-unresolved-offline = Pemain { $uid } sedang offline. Perintah ini memerlukan pemain yang online.

## A command reading an argument its own tree never gave it

commands-argument-missing = Perintah membaca argumen { $name }, yang tidak pernah diterimanya.
# $wanted is one of the commands-argument-as-* messages.
commands-argument-mistyped = Perintah membaca argumen { $name } sebagai { $wanted }, padahal bukan.
commands-argument-as-int = bilangan bulat
commands-argument-as-u32 = bilangan bulat mulai dari 0
commands-argument-as-float = angka
commands-argument-as-id = id
commands-argument-as-ids = daftar id
commands-argument-as-text = teks
commands-argument-as-words = daftar kata
commands-argument-as-position = posisi
commands-argument-as-list = daftar

## Completion hints, shown after <name> in parentheses

commands-hint-range = { $min } sampai { $max }
commands-hint-float = angka
commands-hint-duration-open = { $min } detik atau lebih, misalnya 90 atau 2h
commands-hint-duration = { $min } sampai { $max } detik, misalnya 90 atau 1m30s
commands-hint-lookup = nama atau id { $noun }
commands-hint-player = @s, @a, @w, uid, atau nickname

## Help

commands-help-commands-page = Perintah (halaman { $page } dari { $pages })
commands-help-permissions-page = Izin (halaman { $page } dari { $pages })
commands-help-next-page = Ketik help { $next } untuk halaman berikutnya, atau help <command> untuk detail.
commands-help-details = Ketik help <command> untuk detail.
commands-help-aliases = Alias: { $aliases }.
commands-help-showing = Menampilkan { $shown } dari { $paths } path.
commands-help-narrow = Ketik { $help } <subcommand> untuk mempersempitnya.
commands-help-permission = Izin: { $node }
commands-help-parameter = Parameter:
commands-help-targets-player = Menargetkan pemain, online atau offline.
commands-help-targets-online = Menargetkan pemain yang online.

## Running a line

commands-denied = Anda tidak punya izin { $node }, yang diperlukan perintah ini.
commands-no-command = Tidak ada perintah bernama { $name }.
commands-target-set = Perintah sekarang ditujukan ke { $player }.
commands-target-cleared = Perintah tidak lagi ditujukan ke pemain yang diingat.
commands-no-memory = Tidak ada yang mengingat target di sini. Tambahkan @<uid> ke setiap baris sebagai gantinya.
commands-no-world = Operator tidak punya dunia untuk @w. Ingat seorang pemain dengan target, lalu @w berarti dunianya.
commands-no-world-typed = Operator tidak punya dunia untuk @w. Tambahkan @<uid> ke baris sebagai gantinya.
commands-self-needs-player = Hanya pemain yang bisa menargetkan @s. Tambahkan @<uid> ke baris sebagai gantinya.
commands-needs-target = Perintah ini memerlukan target. Tambahkan @<uid> ke baris.
commands-needs-target-remember = Perintah ini memerlukan target. Tambahkan @<uid> ke baris, atau ingat target dengan target.
commands-nobody-online = Tidak ada pemain yang online.
commands-ran = Perintah berhasil dijalankan.
commands-failed = Perintah gagal.

## A line run for several players

commands-fan-ran-all = Perintah berhasil dijalankan untuk { $total } pemain.
commands-fan-ran-some = Perintah berhasil dijalankan untuk { $ran } dari { $total } pemain.
commands-fan-failed-all = Perintah gagal untuk semua { $total } pemain.
commands-fan-none-in-time = Tidak ada pemain yang mengonfirmasi perintah tepat waktu.
commands-fan-late = Pemain { $uid } tidak menjawab tepat waktu. Perintah mungkin masih selesai di sana; periksa sebelum menjalankannya lagi.
commands-fan-unsent = Waktu perintah habis sebelum mencapai pemain { $uid }. Jalankan lagi untuk pemain itu.
commands-fan-player = Pemain { $uid }:
commands-fan-more = ...dan { $more } lainnya.

## Permission changes

commands-account-set = Akun { $id } sekarang memegang { $set }.
commands-account-gap = Node { $node } tidak memberikan satu pun subperintahnya. Tambahkan { $grant } untuk memberikan subperintah itu saja.
commands-account-replaced = Mengganti set izin pada { $count } akun.

## The thing one row of a table is, as messages name it: "No item is called ..."

commands-noun-abyss-war-level = { $count ->
   *[other] level perang Abyss
}
commands-noun-activity = { $count ->
   *[other] event
}
commands-noun-amusement-stage = { $count ->
   *[other] tahap wahana
}
commands-noun-avatar = { $count ->
   *[other] karakter
}
commands-noun-catchable-monster = { $count ->
   *[other] monster
}
commands-noun-chess-map = { $count ->
   *[other] peta catur
}
commands-noun-daily-task = { $count ->
   *[other] misi harian
}
commands-noun-drop-tag = { $count ->
   *[other] tag drop
}
commands-noun-dungeon = { $count ->
   *[other] Domain
}
commands-noun-effigy2-level = { $count ->
   *[other] level effigy
}
commands-noun-effigy-challenge = { $count ->
   *[other] tantangan effigy
}
commands-noun-expedition-path = { $count ->
   *[other] rute ekspedisi
}
commands-noun-explore-area = { $count ->
   *[other] area eksplorasi
}
commands-noun-fish-bait = { $count ->
   *[other] umpan ikan
}
commands-noun-fungus = { $count ->
   *[other] fungi
}
commands-noun-fungus-cultivate = { $count ->
   *[other] budi daya fungi
}
commands-noun-fungus-plot-dungeon = { $count ->
   *[other] Domain cerita fungi
}
commands-noun-fungus-training-dungeon = { $count ->
   *[other] Domain latihan fungi
}
commands-noun-gadget = { $count ->
   *[other] gadget
}
commands-noun-gallery = { $count ->
   *[other] galeri
}
commands-noun-gcg-card = { $count ->
   *[other] kartu
}
commands-noun-gcg-char = { $count ->
   *[other] kartu karakter
}
commands-noun-gcg-guest = { $count ->
   *[other] tamu permainan kartu
}
commands-noun-gcg-level = { $count ->
   *[other] level permainan kartu
}
commands-noun-group = { $count ->
   *[other] grup
}
commands-noun-group-config = { $count ->
   *[other] konfigurasi grup
}
commands-noun-group-link = { $count ->
   *[other] tautan grup
}
commands-noun-group-var = { $count ->
   *[other] variabel grup
}
commands-noun-hide-and-seek-map = { $count ->
   *[other] peta petak umpet
}
commands-noun-home-module = { $count ->
   *[other] modul rumah
}
commands-noun-irodori-level = { $count ->
   *[other] level Irodori
}
commands-noun-irodori-theme = { $count ->
   *[other] tema Irodori
}
commands-noun-item = { $count ->
   *[other] item
}
commands-noun-level-tag = { $count ->
   *[other] tag level
}
commands-noun-main-quest = { $count ->
   *[other] quest utama
}
commands-noun-monster = { $count ->
   *[other] monster
}
commands-noun-monster-affix = { $count ->
   *[other] afiks monster
}
commands-noun-mp-play = { $count ->
   *[other] permainan multipemain
}
commands-noun-open-state = { $count ->
   *[other] status buka
}
commands-noun-point = { $count ->
   *[other] titik
}
commands-noun-product-card = { $count ->
   *[other] produk kartu
}
commands-noun-product-mcoin = { $count ->
   *[other] produk Genesis Crystal
}
commands-noun-quest = { $count ->
   *[other] quest
}
commands-noun-rand-task = { $count ->
   *[other] misi acak
}
commands-noun-ranked-gallery = { $count ->
   *[other] galeri pertandingan peringkat
}
commands-noun-running-quest = { $count ->
   *[other] quest
}
commands-noun-scene = { $count ->
   *[other] scene
}
commands-noun-server-buff = { $count ->
   *[other] buff server
}
commands-noun-slab-dungeon = { $count ->
   *[other] Domain lempeng
}
commands-noun-spawnable-gadget = { $count ->
   *[other] gadget
}
commands-noun-suite = { $count ->
   *[other] suite
}
commands-noun-talk = { $count ->
   *[other] percakapan
}
commands-noun-vintage-hunt = { $count ->
   *[other] perburuan vintage
}
commands-noun-unknown = { $count ->
   *[other] nilai
}
