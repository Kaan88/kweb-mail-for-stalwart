package ovh.kweb.mail.card

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class CcidTest {
    private fun hex(s: String) = s.chunked(2).map { it.toInt(16).toByte() }.toByteArray()

    @Test
    fun aCommandGoesInOneXfrBlockWithItsLengthLittleEndian() {
        val m = Ccid.message(Ccid.XFR_BLOCK, 7, hex("00A4040006D27600012401"))
        assertArrayEquals(hex("6F0B000000" + "0007" + "000000" + "00A4040006D27600012401"), m)
    }

    @Test
    fun anAnswerSplitOverUsbPacketsIsJoinedAndTimeExtensionsAreWaitedOut() {
        // The SELECT answer of the simulator (9000), then a 300-byte answer in 64-byte packets after one "wait".
        val sent = mutableListOf<ByteArray>()
        val data = ByteArray(300) { it.toByte() } + hex("9000")
        val whole = hex("80") + byteArrayOf(data.size.toByte(), (data.size shr 8).toByte(), 0, 0) + hex("0003000000") + data
        val packets = ArrayDeque<ByteArray>()
        packets += hex("80000000000003800100") // time extension
        whole.toList().chunked(64).forEach { packets += it.toByteArray() }
        val got = Ccid.exchange(Ccid.XFR_BLOCK, 3, hex("00CA006E00"), { sent += it }, { packets.removeFirst() })
        assertArrayEquals(data, got)
        assertEquals(1, sent.size)
        assertEquals(0, packets.size)
    }

    @Test
    fun aFailedSlotOrAWrongSequenceIsNotTakenAsAnAnswer() {
        assertEquals(Ccid.Answer.Failed(0xFE), Ccid.parse(hex("8000000000000540FE00"), 5))
        assertEquals(Ccid.Answer.Failed(-2), Ccid.parse(hex("800200000000060000009000"), 5))
        assertArrayEquals(hex("9000"), (Ccid.parse(hex("800200000000050000009000"), 5) as Ccid.Answer.Data).data)
    }
}
