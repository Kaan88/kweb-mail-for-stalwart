package ovh.kweb.mail.ui.thread

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class QuoteFoldingTest {
    private val label = "Quoted text"

    @Test fun aConversationOfThreeFoldsEveryQuote() {
        assertFalse(QuoteFolding.foldAll(2))
        assertTrue(QuoteFolding.foldAll(3))
    }

    @Test fun aBlockquoteIsWrappedAndNothingIsLost() {
        val html = "<p>Thanks!</p><blockquote>old <b>text</b></blockquote>"
        val out = QuoteFolding.foldHtml(html, label, foldAll = true)
        assertEquals(
            "<p>Thanks!</p><details class=\"kq\"><summary>… Quoted text</summary><blockquote>old <b>text</b></blockquote></details>",
            out,
        )
    }

    @Test fun aGmailQuoteDivIsWrappedWithItsNestedDivs() {
        val html = "<div>Hi</div><div class=\"gmail_quote gmail_quote_container\"><div class=\"gmail_attr\">On Mon, A wrote:<br></div><div>inner</div></div>"
        val out = QuoteFolding.foldHtml(html, label, foldAll = true)
        assertTrue(out.contains("<details class=\"kq\"><summary>… Quoted text</summary><div class=\"gmail_quote gmail_quote_container\">"))
        assertTrue(out.contains("<div>inner</div></div></details>"))
    }

    @Test fun onlyTheOutermostQuoteIsWrapped() {
        val html = "<p>x</p><blockquote>a<blockquote>b</blockquote>c</blockquote>"
        val out = QuoteFolding.foldHtml(html, label, foldAll = true)
        assertEquals(1, Regex("<details").findAll(out).count())
        assertTrue(out.contains("<blockquote>a<blockquote>b</blockquote>c</blockquote></details>"))
    }

    @Test fun aQuoteWithTextAfterItStaysOpenInALongConversation() {
        val html = "<p>Hi</p><blockquote>pull quote</blockquote><p>and more</p>"
        assertEquals(html, QuoteFolding.foldHtml(html, label, foldAll = true))
    }

    @Test fun manyUnclosedQuotesAreFast() {
        val html = "<p>x</p>" + "<blockquote>".repeat(80_000)
        val t = System.nanoTime()
        QuoteFolding.foldHtml(html, label, foldAll = true)
        assertTrue((System.nanoTime() - t) / 1_000_000 < 10_000)
    }

    @Test fun tagsThatNeverEndAreFast() {
        for (open in listOf("<div ", "<blockquote ", "<style ", "<!-- ")) {
            val html = "<p>x</p>" + open.repeat(200_000)
            val t = System.nanoTime()
            QuoteFolding.foldHtml(html, label, foldAll = true)
            assertTrue(open, (System.nanoTime() - t) / 1_000_000 < 10_000)
        }
    }

    @Test fun repeatedQuoteClassesInOneTagAreFast() {
        val html = "<p>x</p><div class=\"" + "gmail_quote ".repeat(80_000) + ">"
        val t = System.nanoTime()
        QuoteFolding.foldHtml(html, label, foldAll = true)
        assertTrue((System.nanoTime() - t) / 1_000_000 < 10_000)
    }

    @Test fun aShortQuoteStaysOpenInAShortConversation() {
        val html = "<p>Thanks!</p><blockquote>old</blockquote>"
        assertEquals(html, QuoteFolding.foldHtml(html, label, foldAll = false))
    }

    @Test fun aLongQuoteIsFoldedEvenInAShortConversation() {
        val html = "<p>Thanks!</p><blockquote>" + "x".repeat(QuoteFolding.LONG_HTML_QUOTE) + "</blockquote>"
        assertTrue(QuoteFolding.foldHtml(html, label, foldAll = false).contains("<details"))
    }

    @Test fun aLongForwardStaysOpenInAShortConversation() {
        val gmail = "<p>FYI</p><div class=\"gmail_quote\"><div class=\"gmail_attr\">---------- Forwarded message ---------<br></div>" +
            "x".repeat(QuoteFolding.LONG_HTML_QUOTE) + "</div>"
        assertEquals(gmail, QuoteFolding.foldHtml(gmail, label, foldAll = false))
        val apple = "<p>FYI</p><div>Begin forwarded message:</div><blockquote>" + "x".repeat(QuoteFolding.LONG_HTML_QUOTE) + "</blockquote>"
        assertEquals(apple, QuoteFolding.foldHtml(apple, label, foldAll = false))
        // A long reply quote is still folded.
        val reply = "<p>Thanks</p><div class=\"gmail_quote\"><div class=\"gmail_attr\">On Mon, Ann wrote:<br></div>" +
            "x".repeat(QuoteFolding.LONG_HTML_QUOTE) + "</div>"
        assertTrue(QuoteFolding.foldHtml(reply, label, foldAll = false).contains("<details"))
    }

    @Test fun aMessageThatIsOnlyAQuoteIsLeftOpen() {
        val html = "<html><head><style>p{}</style></head><body><blockquote>all of it</blockquote>&nbsp;</body></html>"
        assertEquals(html, QuoteFolding.foldHtml(html, label, foldAll = true))
    }

    @Test fun anUnclosedQuoteIsLeftAlone() {
        val html = "<p>hi</p><blockquote>never closed"
        assertEquals(html, QuoteFolding.foldHtml(html, label, foldAll = true))
    }

    @Test fun otherDivsAreNotQuotes() {
        val html = "<div class=\"signature\">me</div><div>text</div>"
        assertEquals(html, QuoteFolding.foldHtml(html, label, foldAll = true))
    }

    @Test fun theLabelIsEscaped() {
        val out = QuoteFolding.foldHtml("<p>a</p><blockquote>q</blockquote>", "<b>&", foldAll = true)
        assertTrue(out.contains("<summary>… &lt;b&gt;&amp;</summary>"))
    }

    @Test fun foldedHtmlKeepsEveryOriginalCharacter() {
        val html = "<p>a</p><blockquote>q1</blockquote><p>b</p><blockquote>q2</blockquote>"
        val out = QuoteFolding.foldHtml(html, label, foldAll = true)
        val stripped = out.replace(Regex("<details class=\"kq\"><summary>[^<]*</summary>"), "").replace("</details>", "")
        assertEquals(html, stripped)
    }

    @Test fun plainTextWithoutQuotesIsOnePart() {
        assertEquals(listOf(QuoteFolding.Part("hello\nworld", false)), QuoteFolding.splitText("hello\nworld", foldAll = true))
    }

    @Test fun plainTextQuotesAreCutOutWithTheirAttribution() {
        val text = "Sounds good.\n\nOn Mon, 3 Nov 2025 at 10:00, Ann <a@x.org> wrote:\n> first\n>\n> second\n"
        val parts = QuoteFolding.splitText(text, foldAll = true)
        assertEquals(3, parts.size)
        assertEquals(QuoteFolding.Part("Sounds good.\n", false), parts[0])
        assertEquals(QuoteFolding.Part("On Mon, 3 Nov 2025 at 10:00, Ann <a@x.org> wrote:\n> first\n>\n> second", true), parts[1])
        assertEquals(QuoteFolding.Part("", false), parts[2])
        assertEquals(text, parts.joinToString("\n") { it.text })
    }

    @Test fun gmailsOwnAttributionBelongsToTheQuote() {
        val text = "ok\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <a@x.org> wrote:\n> q"
        val parts = QuoteFolding.splitText(text, foldAll = true)
        assertEquals(listOf(false, true), parts.map { it.quoted })
        assertEquals("On Tue, Nov 25, 2026 at 10:30 PM Ann <a@x.org> wrote:\n> q", parts[1].text)
    }

    @Test fun aWrappedAttributionBelongsToTheQuote() {
        val text = "ok\nOn Mon, 3 Nov 2025 at 10:00, Ann Example\n<a@x.org> wrote:\n> q"
        val parts = QuoteFolding.splitText(text, foldAll = true)
        assertEquals(listOf(false, true), parts.map { it.quoted })
        assertEquals("On Mon, 3 Nov 2025 at 10:00, Ann Example\n<a@x.org> wrote:\n> q", parts[1].text)
    }

    @Test fun aShortPlainQuoteStaysOpenUnlessTheConversationIsLong() {
        val text = "ok\n> a\n> b"
        assertEquals(1, QuoteFolding.splitText(text, foldAll = false).size)
        assertEquals(2, QuoteFolding.splitText(text, foldAll = true).size)
    }

    @Test fun aLongPlainQuoteIsFoldedInAShortConversation() {
        val quote = (1..QuoteFolding.LONG_TEXT_QUOTE).joinToString("\n") { "> line $it" }
        val parts = QuoteFolding.splitText("ok\n$quote", foldAll = false)
        assertEquals(listOf(false, true), parts.map { it.quoted })
    }

    @Test fun aPlainMessageOfNothingButQuoteIsLeftOpen() {
        val text = "> a\n> b\n> c"
        assertEquals(listOf(QuoteFolding.Part(text, false)), QuoteFolding.splitText(text, foldAll = true))
    }

    @Test fun thePartsAlwaysMakeTheTextAgain() {
        val text = "a\n> q\nb\n\n> r\n\n> s\nc\n"
        assertEquals(text, QuoteFolding.splitText(text, foldAll = true).joinToString("\n") { it.text })
    }

    private val outlookWeb = "<html><body><div>Thanks, see below.</div><div id=\"appendonsend\"></div>" +
        "<hr style=\"display:inline-block;width:98%\" tabindex=\"-1\">" +
        "<div id=\"divRplyFwdMsg\" dir=\"ltr\"><font face=\"Calibri\"><b>From:</b> Ann &lt;ann@x.org&gt;<br><b>Sent:</b> Monday<br>" +
        "<b>To:</b> Me<br><b>Subject:</b> Plans</font><div>&nbsp;</div></div>" +
        "<div><div>the older message</div><div>more</div></div></body></html>"

    @Test fun outlooksHistoryIsFoldedFromItsRuleToTheEndOfTheBody() {
        val out = QuoteFolding.foldHtml(outlookWeb, label, foldAll = true)
        assertTrue(out, out.contains("<div>Thanks, see below.</div><details class=\"kq\"><summary>… Quoted text</summary><div id=\"appendonsend\"></div><hr "))
        assertTrue(out, out.contains("<div>more</div></div></details></body></html>"))
        // Nothing is lost: the fold only adds its wrapper.
        assertEquals(outlookWeb, out.replace("<details class=\"kq\"><summary>… Quoted text</summary>", "").replace("</details>", ""))
    }

    @Test fun outlooksIdsMayBeWrittenWithoutQuotes() {
        val html = outlookWeb.replace("\"appendonsend\"", "appendonsend").replace("\"divRplyFwdMsg\"", "divRplyFwdMsg")
        assertTrue(QuoteFolding.foldHtml(html, label, foldAll = true).contains("<details class=\"kq\">"))
    }

    @Test fun outlooksHistoryStaysOpenInAShortConversationWhenItIsShort() {
        assertEquals(outlookWeb, QuoteFolding.foldHtml(outlookWeb, label, foldAll = false))
    }

    @Test fun aLongOutlookHistoryIsFoldedInAShortConversation() {
        val html = outlookWeb.replace("the older message", "word ".repeat(400))
        assertTrue(QuoteFolding.foldHtml(html, label, foldAll = false).contains("<details class=\"kq\">"))
    }

    @Test fun outlooksNewReferenceContainerAndDesktopBlockAreFoldedToo() {
        val container = "<div>Reply</div><div id=\"mail-editor-reference-message-container\"><div>old stuff</div></div>"
        assertTrue(QuoteFolding.foldHtml(container, label, foldAll = true).contains("<details class=\"kq\"><summary>… Quoted text</summary><div id=\"mail-editor-reference-message-container\">"))
        val desktop = "<div class=WordSection1><p>Reply</p><div><div style='border:none;border-top:solid #E1E1E1 1.0pt;padding:3.0pt 0in 0in 0in'>" +
            "<p class=MsoNormal><b><span>From:</span></b><span> Ann</span><br><b>Sent:</b> Monday</p></div></div><p>old text</p></div>"
        val out = QuoteFolding.foldHtml(desktop, label, foldAll = true)
        assertTrue(out, out.contains("<p>Reply</p><details class=\"kq\"><summary>… Quoted text</summary><div><div style="))
        assertTrue(out, out.contains("<p>old text</p></details></div>"))
    }

    @Test fun aRuleThatIsNotOutlooksIsNotFolded() {
        val html = "<p>Hi</p><hr><p>Footer</p><div style=\"border-top:solid #E1E1E1 1pt\">Plain note</div>"
        assertEquals(html, QuoteFolding.foldHtml(html, label, foldAll = true))
    }

    @Test fun anOutlookHistoryWithAGmailQuoteInsideIsOneFold() {
        val html = outlookWeb.replace("the older message", "<div class=\"gmail_quote\">older</div>")
        val out = QuoteFolding.foldHtml(html, label, foldAll = true)
        assertEquals(1, Regex("<details").findAll(out).count())
    }

    @Test fun anOutlookForwardIsNotFolded() {
        val html = outlookWeb.replace("Thanks, see below.", "FYI")
        assertEquals(html, QuoteFolding.foldHtml(html, label, foldAll = true, forward = true))
        assertTrue(QuoteFolding.foldHtml(html, label, foldAll = true).contains("<details"))
    }

    @Test fun anOutlookReplyToAForwardIsStillFolded() {
        val subject = "RE: FW: contract"
        assertFalse(QuoteFolding.isForwardSubject(subject))
        val out = QuoteFolding.foldHtml(outlookWeb, label, foldAll = true, forward = QuoteFolding.isForwardSubject(subject))
        assertTrue(out.contains("<details"))
    }

    @Test fun forwardSubjectsAreRecognised() {
        for (s in listOf("FW: contract", "Fwd: contract", "fw:x", "WG: Vertrag", "[EXT] FW: x", "İLT: x", "ilt: x", "TR: x", "I: x")) {
            assertTrue(s, QuoteFolding.isForwardSubject(s))
        }
        for (s in listOf("", "Re: contract", "RE: FW: x", "RIF: x", "VS: x", "Forward plans", "Software: new", "Contract FW")) assertFalse(s, QuoteFolding.isForwardSubject(s))
    }

    @Test fun outlooksPlainTextForwardIsNotCutOut() {
        val text = "FYI\n\n________________________________\nFrom: Ann <ann@x.org>\nSent: Monday\nTo: Me\nSubject: Plans\n\nOlder text"
        assertEquals(1, QuoteFolding.splitText(text, foldAll = true, forward = true).size)
        val bare = "\n\n-----Original Message-----\nFrom: Ann\nSent: Monday\nTo: Me\nSubject: x\n\nbody"
        assertEquals(1, QuoteFolding.splitText(bare, foldAll = true).size)
    }

    @Test fun outlooksPlainTextHistoryIsCutOut() {
        val text = "Thanks, see below.\n\n________________________________\nFrom: Ann <ann@x.org>\nSent: Monday, November 24, 2026 9:00 AM\n" +
            "To: Me\nSubject: Plans\n\nOlder text\n> deeper\nmore"
        val parts = QuoteFolding.splitText(text, foldAll = true)
        assertEquals(2, parts.size)
        assertFalse(parts[0].quoted)
        assertEquals("Thanks, see below.\n", parts[0].text)
        assertTrue(parts[1].quoted)
        assertTrue(parts[1].text.startsWith("________________________________\nFrom: Ann"))
        assertEquals(text, parts.joinToString("\n") { it.text })
        // The older form, and the same with a short conversation and a short history: left open.
        val old = "Ok\n\n-----Original Message-----\nFrom: Ann\nSent: Monday\nTo: Me\nSubject: x\n\nbody"
        assertEquals(2, QuoteFolding.splitText(old, foldAll = true).size)
        assertEquals(1, QuoteFolding.splitText(old, foldAll = false).size)
        // A forward's header with "Date:" is not Outlook's history.
        val forward = "FYI\n\nFrom: Ann <ann@x.org>\nDate: Monday\nSubject: x\nTo: Me\n\nbody"
        assertEquals(1, QuoteFolding.splitText(forward, foldAll = true).size)
        // A message of nothing but the history is left open.
        val only = "________________________________\nFrom: Ann\nSent: Monday\nTo: Me\n\nbody"
        assertEquals(1, QuoteFolding.splitText(only, foldAll = true).size)
    }
}
