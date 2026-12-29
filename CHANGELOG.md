# Changelog

## 0.3.9

- Stalwart 1.4: a meeting you organise is recognised as yours again, so its guests are named and told when you change or cancel it.
- Filters: rules saved in Bulwark 1.26 can be edited in the app again. New: "address contains", which looks at the address and not at the name. In "starts with" and "ends with", the characters * and ? now stand for themselves, as in Bulwark; an older rule that used them as wildcards becomes "matches pattern" and goes on matching the same mail.
- Filters: a script whose rules were edited by hand is no longer rewritten when rules of other tools stand below them; it is shown as text until you decide. A second copy of a rule that Bulwark 1.26.1 left behind is removed at the next save. An attachment type such as *.* is refused, because it names no type.
- Assistant: people invited to a single date of a repeating meeting are named on the card, like everyone else who hears of the change.
- Files: a file or folder name with accents typed on a Mac is accepted by Stalwart 1.4. "Keep both" works for very long names too.
- Calendar: your own meeting no longer shows as an invitation when one of your other addresses is among the guests. The device calendar page says that guests are not told about changes made in the phone's calendar.

## 0.3.8

- Assistant: sign in with ChatGPT to use your ChatGPT plan, with no API key. The chat can now also search by sender, unread, files and dates; mark a folder read; rename, move or delete folders and delete labels; reorder or remove filter rules; take mail out of Spam, or delete it for good from Trash or Spam; list and cancel scheduled messages; manage trusted senders for pictures, sending addresses and masked addresses; switch folder notifications; and add a repeat or reminders to a new event or task. Each change waits for your tap on its card, and anything that deletes or cancels asks first.
- Conversations: your drafts look like drafts (a pencil and "Draft") and open in Compose with a tap; a message on its way shows "Sending", and a scheduled one "Scheduled for …".
- Fixes from the release review: a message just sent or scheduled can no longer be reopened as a draft before the next sync, and a new message with only text, not yet on the server, is no longer thrown away when you open it again and leave.
- Signed and encrypted mail: a subject or a name with letters such as ğ or é no longer breaks the headers of a protected message, which used to push Message-ID and Content-Type into the text of the mail. Header values are also cleaned of line breaks, and a very long subject, name or file name no longer makes a line longer than mail servers accept.
- Characters: é, €, curly quotes and every other named or numbered HTML character now show as the character itself in quotes, forwards, search results, the away message and what the assistant reads.
- Stalwart 1.3: an event description written as HTML shows as text instead of tags, and editing one saves plain text; a filter pattern with look-around or back-references, which the server refuses, is caught before saving and names the rule; as an administrator you can no longer switch off the domain you sign in with.
- Filters: a rule whose text contains the server's own rule markers stays harmless text (Bulwark 1.24), and rule values are written on one line as Bulwark writes them.
- Assistant: the part of a request that does not change stays the same from turn to turn, so services that cache it answer faster and cost less.
- Assistant: "Accept, and accept the rest in this chat" is offered only for the changes that may really happen by themselves; cards that switch something show the new state under "New state" rather than "Now"; a finished rename names the new folder; and the texts no longer claim the assistant never deletes mail, since it can offer to, on a card you tap.
- Fixes: a reply you schedule from a conversation shows "Scheduled for …" straight away; Save and the switches wait while ChatGPT sign-in runs; the keyboard closes when you leave Compose; the helper text on Manage folders clears the gesture bar; and the assistant's step lines no longer show internal ids.
- Mail lists: a small mark shows what you answered or forwarded, and mail without a sender name shows the name you gave that address in your contacts, also in notifications.
- Unsubscribe by mail is sent from the address the newsletter came to, so the list recognises it. When that cannot be found out, or you cannot send from that address, nothing is sent, so the list does not learn another of your addresses.
- Compose: a reply can take along the original message's files with one tap, and an address such as gmial.com brings a quiet "Did you mean …?" that never blocks sending.
- Launcher: hold the app icon for Compose and Search. What you were writing stays open underneath, also after you send the new message.
- Calendar: changing, deleting or restoring one occurrence of a repeating event leaves the other occurrences untouched, and undoing a change to one occurrence of a meeting no longer tells the guests it was cancelled. Changing or deleting a meeting that is over no longer promises a mail to its guests, since the server sends none. Before a meeting you organise is deleted, the question names the guests who get a cancellation; nobody else is told, and nothing is deleted when they could not be checked.
- Sign-in: when the server no longer accepts an account's sign-in, its mail list says so and offers to sign in again, and a tap on "Sign-in needed" in the account list opens the sign-in. Before, the list looked as always while no new mail came.
- Uploads that take longer than a minute no longer fail: large attachments, and files on a slow connection.
- Compose: what you write while a file uploads is saved straight away. Text or files changed while an earlier save was still running are always saved, also when you leave the app at once, switch the account or reopen the draft during an upload, or stop at the question for a passphrase. Send waits for a file from the moment you pick it.
- Drafts from another mail program: pictures that came as parts of the message are kept as attached files when you change the draft here; before, they were lost with the first save. A draft too long to be read whole is not opened for changes, so it is never saved cut short.
- Compose: a message that is already being sent no longer opens as a draft you can change, since the change would not have been sent; the screen says so, and opens the draft when you tap Undo.
- Compose: tapping the words To, Cc, Bcc and Subject goes to their field.
- Sharing into the app: when the account you picked cannot be opened, nothing is written from another one.
- Connections prefer a post-quantum key exchange when the server offers it, and several libraries were updated.

## 0.3.7

- Compose: a recipient takes one line again (since 0.3.6 an empty line followed each recipient field); the field labels no longer wrap with large text, sit level with the chips, and a chip keeps its remove button at the largest text size.

## 0.3.6

- Sending: "Sending in 5 seconds… Undo" shows on whatever screen you are on, also above a conversation's Reply bar; 5 seconds is the new default and counts from when the bar appears; after Send you return to where you wrote the message. When the server's answer is lost, Undo stays on offer and is carried out as soon as the outcome is known, and a message is still never sent twice.
- Addresses: tap a sender's picture, an address or a compose chip to copy it, write to it, open or add the contact, or find mail with it.
- Compose: Enter and Tab take the highlighted suggestion (a fully typed address stays as typed), and the cursor and styles survive rotating the phone. The app reopens where you were if Android closed it in the background, with unsaved event and contact forms kept.
- Startup and reading: no more "cannot be opened" screen while an account is still opening, and Remove asks first; mail no longer goes blank after showing pictures; mail to your aliases counts as yours; a failed first sync says why; a bar in the Inbox when notifications are off.
- Filters and away message work with Stalwart 1.2 (its "managed" script, a hand-written "vacation" script left alone), body conditions match Bulwark's, a "Delivered to" condition, and the server's own rules are kept.
- Accessibility: settings rows read as one item with their state, section titles are headings, tasks are read with their name and state.
- Assistant: services without a key (such as a local Ollama) get the sparkle actions; draft cards are marked "Draft — not sent" and can be edited before you save them; switching service with unsaved edits asks first.
- Sign-in renewal no longer slows every request down while offline.

## 0.3.5

- Signed and encrypted mail: S/MIME certificates are checked up to the phone's authorities, a revocation check runs on your tap, and OpenPGP security keys work over NFC and USB.
- Calendar and Tasks: long-press to choose several entries, then mark done or not done, move the date or delete with Undo; deleting a meeting you organise sends cancellations.
- The event editor tells the guests of a changed meeting, after asking and naming them.
- Assistant: a context size per service (Small, Normal, Large), long mails read in parts, free time and event and task search. From the chat it can mark tasks done, change due dates and delete tasks; change or delete events, also one occurrence, with updates to guests; answer invitations, report spam, block a sender, unsubscribe and move mail to Trash; make drafts and contacts. Each is a card you tap, with Undo.

## 0.3.4

- Second navigation review: TalkBack names on the main buttons, a Starred tile that counts right, Home tiles that open the right thing with Back returning to Home, Discard draft in compose, a search that opens the keyboard once, and your place kept in a conversation after the assistant.
- Tasks: Mark done and Mark as not done.
- Settings shows whose settings they are, with This account and App groups. The drawer lists the standard folders first, labels open in the mail list, the list menu has Mark all as read, and search works with only filters.
- The bottom bar stays the same across accounts, accounts with the same first letter get two-letter avatars.
- Large text and edge-to-edge fixes, the formatting bar sits on the keyboard, cleaner previews, and wording fixes.
- Assistant: answers show Markdown, with a question before a link opens; deleting earlier chats can be undone.
- A new README with screenshots.

## 0.3.3

- Navigation: the drawer folds its folders and has a Scheduled entry, each account has its own avatar colour, the Home tile and Back behave as expected, the folder chip shows where you are, and tapping a tab scrolls to the top.
- Search: it knows its scope, offers filters and remembers recent searches.
- Settings: reorganised, with Account management in one place.
- Reading: the thread's top bar shows the subject.
- Calendar: jump to a date from the month title; days with entries have dots.
- Files: tapping a part of the path goes there. Many smaller fixes.
- Back: predictive back with screen transitions.
- Assistant: it can propose filter rules, an away message, labels and folders as cards that you approve (never automatic), and it has prompt templates.
- Away message: ending it now also stops replies sent through filters.
- "Catch me up" is now called "Summarize mail with AI".

## 0.3.2

- Writing: compose templates, saved sentences you insert while writing.
- Accounts: swipe up or down on the avatar to switch account, Gmail-style; accounts that need signing in again are skipped.
- Assistant: earlier prompts to pick from again, the assistant button is easier to reach (mail list and thread bars), the chat follows a new answer, and its mail search returns up to 100 results.
- Reading: long threads scroll smoothly with the list's own fling, and a thread opens at the first unread mail, also when older mail arrives later.
- Notifications: a mail you mark unread again no longer notifies a second time.
- Replies: Outlook forwards are no longer folded wrongly, and tracking pixels are stripped from quotes.
- Delivery: Google push never leaves an account without a way to be notified.
- Sending: a send whose recipients were all refused stays a draft with the server's reply, and a refused send never counts as sent.
- Calendar: edits made in the phone's calendar are no longer lost.
- Filters: the filter editor no longer locks up or loses rules.
- Security: the sender check is stricter about which server's result it believes.
- Notices: invitation and share notices from the server show once and are not removed for other devices.
- Fixes in the updater and Catch me up.

## 0.3.1

- Writing: replies and forwards look like Gmail's (the quoted mail under a "On ... wrote:" line, the forwarded header in Gmail's form), and the compose field takes rich text (bold, italic, lists and links) that is sent as HTML with a plain-text copy.
- Writing: a forward puts your signature above the forwarded header, as Gmail does; Enter continues a list and ends it on an empty item, also from a hardware keyboard.
- Writing: a signature or name changed on the server shows at once in a new draft, not after the next hourly refresh; offline, the saved one is used.
- Reading: the long history of an Outlook reply folds in the thread view like other quotes.
- Replies: hidden tracking pixels in the quoted mail are no longer copied into your reply.

## 0.3.0

- Reading: a mail with a table much wider than the screen now shows its text at full size; only the table is made smaller, as in Gmail, and a wide table in a folded quote is fitted when the quote is opened.
- Assistant: Anthropic as a protocol of its own is gone; every service speaks the OpenAI protocol, and you can keep several, each with its own name, address, model, key and agreement, and pick the one in use. Your OpenAI-compatible service is carried over with its key; an Anthropic setup is removed, and if it was in use the assistant is switched off.
- Assistant: the chat works the same with Gemini, Mistral, DeepSeek, Groq and OpenRouter: a refused request is no longer taken for a model without tools, what a service sends with its tool calls (Gemini's signatures, reasoning) goes back to it, and the model no longer claims it can only read when it can suggest changes.
- Fixes from a review of the week: Undo stays for the mail already marked when Mark all as read fails part-way, and mail in the oldest second of the loaded part is marked too; deleting a domain removes only the DKIM keys the server says are that domain's; the Files bar counts exactly what Delete and Move act on; a key typed for one assistant service is not sent to another address.

## 0.2.9

- Reading: a mail whose table of short cells grew with the text no longer wraps its running text at two thirds of the screen; tables without a width of their own are drawn back at their size. Web addresses written as plain text are links, in HTML and plain-text mail.
- Files: choose several entries with a long press (as in the mail list), then move or delete them together.
- Server administration: an Actions screen, as in Stalwart's own: reload settings, certificates, lookup stores and blocked addresses, update apps, empty caches, pause and resume the outgoing queue, a DMARC check and a spam check.
- Assistant: models that cannot chat are left out of the model list, and "the service does not know this model or address" now says which of four things went wrong; the effort levels come from the service itself, for OpenAI-compatible services and Anthropic alike, and are sent only where the service offers them.

## 0.2.8

- Writing: the assistant's "Draft a reply" has nine choices to tap before it starts (accept, decline, ask for details, propose a meeting, thanks, short, formal, friendly, a named language), at most one of each kind; what you type still wins.
- Menus: a long press in the folder drawer, the Files list and the Delivery and Queue screens opens the menu at your finger, not at the far edge of the row.
- Reading: a mail with one wide fixed element (an Outlook-style signature table) is no longer shrunk to unreadable text; the page is laid out again at the mail's width with the text size scaled back up.

## 0.2.7

- Writing: "Draft a reply" in the assistant menu of a reply or forward, with an optional hint; "Put in reply" puts it above the quote, with Undo. Translate lists every language by its own name, with search and the recent ones first.
- Reading: PDF attachments open in the app (pinch zoom, "Open with"); a drag that starts inside a zoomed mail stops at its edge, only one that starts at the edge changes conversation; a long forwarded message is no longer folded for its length.
- Server administration: domains (with DKIM keys and a guarded delete), background tasks, reports and the cluster.
- Push through Google: after switching it on for one account, the app offers to switch it on for the other accounts that still keep the permanent connection (one of them keeps the status-bar entry).
- Icons in every context menu.
- Fixes from a review of everything since 0.2.4: Mark all as read no longer marks unseen new mail on the server; opening at the first unread stops following after 3 s; very tall PDF pages no longer crash; task delete and retry are guarded in the core; a race in the download service.

## 0.2.6

- Reading a mail: a mail laid out for a wider screen (most newsletters) keeps its own layout and is scaled down until it fits, instead of having its tables squeezed; pinch zoom works, only the mail scales, and the zoomed mail moves inside the frame it had when fitted, handing a drag at its edge on to the pager or the page.
- Mark all as read in a folder (the folder's menu in the drawer, also with its subfolders when they are shown), with Undo; unread mail older than the cached part is marked on the server too.
- A conversation opens at the first message that was unread.
- Home and attention: a finding for a mail you sent that asks something and has had no answer for 3 to 14 days, with Open; it needs no assistant and has its own switch.
- The account menu always opens fully. url 2.5.9 (RUSTSEC-2026-0592).

## 0.2.5

- Reading a mail: the sender check, Unsubscribe, labels and the encryption mark share one compact row; quoted text folds in long conversations (only a quote with nothing after it, or a long one); mail is fitted to the screen (tables, pictures, long words) and only the mail content zooms; a pinch and a swipe at the edge of a wide mail no longer fight the pager.
- Notifications: a Copy code button for verification codes, first among the buttons, on an unlocked phone only; it can be switched off in Notifications.
- Writing: the recipient's name after a greeting and the rest of a sign-off are offered as a suggestion (switch in Swipes and actions).
- Settings is in the account menu; the Home unread count can cover chosen folders; the assistant's "Your instructions" can be 8000 characters.

## 0.2.4

- The app no longer contains a pre-built library: the part that checks server certificates is built from source (copied from rustls-platform-verifier, unchanged).
- A second build without the built-in updater, for F-Droid, signed with the same key. Release builds are reproducible on Linux.

## 0.2.3

- Public links to your files: a link anyone can download from until it expires, with Copy, Share and Revoke. Only on servers that offer share links (the Stalwart fork at Kaan88/stalwart); hidden elsewhere.
- Library updates (base64, GitHub Actions).

## 0.2.2

- When an update is found, a popup says what changed, with Install or Later; the notes are also in the update notices and in About.
- Maintenance: weekly dependency updates and a security audit of the libraries.

## 0.2.1

- Updates download by themselves on Wi-Fi and ask to install; a manual check offers Download and install.

## 0.2.0

- Mail filters that work with Bulwark's: a visual editor with every field, comparator and action, a switch per rule, reorder, delete with Undo, a raw editor, and the old filters moved over. Credit to Bulwark webmail for the format.
- Fixed: repeating events did not repeat on the server; a send the server refused looked sent; sending could stop after 500 messages. Bulwark's tags show as labels.
- Your own calendars in the phone's calendar (two-way for single events, series read-only).
- Invitations, changes and shares from the server as notifications; "Not delivered to" in a thread.
- An optional Home tab and a sparkle when something deserves a look (overlaps, open invitations, overdue tasks, dates in mail), with assistant actions only on your tap.
- Sender check from your server's own results; earlier assistant chats; Catch me up.
- A weekly update check against the release page, on by default (switch it off in About).
- Six more colour themes, crimson by default, a sound button per receiving address, "Show with subfolders" kept per folder, your own instructions for the assistant.
- The assistant asks before an automatic change outside the conversation in view; a full resync when the server's state goes backwards.

## 0.1.0

First release.

- M0 to M2: sign-in with a passkey, live notifications, actions from a notification, settings.
- M3: reading, conversations, folders, search, star and move.
- M4: sending with Undo, drafts, reply and forward, attachments.
- M5: calendar with repeating events, invitations and tasks.
- M6: contacts and an away message.
- M7: AI assistant (bring your own service), files, shared folders, calendars and address books.
- M8: mail filters as one Sieve script.
- M9: signed and encrypted mail (OpenPGP and S/MIME), off by default.
- M10: notify per folder, folder management, spam and blocking, unsubscribe, labels, send later, several accounts, administration, Google push.
- M11: settings and polish after the design review.
