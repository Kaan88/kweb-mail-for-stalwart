package ovh.kweb.mail.ui.calendar

import java.time.LocalDate
import uniffi.kweb_core.EventDeletion
import uniffi.kweb_core.Occurrence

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

    /** The due date-time [start] ("2026-11-18T17:00:00") on [date], at the same time of day; blank when it has no date. */
    fun movedStart(start: String, date: LocalDate): String? {
        val time = start.substringAfter('T', "").ifBlank { return null }
        return "${date}T$time"
    }

    /** How the user stands to an entry, as far as deleting goes. */
    enum class Role {
        /** Nobody else is on it. */
        ALONE,

        /** The user organises it and others are invited: deleting it tells them. */
        ORGANISER,

        /** Invited by someone else: deleting takes it off the user's own calendar only. */
        GUEST,
    }

    /** Whether the core must be asked who is on an entry: only an entry the user is a participant of can have guests. */
    fun needsRole(entry: Occurrence): Boolean = entry.myStatus != null

    /** Which part of a repeating entry goes. */
    enum class Scope { THIS_ONE, ALL }

    /** What the delete dialog says, counted over the chosen entries (repeats counted once per series). */
    data class Summary(
        val total: Int,
        /** Entries that repeat: the scope question. */
        val repeating: Int,
        /** Entries whose guests are told. */
        val organiser: Int,
        /** Entries the user is only a guest of. */
        val guest: Int,
        val tasks: Int,
    )

    fun summary(chosen: List<Occurrence>, roles: Map<String, Role>): Summary = Summary(
        total = chosen.size,
        repeating = chosen.count { it.isRecurring },
        organiser = chosen.count { roles[it.eventId] == Role.ORGANISER },
        guest = chosen.count { roles[it.eventId] == Role.GUEST },
        tasks = chosen.count { it.isTask },
    )

    /** Asks at all: a repeating entry needs its scope, guests are told, or the user asked to be asked. */
    fun mustAsk(summary: Summary, confirmSetting: Boolean): Boolean =
        summary.repeating > 0 || summary.organiser > 0 || confirmSetting

    /**
     * The deletions of the chosen entries. A repeating one goes entirely (the series, once, however many of its repeats are
     * chosen) or only the chosen repeats, as [scope] says; the guests of what the user organises are told.
     */
    fun deletions(chosen: List<Occurrence>, roles: Map<String, Role>, scope: Scope): List<EventDeletion> {
        val out = LinkedHashMap<String, EventDeletion>()
        for (entry in chosen) {
            val notify = roles[entry.eventId] == Role.ORGANISER
            val one = entry.isRecurring && scope == Scope.THIS_ONE && entry.recurrenceId != null
            val id = if (one) "${entry.eventId}/${entry.recurrenceId}" else entry.eventId
            out.getOrPut(id) { EventDeletion(entry.eventId, if (one) entry.recurrenceId else null, notify) }
        }
        return out.values.toList()
    }
}
