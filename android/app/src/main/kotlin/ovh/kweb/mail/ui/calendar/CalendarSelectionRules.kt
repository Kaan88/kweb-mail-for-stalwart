package ovh.kweb.mail.ui.calendar

import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.TreeMap
import uniffi.kweb_core.DeleteRole
import uniffi.kweb_core.DeleteTarget
import uniffi.kweb_core.EventDeletion
import uniffi.kweb_core.EventRole
import uniffi.kweb_core.Occurrence
import uniffi.kweb_core.UpdateGuest

/**
 * Choosing entries in the agenda and the Tasks view (a long press starts it, a tap goes on with it) and what the actions do to
 * them. An entry is known by [TaskRules.key]; the list rules of the mail list ([ovh.kweb.mail.ui.list.SelectionRules]) are the
 * model. Plain Kotlin, no screen.
 */
object CalendarSelectionRules {
    fun key(entry: Occurrence): String = TaskRules.key(entry)

    /** Only entries of the user's own, writable calendars can be chosen (a read-only calendar has nothing to act with). */
    fun selectable(entry: Occurrence, readOnly: Set<String>): Boolean = entry.calendarId !in readOnly

    fun toggle(selected: Set<String>, entry: Occurrence): Set<String> =
        ovh.kweb.mail.ui.list.SelectionRules.toggle(selected, key(entry))

    /** What stays chosen when the list is [live] now. */
    fun prune(selected: Set<String>, live: Collection<Occurrence>): Set<String> =
        ovh.kweb.mail.ui.list.SelectionRules.prune(selected, live.map(::key))

    /** Every entry that can be chosen. */
    fun all(entries: List<Occurrence>, readOnly: Set<String>): Set<String> =
        entries.filter { selectable(it, readOnly) }.mapTo(LinkedHashSet(), ::key)

    fun allSelected(entries: List<Occurrence>, selected: Set<String>, readOnly: Set<String>): Boolean {
        val choosable = entries.filter { selectable(it, readOnly) }
        return choosable.isNotEmpty() && choosable.all { key(it) in selected }
    }

    /** The chosen entries, each once, in the list's order. */
    fun chosen(entries: List<Occurrence>, selected: Set<String>): List<Occurrence> =
        if (selected.isEmpty()) emptyList() else entries.filter { key(it) in selected }.distinctBy(::key)

    /** Done, Not done and Move date are offered when every chosen entry is a task. */
    fun tasksOnly(chosen: List<Occurrence>): Boolean = chosen.isNotEmpty() && chosen.all { it.isTask }

    /** The button ticks the tasks while any is open, and opens them again when all are done. */
    fun marksDone(chosen: List<Occurrence>): Boolean = chosen.any { !it.isDone }

    /** The tasks the ticking changes: those not already as asked. */
    fun toChange(chosen: List<Occurrence>, done: Boolean): List<Occurrence> = chosen.filter { it.isDone != done }

    /**
     * A date moves a task that has one and is not a repeating one (moving a series is the editor's business). Every chosen
     * task must be such for the button to be offered.
     */
    fun moveOffered(chosen: List<Occurrence>): Boolean = tasksOnly(chosen) && chosen.none { it.isRecurring }

    /**
     * The due date-time [start] ("2026-11-18T17:00:00", local to [timeZone]) on [date] as the phone's [phone] zone shows it,
     * at the same time of day there: the time is converted to the phone's zone, its date set, and converted back. A floating
     * time (no zone) and an all-day entry only get the new date. Null when it has no date to move.
     */
    fun movedStart(start: String, timeZone: String?, allDay: Boolean, phone: ZoneId, date: LocalDate): String? {
        val time = start.substringAfter('T', "").ifBlank { return null }
        val parsed = runCatching { LocalDateTime.parse(start) }.getOrNull() ?: return null
        val zone = timeZone?.let { runCatching { ZoneId.of(it) }.getOrNull() }
        if (zone == null || allDay) return "${date}T$time"
        val shown = parsed.atZone(zone).withZoneSameInstant(phone).toLocalTime()
        val moved = LocalDateTime.of(date, shown).atZone(phone).withZoneSameInstant(zone).toLocalDateTime()
        return moved.format(DateTimeFormatter.ofPattern("yyyy-MM-dd'T'HH:mm:ss"))
    }

    /** One entry of each event: a series chosen several times is one event. */
    fun distinctEvents(items: List<Occurrence>): List<Occurrence> = items.distinctBy { it.eventId }

    /** How the user stands to an entry, as far as deleting goes. */
    enum class Role {
        /** Nobody else is on it. */
        ALONE,

        /** The user organises it and others are invited: deleting it tells them. */
        ORGANISER,

        /** The user organises it and others are invited, but it is already over: nobody is told. */
        ORGANISER_PAST,

        /** Invited by someone else: deleting takes it off the user's own calendar only. */
        GUEST,

        /** The server could not say: the entry is left alone. */
        UNKNOWN,
    }

    /** Key for a role lookup: `(eventId, null)` for the whole event/series, `(eventId, recurrenceId)` for one occurrence. */
    data class RoleKey(val eventId: String, val recurrenceId: String? = null)

    /** Role and guests who would be told for one lookup target. */
    data class RoleInfo(val role: Role, val guests: List<UpdateGuest> = emptyList())

    /** The core's answer as the dialog's role. */
    fun role(answer: DeleteRole): Role = when (answer) {
        DeleteRole.ALONE -> Role.ALONE
        DeleteRole.ORGANISER -> Role.ORGANISER
        DeleteRole.ORGANISER_PAST -> Role.ORGANISER_PAST
        DeleteRole.GUEST -> Role.GUEST
        DeleteRole.UNKNOWN -> Role.UNKNOWN
    }

    /** Converts the core's role lookup answers into a lookup map keyed by [RoleKey]. */
    fun rolesMap(answers: List<EventRole>): Map<RoleKey, RoleInfo> =
        answers.associate { RoleKey(it.eventId, it.recurrenceId) to RoleInfo(role(it.role), it.guests) }

    /** Whether the core must be asked who is on an entry: only an entry the user is a participant of can have guests. */
    fun needsRole(entry: Occurrence): Boolean = entry.myStatus != null

    /** The targets to look up before deleting [chosen]: the whole event for each participant entry, plus each chosen occurrence. */
    fun roleTargets(chosen: List<Occurrence>): List<DeleteTarget> {
        val seen = LinkedHashSet<RoleKey>()
        val out = ArrayList<DeleteTarget>()
        for (entry in chosen) {
            if (!needsRole(entry)) continue
            if (seen.add(RoleKey(entry.eventId, null))) {
                out += DeleteTarget(entry.eventId, null)
            }
            if (entry.isRecurring && entry.recurrenceId != null) {
                if (seen.add(RoleKey(entry.eventId, entry.recurrenceId))) {
                    out += DeleteTarget(entry.eventId, entry.recurrenceId)
                }
            }
        }
        return out
    }

    /** Which part of a repeating entry goes. */
    enum class Scope { THIS_ONE, ALL }

    private fun targetKey(entry: Occurrence, scope: Scope): RoleKey {
        val one = scope == Scope.THIS_ONE && entry.isRecurring && entry.recurrenceId != null
        return RoleKey(entry.eventId, if (one) entry.recurrenceId else null)
    }

    /** What the delete dialog says for one [Scope]. */
    data class Summary(
        val total: Int,
        /** Series (or occurrences under `THIS_ONE`) among them: the scope question. */
        val repeating: Int,
        /** Entries whose guests are told. */
        val organiser: Int,
        /** Entries the user is only a guest of. */
        val guest: Int,
        val tasks: Int,
        /** Entries whose guests the server could not be asked about: they are left alone. */
        val unknown: Int = 0,
        /** Past meetings the user organises: over, so guests are not told and Undo is offered. */
        val organiserPast: Int = 0,
        /** Guests who would be told under this scope (deduplicated by lower-case address, sorted by address). */
        val guests: List<UpdateGuest> = emptyList(),
    )

    fun summary(chosen: List<Occurrence>, roles: Map<RoleKey, RoleInfo>, scope: Scope = Scope.ALL): Summary {
        val targets = LinkedHashMap<RoleKey, Occurrence>()
        for (entry in chosen) {
            targets.putIfAbsent(targetKey(entry, scope), entry)
        }
        var repeating = 0
        var organiser = 0
        var guest = 0
        var tasks = 0
        var unknown = 0
        var organiserPast = 0
        val mergedGuests = TreeMap<String, String>()
        for ((key, entry) in targets) {
            if (entry.isRecurring) repeating++
            if (entry.isTask) tasks++
            val info = roles[key] ?: RoleInfo(Role.ALONE)
            when (info.role) {
                Role.ORGANISER -> {
                    organiser++
                    for (g in info.guests) {
                        val addr = g.address.trim().lowercase()
                        if (addr.isEmpty()) continue
                        val existing = mergedGuests[addr]
                        if (existing.isNullOrBlank()) mergedGuests[addr] = g.name.trim()
                    }
                }
                Role.ORGANISER_PAST -> organiserPast++
                Role.GUEST -> guest++
                Role.UNKNOWN -> unknown++
                Role.ALONE -> {}
            }
        }
        return Summary(
            total = targets.size,
            repeating = repeating,
            organiser = organiser,
            guest = guest,
            tasks = tasks,
            unknown = unknown,
            organiserPast = organiserPast,
            guests = mergedGuests.map { (address, name) -> UpdateGuest(name, address) },
        )
    }

    /** What the batch delete dialog says about guests, accounting for both choices when repeating entries are selected. */
    sealed interface BatchGuestNotice {
        /** Nobody is told under either choice. */
        data class None(val pastCount: Int) : BatchGuestNotice

        /** Guests are told regardless of choice (either no repeating entries, or both choices tell the same guests). */
        data class Told(
            val organiserCount: Int,
            val guests: List<UpdateGuest>,
            val pastCount: Int,
            val pastOnlyInChosen: Boolean = false,
        ) : BatchGuestNotice

        /** Only deleting the whole series tells guests; deleting only the chosen occurrences tells nobody. */
        data class SeriesOnly(
            val seriesOrganiserCount: Int,
            val seriesGuests: List<UpdateGuest>,
            val chosenPastCount: Int,
        ) : BatchGuestNotice

        /** Both choices differ in who is told (e.g. a past occurrence of one live series plus another live meeting). */
        data class ByScope(
            val chosenOrganiserCount: Int,
            val chosenGuests: List<UpdateGuest>,
            val chosenPastCount: Int,
            val seriesOrganiserCount: Int,
            val seriesGuests: List<UpdateGuest>,
            val seriesPastCount: Int,
        ) : BatchGuestNotice
    }

    fun batchGuestNotice(series: Summary, chosen: Summary): BatchGuestNotice {
        if (series.repeating == 0) {
            return if (series.organiser > 0) {
                BatchGuestNotice.Told(series.organiser, series.guests, series.organiserPast)
            } else {
                BatchGuestNotice.None(series.organiserPast)
            }
        }
        return when {
            series.organiser == 0 && chosen.organiser == 0 ->
                BatchGuestNotice.None(maxOf(series.organiserPast, chosen.organiserPast))
            series.organiser > 0 && chosen.organiser == 0 ->
                BatchGuestNotice.SeriesOnly(series.organiser, series.guests, chosen.organiserPast)
            series.organiser > 0 && chosen.organiser > 0 &&
                series.guests.map { it.address } == chosen.guests.map { it.address } &&
                series.organiser == chosen.organiser ->
                BatchGuestNotice.Told(
                    organiserCount = series.organiser,
                    guests = series.guests,
                    pastCount = chosen.organiserPast,
                    pastOnlyInChosen = chosen.organiserPast > series.organiserPast,
                )
            else ->
                BatchGuestNotice.ByScope(
                    chosenOrganiserCount = chosen.organiser,
                    chosenGuests = chosen.guests,
                    chosenPastCount = chosen.organiserPast,
                    seriesOrganiserCount = series.organiser,
                    seriesGuests = series.guests,
                    seriesPastCount = series.organiserPast,
                )
        }
    }

    /** Asks at all: a repeating entry needs its scope, guests are told, or the user asked to be asked. */
    fun mustAsk(summary: Summary, confirmSetting: Boolean): Boolean =
        summary.repeating > 0 || summary.organiser > 0 || confirmSetting

    /**
     * The deletions of the chosen entries. A repeating one goes entirely (the series, once, however many of its repeats are
     * chosen) or only the chosen repeats, as [scope] says; each carries only the guest addresses agreed for that target.
     */
    fun deletions(chosen: List<Occurrence>, roles: Map<RoleKey, RoleInfo>, scope: Scope): List<EventDeletion> {
        val out = LinkedHashMap<RoleKey, EventDeletion>()
        for (entry in chosen) {
            val key = targetKey(entry, scope)
            val info = roles[key] ?: RoleInfo(Role.ALONE)
            // An entry whose guests could not be looked up is not touched: it might tell people.
            if (info.role == Role.UNKNOWN) continue
            val agreed = if (info.role == Role.ORGANISER) info.guests.map { it.address } else emptyList()
            out.getOrPut(key) { EventDeletion(entry.eventId, key.recurrenceId, agreed) }
        }
        return out.values.toList()
    }
}
