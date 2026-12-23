package ovh.kweb.mail.ui.list

import java.time.ZoneId
import java.time.ZonedDateTime
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.Address
import uniffi.kweb_core.MessageHeader
import uniffi.kweb_core.ThreadRow

class RowFormatTest {
    private val zone = ZoneId.of("UTC")
    private val locale = Locale.UK

    /** Friday 13 November 2026, 12:00. */
    private val now = ZonedDateTime.of(2026, 11, 13, 12, 0, 0, 0, zone).toInstant().toEpochMilli()

    private fun at(day: Int, hour: Int, minute: Int = 0, month: Int = 11, year: Int = 2026): Long =
        ZonedDateTime.of(year, month, day, hour, minute, 0, 0, zone).toEpochSecond()

    private fun format(received: Long) = RowTime.format(received, now, zone, locale, "Yesterday")

    @Test fun todayShowsTheTime() = assertTrue(format(at(13, 9, 38)).contains("09:38"))

    @Test fun justAfterMidnightIsStillToday() = assertTrue(format(at(13, 0, 1)).contains("00:01"))

    @Test fun yesterdayIsNamed() = assertEquals("Yesterday", format(at(12, 23, 59)))

    @Test fun withinAWeekShowsTheWeekday() {
        assertEquals("Wed", format(at(11, 8)))
        assertEquals("Sat", format(at(7, 8)))
    }

    @Test fun sevenDaysAgoShowsTheDate() = assertTrue(format(at(6, 8)).contains("6 Nov"))

    @Test fun olderMailShowsTheYearToo() = assertTrue(format(at(3, 8, month = 2, year = 2025)).contains("2025"))

    @Test fun aTimeInTheFutureCountsAsToday() = assertTrue(format(at(14, 9, 38)).contains("09:38"))

    @Test fun theLocalZoneDecidesWhereTheDayStarts() {
        val tokyo = ZoneId.of("Asia/Tokyo")
        // 20:00 UTC on the 12th is 05:00 on the 13th in Tokyo, which is "now" there too.
        val received = ZonedDateTime.of(2026, 11, 12, 20, 0, 0, 0, ZoneId.of("UTC")).toEpochSecond()
        assertTrue(RowTime.format(received, now, tokyo, locale, "Yesterday").contains("05:00"))
    }

    @Test fun senderPrefersTheName() = assertEquals("Merve", Sender.label("Merve", "merve@example.org"))

    @Test fun senderFallsBackToTheAddress() = assertEquals("a@b.c", Sender.label("  ", "a@b.c"))

    @Test fun noSenderAtAll() = assertNull(Sender.label("", " "))

    @Test fun initialIsUpperCase() = assertEquals("M", Sender.initial("merve", "x@y.z"))

    @Test fun initialKeepsNonAsciiLetters() = assertEquals("Ş", Sender.initial("Şule", "x@y.z"))

    @Test fun initialSkipsQuotesAndPunctuation() = assertEquals("H", Sender.initial("\"<Hetzner>\"", ""))

    @Test fun initialOfAnAddress() = assertEquals("S", Sender.initial("", "selin@example.org"))

    @Test fun initialOfNothingIsAQuestionMark() = assertEquals("?", Sender.initial("", ""))

    @Test fun initialDoesNotSplitASurrogatePair() = assertEquals("𝐀", Sender.initial("𝐀bc", ""))

    @Test fun oneSenderKeepsTheFullName() = assertEquals("Merve Kaya", SenderLine.senders(listOf("Merve Kaya")))

    @Test fun severalSendersUseFirstNames() =
        assertEquals("Merve, Ali, selin@example.org", SenderLine.senders(listOf("Merve Kaya", "Ali Veli", "selin@example.org")))

    @Test fun noSendersIsNull() {
        assertNull(SenderLine.senders(emptyList()))
        assertNull(SenderLine.senders(listOf(" ", "")))
    }

    @Test fun blankSendersAreSkipped() = assertEquals("Merve", SenderLine.senders(listOf("", "Merve")))

    @Test fun recipientsUseNamesThenAddresses() = assertEquals(
        "Ayşe, b@example.org",
        SenderLine.recipients(listOf(Address("Ayşe", "a@example.org"), Address("", "b@example.org"))),
    )

    @Test fun noRecipientsIsNull() = assertNull(SenderLine.recipients(emptyList()))

    @Test fun theCountIsShownFromTwoMessages() {
        assertEquals("Merve", SenderLine.withCount("Merve", 1))
        assertEquals("Merve · 3", SenderLine.withCount("Merve", 3))
    }

    @Test
    fun previewIsOneLine() {
        assertEquals("Monday is fine for me. > Shall we ship?", Preview.oneLine("Monday is fine for me.\n\n> Shall we ship?\r\n"))
        assertEquals("", Preview.oneLine(" \n\t "))
    }

    @Test
    fun snippetDropsQuotes() {
        assertEquals("Monday is fine.", Preview.snippet("Monday is fine.\nOn Mon, 3 Nov 2026 at 10:00, Ann <a@b.c> wrote:\n> Shall we ship?\n> Yes"))
        assertEquals("Monday is fine.", Preview.snippet("Monday is fine. On Mon, 3 Nov 2026, Ann wrote: > Shall we ship?"))
        assertEquals("Thanks", Preview.snippet("> old\nThanks"))
        assertEquals("It went on and on", Preview.snippet("It went on and on"))
    }

    @Test
    fun replyMarkPicksAnsweredForwardedBothOrNone() {
        assertNull(ReplyMarkRules.pick(answered = false, forwarded = false))
        assertEquals(ReplyMark.ANSWERED, ReplyMarkRules.pick(answered = true, forwarded = false))
        assertEquals(ReplyMark.FORWARDED, ReplyMarkRules.pick(answered = false, forwarded = true))
        assertEquals(ReplyMark.BOTH, ReplyMarkRules.pick(answered = true, forwarded = true))
    }

    @Test
    fun replyMarkReadsMessageHeaderAndThreadRow() {
        val plain = MessageHeader("m1", "t1", listOf("in"), "Ann", "ann@x.org", emptyList(), "Hi", "", 0, false, false, false, 1u)
        val answered = plain.copy(isAnswered = true)
        val forwarded = plain.copy(isForwarded = true)
        val both = plain.copy(isAnswered = true, isForwarded = true)
        assertNull(ReplyMarkRules.forMessage(plain))
        assertEquals(ReplyMark.ANSWERED, ReplyMarkRules.forMessage(answered))
        assertEquals(ReplyMark.FORWARDED, ReplyMarkRules.forMessage(forwarded))
        assertEquals(ReplyMark.BOTH, ReplyMarkRules.forMessage(both))

        // Conversation row uses thread-level flags (like star and unread), even when the newest message itself has neither.
        val thread = ThreadRow(
            newest = plain,
            messageIds = listOf("m0", "m1"),
            unreadCount = 0u,
            isFlagged = false,
            hasAttachment = false,
            senders = listOf("Ann"),
            isAnswered = true,
            isForwarded = true,
        )
        assertEquals(ReplyMark.BOTH, ReplyMarkRules.forThread(thread))
    }

    @Test
    fun senderDisplayUsesContactNameOnlyWhenHeaderHasNoName() {
        val contacts = Sender.contactNamesMap(
            listOf(
                Address("Ann Smith", "ann@example.org"),
                Address("Second Ann", "ANN@example.org"),
                Address("  Bo Trim  ", "  BO@Example.ORG  "),
                Address("   ", "blank@example.org"),
            ),
        )
        // Exact match and trimmed case-insensitive match.
        assertEquals("Ann Smith", Sender.displayLabel("", "ann@example.org", contacts))
        assertEquals("Ann Smith", Sender.displayLabel("   ", "  ANN@EXAMPLE.ORG ", contacts))
        assertEquals("Bo Trim", Sender.displayLabel("", "bo@example.org", contacts))
        assertEquals("A", Sender.displayInitial("", "ann@example.org", contacts))
        // Given name from the mail always wins over the contact's name.
        assertEquals("Header Name", Sender.displayLabel("Header Name", "ann@example.org", contacts))
        assertEquals("H", Sender.displayInitial("Header Name", "ann@example.org", contacts))
        // No match or blank contact name falls back to the bare address.
        assertEquals("other@example.org", Sender.displayLabel("", "other@example.org", contacts))
        assertEquals("blank@example.org", Sender.displayLabel("", "blank@example.org", contacts))
        assertNull(Sender.displayLabel("", "   ", contacts))

        // Only messages without a given name are collected for the batch lookup, distinct by key.
        val m1 = MessageHeader("1", "t1", listOf("in"), "", "ann@example.org", emptyList(), "s", "", 0, false, false, false, 1u)
        val m2 = MessageHeader("2", "t2", listOf("in"), "", " ANN@EXAMPLE.ORG ", emptyList(), "s", "", 0, false, false, false, 1u)
        val m3 = MessageHeader("3", "t3", listOf("in"), "Given", "given@example.org", emptyList(), "s", "", 0, false, false, false, 1u)
        assertEquals(listOf("ann@example.org"), Sender.namelessEmails(listOf(m1, m2, m3)))
    }
}
