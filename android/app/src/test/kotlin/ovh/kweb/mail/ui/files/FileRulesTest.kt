package ovh.kweb.mail.ui.files

import java.time.ZoneId
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.FileEntry
import uniffi.kweb_core.FileKind
import uniffi.kweb_core.PublicLinkLimits

internal fun entry(
    id: String = "1",
    name: String = "a.txt",
    kind: FileKind = FileKind.FILE,
    parentId: String? = null,
    size: ULong = 0uL,
    mediaType: String = "text/plain",
    modified: Long? = null,
    mayRename: Boolean = true,
    mayDelete: Boolean = true,
    mayReplace: Boolean = true,
) = FileEntry(
    accountId = null,
    id = id,
    parentId = parentId,
    name = name,
    kind = kind,
    size = size,
    mediaType = mediaType,
    blobId = if (kind == FileKind.FOLDER) null else "blob-$id",
    modified = modified,
    mayAdd = kind == FileKind.FOLDER,
    mayRename = mayRename,
    mayDelete = mayDelete,
    mayReplace = mayReplace,
)

class FileRulesTest {
    private val en = Locale.ENGLISH

    @Test fun aChosenFolderTakesItsChosenChildrenAlong() {
        val folder = entry(id = "f", kind = FileKind.FOLDER)
        val child = entry(id = "c", parentId = "f")
        val other = entry(id = "o", parentId = "x")
        assertEquals(listOf("f", "o"), FileRules.withoutChildren(listOf(child, folder, other)).map { it.id })
    }

    @Test fun smallSizesAreBytes() {
        assertEquals("0 B", FileRules.sizeText(0uL, en))
        assertEquals("999 B", FileRules.sizeText(999uL, en))
    }

    @Test fun sizesUseThousandsAndOneDecimalBelowTen() {
        assertEquals("1.0 KB", FileRules.sizeText(1000uL, en))
        assertEquals("1.5 KB", FileRules.sizeText(1500uL, en))
        assertEquals("2.1 MB", FileRules.sizeText(2_097_152uL, en))
    }

    @Test fun sizesFromTenUpHaveNoDecimal() {
        assertEquals("25 MB", FileRules.sizeText(25_000_000uL, en))
        assertEquals("50 MB", FileRules.sizeText(50_000_000uL, en))
        assertEquals("12 KB", FileRules.sizeText(12_345uL, en))
    }

    @Test fun aSizeJustBelowTheNextUnitRoundsUp() = assertEquals("1.0 MB", FileRules.sizeText(999_990uL, en))

    @Test fun theDecimalMarkFollowsTheLocale() = assertEquals("1,5 KB", FileRules.sizeText(1500uL, Locale.GERMANY))

    @Test fun aDateIsTheLocalDayInTheZone() {
        // 2026-11-14 23:30 UTC is already the 15th in Istanbul.
        val seconds = 1_794_699_000L
        assertEquals("Nov 14, 2026", FileRules.dateText(seconds, ZoneId.of("UTC"), en))
        assertEquals("Nov 15, 2026", FileRules.dateText(seconds, ZoneId.of("Europe/Istanbul"), en))
    }

    @Test fun aFileHasSizeAndDateOnItsLine() {
        val e = entry(size = 1500uL, modified = 1_794_699_000L)
        assertEquals("1.5 KB · Nov 14, 2026", FileRules.subtitle(e, ZoneId.of("UTC"), en))
    }

    @Test fun aFileWithoutADateHasOnlyItsSize() = assertEquals("12 B", FileRules.subtitle(entry(size = 12uL), ZoneId.of("UTC"), en))

    @Test fun aFolderHasNoLine() = assertEquals("", FileRules.subtitle(entry(kind = FileKind.FOLDER), ZoneId.of("UTC"), en))

    @Test fun iconsFollowKindAndMediaType() {
        assertEquals(FileIcon.Folder, FileRules.iconFor(FileKind.FOLDER, "", "Docs"))
        assertEquals(FileIcon.Other, FileRules.iconFor(FileKind.OTHER, "", "link"))
        assertEquals(FileIcon.Picture, FileRules.iconFor(FileKind.FILE, "image/png", "x"))
        assertEquals(FileIcon.Pdf, FileRules.iconFor(FileKind.FILE, "application/pdf", "x"))
        assertEquals(FileIcon.Text, FileRules.iconFor(FileKind.FILE, "text/markdown", "x"))
        assertEquals(FileIcon.Text, FileRules.iconFor(FileKind.FILE, "application/json", "x"))
        assertEquals(FileIcon.Text, FileRules.iconFor(FileKind.FILE, "text/plain; charset=utf-8", "x"))
        assertEquals(FileIcon.Other, FileRules.iconFor(FileKind.FILE, "application/zip", "a.png"))
    }

    @Test fun plainBinaryIsJudgedByItsExtension() {
        assertEquals(FileIcon.Picture, FileRules.iconFor(FileKind.FILE, "application/octet-stream", "Photo.JPG"))
        assertEquals(FileIcon.Pdf, FileRules.iconFor(FileKind.FILE, "", "paper.pdf"))
        assertEquals(FileIcon.Text, FileRules.iconFor(FileKind.FILE, "application/octet-stream", "notes.md"))
        assertEquals(FileIcon.Other, FileRules.iconFor(FileKind.FILE, "application/octet-stream", "two-mb.bin"))
        assertEquals(FileIcon.Other, FileRules.iconFor(FileKind.FILE, "application/octet-stream", "noextension"))
    }

    @Test fun renameSelectsUpToTheLastDot() {
        assertEquals(5, FileRules.renameSelectionEnd("hello.txt", FileKind.FILE))
        assertEquals(5, FileRules.renameSelectionEnd("a.tar.gz", FileKind.FILE))
    }

    @Test fun renameSelectsTheWholeNameWithoutAnExtension() {
        assertEquals(6, FileRules.renameSelectionEnd("README", FileKind.FILE))
        assertEquals(4, FileRules.renameSelectionEnd(".git", FileKind.FILE))
    }

    @Test fun renameOfAFolderSelectsTheWholeName() = assertEquals(9, FileRules.renameSelectionEnd("v1.2 docs", FileKind.FOLDER))

    @Test fun aFreeNameStaysAsItIs() = assertEquals("a.txt", FileRules.freeName("a.txt", listOf("b.txt")))

    @Test fun aTakenNameGetsTheNextNumberBeforeTheExtension() {
        assertEquals("a (2).txt", FileRules.freeName("a.txt", listOf("a.txt")))
        assertEquals("a (3).txt", FileRules.freeName("a.txt", listOf("a.txt", "a (2).txt")))
        assertEquals("a.tar (2).gz", FileRules.freeName("a.tar.gz", listOf("a.tar.gz")))
    }

    @Test fun aTakenNameWithoutExtensionGetsTheNumberAtTheEnd() {
        assertEquals("Makefile (2)", FileRules.freeName("Makefile", listOf("Makefile")))
        assertEquals(".git (2)", FileRules.freeName(".git", listOf(".git")))
    }

    @Test fun aLongNameMakesRoomForTheNumber() {
        val long = "ü".repeat(125) + "a.txt"
        assertEquals(255, long.toByteArray().size)
        val free = FileRules.freeName(long, listOf(long))
        assertTrue(free, free.endsWith("ü (2).txt") && free.toByteArray().size <= 255)
        val noExtension = "a." + "b".repeat(253)
        assertEquals(noExtension.dropLast(4) + " (2)", FileRules.freeName(noExtension, listOf(noExtension)))
    }

    @Test fun aNameWithItsAccentsApartIsTheSameName() {
        assertTrue(FileRules.sameName("Übung.txt", "U\u0308bung.txt"))
        assertEquals("Übung (2).txt", FileRules.freeName("Übung.txt", listOf("U\u0308bung.txt")))
    }

    @Test fun replaceMeansTheFileOfExactlyThatNameFirst() {
        val apart = entry(id = "1", name = "u\u0308.txt")
        val whole = entry(id = "2", name = "ü.txt")
        assertEquals("2", FileRules.alreadyThere(listOf(apart, whole), "ü.txt")?.id)
        assertEquals("1", FileRules.alreadyThere(listOf(apart), "ü.txt")?.id)
        assertEquals(null, FileRules.alreadyThere(listOf(apart, whole), "u.txt"))
        // Two other spellings of one name.
        val mixed = listOf(entry(id = "3", name = "ü-u\u0308"), entry(id = "4", name = "u\u0308-ü"))
        assertEquals(null, FileRules.alreadyThere(mixed, "ü-ü"))
    }

    @Test fun namesAreComparedByCase() = assertEquals("A.txt", FileRules.freeName("A.txt", listOf("a.txt")))

    @Test fun theMoveDialogOffersFoldersButNotTheItemItself() {
        val moving = entry(id = "f1", name = "Mine", kind = FileKind.FOLDER)
        val entries = listOf(
            moving,
            entry(id = "f2", name = "Other", kind = FileKind.FOLDER),
            entry(id = "x", name = "file.txt"),
        )
        assertEquals(listOf("f2"), FileRules.moveChoices(entries, moving).map { it.id })
    }

    @Test fun aFileBeingMovedIsNotAmongTheChoicesAnyway() {
        val moving = entry(id = "x", name = "file.txt")
        val entries = listOf(moving, entry(id = "f2", kind = FileKind.FOLDER))
        assertEquals(listOf("f2"), FileRules.moveChoices(entries, moving).map { it.id })
    }

    @Test fun moveHereIsOffAtTheItemsOwnPlace() {
        val moving = entry(id = "x", parentId = "p")
        assertFalse(FileRules.canMoveHere(moving, listOf(entry(id = "p", kind = FileKind.FOLDER)), mayAdd = true))
    }

    @Test fun moveHereIsOffAtTheTopWhenItIsAlreadyThere() {
        assertFalse(FileRules.canMoveHere(entry(id = "x", parentId = null), emptyList(), mayAdd = true))
    }

    @Test fun moveHereIsOnInAnotherFolderThatTakesFiles() {
        val moving = entry(id = "x", parentId = "p")
        assertTrue(FileRules.canMoveHere(moving, listOf(entry(id = "q", kind = FileKind.FOLDER)), mayAdd = true))
        assertTrue(FileRules.canMoveHere(moving, emptyList(), mayAdd = true))
    }

    @Test fun moveHereIsOffInAFolderThatDoesNotTakeFiles() {
        assertFalse(FileRules.canMoveHere(entry(id = "x", parentId = "p"), listOf(entry(id = "q", kind = FileKind.FOLDER)), mayAdd = false))
    }

    @Test fun moveHereIsOffInsideTheFolderBeingMoved() {
        val moving = entry(id = "f1", kind = FileKind.FOLDER, parentId = null)
        val trail = listOf(moving, entry(id = "f9", kind = FileKind.FOLDER, parentId = "f1"))
        assertFalse(FileRules.canMoveHere(moving, trail, mayAdd = true))
    }

    @Test fun aFileOffersEverythingTheRightsAllow() {
        assertEquals(
            listOf(RowAction.Open, RowAction.Save, RowAction.Rename, RowAction.Move, RowAction.Delete),
            FileRules.rowActions(entry()),
        )
    }

    @Test fun aFolderCannotBeSaved() {
        assertEquals(
            listOf(RowAction.Open, RowAction.Rename, RowAction.Move, RowAction.Delete),
            FileRules.rowActions(entry(kind = FileKind.FOLDER)),
        )
    }

    @Test fun withoutRenameRightsThereIsNoRenameAndNoMove() {
        assertEquals(listOf(RowAction.Open, RowAction.Save, RowAction.Delete), FileRules.rowActions(entry(mayRename = false)))
    }

    @Test fun withoutDeleteRightsThereIsNoDelete() {
        assertEquals(
            listOf(RowAction.Open, RowAction.Save, RowAction.Rename, RowAction.Move),
            FileRules.rowActions(entry(mayDelete = false)),
        )
    }

    @Test fun aReadOnlyEntryCanOnlyBeOpenedOrSaved() {
        assertEquals(listOf(RowAction.Open, RowAction.Save), FileRules.rowActions(entry(mayRename = false, mayDelete = false)))
    }

    @Test fun anItemTheAppCannotOpenOffersOnlyDelete() {
        assertEquals(listOf(RowAction.Delete), FileRules.rowActions(entry(kind = FileKind.OTHER)))
        assertEquals(emptyList<RowAction>(), FileRules.rowActions(entry(kind = FileKind.OTHER, mayDelete = false)))
    }

    @Test fun aFileOverTheLimitIsTooLarge() {
        assertTrue(FileRules.tooLarge(50_000_001L, 50_000_000uL))
        assertFalse(FileRules.tooLarge(50_000_000L, 50_000_000uL))
    }

    @Test fun aLimitOfZeroMeansNoLimitIsKnown() = assertFalse(FileRules.tooLarge(1L shl 40, 0uL))

    @Test fun anUnknownSizeIsNotTooLarge() = assertFalse(FileRules.tooLarge(-1L, 10uL))

    @Test fun everyPartOfThePathIsAPlaceToGoBackTo() {
        val trail = listOf(entry(name = "Docs", kind = FileKind.FOLDER), entry(name = "Sub", kind = FileKind.FOLDER))
        assertEquals(
            listOf(FileRules.Crumb("My files", 0), FileRules.Crumb("Docs", 1), FileRules.Crumb("Sub", 2)),
            FileRules.crumbs("My files", trail),
        )
        assertEquals(listOf(FileRules.Crumb("My files", 0)), FileRules.crumbs("My files", emptyList()))
    }

    @Test fun thePathLineJoinsSpaceAndFolders() {
        val trail = listOf(entry(name = "Docs", kind = FileKind.FOLDER), entry(name = "Sub", kind = FileKind.FOLDER))
        assertEquals("My files / Docs / Sub", FileRules.pathLine("My files", trail))
        assertEquals("My files", FileRules.pathLine("My files", emptyList()))
    }

    @Test fun aNameIsTrimmed() = assertEquals("x y", FileRules.cleanName("  x y \n"))

    @Test fun aLetterInPiecesBecomesOne() = assertEquals("\u015firket", FileRules.cleanName(" s\u0327irket"))

    @Test fun sizeWordsComeFromTheCaller() = assertEquals("1.5 Ko", FileRules.sizeText(1500uL, en, SizeUnits(byte = "o", kilo = "Ko")))

    @Test fun aBinaryFileIsOpenedAsWhatItsExtensionSays() {
        assertEquals("application/pdf", FileRules.viewType("application/octet-stream", "report.PDF"))
        assertEquals("application/pdf", FileRules.viewType("", "report.pdf"))
        assertEquals("application/octet-stream", FileRules.viewType("application/octet-stream", "thing.unknownext"))
        assertEquals("text/plain", FileRules.viewType("text/plain", "report.pdf"))
        // What senders put on a PDF: parameters, other spellings of binary, old names.
        assertEquals("application/pdf", FileRules.viewType("application/pdf; name=\"report.pdf\"", "report.pdf"))
        assertEquals("application/pdf", FileRules.viewType("Application/PDF", "scan"))
        assertEquals("application/pdf", FileRules.viewType("binary/octet-stream", "report.pdf"))
        assertEquals("application/pdf", FileRules.viewType("application/force-download", "report.pdf"))
        assertEquals("application/pdf", FileRules.viewType("application/x-pdf", "report.pdf"))
        assertEquals("application/x-pdf", FileRules.viewType("application/x-pdf", "report"))
    }

    @Test fun theServerNameKeepsWhatTheServerTakes() {
        assertEquals(".htaccess", FileRules.serverName(".htaccess"))
        assertEquals("env.", FileRules.serverName("env."))
        assertEquals(" a ", FileRules.serverName(" a "))
        val long = "x".repeat(200) + ".txt"
        assertEquals(long, FileRules.serverName(long))
    }

    @Test fun theServerNameChangesWhatTheServerRefuses() {
        assertEquals("a_b_c.txt", FileRules.serverName("a/b:c.txt"))
        assertEquals("attachment", FileRules.serverName(".."))
        assertEquals("attachment", FileRules.serverName(null))
        assertEquals("_NUL.txt", FileRules.serverName("NUL.txt"))
        assertEquals("CONSOLE.txt", FileRules.serverName("CONSOLE.txt"))
        assertEquals("\u00fcber.txt", FileRules.serverName("u\u0308ber.txt"))
        val cut = FileRules.serverName("é".repeat(200) + ".txt")
        assertTrue(cut.toByteArray().size <= 255 && cut.endsWith(".txt"))
    }

    private fun limits(default: ULong = 604_800uL, min: ULong = 3_600uL, max: ULong = 31_536_000uL, perFile: UInt = 5u) =
        PublicLinkLimits(defaultExpiresIn = default, minExpiresIn = min, maxExpiresIn = max, maxPerFile = perFile)

    @Test fun anOwnFileOffersAPublicLinkWhenTheServerHasThem() {
        assertEquals(
            listOf(RowAction.Open, RowAction.Save, RowAction.Rename, RowAction.Move, RowAction.PublicLink, RowAction.Delete),
            FileRules.rowActions(entry(), publicLinks = true),
        )
    }

    @Test fun aFolderOffersNoPublicLink() {
        assertFalse(RowAction.PublicLink in FileRules.rowActions(entry(kind = FileKind.FOLDER), publicLinks = true))
    }

    @Test fun aFileOfASharedSpaceOffersNoPublicLink() {
        assertFalse(RowAction.PublicLink in FileRules.rowActions(entry().copy(accountId = "x"), publicLinks = true))
    }

    @Test fun aServerWithoutPublicLinksOffersNone() {
        assertFalse(RowAction.PublicLink in FileRules.rowActions(entry(), publicLinks = false))
        assertFalse(RowAction.PublicLink in FileRules.rowActions(entry()))
    }

    @Test fun theChoicesStayInsideTheLimits() {
        assertEquals(LinkValidity.entries, FileRules.linkChoices(limits()))
        assertEquals(listOf(LinkValidity.Day, LinkValidity.Week), FileRules.linkChoices(limits(max = 700_000uL)))
        assertEquals(listOf(LinkValidity.Week, LinkValidity.Month, LinkValidity.Year), FileRules.linkChoices(limits(min = 100_000uL)))
    }

    @Test fun whenNoChoiceFitsTheNearestToTheDefaultIsOffered() {
        val l = limits(default = 2_000_000uL, min = 1_000_000uL, max = 1_500_000uL)
        assertEquals(listOf(LinkValidity.Month), FileRules.linkChoices(l))
        // What is asked for is still kept inside the limits.
        assertEquals(1_500_000uL, FileRules.expiresIn(LinkValidity.Month, l))
    }

    @Test fun theDefaultChoiceIsTheNearestToTheServersDefault() {
        assertEquals(LinkValidity.Week, FileRules.defaultValidity(limits(default = 604_800uL)))
        assertEquals(LinkValidity.Day, FileRules.defaultValidity(limits(default = 3_600uL)))
        assertEquals(LinkValidity.Year, FileRules.defaultValidity(limits(default = 99_999_999uL)))
    }

    @Test fun theLinkLimitPerFileIsReachedAtTheCount() {
        val link = { id: String -> uniffi.kweb_core.PublicLink(id = id, url = "u$id", created = 1L, expires = 2L) }
        assertFalse(FileRules.atLinkLimit(listOf(link("a")), limits(perFile = 2u)))
        assertTrue(FileRules.atLinkLimit(listOf(link("a"), link("b")), limits(perFile = 2u)))
        assertFalse(FileRules.atLinkLimit(listOf(link("a"), link("b")), limits(perFile = 0u)))
    }

    @Test fun aLongNameIsCutInTheMiddleAndKeepsItsExtension() {
        assertEquals("short.pdf", FileRules.middleCut("short.pdf"))
        val long = "quarterly-report-final-version-three-signed.pdf"
        val cut = FileRules.middleCut(long)
        assertEquals(40, cut.length)
        assertTrue(cut.startsWith("quarterly-report"))
        assertTrue(cut.endsWith("-signed.pdf"))
        assertTrue(cut.contains("…"))
    }

    @Test fun theCutNeverSplitsASurrogatePair() {
        val smile = "😀"
        val cut = FileRules.middleCut(smile.repeat(60) + ".pdf")
        assertEquals(smile.repeat(27) + "…" + smile.repeat(8) + ".pdf", cut)
    }
}
