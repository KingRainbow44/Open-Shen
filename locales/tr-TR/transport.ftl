### Machine draft. Review it in Crowdin before trusting it.

## Admin errors, the reply to a request that did not run

transport-admin-permission-denied = Bu isteğin gerektirdiği { $node } iznine sahip değilsiniz.
transport-admin-player-offline = Oyuncu { $uid } çevrim dışı. Bu komut çevrim içi bir oyuncu gerektirir.
# $what is a kind and an id, such as "player 100000002" or "account 7".
transport-admin-not-found = Bulunamadı: { $what }.
# $retcode is the game's code and name, such as "retcode -1, RET_FAIL".
transport-admin-rejected = Oyun isteği reddetti ({ $retcode }).
transport-admin-not-here = Bu oyun sunucusu oyuncuyu barındırmıyor. Tekrar deneyin.
transport-admin-wrong-server = Bu istek bu sunucuda çalışmaz.
# $what names a server kind, such as "gate" or "node or dbgate".
transport-admin-unavailable = "{ $what }" kullanılamıyor. Daha sonra tekrar deneyin.
# $what names a server kind or "command".
transport-admin-timeout = "{ $what }" zamanında yanıt vermedi. Daha sonra tekrar deneyin.
transport-admin-internal = Sunucu isteği tamamlayamadı: { $what }.
