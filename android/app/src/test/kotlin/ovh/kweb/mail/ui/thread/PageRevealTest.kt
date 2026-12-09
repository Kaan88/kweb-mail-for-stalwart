package ovh.kweb.mail.ui.thread

import org.junit.Assert.assertEquals
import org.junit.Test

class PageRevealTest {
    private val shown = mutableListOf<Boolean>()
    private val reveal = PageReveal(show = { measured -> shown += measured })

    @Test fun aPageThatFitsIsShownOnceDrawn() {
        val page = reveal.newPage(measure = true)
        reveal.drawn(reveal.finished()) { false }
        assertEquals(listOf(true), shown)
        reveal.timedOut(page)
        assertEquals(listOf(true, false), shown) // harmless: it is shown already
    }

    @Test fun aWidePageIsNotShownAndTheNextLoadIs() {
        reveal.newPage(measure = true)
        reveal.drawn(reveal.finished()) { true }
        assertEquals(emptyList<Boolean>(), shown)
        reveal.newPage(measure = false)
        reveal.drawn(reveal.finished()) { error("the second layout is not measured") }
        assertEquals(listOf(true), shown)
    }

    @Test fun aLateFinishOfAReplacedLoadDoesNotStopTheNewOneBeingMeasured() {
        reveal.newPage(measure = true)
        reveal.newPage(measure = true)
        // The replaced load finishes after the new one started: it counts for the new number.
        reveal.drawn(reveal.finished()) { false }
        var measured = false
        reveal.drawn(reveal.finished()) { measured = true; true }
        assertEquals(true, measured)
    }

    @Test fun aCallbackOfAnEarlierLoadIsIgnored() {
        reveal.newPage(measure = true)
        val old = reveal.finished()
        reveal.newPage(measure = true)
        reveal.drawn(old) { error("an old load is not measured") }
        reveal.timedOut(old)
        assertEquals(emptyList<Boolean>(), shown)
    }

    @Test fun aSecondFinishAfterTheMeasurementAskedForASecondLayoutDoesNotShowTheSmallOne() {
        reveal.newPage(measure = true)
        val first = reveal.finished()
        val second = reveal.finished()
        reveal.drawn(first) { true }
        // The fit is set by now, so a second measurement would answer false.
        reveal.drawn(second) { false }
        assertEquals(emptyList<Boolean>(), shown)
    }

    @Test fun aPageShownByTheTimeOutIsNeverHiddenByItsLateMeasurement() {
        // The renderer was slow (a cold start, a picture that hangs): the page was shown unmeasured. Its measurement
        // then asks for a second layout: nothing is hidden, the next layout loads in a view behind it.
        val page = reveal.newPage(measure = true)
        reveal.timedOut(page)
        assertEquals(listOf(false), shown)
        reveal.drawn(reveal.finished()) { true }
        assertEquals(listOf(false), shown)
    }

    @Test fun aPageThatNeverReportsIsShownAfterAll() {
        val page = reveal.newPage(measure = true)
        reveal.timedOut(page)
        assertEquals(listOf(false), shown)
    }
}
