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
        assertEquals(listOf(Run("bad")), runs("[bad](javascript:alert(1))"))
        assertEquals(listOf(Run("intent")), runs("[intent](intent://x#Intent;end)"))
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

    @Test fun plainLineIsOneLine() = assertEquals("Title and text", Markdown.plainLine("# Title\n\nand **text**"))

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
