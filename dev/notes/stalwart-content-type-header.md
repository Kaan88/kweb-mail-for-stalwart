# Reading the top content type of a message (2026-12-06)

Checked on the local test Stalwart 1.1.0 only (user `tester`, never the owner's server).

`Email/get` with `properties: ["id", "header:Content-Type:asText:all"]` is accepted and answers each
message with an array holding the header text, for example `["text/plain; charset=\"utf-8\""]` or
`["multipart/alternative; boundary=\"...\""]`. The core reads it in `Connection::encrypted_flags` and
stores `messages.encrypted` (`crypto::content_type_is_encrypted`: `multipart/encrypted`,
`application/pkcs7-mime`).

Not seen: a real encrypted message on the server (the local mailbox has none), and how a server that
refuses the property answers. The call is separate from the recipients fetch (`Connection::receivers`)
for that reason: a refusal only skips the flag, and `fill_encrypted` (`core/src/sync/mod.rs`) does not
ask again for six hours.
