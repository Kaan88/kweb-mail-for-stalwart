# A note with the answer to an invitation: what Stalwart 1.3.2 really does

Probed 2026-12-23. The question: when the user answers an invitation over JMAP and writes `participationComment` on their own participant, does the organiser get that text?

**No.** Stalwart 1.3.2 accepts the property, stores it on the guest's own copy and gives it back, but it never leaves the server: not in the iTIP REPLY, not in the answer mail, not in the organiser's event, not in the organiser's `CalendarEventNotification`. There is no error or warning, so an app that offered the note would let the user believe it was delivered. The app therefore offers no note, on any version.

The line in the 1.3.2 change log ("A note an attendee adds when answering an invitation (iCalendar `COMMENT`) is sent to the organizer in the iTIP REPLY and shown in the response e-mail", `CHANGELOG.md:20`) is true, but only for the iCalendar property `COMMENT` of the event. CalDAV clients write that one, and the Exchange protocols are converted to it. JMAP's `participationComment` is not converted to `COMMENT`.

## How it was tried

- Server: the release build `stalwart-x86_64-unknown-linux-gnu.tar.gz` of v1.3.2 (SHA-256 of the archive `93f67daa04f446db3ed077549e116f0aa8cd25e23fc8d26616fcfcdc5c56aa45`), in a cloud container, set up with `dev/stalwart-setup.sh` as it is (`KWEB_TOOLS` pointing to a scratch folder), plus the users `second` and `third`. `tester` invites `second` and `third`; `second` answers. Raw JMAP with basic auth, raw CalDAV for the comparison. All data invented.
- Not tried: a 1.3.1 or older server (their release archives were not to be had, the download address answered 404; what is said about 1.3.1 is from its source), an organiser on another server, an answer to one date of a series, a shared calendar.

## The raw requests

The write in the shape the app uses today, with the note added (accounts: `c` tester, `d` second):

```
second -> [["CalendarEvent/set", {"accountId": "d", "sendSchedulingMessages": true, "update": {"b": {"participants/p1/participationStatus": "accepted", "participants/p1/participationComment": "NOTE-ONE late by ten"}}}, "0"]]
second <- [["CalendarEvent/set", {"accountId": "d", "oldState": "sai", "newState": "sam", "updated": {"b": null}}, "0"]]
```

The guest's own copy afterwards, over JMAP and as CalDAV gives it (the second from another run of the same write, with the text `JSP-NOTE`):

```
"p1": {"calendarAddress": "mailto:second@kweb.test", "@type": "Participant", "name": "Second", "roles": {"required": true}, "participationStatus": "accepted", "expectReply": true, "participationComment": "NOTE-ONE late by ten"}

JSPROP;JSPTR="participants/p1/participationComment":"JSP-NOTE"
```

The organiser got one mail, "Accepted: Probe A @ ...". The note is in none of its parts (`text/plain`, `text/html`, `text/calendar`, `application/ics`). The scheduling lines of its `text/calendar` part, whole (there is no `COMMENT`):

```
METHOD:REPLY
ATTENDEE;CN=Second;ROLE=REQ-PARTICIPANT;PARTSTAT=ACCEPTED;RSVP=TRUE;JSID=p1:mailto:second@kweb.test
```

The guest as the organiser's event shows them afterwards, and the organiser's notification of that kind of answer:

```
"p1": {"calendarAddress": "mailto:second@kweb.test", "@type": "Participant", "name": "Second", "roles": {"required": true}, "expectReply": true, "participationStatus": "accepted"}

{"type": "updated", "comment": null, "eventPatch": {"participants/p1/participationStatus": "accepted"}, ...}
```

## Every case

| Written by the guest over JMAP | Mails to the organiser | Note in the mail |
|---|---|---|
| answer and `participationComment` | 1 | no |
| only `participationComment` changed, same answer | 0 | |
| another answer and another `participationComment` | 1 | no |
| `participationComment` first, the answer in a later write | 1 | no |
| answer and `participationComment: ""` | 1 | no; the empty text is stored and given back as `""` |
| answer and `participationComment: null` | 1 | no; the property is gone |
| answer and `participationComment` on **another** guest (`p2`) | 1 | no; accepted and stored on the user's copy |
| answer and `participationComment`, without `sendSchedulingMessages` | 0 | |
| `participationComment: 42` or `{"a": 1}` | not looked at | accepted, no type check |

- **Length:** the property has no limit of its own. 10,000, 200,000 and 400,000 characters were stored whole; at 600,000 the whole write is refused: `tooLarge`, "Event size 625491 exceeds the maximum allowed size of 524288 bytes." (the limit of the event, `maxICalendarSize`).
- The guest's `participationComment` stays on their copy when the organiser changes the meeting (title changed with `sendSchedulingMessages`).
- An organiser's own `participationComment` does not reach the guest's copy either.

## The comparison: `COMMENT` is sent

This shows that the test would have seen a note.

- **CalDAV**, `PUT` of the guest's copy with `PARTSTAT=ACCEPTED` and `COMMENT:DAV-NOTE`: one mail, the note in all four parts, `COMMENT:DAV-NOTE` in the `text/calendar` part. `COMMENT` changed alone: no mail. The answer changed and the `COMMENT` left as it was: one mail without it.
- **JMAP**, through the raw iCalendar pass-through:

  ```
  second -> {"participants/p1/participationStatus": "accepted", "iCalendar": {"properties": [["comment", {}, "text", "ROUTE-NOTE"]]}}
  ```

  One mail, the note in all four parts, and the organiser's notification says `"comment": "ROUTE-NOTE"`. Changed alone: no mail. The next answer with the comment left as it was: one mail without it. 3004 characters went through whole.

The organiser's stored event does not get the text (looked for in its CalDAV copy after the JMAP pass-through): it is only in the answer mail and in `CalendarEventNotification.comment`.

### Why the app does not use the pass-through

It works on 1.3.2, but it is another feature than the one asked for, with faults of its own:

- It is a property of the whole event, not of the user's participant entry.
- `iCalendar` can only be written whole (`iCalendar/properties` as a path gave `invalidPatch`, "Patch operation failed.", on an event without one), and what is not written back is lost: an `X-INVENTED:keep me` line put on the copy by CalDAV was gone after the write above. An app would have to read `iCalendar` by name (a plain `CalendarEvent/get` leaves it out), add to it and write all of it back.
- The app cannot tell whether the server sends it (next section): 1.3.1 stores the `COMMENT` and leaves it out of the REPLY.

## Telling the servers apart

No reliable way was found for the app's sign-in.

- The JMAP session names no version. `urn:ietf:params:jmap:sieve` has `"implementation": "Stalwart v1.0.0"`, a fixed text in both versions (`crates/jmap-proto/src/request/capability.rs:455`). The session's HTTP answer has no `Server` header, and the OAuth metadata names no version.
- From 1.3.1 to 1.3.2 `crates/jmap-proto/src/request/capability.rs` and `crates/common/src/config/mailstore/capabilities.rs` did not change, so no capability is new. The registry (`x:` objects) differs only in one default (`maxRequestSize` 64 MiB instead of 50 MiB), which an administrator can set.
- A stored `participationComment` or `COMMENT` proves nothing: both versions take them without a word.

## In the source

Paths under `crates/` at tag v1.3.2 unless it says v1.3.1.

- **`participationComment` is known only by name** (`calcard/src/jscalendar/types.rs:96`, `:275`). The conversion of a participant has no case for it, so it falls into the last branch and becomes a `JSPROP` line with the path of the property (`calcard/src/jscalendar/export/convert.rs:634` to `:652`; the line is made in `insert_encoded_jsprop`, `:3207` to `:3225`, where a null value writes nothing). v1.3.1 has the same branch (`export/convert.rs:617` to `:633`). The only other use of the name in 1.3.2 is in the Exchange code, which picks such lines out of a forwarded meeting (`exchange-proto/src/convert/ical/forward.rs:20`, `:223`).
- **What goes into a guest's REPLY:** recurrence id, start, end, duration, due, description, summary and, new in 1.3.2, `COMMENT` (`groupware/src/scheduling/itip.rs:297` to `:310`). Everything else, `JSPROP` too, is dropped (`_ => {}`, `:319`). v1.3.1 has the same list without `COMMENT`.
- **When an answer mail goes out:** the guest is scheduled by this server, a reply is expected, and the answer changed or a resend was forced (for a task also its status, percentage or completion): `groupware/src/scheduling/attendee.rs:123` to `:127`. A change of `COMMENT` alone is allowed (`itip.rs:454`) but is no reason to send.
- **An unchanged `COMMENT` is taken out of the next REPLY:** `drop_unchanged_comments`, `attendee.rs:167`, `:234`, `:412` to `:422`; new in 1.3.2.
- **The answer mail** shows the REPLY's `COMMENT` (`build_reply_summary`, `groupware/src/scheduling/snapshot.rs:532`; `services/src/task_manager/tasks/imip.rs:558`, `:569`); new in 1.3.2. The notification's `comment` is read from the same message (`jmap/src/calendar_event_notification/get.rs:247` to `:262`).
- **Length:** only the event's size is checked for JMAP (`jmap/src/calendar_event/set.rs:1067`; default 524288, `registry/src/schema/structs_impl.rs:19087`). The 512 bytes of `MAX_RSVP_COMMENT_LEN` (`groupware/src/calendar/itip.rs:68`, `:1834`) are for the comment of the server's own answer page, not for JMAP.
- **Rights, read only, not tried:** `participationComment` is not among the properties that count as an answer (`groupware/src/calendar/rights.rs:984` to `:992`), so on a shared calendar with only `mayRSVP` a write that holds it is more than an answer.

## When to look again

If a later release says that `participationComment` is sent or mapped to `COMMENT`, repeat the first case above. The test is one answer with a note: `COMMENT` must be in the `text/calendar` part of the organiser's mail. The app also needs something that tells that release from the older ones.
