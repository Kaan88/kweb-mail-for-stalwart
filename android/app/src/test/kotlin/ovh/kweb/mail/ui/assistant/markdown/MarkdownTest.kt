package ovh.kweb.mail.ui.assistant.markdown

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MarkdownTest {
    private fun runs(text: String) = Markdown.inline(text)
    private fun para(text: String) = (Markdown.parse(text).single() as Block.Paragraph).runs

    @Test fun plainTextIsOneRun() = assertEquals(listOf(Run("Hello world")), runs("Hello world"))

    @Test fun boldAndItalic() {
        assertEquals(listOf(Run("a "), Run("b", bold = true), Run(" c")), runs("a **b** c"))
        assertEquals(listOf(Run("a "), Run("b", italic = true), Run(" c")), runs("a *b* c"))
        assertEquals(listOf(Run("a "), Run("b", italic = true), Run(" c")), runs("a _b_ c"))
        assertEquals(listOf(Run("b", bold = true, italic = true)), runs("***b***"))
    }

    @Test fun nesting() {
        assertEquals(
            listOf(Run("a ", bold = true), Run("b", bold = true, italic = true), Run(" c", bold = true)),
            runs("**a *b* c**"),
        )
        assertEquals(listOf(Run("x", bold = true, code = false), Run(" "), Run("y", code = true)), runs("**x** `y`"))
    }

    @Test fun unclosedMarksStayText() {
        assertEquals(listOf(Run("a **b")), runs("a **b"))
        assertEquals(listOf(Run("a *b")), runs("a *b"))
        assertEquals(listOf(Run("a `b")), runs("a `b"))
        assertEquals(listOf(Run("[a](https://x.org")), runs("[a](https://x.org"))
    }

    @Test fun anUnclosedFenceIsTextUntilClosed() {
        val open = Markdown.parse("Here:\n```kotlin\nval x = 1")
        assertTrue(open.none { it is Block.Code })
        val closed = Markdown.parse("Here:\n```kotlin\nval x = 1\n```")
        assertEquals(Block.Code("val x = 1"), closed.last())
    }

    @Test fun escapedMarksAreText() {
        assertEquals(listOf(Run("*a*")), runs("\\*a\\*"))
        assertEquals(listOf(Run("a_b")), runs("a\\_b"))
    }

    @Test fun underscoresInsideWordsAreNotItalic() {
        assertEquals(listOf(Run("use snake_case_name here")), runs("use snake_case_name here"))
        assertEquals(listOf(Run("a "), Run("b", italic = true)), runs("a _b_"))
    }

    @Test fun spacedStarsAreNotItalic() = assertEquals(listOf(Run("2 * 3 * 4")), runs("2 * 3 * 4"))

    @Test fun inlineCodeKeepsMarks() = assertEquals(listOf(Run("a*b*", code = true)), runs("`a*b*`"))

    @Test fun headings() {
        assertEquals(Block.Heading(1, listOf(Run("Title"))), Markdown.parse("# Title").single())
        assertEquals(Block.Heading(3, listOf(Run("T"))), Markdown.parse("### T").single())
        assertEquals(Block.Heading(3, listOf(Run("T"))), Markdown.parse("###### T").single())
        assertTrue(Markdown.parse("#hashtag").single() is Block.Paragraph)
    }

    @Test fun listsWithOneNestingLevel() {
        val list = Markdown.parse("- one\n- two\n  - inner\n- three").single() as Block.Items
        assertFalse(list.ordered)
        assertEquals(3, list.items.size)
        assertEquals(listOf(Run("inner")), list.items[1].sub!!.items.single().runs)
        val numbered = Markdown.parse("1. a\n2. b") .single() as Block.Items
        assertTrue(numbered.ordered)
        assertEquals(listOf(1, 2), numbered.items.map { it.number })
    }

    @Test fun boldAtTheStartOfALineIsNotAList() {
        val b = Markdown.parse("**Note** this").single()
        assertTrue(b is Block.Paragraph)
    }

    @Test fun quotesAndRules() {
        val quote = Markdown.parse("> a\n> b").single() as Block.Quote
        assertEquals(1, quote.blocks.size)
        assertEquals(Block.Rule, Markdown.parse("---").single())
        assertEquals(Block.Rule, Markdown.parse("* * *").single())
    }

    @Test fun paragraphsKeepTheirLineBreaks() {
        val blocks = Markdown.parse("a\nb\n\nc")
        assertEquals(2, blocks.size)
        assertEquals(listOf(Run("a\nb")), (blocks[0] as Block.Paragraph).runs)
    }

    @Test fun linksOnlyForSafeSchemes() {
        assertEquals(listOf(Run("site", link = "https://x.org/a(b)")), runs("[site](https://x.org/a(b))"))
        assertEquals(listOf(Run("mail", link = "mailto:a@b.org")), runs("[mail](mailto:a@b.org)"))
        // An address that is not offered is not hidden behind its words.
        assertEquals(listOf(Run("bad (javascript:alert(1))")), runs("[bad](javascript:alert(1))"))
        assertEquals(listOf(Run("intent (intent://x#Intent;end)")), runs("[intent](intent://x#Intent;end)"))
        assertEquals("https", Markdown.facts("HTTPS://x.org/p")!!.address.substringBefore(':'))
        assertTrue(Markdown.openable("https://x.org"))
        assertFalse(Markdown.openable("javascript:alert(1)"))
        assertFalse(Markdown.openable("https://x.org/a b"))
        assertFalse(Markdown.openable("file:///etc/passwd"))
    }

    @Test fun aLinkTitleIsDropped() = assertEquals(listOf(Run("a", link = "https://x.org")), runs("[a](https://x.org \"t\")"))

    @Test fun aLinkLabelCanBeBold() = assertEquals(listOf(Run("a", bold = true, link = "https://x.org")), runs("[**a**](https://x.org)"))

    @Test fun imagesShowTheirAltText() = assertEquals(listOf(Run("see: a cat")), runs("see: ![a cat](https://x.org/c.png)"))

    @Test fun htmlIsText() = assertEquals(listOf(Run("<b>x</b> <script>")), runs("<b>x</b> <script>"))

    @Test fun plainTextForCopy() {
        val md = "# Title\n\nSome **bold** and `code`.\n\n- one\n- two\n\n1. a\n2. b\n\nSee [the site](https://x.org)."
        assertEquals(
            "Title\n\nSome bold and code.\n\n- one\n- two\n\n1. a\n2. b\n\nSee the site (https://x.org).",
            Markdown.plain(md),
        )
    }

    @Test fun disguisedAddressesAreRefused() {
        assertFalse(Markdown.openable("https://good.com@evil.com/"))
        assertFalse(Markdown.openable("https://good.com\u2215@evil.com/"))
        assertFalse(Markdown.openable("https://good.com/\u202Eexe.txt"))
        assertFalse(Markdown.openable("https://goo\u200Bd.com/"))
        assertFalse(Markdown.openable("https://good.com\\@evil.com/"))
        assertFalse(Markdown.openable("https://x.org/\uE000"))
        assertFalse(Markdown.openable("https://x.org/" + "a".repeat(600)))
        assertFalse(Markdown.openable("https:/x.org"))
        assertFalse(Markdown.openable("https://"))
    }

    @Test fun aLookalikeHostShowsAsPunycode() {
        assertEquals("xn--pple-43d.com", Markdown.facts("https://\u0430pple.com/login")!!.host)
        assertEquals("example.org", Markdown.facts("https://Example.org:8080/a?b=c")!!.host)
        assertEquals("[::1]", Markdown.facts("http://[::1]/")!!.host)
    }

    @Test fun theOpenedAddressIsTheOneShown() {
        val f = Markdown.facts("https://\u0430pple.com:8443/login?x=1")!!
        assertEquals("xn--pple-43d.com", f.host)
        assertEquals("https://xn--pple-43d.com:8443/login?x=1", f.address)
        assertEquals("http://example.org/A", Markdown.facts("HTTP://Example.ORG/A")!!.address)
    }

    @Test fun hostsWithSharpSAndFinalSigmaAreRefused() {
        assertFalse(Markdown.openable("https://gro\u00dfbank.de/"))
        assertFalse(Markdown.openable("https://\u03bf\u03b4\u03cc\u03c2.gr/"))
    }

    @Test fun mailtoIsShownDecodedAndCheckedAgain() {
        val f = Markdown.facts("mailto:a%40b.org?subject=Hi%20there&body=a+b")!!
        assertEquals("a@b.org", f.recipient)
        assertEquals(listOf("subject=Hi there", "body=a+b"), f.fields)
        assertFalse(Markdown.openable("mailto:a@b.org?subject=x%E2%80%AEfdp"))
        assertFalse(Markdown.openable("mailto:a@b.org?subject=%0Abcc"))
        assertFalse(Markdown.openable("mailto:a@b.org?subject=%zz"))
    }

    @Test fun anUnderscoreSpanInsideBoldCloses() =
        assertEquals(listOf(Run("a", bold = true, italic = true)), runs("**_a_**"))

    @Test fun mailtoShowsRecipientAndFieldsApart() {
        val f = Markdown.facts("mailto:a@b.org?cc=c@d.org&subject=Hi")!!
        assertEquals("a@b.org", f.recipient)
        assertEquals(listOf("cc=c@d.org", "subject=Hi"), f.fields)
    }

    @Test fun aLinkOfSeveralStylesKeepsItsAddressOnceInTheCopy() {
        assertEquals("a b (https://x.org)", Markdown.plain("[a **b**](https://x.org)"))
    }

    @Test fun fencesFollowTheirRules() {
        // The opener may not have a backtick after its words; the closer is backticks only, as many as the opener.
        assertTrue(Markdown.parse("```a`b\ncode\n```").none { it is Block.Code })
        assertEquals(Block.Code("x\n```y"), Markdown.parse("````\nx\n```y\n````").single())
        assertTrue(Markdown.parse("````\nx\n```").none { it is Block.Code })
    }

    @Test fun dunderNamesStayAsTheyAre() {
        assertEquals(listOf(Run("see __init__.py now")), runs("see __init__.py now"))
        assertEquals(listOf(Run("a "), Run("b", bold = true), Run(".")), runs("a __b__."))
    }

    @Test fun marksInsideCodeAreNotClosers() = assertEquals(
        listOf(Run("a "), Run("b ", italic = true), Run("*", italic = true, code = true), Run(" c", italic = true)),
        runs("a *b `*` c*"),
    )

    @Test fun leadingSpacesOfAParagraphStay() = assertEquals(listOf(Run("a\n  b")), para("a\n  b"))

    @Test fun streamingPrefixesNeverFail() {
        val text = "# Head\n\nSome **bold *mix* text** and `code` [a link](https://x.org/y) end.\n\n```\ncode\n```\n\n- a\n  - b\n> q\n"
        for (n in 0..text.length) Markdown.parse(text.substring(0, n))
    }

    @Test fun longInputIsFast() {
        val inputs = listOf(
            "*".repeat(200_000),
            "**a ".repeat(50_000),
            "[".repeat(200_000),
            "`a".repeat(100_000),
            "_a ".repeat(70_000),
            "- x\n".repeat(30_000),
            "> ".repeat(20_000) + "a",
            "[a](".repeat(50_000),
            "[a](b ".repeat(50_000),
            "word *emph* and **bold** and `code`. ".repeat(10_000),
        )
        val start = System.nanoTime()
        for (input in inputs) Markdown.parse(input)
        val ms = (System.nanoTime() - start) / 1_000_000
        assertTrue("took $ms ms", ms < 5_000)
    }

    @Test fun deepNestingIsBounded() {
        val deep = "*a ".repeat(50) + "b" + "*".repeat(50)
        assertNull(Markdown.parse(deep).firstOrNull { it is Block.Code })
    }
}
