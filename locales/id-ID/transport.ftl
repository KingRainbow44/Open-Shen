### Machine draft. Review it in Crowdin before trusting it.

## Admin errors, the reply to a request that did not run

transport-admin-permission-denied = Anda tidak punya izin { $node }, yang diperlukan permintaan ini.
transport-admin-player-offline = Pemain { $uid } sedang offline. Perintah ini memerlukan pemain yang online.
# $what is a kind and an id, such as "player 100000002" or "account 7".
transport-admin-not-found = Tidak ditemukan: { $what }.
# $retcode is the game's code and name, such as "retcode -1, RET_FAIL".
transport-admin-rejected = Game menolaknya ({ $retcode }).
transport-admin-not-here = Server game ini tidak menampung pemain tersebut. Coba lagi.
transport-admin-wrong-server = Permintaan ini tidak dijalankan di server ini.
# $what names a server kind, such as "gate" or "node or dbgate".
transport-admin-unavailable = "{ $what }" tidak tersedia. Coba lagi nanti.
# $what names a server kind or "command".
transport-admin-timeout = "{ $what }" tidak menjawab tepat waktu. Coba lagi nanti.
transport-admin-internal = Server gagal menyelesaikan permintaan: { $what }.
