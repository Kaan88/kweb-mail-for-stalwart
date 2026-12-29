# Rules: S/MIME and OpenPGP

Binding for every change here. Short form of what was decided; why and how is in [m9-encryption.md](../history/m9-encryption.md). Replace what is outdated instead of adding.

## Encryption

- Off by default, free when off. Private keys, passphrases, PINs, session keys and decrypted text never reach a log, an error, the cache or a notification. Private keys live only in the secret store, in memory for one call, zeroized. Decrypted text is made again on each open; decrypted files are written only on a tap, into a cache folder that is emptied.
- Protected mail is made once in the user's own send call and kept with the row (`drafts.raw`, `ffi/crypto_send.rs`, `flush.rs make_copy`), so a retry uploads the same bytes. Anything missing, or a card failure, stops the call before anything is stored as sending, with the draft intact. Mail that asked for protection is never sent plain. A draft to be encrypted, or quoting decrypted text, is never saved to the server.
- A status is good news only for a valid signature from a key the user has whose address is the From address. A certificate that only came with the message is "not checked"; a status says when it covers only part of the message.
- OpenPGP without an integrity packet is refused. A decrypted part is shown alone, S/MIME content alone with remote content off.
- Nothing is imported or trusted by itself; an Autocrypt or WKD key is "verified" only when the user says so. WKD and revocation requests start only from a tap; a revocation request carries only the certificate id. A PIN goes only into VERIFY and is zeroized. The card simulator transport exists only in the debug source set.
