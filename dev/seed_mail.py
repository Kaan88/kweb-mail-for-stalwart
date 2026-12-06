#!/usr/bin/env python3
"""Puts sample mail into the Inbox of the local Stalwart test server.

    python dev/seed_mail.py            # the full sample set
    python dev/seed_mail.py one        # one new plain mail (to watch a notification arrive)
    python dev/seed_mail.py bulk 200   # 200 short mails, for lists and search
    python dev/seed_mail.py wide       # a 640-pixel newsletter of fixed-width tables (fit and zoom)
    python dev/seed_mail.py signature  # an Outlook reply: running text and a 550-pixel signature table (text size)
    python dev/seed_mail.py outlook    # an Outlook.com reply with its history after the rule (folds in the thread view)
    python dev/seed_mail.py tracker    # a mail with a real picture and a 1x1 tracking image (a reply's quote drops the tracker)
    python dev/seed_mail.py table      # running text and a table of short cells with no width of its own (third layout)
    python dev/seed_mail.py long       # a report of about 30,000 characters (the assistant reads it in parts)

See dev/README.md for the server itself.
"""

import json
import os
import sys
import time
import urllib.request
from email.message import EmailMessage
from email.utils import formatdate, make_msgid

BASE = "http://127.0.0.1:18080"
TO = "tester@kweb.test"

# An 8x8 crimson PNG, for the inline image and the attachment.
PNG = bytes.fromhex(
    "89504e470d0a1a0a0000000d49484452000000080000000808020000004b6d29dc"
    "000000154944415478da633ca1ecc5800d3031e00083530200f6840145c67bd891"
    "0000000049454e44ae426082"
)


def base(sender, subject, to=TO):
    m = EmailMessage()
    m["From"] = sender
    m["To"] = to
    m["Subject"] = subject
    m["Date"] = formatdate(localtime=True)
    m["Message-ID"] = make_msgid(domain="example.org")
    return m


def plain(sender, subject, text):
    m = base(sender, subject)
    m.set_content(text)
    return m


def html(sender, subject, text, markup):
    m = base(sender, subject)
    m.set_content(text)
    m.add_alternative(markup, subtype="html")
    return m


def sample_set():
    out = []
    out.append(plain("Ada Lovelace <ada@example.org>", "Lunch on Friday?", "Are you free at 12:30?\n\nAda\n"))
    out.append(plain("Zeynep Çağlar <zeynep@example.org>", "Toplantı notları: şüphe, ığdır, öğle", "Merhaba,\n\nNotlar ektedir.\nİyi çalışmalar.\n"))

    newsletter = html(
        "Weekly Digest <news@example.com>",
        "This week: remote images and tracking pixels",
        "Plain text part of the newsletter.\n",
        """<html><body style="font-family:sans-serif">
<h1 style="color:#c8234a">Weekly Digest</h1>
<p>This mail has a <b>remote image</b>; it must not load until the reader allows it.</p>
<img src="https://picsum.photos/600/200" width="600" height="200" alt="remote banner">
<p><a href="https://example.com/article?id=1">Read the article</a></p>
<table border="1" cellpadding="6"><tr><th>Item</th><th>Price</th></tr><tr><td>Tea</td><td>4.50</td></tr></table>
<img src="https://example.com/pixel.gif?u=tester" width="1" height="1" alt="">
<script>document.body.innerHTML = "SCRIPT RAN: the sandbox is broken";</script>
</body></html>""",
    )
    out.append(newsletter)

    only_html = base("Shop <orders@example.net>", "Your order 10482 has shipped (HTML only)")
    only_html.set_content("<html><body><p>Order <b>10482</b> is on its way.</p><p style='color:gray'>No plain part in this mail.</p></body></html>", subtype="html")
    out.append(only_html)

    inline = base("Design <design@example.org>", "Logo draft with an inline image")
    inline.set_content("The logo is inline in the HTML part.\n")
    cid = make_msgid(domain="example.org")
    inline.add_alternative(f'<html><body><p>Logo draft:</p><img src="cid:{cid[1:-1]}" width="40" height="40"></body></html>', subtype="html")
    inline.get_payload()[1].add_related(PNG, "image", "png", cid=cid)
    out.append(inline)

    attached = plain("Accounts <accounts@example.org>", "Invoice 2026-114 attached", "Please find the invoice attached.\n")
    attached.add_attachment(b"%PDF-1.4\n% sample, not a real PDF\n", maintype="application", subtype="pdf", filename="invoice-2026-114.pdf")
    attached.add_attachment(PNG, maintype="image", subtype="png", filename="receipt.png")
    attached.add_attachment("id,amount\n1,40.00\n2,12.50\n".encode(), maintype="text", subtype="csv", filename="lines.csv")
    out.append(attached)

    # A thread of four between two people.
    first = plain("Grace Hopper <grace@example.org>", "Release plan", "Shall we ship on Monday?\n")
    out.append(first)
    refs = [first["Message-ID"]]
    for who, text in [
        ("Linus <linus@example.org>", "Monday is fine for me.\n\n> Shall we ship on Monday?\n"),
        ("Grace Hopper <grace@example.org>", "Good. I will write the notes.\n\n> Monday is fine for me.\n"),
        ("Linus <linus@example.org>", "Thanks!\n"),
    ]:
        reply = plain(who, "Re: Release plan", text)
        reply["In-Reply-To"] = refs[-1]
        reply["References"] = " ".join(refs)
        refs.append(reply["Message-ID"])
        out.append(reply)

    out.append(plain("No Subject <nosubject@example.org>", "", "This mail has an empty subject.\n"))
    out.append(plain("Long <long@example.org>", "A very long subject " + "that goes on and on " * 12, "Long body.\n" + ("A fairly long line of text that should wrap on a phone screen. " * 8 + "\n\n") * 40))
    return out


def bulk(count):
    words = ["budget", "holiday", "server", "invoice", "meeting", "garden", "report", "ticket"]
    for i in range(count):
        word = words[i % len(words)]
        yield plain(f"Sender {i % 17} <sender{i % 17}@example.org>", f"Bulk {i:04d}: about the {word}", f"Message number {i} mentions the {word}.\n")


def wide():
    """A newsletter laid out for a 640-pixel desktop window, as most are: nested tables with fixed widths, two columns."""
    cell = '<td width="300" style="width:300px;padding:10px;background:#f3e8e8;vertical-align:top">' \
        '<h3 style="margin:0 0 6px">{}</h3><p style="margin:0;font-size:14px">{}</p></td>'
    text = "A paragraph of copy in a fixed column, written for a desktop reader, long enough to wrap a few times."
    markup = f"""<html><body style="margin:0;background:#dddddd">
<table width="100%" cellpadding="0" cellspacing="0" style="background:#dddddd"><tr><td align="center">
<table width="640" cellpadding="0" cellspacing="0" style="width:640px;background:#ffffff">
<tr><td colspan="2" style="background:#8b1a1a;color:#ffffff;padding:24px;font:bold 28px sans-serif">Wide Weekly, issue 12</td></tr>
<tr>{cell.format("Left column", text)}{cell.format("Right column", text)}</tr>
<tr><td colspan="2" style="padding:16px;font:15px sans-serif">
<table width="608" cellpadding="6" style="border-collapse:collapse;width:608px"><tr>
<th style="border:1px solid #999">Item</th><th style="border:1px solid #999">Quantity</th><th style="border:1px solid #999">Price</th><th style="border:1px solid #999">Total</th></tr>
<tr><td style="border:1px solid #999">Widget</td><td style="border:1px solid #999">3</td><td style="border:1px solid #999">9.99</td><td style="border:1px solid #999">29.97</td></tr></table>
<p>The last line of the mail: <b>END</b>.</p></td></tr>
</table></td></tr></table></body></html>"""
    return html("Wide Weekly <wide@example.com>", "Wide Weekly, issue 12 (fixed 640 px)", "Plain part.\n", markup)


def signature():
    """An Outlook reply as the owner's example (2026-11-24): running text that wraps anywhere, 11 pt Calibri, and a
    signature table of a fixed 550 pixels, which used to scale the whole mail to about 60 %."""
    span = "<span style='font-size:11.0pt;font-family:\"Calibri\",sans-serif'>{}</span>"
    para = "<p class=MsoNormal style='margin:0'>" + span + "</p>"
    long = ("Thanks for sending the figures over. I went through them this morning and the totals for the second "
            "quarter match what we had, so I think we can go ahead with the order as planned next week.")
    cell = "<td width={w} valign=top style='width:{w}px;padding:0 8px'>{body}</td>"
    sig = ("<table border=0 cellspacing=0 cellpadding=0 width=550 style='width:412.5pt;border-top:2px solid #8b1a1a'><tr>"
           + cell.format(w=120, body="<div style='width:100px;height:60px;background:#8b1a1a'></div>")
           + cell.format(w=230, body=para.format("<b>Jane Example</b>") + para.format("Head of Purchasing")
                         + para.format("Example Trading Ltd."))
           + cell.format(w=200, body=para.format("+44 20 7946 0000") + para.format("jane@example.com")
                         + para.format("www.example.com"))
           + "</tr></table>")
    markup = (f"<html><head><style>p.MsoNormal{{margin:0}}</style></head><body lang=EN-GB>"
              f"<div class=WordSection1>{para.format('Hi,')}{para.format('&nbsp;')}{para.format(long)}"
              f"{para.format('&nbsp;')}{para.format('Best regards,')}{para.format('Jane')}{para.format('&nbsp;')}{sig}"
              f"<div style='border:none;border-top:solid #E1E1E1 1.0pt;padding:3.0pt 0 0 0'>"
              f"{para.format('<b>From:</b> Tester &lt;tester@kweb.test&gt;<br><b>Sent:</b> Monday<br><b>Subject:</b> Figures')}"
              f"</div>{para.format('Here are the figures for the second quarter.')}</div></body></html>")
    return html("Jane Example <jane@example.com>", "RE: Figures (550 px signature)", long + "\n", markup)


def outlook_web():
    """An Outlook.com reply (2026-11-29): a short answer, then the history after an empty `appendonsend` div, a rule and
    the `divRplyFwdMsg` block, with no wrapper (the thread view folds from the rule to the end of the body)."""
    markup = ("<html><head><meta charset=utf-8></head><body dir=ltr><div style='font-family:Aptos,Arial;font-size:12pt'>"
              "Thanks, that works for me.</div><div id=appendonsend></div>"
              "<hr style='display:inline-block;width:98%' tabindex=-1>"
              "<div id=divRplyFwdMsg dir=ltr><font face=Calibri style='font-size:11pt'><b>From:</b> Tester &lt;tester@kweb.test&gt;"
              "<br><b>Sent:</b> Monday, November 24, 2026 9:00 AM<br><b>To:</b> Jane Example<br><b>Subject:</b> Plans</font>"
              "<div>&nbsp;</div></div><div><div style='font-family:Aptos,Arial;font-size:12pt'>Could we meet on Thursday?</div>"
              "<div style='font-family:Aptos,Arial;font-size:12pt'>The older message, with a second line.</div>"
              + "<div style='font-family:Aptos,Arial;font-size:12pt'>" + "More of the older message. " * 50 + "</div></div></body></html>")
    text = ("Thanks, that works for me.\n\n" + "_" * 32 + "\nFrom: Tester <tester@kweb.test>\n"
            "Sent: Monday, November 24, 2026 9:00 AM\nTo: Jane Example\nSubject: Plans\n\n"
            "Could we meet on Thursday?\nThe older message, with a second line.\n")
    return html("Jane Example <jane@example.com>", "RE: Plans (Outlook history)", text, markup)


def tracker():
    """A newsletter-like mail with a real remote picture and a one-pixel open-tracking image (a quote must keep the
    first and drop the second)."""
    markup = ("<html><body><p>Hello, here is this week's news.</p>"
              "<p><img src='https://pics.example.org/photo.jpg' width=600 height=300 alt='Photo'></p>"
              "<p>Read more on our site.</p>"
              "<img src='https://track.example.org/open.gif?u=abc123' width=1 height=1 style='display:none' alt=''>"
              "</body></html>")
    return html("News Desk <news@example.org>", "Weekly news (with a tracker)",
                "Hello, here is this week's news.\nRead more on our site.\n", markup)


def table():
    """A request with a data table of short, unbreakable cells and no width of its own, as in the owner's example
    (2026-11-25): with the text made larger the table grew too, and the running text wrapped at two thirds of the window."""
    span = "<span style='font-size:11.0pt;font-family:\"Calibri\",sans-serif'>{}</span>"
    para = "<p class=MsoNormal style='margin:0'>" + span + "</p>"
    head = "<td nowrap style='border:solid #999 1.0pt;background:#D9E1F2;padding:0 3pt'><b>{}</b></td>"
    cell = "<td nowrap style='border:solid #999 1.0pt;padding:0 3pt'>{}</td>"
    grid = ("<table class=MsoNormalTable border=0 cellspacing=0 cellpadding=0 style='border-collapse:collapse'><tr>"
            + "".join(head.format(h) for h in ["Job ID", "Client", "Project Name", "Runtime", "Due date"])
            + "</tr><tr>"
            + "".join(cell.format(c) for c in ["1000001", "Example Films", "Sample_Feature_EX_FT_01", "120min",
                                               "30-Nov, 6PM UTC"])
            + "</tr></table>")
    text = ("We have received the title below for a review task. Please check the details and let us know "
            "if you are available to take on the file.")
    markup = (f"<html><body><div class=WordSection1 style='background:white'>{para.format('Hello Tester,')}"
              f"{para.format('&nbsp;')}{para.format(text)}{para.format('&nbsp;')}{grid}{para.format('&nbsp;')}"
              f"{para.format('Please follow the guidelines at https://example.com/guide/2032 for this one.')}"
              f"{para.format('&nbsp;')}{para.format('Looking forward to hearing from you.')}</div></body></html>")
    return html("Coordinator <coord@example.com>", "New task (table of short cells)", text + "\n", markup)


def widetable():
    """The owner's example of 2026-11-25: running text, a data table of eight columns of unbreakable cells, many times
    wider than a phone, a signature table and an Outlook quote. Only the table may come out small."""
    span = "<span style='font-size:10.0pt;font-family:\"Arial\",sans-serif'>{}</span>"
    para = "<p class=MsoNormal style='margin:0'>" + span + "</p>"
    head = "<td nowrap style='border:solid #999 1.0pt;background:#FCE4D6;padding:0 5.4pt'><b>{}</b></td>"
    cell = "<td nowrap style='border:solid #999 1.0pt;padding:0 5.4pt'>{}</td>"
    cols = ["Job ID", "Project Name", "EP NO", "Runtime", "Language", "Task", "Template ETA", "Deadline"]
    rows = [["1000167", "Sample Show: Season 1: \"Episode 3\"", "3", "25 mins", "TUR", "Create Timed Text Translation",
             "27th Nov 12 PM UTC", "28th Nov 5 PM UTC"],
            ["1000168", "Sample Show: Season 1: \"Episode 4\"", "4", "23 mins", "TUR", "Create Timed Text Translation",
             "27th Nov 12 PM UTC", "29th Nov 5 PM UTC"]]
    grid = ("<table class=MsoNormalTable border=0 cellspacing=0 cellpadding=0 width=1200 style='width:900pt;"
            "border-collapse:collapse'><tr>" + "".join(head.format(h) for h in cols) + "</tr>"
            + "".join("<tr>" + "".join(cell.format(c) for c in r) + "</tr>" for r in rows) + "</table>")
    goal = ("<b>The goal is not to fix every issue in the file, but to focus on major and critical issues, particularly "
            "those that could significantly impact viewer understanding or experience. On-time delivery should take "
            "precedence over extensive polishing.</b>")
    sig = ("<table border=0 cellspacing=0 cellpadding=0 width=600 style='width:450pt'><tr>"
           "<td width=100 style='width:75pt'><div style='width:60px;height:60px;border-radius:30px;"
           "border:3px solid #c00'></div></td><td width=500 style='width:375pt'>"
           + para.format("<b>Thanks and Regards</b>") + para.format("SAMPLE COORDINATOR")
           + para.format("Localization Coordinator - Subtitling") + "</td></tr></table>")
    mark = '<span style="background:yellow">Instructions:</span>'
    quote = ("<div style='border:none;border-top:solid #E1E1E1 1.0pt;padding:3.0pt 0 0 0'>"
             + para.format("<b>From:</b> Tester &lt;tester@kweb.test&gt;<br><b>Sent:</b> 24 November 2026 12:33 PM"
                           "<br><b>Subject:</b> Re: Prebooking for a sample title") + "</div>"
             + para.format("I can take up however many you assign."))
    markup = (f"<html><body><div class=WordSection1>{para.format('Hello Tester,')}{para.format('&nbsp;')}"
              f"{para.format('Please note the below episodes are assigned to you.')}{para.format('&nbsp;')}"
              f"{para.format('Kindly proceed and deliver by the below dates.')}{para.format('&nbsp;')}{grid}"
              f"{para.format('&nbsp;')}{para.format(mark)}"
              f"{para.format('&nbsp;')}{para.format(goal)}{para.format('&nbsp;')}{sig}{quote}"
              f"<blockquote>{para.format('An older message, quoted, with its own wide table:')}{grid}</blockquote>"
              f"</div></body></html>")
    return html("Sample Coordinator <coord@example.com>", "Assignment (very wide table)", "Plain part.\n", markup)


def scripts():
    """A mail that tries to run script in every common way. Shown in the app, it must read exactly as written: any
    red background, changed text or 'RAN' means a script ran."""
    markup = ("<html><head><meta http-equiv=\"refresh\" content=\"1;url=https://example.com/moved\"></head>"
              "<body><p id=t>Nothing ran.</p>"
              "<script>document.getElementById('t').textContent='SCRIPT RAN';document.body.style.background='red'</script>"
              "<img src=x onerror=\"document.getElementById('t').textContent='ONERROR RAN'\">"
              "<svg onload=\"document.body.style.background='red'\"></svg>"
              "<p><a href=\"javascript:document.body.innerHTML='LINK RAN'\">Tap this link</a></p>"
              "<iframe srcdoc=\"<script>parent.document.body.style.background='red'</script>\"></iframe>"
              "</body></html>")
    return html("Script Check <script@example.com>", "Script check (nothing may run)", "Plain part.\n", markup)


def credentials():
    """`user:password` of the test user, written by the set-up (see dev/README.md)."""
    path = os.environ.get("KWEB_TEST_CREDS") or os.path.expanduser("~/tools/stalwart-test/etc/tester.txt")
    user, _, password = open(path, encoding="utf-8").read().strip().partition(":")
    return user, password


def call(opener, url, body=None, content_type="application/json"):
    data = json.dumps(body).encode() if isinstance(body, (dict, list)) else body
    request = urllib.request.Request(url, data=data, headers={"Content-Type": content_type} if data else {})
    with opener.open(request, timeout=30) as response:
        return json.load(response)


def send(messages):
    """Imports the messages into the Inbox through JMAP, as the server does for arriving mail.

    SMTP is not used: the server only takes unauthenticated mail on port 25 and would run
    its spam checks on it.
    """
    user, password = credentials()
    passwords = urllib.request.HTTPPasswordMgrWithPriorAuth()
    passwords.add_password(None, BASE, user, password, is_authenticated=True)
    opener = urllib.request.build_opener(urllib.request.HTTPBasicAuthHandler(passwords))

    session = call(opener, BASE + "/jmap/session")
    account = session["primaryAccounts"]["urn:ietf:params:jmap:mail"]
    using = ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"]
    boxes = call(opener, BASE + "/jmap/", {"using": using, "methodCalls": [["Mailbox/get", {"accountId": account}, "0"]]})
    boxes = boxes["methodResponses"][0][1]["list"]
    inbox = next(b["id"] for b in boxes if b.get("role") == "inbox")
    if not any(b.get("role") == "archive" for b in boxes):
        create = {"accountId": account, "create": {"a": {"name": "Archive", "role": "archive"}}}
        call(opener, BASE + "/jmap/", {"using": using, "methodCalls": [["Mailbox/set", create, "0"]]})

    sent = 0
    for m in messages:
        upload = call(opener, f"{BASE}/jmap/upload/{account}/", m.as_bytes(), "message/rfc822")
        email = {"blobId": upload["blobId"], "mailboxIds": {inbox: True}, "keywords": {}}
        result = call(opener, BASE + "/jmap/", {"using": using, "methodCalls": [["Email/import", {"accountId": account, "emails": {"m": email}}, "0"]]})
        answer = result["methodResponses"][0][1]
        if "m" not in (answer.get("created") or {}):
            sys.exit(f"import failed: {answer}")
        sent += 1
    print(f"delivered {sent} mail(s) to {user}")


if __name__ == "__main__":
    mode = sys.argv[1] if len(sys.argv) > 1 else "all"
    if mode == "one":
        send([plain("Ada Lovelace <ada@example.org>", f"Test at {time.strftime('%H:%M:%S')}", "A single new mail.\n")])
    elif mode == "wide":
        send([wide()])
    elif mode == "long":
        lines = [f"Section {n}: the figures for week {n} are in line with the plan, nothing to act on." for n in range(1, 400)]
        text = "Hello,\n\nthe long report follows.\n\n" + "\n".join(lines) + "\n\nThe last line: all done.\n"
        send([plain("Report Bot <reports@example.org>", "Long weekly report", text)])
    elif mode == "signature":
        send([signature()])
    elif mode == "table":
        send([table()])
    elif mode == "outlook":
        send([outlook_web()])
    elif mode == "tracker":
        send([tracker()])
    elif mode == "widetable":
        send([widetable()])
    elif mode == "scripts":
        send([scripts()])
    elif mode == "bulk":
        send(bulk(int(sys.argv[2]) if len(sys.argv) > 2 else 100))
    else:
        send(sample_set())
