# What Stalwart 1.1.0 writes for the sender check (probed 2026-11-16)

Probed on the local test server (`~/tools/stalwart-test`), by delivering mail through its SMTP listener and
reading the headers back over JMAP (`Email/get` with `headers`). Nothing of this touches the owner's server.

## How mail got in

- **Mail made over JMAP** (the seeded mail, `EmailSubmission/set` between the two local users) gets **no**
  `Authentication-Results`, no `Received` and no `Received-SPF`. The server did no checks, so the app shows no mark.
- **Mail over SMTP** gets the full set. The server had a listener named `smtp` on `127.0.0.1:18025`, but it
  answers `503 5.5.1 You must authenticate first` to anyone (the "no login needed" rule is for port 25 itself).
  To probe, a second bind was added to that listener with the admin API and the server restarted:

  ```
  x:NetworkListener/set  update  <id of "smtp">  {"bind": {"127.0.0.1:18025": true, "127.0.0.1:25": true}}
  ```

  The test server now also listens on `127.0.0.1:25` (loopback only). Mail to `tester@kweb.test` from any
  sender is then taken without a login:
  `python -c "import smtplib; ..."` with `smtplib.SMTP('127.0.0.1', 25)` and `send_message(msg, from_addr=..., to_addrs=['tester@kweb.test'])`.
  The server checks SPF, DKIM and DMARC for real; from loopback with a made-up domain they all come out as failed
  or none, and the spam filter marks the message (`X-Spam-Status: Yes`) but still delivers it to the Inbox.

## The header, as Stalwart wrote it

```
Delivered-To: tester@kweb.test
X-Spam-Status: Yes
Received: from mail.example.org (netlimiter.com [127.0.0.1])
	by localhost (Stalwart SMTP) with ESMTP id 4BB28FB60A00000;
	Mon, 16 Nov 2026 14:25:54 +0000
Authentication-Results: localhost;
	spf=none (localhost: no SPF records found for postmaster@mail.example.org) smtp.helo=mail.example.org;
	spf=fail (localhost: domain of someone@example.org does not designate 127.0.0.1 as permitted sender) smtp.mailfrom=someone@example.org;
	iprev=pass policy.iprev=127.0.0.1;
	dmarc=fail (policy not aligned) header.from=example.org policy.dmarc=reject
Received-SPF: fail (localhost: domain of someone@example.org does not designate 127.0.0.1 as permitted sender) ...
X-Spam-Result: ...
X-Spam-Score: spam, score=13.80
Return-Path: <someone@example.org>
Date: ...   (the sender's own headers start here)
```

- The **authserv-id** (first word) is the server's hostname (`localhost` here, the `defaultHostname`), the same
  word as the `by` of the topmost `Received`.
- The order is: `Delivered-To`, `X-Spam-Status`, `Received`, `Authentication-Results`, `Received-SPF`,
  `X-Spam-*`, `Return-Path`, then the sender's own headers. The server's block is **above** every header the sender
  wrote (`Date`, `Message-ID`, `From`, ...).
- JMAP `header:Authentication-Results:asText:all` is refused for `Received` and `Return-Path` as text
  (`Invalid property`); `asRaw` works, and so does the whole-block property `headers` (name and raw value in the
  order they stand). The app asks for `headers` and `from`.

## A forged header is not removed

A message that carried its own `Authentication-Results: kweb.test; dkim=pass header.d=paypal.com; spf=pass; dmarc=pass header.from=paypal.com`
kept it. It stands **below** the server's block, after `Date`, `Message-ID` and `From`. Stalwart neither
removes nor renames it (RFC 8601 section 5 says it should). So the app believes only the topmost
`Authentication-Results` whose authserv-id equals the `by` host of the topmost `Received`, and only when no header of the
sender's own (From, To, Subject, Date, Message-ID, MIME-Version, Content-Type, Reply-To) stands above it
(`core/src/sender_check.rs`). Since 2026-12-06 (after two reviews) it must also stand inside the block the server
writes on delivery, as the probe below shows it: the block starts with `Delivered-To`, holds only `Delivered-To`,
`Received`, `Authentication-Results`, `Received-SPF` and `X-Spam-*`, ends on the first `Return-Path`, and its
`Received-SPF` names the same host (`receiver=`) as the `by` of its `Received`. Anything else is "not checked".

## What the app does with it

`Core::sender_check(message_id)` asks for `headers` and `from` live, keeps nothing, and gives Verified (DMARC pass, or
a DKIM signature or SPF pass for the From domain), Failed (DMARC fail, or a DKIM or SPF fail for it with no pass),
Unverified (nothing passes for the From domain, or only for another domain) or Not checked (no header of the
server's): the last shows no mark. Shared mail is not checked (`sender_check` is for the own account only, and a
shared message is never cached or computed here).

## Probe of 2026-12-06: what each road writes

Local test server only (Windows PC, `~/tools/stalwart-test`, started and stopped for the probe). Each message carried a
sender-written `Authentication-Results: 127.0.0.1; dmarc=pass header.from=paypal.com` and `Return-Path` at the top of
its own headers, then From, To, Subject.

- **(a) SMTP on port 25, no login:** the server wrote `Delivered-To`, `X-Spam-Status`, `Received` (`by localhost`),
  `Authentication-Results: localhost; ...`, `Received-SPF: softfail (...) receiver=localhost; ...`, `X-Spam-Result`,
  `X-Spam-Score`, `Return-Path`; the sender's own copy and its `Return-Path` followed, below `Date` and `Message-ID`.
- **(b) authenticated submission from `second` to `tester`:** not probed. The `smtp` listener on 18025 offers no AUTH
  without TLS and nothing listens on 587 or 465 on this setup. Not known what the server writes there.
- **(c) `Email/import` over JMAP into tester's Inbox:** the server wrote nothing; the message's first header is the
  sender's `Authentication-Results`.
- Also not probed: SMTP delivery with the server's checks switched off.

So the rule takes the strict side: the whole block shape above is required, and on a road where the server writes no
`Delivered-To`/`Received-SPF` pair (c, and whatever b and checks-off do) the result is "not checked". What is left:
a sender on a road where the server writes nothing at all, or only `Delivered-To` and `Received`, could write the
rest of the block (`Authentication-Results`, `Received-SPF` naming the server, `Return-Path`) right under it; headers
alone cannot tell that apart. Probing (b) and checks-off would show whether such a road exists for mail from outside.
