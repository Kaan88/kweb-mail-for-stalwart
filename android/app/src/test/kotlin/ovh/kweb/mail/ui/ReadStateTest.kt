package ovh.kweb.mail.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ReadStateTest {
    @Test
    fun aSuccessfulReadIsReady() {
        assertEquals(Read.Ready(3), Read.of(Result.success(3)))
        assertEquals(3, Read.of(Result.success(3)).valueOrNull)
    }

    @Test
    fun aFailedReadIsFailedAndHasNoValue() {
        val read: Read<List<String>> = Read.of(Result.failure(IllegalStateException("x")))
        assertEquals(Read.Failed, read)
        assertNull(read.valueOrNull)
    }

    @Test
    fun loadingHasNoValue() {
        assertNull(Read.Loading.valueOrNull)
    }
}
