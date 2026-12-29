package ovh.kweb.mail.ui.files

import java.text.Normalizer
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import uniffi.kweb_core.FileEntry
import uniffi.kweb_core.FileKind
import uniffi.kweb_core.PublicLink
import uniffi.kweb_core.PublicLinkLimits

/** The picture on a row. */
enum class FileIcon { Folder, Picture, Text, Pdf, Other }

/** What a row's menu can offer. */
enum class RowAction { Open, Save, Rename, Move, PublicLink, Delete }

/** How long a new public link works; the labels are in the string resources. */
enum class LinkValidity(val seconds: ULong) { Day(86_400uL), Week(604_800uL), Month(2_592_000uL), Year(31_536_000uL) }

/** The answer to "that name is already there". */
enum class ConflictChoice { Replace, KeepBoth, Skip }

/** The decisions of the Files screens that need no Android: wording of sizes and dates, icons, names, menus. */
/** The words after a size; the screens take them from the string resources. */
data class SizeUnits(val byte: String = "B", val kilo: String = "KB", val mega: String = "MB", val giga: String = "GB", val tera: String = "TB")

object FileRules {
    /**
     * A long name cut in the middle so that its beginning and its ending (the extension) both stay:
     * "quarterly-report-final-v3-signed.pdf" becomes "quarterly-report-final-…signed.pdf". Names of
     * [limit] characters or fewer are kept whole; the tail is the last 12 characters.
     */
    fun middleCut(name: String, limit: Int = 40): String {
        // By code points, so that a character outside the basic plane is never cut in two.
        val count = name.codePointCount(0, name.length)
        if (count <= limit) return name
        val tail = 12
        val head = name.substring(0, name.offsetByCodePoints(0, limit - tail - 1))
        return head + "…" + name.substring(name.offsetByCodePoints(0, count - tail))
    }

    /**
     * A size as people read it, in thousands as Android's own file sizes are: "0 B", "999 B", "1.5 KB",
     * "25 MB". One decimal below 10, none from 10 up.
     */
    fun sizeText(bytes: ULong, locale: Locale, words: SizeUnits = SizeUnits()): String {
        if (bytes < 1000uL) return "$bytes ${words.byte}"
        val units = listOf(words.kilo, words.mega, words.giga, words.tera)
        var value = bytes.toDouble() / 1000.0
        var unit = 0
        while (value >= 999.95 && unit < units.size - 1) {
            value /= 1000.0
            unit++
        }
        val number = if (value < 9.95) String.format(locale, "%.1f", value) else String.format(locale, "%.0f", value)
        return "$number ${units[unit]}"
    }

    /** The day of [epochSeconds] in [zone], as the locale writes a medium date ("14 Nov 2026"). */
    fun dateText(epochSeconds: Long, zone: ZoneId, locale: Locale): String =
        DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(locale).format(Instant.ofEpochSecond(epochSeconds).atZone(zone))

    /** The quiet line under a name: size and date of a file ("1.5 KB · 14 Nov 2026"), nothing for a folder. */
    fun subtitle(entry: FileEntry, zone: ZoneId, locale: Locale, words: SizeUnits = SizeUnits()): String {
        if (entry.kind != FileKind.FILE) return ""
        val parts = listOfNotNull(sizeText(entry.size, locale, words), entry.modified?.let { dateText(it, zone, locale) })
        return parts.joinToString(" · ")
    }

    private val pictureExtensions = setOf("png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "heif", "avif", "svg")
    private val textExtensions = setOf("txt", "md", "csv", "log", "json", "xml", "yml", "yaml", "html", "htm", "ini", "conf", "rtf")
    private val textTypes = setOf("application/json", "application/xml", "application/x-yaml", "application/yaml", "application/rtf")

    /** The icon of an entry, from its kind and media type; a file the server calls plain binary is judged by its extension. */
    fun iconFor(kind: FileKind, mediaType: String, name: String): FileIcon {
        when (kind) {
            FileKind.FOLDER -> return FileIcon.Folder
            FileKind.OTHER -> return FileIcon.Other
            FileKind.FILE -> Unit
        }
        val type = mediaType.substringBefore(';').trim().lowercase()
        when {
            type.startsWith("image/") -> return FileIcon.Picture
            type == "application/pdf" -> return FileIcon.Pdf
            type.startsWith("text/") || type in textTypes || type.endsWith("+json") || type.endsWith("+xml") -> return FileIcon.Text
        }
        if (type.isEmpty() || type == "application/octet-stream") {
            val extension = name.substringAfterLast('.', "").lowercase()
            return when {
                extension in pictureExtensions -> FileIcon.Picture
                extension == "pdf" -> FileIcon.Pdf
                extension in textExtensions -> FileIcon.Text
                else -> FileIcon.Other
            }
        }
        return FileIcon.Other
    }

    private val reservedNames = Regex("(?i)(CON|PRN|AUX|NUL|COM[0-9]|LPT[0-9])")
    private const val SERVER_NAME_BYTES = 255
    private const val FORBIDDEN = "/<>:\\\"|?*"

    /**
     * The name a picked document gets on the server: what the provider calls it, changed only where the server
     * would refuse it (notes: `/ < > : " \ | ? *` and control characters, "." and "..", the reserved device names,
     * more than 255 bytes, letters in pieces). Leading dots and blanks stay. [fallback] when there is no name.
     */
    fun serverName(raw: String?, fallback: String = "attachment"): String {
        var name = composed(raw ?: "").map { if (Character.isISOControl(it) || it in FORBIDDEN) '_' else it }.joinToString("")
        if (name.isEmpty() || name == "." || name == "..") return fallback
        if (reservedNames.matches(name.substringBefore('.'))) name = "_$name"
        if (name.toByteArray(Charsets.UTF_8).size <= SERVER_NAME_BYTES) return name
        val dot = name.lastIndexOf('.')
        val extension = if (dot > 0 && name.length - dot <= 16) name.substring(dot) else ""
        val base = shortened(name.substring(0, name.length - extension.length), extension)
        return if (base.isEmpty()) fallback else base + extension
    }

    /** As much of [base] as the server takes in one name with [tail] after it. */
    private fun shortened(base: String, tail: String): String {
        val room = SERVER_NAME_BYTES - tail.toByteArray(Charsets.UTF_8).size
        val out = StringBuilder(base)
        while (out.isNotEmpty() && out.toString().toByteArray(Charsets.UTF_8).size > room) {
            out.setLength(out.offsetByCodePoints(out.length, -1))
        }
        return out.toString()
    }

    /** The same name, also when one of them has its accents as separate signs (an older upload from a Mac). */
    fun sameName(a: String, b: String): Boolean = composed(a) == composed(b)

    /**
     * The entry an upload called [name] would replace: the one of exactly that name, else the only one that is the same
     * name with its accents written the other way. Two of those and nobody can say which is meant: none, and the upload
     * becomes a file of its own.
     */
    fun alreadyThere(entries: List<FileEntry>, name: String): FileEntry? =
        entries.firstOrNull { it.name == name } ?: entries.filter { sameName(it.name, name) }.singleOrNull()

    private val extensionTypes = mapOf(
        "pdf" to "application/pdf", "png" to "image/png", "jpg" to "image/jpeg", "jpeg" to "image/jpeg", "gif" to "image/gif",
        "webp" to "image/webp", "bmp" to "image/bmp", "heic" to "image/heic", "heif" to "image/heif", "avif" to "image/avif",
        "svg" to "image/svg+xml", "txt" to "text/plain", "md" to "text/markdown", "csv" to "text/csv", "log" to "text/plain",
        "json" to "application/json", "xml" to "application/xml", "html" to "text/html", "htm" to "text/html",
        "mp3" to "audio/mpeg", "wav" to "audio/wav", "ogg" to "audio/ogg", "mp4" to "video/mp4", "webm" to "video/webm",
        "zip" to "application/zip", "doc" to "application/msword",
        "docx" to "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" to "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" to "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" to "application/vnd.oasis.opendocument.text", "ods" to "application/vnd.oasis.opendocument.spreadsheet",
    )

    /**
     * The type to hand to a viewer: the stored one, but when that is blank or plain binary (what the server says
     * when the creator gave none) the one the extension suggests, as the icon does. Still plain binary when unknown.
     */
    fun viewType(mediaType: String, name: String): String {
        // Parameters (`; name=...`) go: a viewer matches the bare type, and some refuse a type with them.
        val type = mediaType.substringBefore(';').trim().lowercase()
        val extension = name.substringAfterLast('.', "").lowercase()
        val byExtension = extensionTypes[extension]
        if (type.isNotEmpty() && type !in genericTypes && !(byExtension != null && type in aliases)) return type
        return byExtension ?: "application/octet-stream"
    }

    /** Types senders put on any file: they say nothing about it, so the extension decides. */
    private val genericTypes = setOf(
        "application/octet-stream", "binary/octet-stream", "application/binary", "application/unknown",
        "application/x-download", "application/download", "application/force-download", "application/x-unknown",
    )

    /** Old or private names of a type the extension names properly (`application/x-pdf`, `image/jpg`, ...). */
    private val aliases = setOf("application/x-pdf", "application/acrobat", "applications/vnd.pdf", "text/pdf", "image/jpg", "image/pjpeg")

    /** Where the extension starts in [name] (a leading dot is part of the name, not an extension); the length when there is none. */
    private fun extensionStart(name: String): Int {
        val dot = name.lastIndexOf('.')
        return if (dot > 0) dot else name.length
    }

    /**
     * Where the selection in the rename dialog ends: up to the extension of a file, so typing replaces the name
     * and keeps ".pdf"; the whole name for a folder or a name without an extension.
     */
    fun renameSelectionEnd(name: String, kind: FileKind): Int = if (kind == FileKind.FILE) extensionStart(name) else name.length

    /**
     * A name for "Keep both": [name] itself when it is free, else "name (2).ext", "name (3).ext" and so on until
     * the name is not in [taken]. The server tells names apart by case, and so does this. A long name gives up
     * its last letters for the number.
     */
    fun freeName(name: String, taken: Collection<String>): String {
        val used = taken.mapTo(HashSet()) { composed(it) }
        if (composed(name) !in used) return name
        val cut = extensionStart(name)
        val base = name.substring(0, cut)
        val extension = name.substring(cut)
        var n = 2
        while (true) {
            val number = " ($n)"
            // Something longer than an extension after the dot is part of the name.
            val candidate = if (extension.length <= 16) shortened(base, number + extension) + number + extension
            else shortened(name, number) + number
            if (composed(candidate) !in used) return candidate
            n++
        }
    }

    /** The folders the move dialog lists: the folders of the listing, but never the item being moved. */
    fun moveChoices(entries: List<FileEntry>, moving: FileEntry): List<FileEntry> = moveChoices(entries, listOf(moving))

    /** As above for several entries moved together: none of them is offered as a place to go. */
    fun moveChoices(entries: List<FileEntry>, moving: List<FileEntry>): List<FileEntry> {
        val ids = moving.mapTo(HashSet()) { it.id }
        return entries.filter { it.kind == FileKind.FOLDER && it.id !in ids }
    }

    /**
     * Whether "Move here" is on for the folder the dialog shows ([trail] is the way down to it, empty at the top):
     * not into the item itself or a folder in it, not where it already is, and only where the user may add.
     * [mayAdd] is the shown listing's own answer.
     */
    fun canMoveHere(moving: FileEntry, trail: List<FileEntry>, mayAdd: Boolean): Boolean =
        mayAdd && trail.none { it.id == moving.id } && trail.lastOrNull()?.id != moving.parentId

    /** As above for several entries: into no folder of them, and not where any of them already is. */
    fun canMoveHere(moving: List<FileEntry>, trail: List<FileEntry>, mayAdd: Boolean): Boolean =
        moving.isNotEmpty() && moving.all { canMoveHere(it, trail, mayAdd) }

    /** The chosen entries can be moved together: every one may be moved and is a file or a folder. */
    fun canMoveAll(chosen: List<FileEntry>): Boolean = chosen.isNotEmpty() && chosen.all { it.kind != FileKind.OTHER && it.mayRename }

    /** The chosen entries can be deleted together: every one may be deleted. */
    fun canDeleteAll(chosen: List<FileEntry>): Boolean = chosen.isNotEmpty() && chosen.all { it.mayDelete }

    /**
     * [entries] without those whose folder is chosen too (search can show both): the folder takes them along, and moving
     * them as well would take them out of it.
     */
    fun withoutChildren(entries: List<FileEntry>): List<FileEntry> {
        val ids = entries.mapTo(HashSet()) { it.id }
        return entries.filter { it.parentId == null || it.parentId !in ids }
    }

    /** What stays chosen when the list shows [shown] now: entries that went away are dropped. */
    fun prune(selected: Set<String>, shown: List<FileEntry>?): Set<String> {
        if (selected.isEmpty()) return selected
        val live = shown.orEmpty().mapTo(HashSet()) { it.id }
        return selected.filterTo(LinkedHashSet()) { it in live }
    }

    /** A public link can be made for [entry]: the server has the feature, and it is a file in the user's own space. */
    fun publicLinkAllowed(entry: FileEntry, supported: Boolean): Boolean =
        supported && entry.accountId == null && entry.kind == FileKind.FILE

    /** The validity choices the server's limits allow, shortest first; when none fits, the one nearest the default. */
    fun linkChoices(limits: PublicLinkLimits): List<LinkValidity> {
        val fits = LinkValidity.entries.filter { it.seconds >= limits.minExpiresIn && it.seconds <= limits.maxExpiresIn }
        return fits.ifEmpty { listOf(nearest(LinkValidity.entries, limits.defaultExpiresIn)) }
    }

    /** The choice nearest the server's default validity. */
    fun defaultValidity(limits: PublicLinkLimits, choices: List<LinkValidity> = linkChoices(limits)): LinkValidity =
        nearest(choices, limits.defaultExpiresIn)

    private fun nearest(choices: List<LinkValidity>, target: ULong): LinkValidity =
        choices.minBy { if (it.seconds >= target) it.seconds - target else target - it.seconds }

    /** The validity to ask the server for: [validity] kept inside the server's limits. */
    fun expiresIn(validity: LinkValidity, limits: PublicLinkLimits): ULong {
        val low = limits.minExpiresIn
        val high = if (limits.maxExpiresIn >= low) limits.maxExpiresIn else low
        return validity.seconds.coerceIn(low, high)
    }

    /** The file has as many live links as the server allows (a limit of 0 means none was set). */
    fun atLinkLimit(links: List<PublicLink>, limits: PublicLinkLimits): Boolean =
        limits.maxPerFile > 0u && links.size.toUInt() >= limits.maxPerFile

    /** A moment as the locale writes a medium date and a short time, for "Expires ...". */
    fun dateTimeText(epochSeconds: Long, zone: ZoneId, locale: Locale): String =
        DateTimeFormatter.ofLocalizedDateTime(FormatStyle.MEDIUM, FormatStyle.SHORT).withLocale(locale)
            .format(Instant.ofEpochSecond(epochSeconds).atZone(zone))

    /** What the menu of a row offers, in order, for the rights of the entry; [publicLinks] says the server has public links. */
    fun rowActions(entry: FileEntry, publicLinks: Boolean = false): List<RowAction> = buildList {
        when (entry.kind) {
            FileKind.FOLDER -> add(RowAction.Open)
            FileKind.FILE -> {
                add(RowAction.Open)
                add(RowAction.Save)
            }
            FileKind.OTHER -> Unit
        }
        if (entry.kind != FileKind.OTHER && entry.mayRename) {
            add(RowAction.Rename)
            add(RowAction.Move)
        }
        if (publicLinkAllowed(entry, publicLinks)) add(RowAction.PublicLink)
        if (entry.mayDelete) add(RowAction.Delete)
    }

    /** True when a file of [size] bytes is more than the server takes. A limit of 0 means the server did not say. */
    fun tooLarge(size: Long, maxUpload: ULong): Boolean = maxUpload > 0uL && size >= 0 && size.toULong() > maxUpload

    /** The line under the top bar: the space and the folders down to the one shown. */
    fun pathLine(spaceName: String, trail: List<FileEntry>): String = (listOf(spaceName) + trail.map { it.name }).joinToString(" / ")

    /** One part of the path line: its text and how many folders of the trail lead to it (0 is the space itself). */
    data class Crumb(val label: String, val depth: Int)

    /** The parts of [pathLine], each one a place the user can go back to; the last one is where they are. */
    fun crumbs(spaceName: String, trail: List<FileEntry>): List<Crumb> =
        listOf(Crumb(spaceName, 0)) + trail.mapIndexed { i, folder -> Crumb(folder.name, i + 1) }

    /** What the user may do with the name they typed: it counts when it is not blank. */
    fun cleanName(text: String): String = composed(text.trim())

    /** `u` and its dots as one character (NFC): Stalwart refuses any other form from 1.4 on, and files from a Mac have it. */
    private fun composed(name: String): String = Normalizer.normalize(name, Normalizer.Form.NFC)
}
