package ovh.kweb.mail.ui.compose

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.FormatKind
import uniffi.kweb_core.TextFormat

/** [FormatRules]: where the formats go after an edit, and what the toolbar does to the selection. */
class FormatRulesTest {
    private fun fmt(start: Int, end: Int, kind: FormatKind) = TextFormat(start.toUInt(), end.toUInt(), kind)

    private fun bold(start: Int, end: Int) = fmt(start, end, FormatKind.Bold)

    private fun ranges(formats: List<TextFormat>) = formats.map { Triple(it.start.toInt(), it.end.toInt(), it.kind) }

    @Test
    fun typing_at_the_end_of_a_bold_run_continues_it() {
        val formats = listOf(bold(0, 3))
        assertEquals(listOf(bold(0, 4)), FormatRules.shift(formats, "abc", "abcd"))
        assertEquals(listOf(bold(0, 6)), FormatRules.shift(formats, "abc", "abcdef"))
    }

    @Test
    fun typing_before_or_inside_a_formatted_run_moves_it() {
        // At the very start: the run moves right, the typed word is not bold.
        assertEquals(listOf(bold(2, 5)), FormatRules.shift(listOf(bold(1, 4)), "abcde", "Xabcde"))
        // Inside: the run grows.
        assertEquals(listOf(bold(1, 5)), FormatRules.shift(listOf(bold(1, 4)), "abcde", "abXcde"))
        // After the run but not at the end of the text: it stays where it is.
        assertEquals(listOf(bold(1, 4)), FormatRules.shift(listOf(bold(1, 4)), "abcde", "abcdeX"))
    }

    @Test
    fun deleting_the_text_of_a_range_takes_the_range_with_it() {
        // "cd" deleted from "abcdef": bold 1..5 becomes 1..3.
        assertEquals(listOf(bold(1, 3)), FormatRules.shift(listOf(bold(1, 5)), "abcdef", "abef"))
        // The whole range deleted.
        assertEquals(emptyList<TextFormat>(), FormatRules.shift(listOf(bold(1, 4)), "abcde", "ae"))
        // A deletion before the range moves it left.
        assertEquals(listOf(bold(0, 2)), FormatRules.shift(listOf(bold(2, 4)), "abcde", "cde"))
    }

    @Test
    fun replacing_a_range_carries_the_format_onto_the_new_text() {
        val formats = listOf(bold(1, 5), fmt(5, 9, FormatKind.Italic))
        val result = FormatRules.shift(formats, "abcdeWXYZ", "aQQQQWXYZ")
        // The bold part is the changed stretch; the italic part after it stays where it was.
        assertTrue("${ranges(result)}", result.any { it.kind == FormatKind.Italic && it.start.toInt() == 5 })
    }

    @Test
    fun offsets_that_split_a_character_are_not_produced() {
        // An emoji is two UTF-16 units; typing after it must not split it.
        val old = "\uD83D\uDE00 x"
        val new = "\uD83D\uDE00 xy"
        val edit = FormatRules.change(old, new)
        assertEquals(4, edit.at)
        assertEquals(0, edit.removed)
        assertEquals(1, edit.inserted)
        // A format over the emoji itself stays whole.
        val formats = listOf(bold(0, 2))
        assertEquals(listOf(bold(0, 2)), FormatRules.shift(formats, old, new))
    }

    @Test
    fun a_signature_swapped_for_one_with_turkish_letters_and_an_emoji_moves_the_formats_by_utf16_units() {
        // The same text as the core's swap test: the sender changes and the signature with it.
        val head = "\u0130yi g\u00fcnler \uD83C\uDF89"
        val quote = "\n\nBo wrote:\n> Te\u015fekk\u00fcrler, \u011f \u015f"
        val old = "$head\n\n-- \n\u00c7a\u011fla$quote"
        val new = "$head\n\n-- \n\u00d6mer \uD83C\uDF89\n\u0130\u015f Ltd$quote"
        val word = "Te\u015fekk\u00fcrler"
        val start = old.indexOf(word)
        val moved = FormatRules.shift(listOf(bold(start, start + word.length)), old, new)
        // The word stays on its letters: counted as Kotlin counts them, the emoji being two units.
        val at = new.indexOf(word)
        assertEquals(listOf(bold(at, at + word.length)), moved)
        // The signatures differ by 14 - 5 UTF-16 units (not by their bytes, which are more).
        assertEquals(9, at - start)
    }

    @Test
    fun an_empty_list_stays_empty_and_is_handed_back_unchanged() {
        assertEquals(emptyList<TextFormat>(), FormatRules.shift(emptyList(), "a", "ab"))
        val formats = listOf(bold(0, 1))
        assertEquals(formats, FormatRules.shift(formats, "same", "same"))
    }

    @Test
    fun toggle_puts_a_kind_on_the_selection_and_takes_it_off_again() {
        val on = FormatRules.toggle(emptyList(), FormatKind.Bold, 2, 5)
        assertEquals(listOf(bold(2, 5)), on)
        assertTrue(FormatRules.covers(on, FormatKind.Bold, 2, 5))
        assertTrue(FormatRules.covers(on, FormatKind.Bold, 3, 4))
        assertFalse(FormatRules.covers(on, FormatKind.Bold, 1, 5))
        assertEquals(emptyList<TextFormat>(), FormatRules.toggle(on, FormatKind.Bold, 2, 5))
        // Off in the middle splits the range in two.
        assertEquals(
            listOf(bold(0, 2), bold(4, 6)),
            FormatRules.toggle(listOf(bold(0, 6)), FormatKind.Bold, 2, 4),
        )
    }

    @Test
    fun touching_ranges_of_one_kind_are_joined() {
        val joined = FormatRules.normalize(listOf(bold(0, 2), bold(2, 4)))
        assertEquals(listOf(bold(0, 4)), joined)
        // A link and a bold over the same words are not joined.
        val both = FormatRules.normalize(
            listOf(fmt(0, 2, FormatKind.Link("https://x.org")), bold(0, 2)),
        )
        assertEquals(2, both.size)
    }

    @Test
    fun clear_takes_every_kind_off_the_selection() {
        val formats = listOf(bold(0, 6), fmt(1, 5, FormatKind.Underline))
        assertEquals(
            listOf(bold(0, 1), bold(5, 6)),
            FormatRules.clear(formats, 1, 5),
        )
        // At a cursor: everything over the word it stands in.
        assertEquals(emptyList<TextFormat>(), FormatRules.clear(listOf(bold(0, 6)), 3, 3))
    }

    @Test
    fun a_link_is_http_https_or_mailto_and_nothing_else() {
        assertTrue(FormatRules.isLink("https://x.org/a"))
        assertTrue(FormatRules.isLink("http://x.org"))
        assertTrue(FormatRules.isLink("mailto:ann@x.org"))
        assertFalse(FormatRules.isLink("javascript:alert(1)"))
        assertFalse(FormatRules.isLink("x.org"))
        assertFalse(FormatRules.isLink("https://"))
        assertFalse(FormatRules.isLink("https://x.org/a b"))
        assertFalse(FormatRules.isLink(""))
    }

    @Test
    fun a_link_over_words_keeps_the_words_and_puts_the_address_on_them() {
        val linked = FormatRules.link(emptyList(), 3, 7, "https://x.org")
        assertEquals(listOf(fmt(3, 7, FormatKind.Link("https://x.org"))), linked)
        assertTrue(FormatRules.linked(linked, 3, 7))
        assertFalse(FormatRules.linked(linked, 0, 7))
        // A new address over the same words replaces the old one, and a bad one changes nothing.
        assertEquals(
            listOf(fmt(3, 7, FormatKind.Link("https://y.org"))),
            FormatRules.link(linked, 3, 7, "https://y.org"),
        )
        assertEquals(linked, FormatRules.link(linked, 3, 7, "javascript:x"))
        assertEquals(emptyList<TextFormat>(), FormatRules.unlink(linked, 3, 7))
        // A link is not made over an empty selection.
        assertEquals(emptyList<TextFormat>(), FormatRules.link(emptyList(), 3, 3, "https://x.org"))
    }

    @Test
    fun the_users_own_text_ends_at_the_quote_or_the_signature() {
        val quoted = "Hi\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> Hello"
        assertEquals(4, FormatRules.ownTextEnd(quoted))
        val signed = "Hi\n\n-- \nMe\nAcme"
        assertEquals(4, FormatRules.ownTextEnd(signed))
        // A "wrote:" line with nothing quoted under it is the user's own text.
        assertEquals("I wrote:\nnothing yet".length, FormatRules.ownTextEnd("I wrote:\nnothing yet"))
        // A forward's content is not the user's.
        val forwarded = "Look\n\n---------- Forwarded message ---------\nFrom: Ann <ann@x.org>\n\nHello"
        assertEquals(6, FormatRules.ownTextEnd(forwarded))
        // A plain body ends at its end.
        assertEquals(5, FormatRules.ownTextEnd("Hello"))
    }

    @Test
    fun a_list_toggles_the_selected_lines_and_numbers_them() {
        val body = "one\ntwo\nthree"
        val bullets = FormatRules.toggleList(body, emptyList(), 0, body.length, false)
        assertEquals("\u2022 one\n\u2022 two\n\u2022 three", bullets.text)
        // Off again.
        val plain = FormatRules.toggleList(bullets.text, bullets.formats, 0, bullets.text.length, false)
        assertEquals(body, plain.text)

        val numbers = FormatRules.toggleList(body, emptyList(), 0, body.length, true)
        assertEquals("1. one\n2. two\n3. three", numbers.text)
        // Pressing it again on the last item takes that item out of the list; the list stays numbered.
        val fewer = FormatRules.toggleList(numbers.text, numbers.formats, numbers.text.length, numbers.text.length, true)
        assertEquals("1. one\n2. two\nthree", fewer.text)
        val body4 = "one\ntwo\nthree\nfour"
        val four = FormatRules.toggleList(body4, emptyList(), 0, body4.length, true)
        assertEquals("1. one\n2. two\n3. three\n4. four", four.text)
    }

    @Test
    fun only_the_selected_lines_of_a_list_change() {
        val body = "a\nb\nc"
        // Only "b" (offsets 2..3).
        val edit = FormatRules.toggleList(body, emptyList(), 2, 3, false)
        assertEquals("a\n\u2022 b\nc", edit.text)
        // Taking the middle item off renumbers what is left of that list.
        val numbered = "1. a\n2. b\n3. c"
        val removed = FormatRules.toggleList(numbered, emptyList(), 7, 8, true)
        assertEquals("1. a\nb\n2. c", removed.text)
    }

    @Test
    fun a_list_toggle_moves_the_formats_with_the_text() {
        val body = "one\ntwo"
        val formats = listOf(bold(0, 3), bold(4, 7))
        val bullets = FormatRules.toggleList(body, formats, 0, body.length, false)
        assertEquals("\u2022 one\n\u2022 two", bullets.text)
        // Each run moved two places right, and is still bold over the same words.
        assertEquals(listOf(bold(2, 5), bold(8, 11)), bullets.formats)
        assertEquals(bullets.text.length, bullets.end)
    }

    @Test
    fun a_list_starts_on_an_empty_line() {
        // An empty new message (the signature below it): the cursor's empty line becomes an item.
        val fresh = "\n\n-- \nMe"
        val bullet = FormatRules.toggleList(fresh, emptyList(), 0, 0, false)
        assertEquals("• \n\n-- \nMe", bullet.text)
        assertEquals(2, bullet.start)
        // And off again.
        assertEquals(fresh, FormatRules.toggleList(bullet.text, emptyList(), 2, 2, false).text)
        // An empty line between written ones, numbered.
        val body = "Hi\n\nBye"
        val numbered = FormatRules.toggleList(body, emptyList(), 3, 3, true)
        assertEquals("Hi\n1. \nBye", numbered.text)
        assertEquals(6, numbered.start)
        // The empty line opened under a quote, at the end of the body.
        val reply = "Hi\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> a\n"
        assertEquals("$reply• ", FormatRules.toggleList(reply, emptyList(), reply.length, reply.length, false).text)
        // A blank line inside a longer selection stays blank.
        val two = "a\n\nb"
        assertEquals("• a\n\n• b", FormatRules.toggleList(two, emptyList(), 0, two.length, false).text)
    }

    @Test
    fun a_run_ends_where_the_cursor_was_moved_to() {
        val formats = listOf(bold(3, 7), fmt(0, 7, FormatKind.Italic))
        assertEquals(setOf(FormatKind.Bold, FormatKind.Italic), FormatRules.endingAt(formats, 7))
        // Inside a run, or at its start, nothing ends.
        assertEquals(emptySet<FormatKind>(), FormatRules.endingAt(formats, 5))
        assertEquals(emptySet<FormatKind>(), FormatRules.endingAt(formats, 3).filter { it == FormatKind.Bold }.toSet())
        // Two runs of a kind that meet: the first does not end there.
        assertEquals(emptySet<FormatKind>(), FormatRules.endingAt(listOf(bold(0, 2), bold(2, 4)), 2))
        assertEquals(emptySet<FormatKind>(), FormatRules.endingAt(formats, 0))
    }

    @Test
    fun a_list_is_never_made_in_the_quote() {
        val body = "Hi\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> a\n> b"
        val edit = FormatRules.toggleList(body, emptyList(), 4, body.length, false)
        assertEquals(body, edit.text)
    }

    @Test
    fun a_style_at_the_end_of_a_run_is_shown_as_on_and_can_be_stopped() {
        // Cursor after "bold" in "Hi bold": the run covers the character before it, so the button reads on.
        val formats = listOf(bold(3, 7))
        assertTrue(FormatRules.coversBefore(formats, FormatKind.Bold, 7))
        assertFalse(FormatRules.coversBefore(formats, FormatKind.Bold, 3))
        assertFalse(FormatRules.coversBefore(formats, FormatKind.Italic, 7))
        // Typing at 7 continues the run (that is why the button must say so).
        assertEquals(listOf(bold(3, 8)), FormatRules.shift(formats, "Hi bold", "Hi boldx"))
        // Turning it off there and typing: the run stays as it was and the typed letter is plain.
        val typed = FormatRules.shift(formats, "Hi bold", "Hi boldx")
        assertEquals(listOf(bold(3, 7)), FormatRules.removeKind(typed, FormatKind.Bold, 7, 8))
        // In the middle of a run, turning it off splits the run around the typed text.
        val inside = FormatRules.shift(listOf(bold(0, 6)), "abcdef", "abcXdef")
        assertEquals(listOf(bold(0, 3), bold(4, 7)), FormatRules.removeKind(inside, FormatKind.Bold, 3, 4))
    }

    @Test
    fun the_cursors_settle_an_edit_between_repeated_letters() {
        // "aaa" with the cursor after the first letter, one "a" typed: the text alone could place it anywhere.
        val byText = FormatRules.change("aaa", "aaaa")
        assertEquals(3, byText.at)
        val byCursor = FormatRules.change("aaa", "aaaa", FormatRules.Sel(1, 1), FormatRules.Sel(2, 2))
        assertEquals(1, byCursor.at)
        // The formats follow the place the user typed.
        val formats = listOf(fmt(0, 1, FormatKind.Bold), fmt(2, 3, FormatKind.Italic))
        assertEquals(
            listOf(fmt(0, 2, FormatKind.Bold), fmt(3, 4, FormatKind.Italic)),
            FormatRules.shift(formats, "aaa", "aaaa", FormatRules.Sel(1, 1), FormatRules.Sel(2, 2)),
        )
        // A cursor pair that does not fit the two texts falls back to the text's own difference.
        assertEquals(FormatRules.change("ab", "axb"), FormatRules.change("ab", "axb", FormatRules.Sel(0, 0), FormatRules.Sel(5, 5)))
        // Deleting: the cursor says what went.
        assertEquals(FormatRules.Edit(1, 1, 0), FormatRules.change("abc", "ac", FormatRules.Sel(1, 2), FormatRules.Sel(1, 1)))
    }

    @Test
    fun the_users_own_text_is_the_text_before_and_below_the_quote() {
        val body = "Hi\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> quoted\n\nThanks"
        val ranges = FormatRules.ownRanges(body)
        assertEquals(2, ranges.size)
        // Everything above the attribution line, blank lines included.
        assertEquals(0 until 4, ranges[0])
        // "Thanks" is the answer below the quote, and it is the user's own text.
        assertEquals("Thanks", body.substring(ranges[1].first, ranges[1].last + 1))
        // The signature is not, and neither is a forwarded message.
        assertEquals(listOf(0 until 4), FormatRules.ownRanges("Hi\n\n-- \nMe"))
        assertEquals(
            listOf(0 until 6),
            FormatRules.ownRanges("Look\n\n---------- Forwarded message ---------\nFrom: Ann\n\nHello"),
        )
        assertEquals(listOf(0 until 5), FormatRules.ownRanges("Hello"))
    }

    @Test
    fun a_signature_above_the_quote_does_not_hide_the_answer_below_it() {
        // A reply as the core makes it: the signature above the quote, the answer below it.
        val body = "\n\n-- \nMe\nAcme\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> quoted\n\nThanks"
        val ranges = FormatRules.ownRanges(body)
        assertEquals(2, ranges.size)
        // Above the quote the own text ends at the signature line (two empty lines before it).
        assertEquals(0 until 2, ranges[0])
        // Below the quote it is the answer, signature or no signature above.
        assertEquals("Thanks", body.substring(ranges[1].first, ranges[1].last + 1))
        // A second signature below the quote belongs to that stretch, and the answer ends at it.
        val twice = "\n\n-- \nMe\n\nOn Monday Bo wrote:\n> hi\n\nAnswer\n\n-- \nMe again"
        val two = FormatRules.ownRanges(twice)
        assertEquals(2, two.size)
        // The blank lines before the second signature are in the stretch, as the core draws them.
        assertEquals("Answer", twice.substring(two[1].first, two[1].last + 1).trim())
    }

    @Test
    fun a_selection_settles_where_a_replacement_happened() {
        // "no no": the user selected the first "no" and typed "yes" over it.
        assertEquals(FormatRules.Edit(0, 2, 3), FormatRules.change("no no", "yes no", FormatRules.Sel(0, 2), FormatRules.Sel(3, 3)))
        // The same kind of change at the end of the text.
        assertEquals(FormatRules.Edit(3, 2, 3), FormatRules.change("no no", "no yes", FormatRules.Sel(3, 5), FormatRules.Sel(6, 6)))
        // A selection made backwards (the cursor at its start) is the same edit as one made forwards.
        assertEquals(FormatRules.Edit(0, 2, 0), FormatRules.change("no no", " no", FormatRules.Sel(2, 0), FormatRules.Sel(1, 1)))
        assertEquals(FormatRules.Edit(0, 2, 0), FormatRules.change("no no", " no", FormatRules.Sel(0, 2), FormatRules.Sel(1, 1)))
        // Deleting a selection drops what was formatted on it and keeps the rest in place.
        val formats = listOf(fmt(0, 2, FormatKind.Bold), fmt(3, 5, FormatKind.Italic))
        assertEquals(
            listOf(fmt(1, 3, FormatKind.Italic)),
            FormatRules.shift(formats, "no no", " no", FormatRules.Sel(0, 2), FormatRules.Sel(0, 0)),
        )
    }

    @Test
    fun a_backspace_between_two_letters_keeps_the_formatting_where_it_belongs() {
        // "aa" with only the second letter bold; one backspace between them.
        val formats = listOf(bold(1, 2))
        val edit = FormatRules.change("aa", "a", FormatRules.Sel(1, 1), FormatRules.Sel(0, 0))
        assertEquals(FormatRules.Edit(0, 1, 0), edit)
        // The bold letter is the one that is left.
        assertEquals(listOf(bold(0, 1)), FormatRules.shift(formats, "aa", "a", FormatRules.Sel(1, 1), FormatRules.Sel(0, 0)))
        // The same backspace with the bold on the first letter: it goes with the character deleted.
        assertEquals(
            emptyList<TextFormat>(),
            FormatRules.shift(listOf(bold(0, 1)), "aa", "a", FormatRules.Sel(1, 1), FormatRules.Sel(0, 0)),
        )
        // A delete key forward: the character after the cursor went.
        assertEquals(
            FormatRules.Edit(0, 1, 0),
            FormatRules.change("aa", "a", FormatRules.Sel(0, 0), FormatRules.Sel(0, 0)),
        )
    }

    @Test
    fun a_style_may_begin_where_the_users_text_would_start() {
        // An empty new message, and the empty line under a quote.
        assertTrue(FormatRules.canFormatAt("", 0))
        val reply = "On Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> quoted\n\n"
        assertTrue(FormatRules.canFormatAt(reply, reply.length))
        // Not inside the quote, not at the end of a quoted line.
        val quoted = reply.indexOf("> quoted")
        assertFalse(FormatRules.canFormatAt(reply, quoted))
        assertFalse(FormatRules.canFormatAt(reply, quoted + "> quoted".length))
        // And the place where there is text of the user's own is accepted as before.
        assertTrue(FormatRules.canFormatAt("Hi there", 3))
    }

    @Test
    fun nothing_is_formatted_after_the_signature_or_the_forwarded_text() {
        // The end of a new message, on an empty line below the signature.
        val fresh = "Hi\n\n-- \nMe\n"
        assertFalse(FormatRules.canFormatAt(fresh, fresh.length))
        assertEquals(fresh, FormatRules.toggleList(fresh, emptyList(), fresh.length, fresh.length, false).text)
        // The end of a forward, below the forwarded text and the signature.
        val forward = "FYI\n\n---------- Forwarded message ---------\nFrom: Ann <ann@x.org>\n\nPlan\n\n-- \nMe\n"
        assertFalse(FormatRules.canFormatAt(forward, forward.length))
        assertEquals(forward, FormatRules.toggleList(forward, emptyList(), forward.length, forward.length, false).text)
        val noSignature = "FYI\n\n---------- Forwarded message ---------\nFrom: Ann <ann@x.org>\n\nPlan\n"
        assertFalse(FormatRules.canFormatAt(noSignature, noSignature.length))
        // Below a reply's quote the empty line is still the user's, even with the signature above the quote.
        val reply = "Hi\n\n-- \nMe\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> quoted\n\n"
        assertTrue(FormatRules.canFormatAt(reply, reply.length))
        // An empty line of a message with no signature.
        assertTrue(FormatRules.canFormatAt("Hi\n", 3))
    }

    @Test
    fun a_keystroke_on_text_replaced_elsewhere_is_made_on_the_new_text() {
        val stale = "AbX\n\n-- \nTest User\nKweb"
        val current = "AbX\n\n-- \nÖmer 🎉\nİş Ltd"
        // "K" typed after "AbX" in the field's old text.
        val typed = "AbXK\n\n-- \nTest User\nKweb"
        val r = FormatRules.rebase(stale, typed, current, FormatRules.Sel(3, 3), FormatRules.Sel(4, 4))!!
        assertEquals("AbXK\n\n-- \nÖmer 🎉\nİş Ltd", r.text)
        assertEquals(FormatRules.Edit(3, 0, 1), r.edit)
        assertEquals(FormatRules.Sel(4, 4), r.selection)
        // Below the other change: the keystroke and the cursor move with the text (UTF-16 units, the emoji is two).
        val stale2 = "Hi\n\n-- \nOld\n\n> quote"
        val current2 = "Hi\n\n-- \nNew 🎉\n\n> quote"
        val at = stale2.length
        val r2 = FormatRules.rebase(stale2, "$stale2!", current2, FormatRules.Sel(at, at), FormatRules.Sel(at + 1, at + 1))!!
        assertEquals("$current2!", r2.text)
        assertEquals(FormatRules.Sel(current2.length + 1, current2.length + 1), r2.selection)
        assertEquals(current2.length, r2.edit.at)
        // A backspace above the change.
        val r3 = FormatRules.rebase(stale, "Ab\n\n-- \nTest User\nKweb", current, FormatRules.Sel(3, 3), FormatRules.Sel(2, 2))!!
        assertEquals("Ab\n\n-- \nÖmer 🎉\nİş Ltd", r3.text)
        assertEquals(FormatRules.Edit(2, 1, 0), r3.edit)
        // A keystroke that removed text the other change replaced is dropped, never undoing that change.
        val inside = stale.indexOf("User")
        val gone = stale.removeRange(inside, inside + 1)
        assertEquals(null, FormatRules.rebase(stale, gone, current, FormatRules.Sel(inside + 1, inside + 1), FormatRules.Sel(inside, inside)))
    }

    @Test
    fun the_cursor_moves_with_a_change_made_elsewhere() {
        val old = "Hi\n\n-- \nOld\n\nOn Mon Bo wrote:\n> x 😀 y"
        val new = old.replace("-- \nOld", "-- \nNewer name")
        val grow = new.length - old.length
        // Above the change it stays, below it moves by as much as the text grew.
        assertEquals(1, FormatRules.moveWith(old, new, 1))
        val below = old.indexOf("> x")
        assertEquals(below + grow, FormatRules.moveWith(old, new, below))
        assertEquals(new.length, FormatRules.moveWith(old, new, old.length))
        // Inside the replaced text: to the end of what replaced it.
        val inside = old.indexOf("Old") + 1
        assertEquals(new.indexOf("Newer name") + "Newer name".length, FormatRules.moveWith(old, new, inside))
        // Never between the two halves of an emoji.
        val a = "a😀b"
        val b = "a😀😀b"
        for (at in 0..a.length) {
            val moved = FormatRules.moveWith(a, b, at)
            assertTrue("$at -> $moved", moved == 0 || moved == b.length || !b[moved - 1].isHighSurrogate())
        }
        val c = "x😀"
        val d = "x😁"
        val moved = FormatRules.moveWith(c, d, 2)
        assertTrue("$moved", !d[moved - 1].isHighSurrogate())
    }

    @Test
    fun a_list_can_be_made_below_the_quote_but_not_inside_it() {
        val body = "On Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> quoted\n\nThanks"
        val edit = FormatRules.toggleList(body, emptyList(), body.indexOf("Thanks"), body.length, false)
        assertEquals("\u2022 Thanks", edit.text.substring(edit.text.indexOf("\u2022")))
        // A selection inside the quote is left alone.
        val at = body.indexOf("> quoted")
        assertEquals(body, FormatRules.toggleList(body, emptyList(), at, at + 5, false).text)
    }

    @Test
    fun enter_in_a_list_starts_the_next_item_and_enter_on_an_empty_one_ends_it() {
        val b = "\u2022 "
        // Enter at the end of the last bullet.
        val one = FormatRules.continueList("${b}milk\n", emptyList(), 6)!!
        assertEquals("${b}milk\n$b", one.text)
        assertEquals(one.text.length, one.start)
        // Enter on that empty item (typed again): the marker and the break go, the cursor stays on the plain line.
        val ended = FormatRules.continueList("${b}milk\n$b\n", emptyList(), 9)!!
        assertEquals("${b}milk\n", ended.text)
        assertEquals(7, ended.start)
        // In the middle of an item the rest of it becomes the next item.
        val split = FormatRules.continueList("${b}ab\ncd", emptyList(), 4)!!
        assertEquals("${b}ab\n${b}cd", split.text)
        assertEquals(7, split.start)
        // Numbers continue, and the items below are numbered again.
        val numbered = FormatRules.continueList("1. a\n\n2. b\n3. c\nafter", emptyList(), 4)!!
        assertEquals("1. a\n2. \n3. b\n4. c\nafter", numbered.text)
        assertEquals(8, numbered.start)
        // A numbered list ended on an empty item.
        assertEquals("1. a\n", FormatRules.continueList("1. a\n2. \n", emptyList(), 8)!!.text)
        // Not a list, a line break that is not at an item, and the quote or signature are left alone.
        assertEquals(null, FormatRules.continueList("hello\n", emptyList(), 5))
        assertEquals(null, FormatRules.continueList("-- \n${b}Sig\n", emptyList(), 9))
        assertEquals(null, FormatRules.continueList("x", emptyList(), 0))
    }

    @Test
    fun a_hardware_enter_does_what_the_keyboards_enter_does() {
        val b = "• "
        // The break is not typed yet: the rule puts it in and continues, with no double break.
        val one = FormatRules.enterInList("${b}milk", emptyList(), 6)!!
        assertEquals("${b}milk\n$b", one.text)
        assertEquals(one.text.length, one.start)
        // On the empty item the list ends.
        val ended = FormatRules.enterInList("${b}milk\n$b", emptyList(), 9)!!
        assertEquals("${b}milk\n", ended.text)
        assertEquals(7, ended.start)
        // Numbers: the next number, the ones below renumbered.
        val numbered = FormatRules.enterInList("1. a\n2. b\n3. c", emptyList(), 4)!!
        assertEquals("1. a\n2. \n3. b\n4. c", numbered.text)
        assertEquals(8, numbered.start)
        // Numbered list ended on an empty item.
        assertEquals("1. a\n", FormatRules.enterInList("1. a\n2. ", emptyList(), 8)!!.text)
        // Not a list: null, so the field types its own break.
        assertEquals(null, FormatRules.enterInList("hello", emptyList(), 5))
        assertEquals(null, FormatRules.enterInList("x", emptyList(), 9))
        // Same result as the on-screen path for the same keystroke.
        val typed = FormatRules.continueList("${b}milk\n", emptyList(), 6)!!
        assertEquals(typed, FormatRules.enterInList("${b}milk", emptyList(), 6))
    }

    @Test
    fun enter_in_a_list_moves_the_formats_with_the_text() {
        val b = "\u2022 "
        // The break was typed after "a"; "b" (offsets 7..8) is bold.
        val result = FormatRules.continueList("${b}a\n\n${b}b", listOf(bold(7, 8)), 3)!!
        assertEquals("${b}a\n$b\n${b}b", result.text)
        assertEquals(listOf(bold(9, 10)), result.formats)
        assertEquals("b", result.text.substring(9, 10))
    }

    @Test fun theStylesKeptForTheNextWordAreSavedByName() {
        val styles = setOf(uniffi.kweb_core.FormatKind.Italic, uniffi.kweb_core.FormatKind.Bold, uniffi.kweb_core.FormatKind.Link("https://x"))
        val names = FormatRules.styleNames(styles)
        assertEquals(listOf("bold", "italic"), names)
        assertEquals(setOf(uniffi.kweb_core.FormatKind.Bold, uniffi.kweb_core.FormatKind.Italic), FormatRules.stylesNamed(names + "strange"))
    }

    @Test fun aSavedCursorIsKeptInsideTheText() {
        assertEquals(androidx.compose.ui.text.TextRange(3, 5), FormatRules.clampedRange(intArrayOf(3, 5), 10))
        assertEquals(androidx.compose.ui.text.TextRange(4, 4), FormatRules.clampedRange(intArrayOf(7, 9), 4))
        assertEquals(androidx.compose.ui.text.TextRange(0, 0), FormatRules.clampedRange(intArrayOf(), 4))
    }
}
