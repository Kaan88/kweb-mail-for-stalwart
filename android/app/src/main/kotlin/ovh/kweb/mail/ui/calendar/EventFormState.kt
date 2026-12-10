package ovh.kweb.mail.ui.calendar

import java.time.DayOfWeek
import java.time.LocalDate
import java.time.LocalTime
import ovh.kweb.mail.ui.filters.Json
import uniffi.kweb_core.Frequency

/**
 * A half-filled entry form as text, kept with the screen's saved state so that it is still there when Android ended the
 * process in the background and the user comes back. Both the form and what it was opened with are kept: the second
 * decides what counts as changed and what a save of an existing entry patches.
 */
internal object EventFormState {
    /** The most text kept; a larger form (a very long description) is not kept rather than make the saved state too big. */
    const val MAX_CHARS = 200_000

    /** [form] and [initial] as text; null when there is nothing to keep (unchanged) or it is too large. */
    fun write(form: EventForm, initial: EventForm?): String? {
        if (form == initial) return null
        return Json.write(mapOf("v" to 1L, "form" to map(form), "initial" to initial?.let(::map))).takeIf { it.length <= MAX_CHARS }
    }

    /** The form and what it was opened with, from [text]; null when there is none or it cannot be read. */
    fun read(text: String?): Pair<EventForm, EventForm?>? = try {
        text?.let { Json.obj(Json.parse(it)) }?.takeIf { it["v"] == 1L }?.let { m ->
            form(Json.obj(m["form"])!!) to Json.obj(m["initial"])?.let(::form)
        }
    } catch (_: Exception) {
        null
    }

    private fun map(f: EventForm): Map<String, Any?> = mapOf(
        "calendarId" to f.calendarId,
        "title" to f.title,
        "location" to f.location,
        "description" to f.description,
        "isTask" to f.isTask,
        "allDay" to f.allDay,
        "startDate" to f.startDate.toString(),
        "startTime" to f.startTime.toString(),
        "endDate" to f.endDate.toString(),
        "endTime" to f.endTime.toString(),
        "zone" to f.zone,
        "repeat" to f.repeat?.let { r ->
            mapOf(
                "frequency" to r.frequency.name,
                "interval" to r.interval.toLong(),
                "days" to r.days.map { it.name },
                "endKind" to r.endKind.name,
                "until" to r.until?.toString(),
                "countText" to r.countText,
            )
        },
        "repeatLocked" to f.repeatLocked,
        "alerts" to f.alerts.map { it.toLong() },
        "loadedFloating" to f.loadedFloating,
        "loaded" to f.loaded?.let { t ->
            mapOf(
                "startDate" to t.startDate.toString(),
                "startTime" to t.startTime.toString(),
                "endDate" to t.endDate.toString(),
                "endTime" to t.endTime.toString(),
                "allDay" to t.allDay,
                "isTask" to t.isTask,
                "zone" to t.zone,
                "durationSecs" to t.durationSecs.toString(),
            )
        },
    )

    private fun form(m: Map<String, Any?>): EventForm = EventForm(
        calendarId = m["calendarId"] as String,
        title = m["title"] as String,
        location = m["location"] as String,
        description = m["description"] as String,
        isTask = m["isTask"] as Boolean,
        allDay = m["allDay"] as Boolean,
        startDate = LocalDate.parse(m["startDate"] as String),
        startTime = LocalTime.parse(m["startTime"] as String),
        endDate = LocalDate.parse(m["endDate"] as String),
        endTime = LocalTime.parse(m["endTime"] as String),
        zone = m["zone"] as String?,
        repeat = Json.obj(m["repeat"])?.let { r ->
            RepeatForm(
                frequency = Frequency.valueOf(r["frequency"] as String),
                interval = (r["interval"] as Long).toInt(),
                days = Json.arr(r["days"])!!.map { DayOfWeek.valueOf(it as String) }.toSet(),
                endKind = EndKind.valueOf(r["endKind"] as String),
                until = (r["until"] as String?)?.let(LocalDate::parse),
                countText = r["countText"] as String,
            )
        },
        repeatLocked = m["repeatLocked"] as Boolean,
        alerts = Json.arr(m["alerts"])!!.map { (it as Long).toInt() },
        loadedFloating = m["loadedFloating"] as Boolean,
        loaded = Json.obj(m["loaded"])?.let { t ->
            LoadedTiming(
                startDate = LocalDate.parse(t["startDate"] as String),
                startTime = LocalTime.parse(t["startTime"] as String),
                endDate = LocalDate.parse(t["endDate"] as String),
                endTime = LocalTime.parse(t["endTime"] as String),
                allDay = t["allDay"] as Boolean,
                isTask = t["isTask"] as Boolean,
                zone = t["zone"] as String?,
                durationSecs = (t["durationSecs"] as String).toULong(),
            )
        },
    )
}
