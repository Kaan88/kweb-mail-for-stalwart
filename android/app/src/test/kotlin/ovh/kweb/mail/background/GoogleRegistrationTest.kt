package ovh.kweb.mail.background

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class GoogleRegistrationTest {
    @Test
    fun theRegistrationCarriesEveryExtraNameOldAndNew() {
        val e = GoogleRegistration.extras("acct1", "KEY", "wp:https://mail.example/#id", delete = false)
        assertEquals("KEY", e["sender"])
        assertEquals("KEY", e["subscription"])
        assertEquals("KEY", e["X-subscription"])
        assertEquals("wp:https://mail.example/#id", e["subtype"])
        assertEquals("wp:https://mail.example/#id", e["X-subtype"])
        assertEquals("GCM", e["scope"])
        assertEquals("|ID|acct1|", e["kid"])
        assertFalse(e.containsKey("delete"))
    }

    @Test
    fun anUnregisterAddsDelete() {
        assertEquals("1", GoogleRegistration.extras("a", "K", "s", delete = true)["delete"])
    }

    @Test
    fun aTokenReplyNamesItsAccountThroughTheKid() {
        val r = GoogleRegistration.parseReply("|ID|acct1|:abc-DEF_1:2", null, "ovh.kweb.mail")
        assertEquals(RegistrationReply.Token("acct1", "abc-DEF_1:2"), r)
    }

    @Test
    fun aTokenEqualToThePackageNameAnswersAnUnregister() {
        assertEquals(RegistrationReply.Unregistered("acct1"), GoogleRegistration.parseReply("|ID|acct1|:ovh.kweb.mail", null, "ovh.kweb.mail"))
    }

    @Test
    fun anErrorIsARefusalWithOrWithoutAnAccount() {
        assertEquals(RegistrationReply.Error(null, "SERVICE_NOT_AVAILABLE"), GoogleRegistration.parseReply(null, "SERVICE_NOT_AVAILABLE", "p"))
        assertEquals(RegistrationReply.Error("a", "X"), GoogleRegistration.parseReply("|ID|a|:", "X", "p"))
    }

    @Test
    fun anErrorThatCarriesTheKidNamesItsAccount() {
        assertEquals(RegistrationReply.Error("acct1", "SERVICE_NOT_AVAILABLE"), GoogleRegistration.parseReply(null, "|ID|acct1|:SERVICE_NOT_AVAILABLE", "p"))
        // So it reaches only that account's request, never the one of another account that happens to wait.
        val err = RegistrationReply.Error("acct1", "E")
        assertNull(GoogleRegistration.answerFor(err, "acct2", delete = false))
        assertEquals(RegistrationResult.Refused("E"), GoogleRegistration.answerFor(err, "acct1", delete = false))
    }

    @Test
    fun anErrorWithoutAnAccountRightAfterAnUnansweredRequestIsNotTrusted() {
        val bare = RegistrationReply.Error(null, "SERVICE_NOT_AVAILABLE")
        assertFalse("no request was left unanswered", GoogleRegistration.mayBeStray(bare, null))
        assertTrue(GoogleRegistration.mayBeStray(bare, 0))
        assertTrue(GoogleRegistration.mayBeStray(bare, GoogleRegistration.STRAY_WINDOW_MS - 1))
        assertFalse(GoogleRegistration.mayBeStray(bare, GoogleRegistration.STRAY_WINDOW_MS))
        // What names its account is always delivered.
        assertFalse(GoogleRegistration.mayBeStray(RegistrationReply.Error("a", "E"), 0))
        assertFalse(GoogleRegistration.mayBeStray(RegistrationReply.Token("a", "t"), 0))
    }

    @Test
    fun nonsenseIsUnknown() {
        assertEquals(RegistrationReply.Unknown, GoogleRegistration.parseReply(null, null, "p"))
        assertEquals(RegistrationReply.Unknown, GoogleRegistration.parseReply("abc", null, "p"))
        assertEquals(RegistrationReply.Unknown, GoogleRegistration.parseReply("|ID|a|:", null, "p"))
    }

    @Test
    fun aReplyReachesOnlyTheAccountItIsFor() {
        val token = RegistrationReply.Token("a", "tok")
        assertEquals(RegistrationResult.Token("tok"), GoogleRegistration.answerFor(token, "a", delete = false))
        assertNull(GoogleRegistration.answerFor(token, "b", delete = false))
        assertNull(GoogleRegistration.answerFor(token, "a", delete = true))
        assertEquals(RegistrationResult.Token(""), GoogleRegistration.answerFor(RegistrationReply.Unregistered("a"), "a", delete = true))
        assertNull(GoogleRegistration.answerFor(RegistrationReply.Unregistered("a"), "a", delete = false))
    }

    @Test
    fun anErrorWithoutAnAccountGoesToTheWaiter() {
        val err = RegistrationReply.Error(null, "E")
        assertEquals(RegistrationResult.Refused("E"), GoogleRegistration.answerFor(err, "a", delete = false))
        assertNull(GoogleRegistration.answerFor(RegistrationReply.Error("b", "E"), "a", delete = false))
    }

    @Test
    fun theBoundRoadComesFirstWhereverPlayServicesHasTheService() {
        assertEquals(listOf(GoogleRegistration.Road.Bound, GoogleRegistration.Road.Broadcast, GoogleRegistration.Road.Service), GoogleRegistration.allRoads(hasReceiver = true, hasService = true))
        assertEquals(listOf(GoogleRegistration.Road.Bound, GoogleRegistration.Road.Service), GoogleRegistration.allRoads(hasReceiver = false, hasService = true))
        assertEquals(listOf(GoogleRegistration.Road.Broadcast), GoogleRegistration.allRoads(hasReceiver = true, hasService = false))
        assertEquals(listOf(GoogleRegistration.Road.Bound, GoogleRegistration.Road.Broadcast, GoogleRegistration.Road.Service), GoogleRegistration.allRoads(hasReceiver = false, hasService = false))
    }

    @Test
    fun aBoundAnswerGivesTheTokenBareOrWithTheKid() {
        assertEquals(RegistrationResult.Token("tok"), GoogleRegistration.boundAnswer("tok", null, null, "a", delete = false, packageName = "pkg"))
        assertEquals(RegistrationResult.Token("tok"), GoogleRegistration.boundAnswer("|ID|a|:tok", null, null, "a", delete = false, packageName = "pkg"))
        // Another account's kid, nothing at all, or the package name where a token was asked for: not usable.
        assertNull(GoogleRegistration.boundAnswer("|ID|b|:tok", null, null, "a", delete = false, packageName = "pkg"))
        assertNull(GoogleRegistration.boundAnswer(null, null, null, "a", delete = false, packageName = "pkg"))
        assertNull(GoogleRegistration.boundAnswer("pkg", null, null, "a", delete = false, packageName = "pkg"))
    }

    @Test
    fun aBoundAnswerToAnUnregisterAndAnError() {
        assertEquals(RegistrationResult.Token(""), GoogleRegistration.boundAnswer(null, "pkg", null, "a", delete = true, packageName = "pkg"))
        assertEquals(RegistrationResult.Token(""), GoogleRegistration.boundAnswer("pkg", null, null, "a", delete = true, packageName = "pkg"))
        assertNull(GoogleRegistration.boundAnswer(null, null, null, "a", delete = true, packageName = "pkg"))
        assertEquals(RegistrationResult.Refused("E"), GoogleRegistration.boundAnswer(null, null, "E", "a", delete = false, packageName = "pkg"))
        assertEquals(RegistrationResult.Refused("E"), GoogleRegistration.boundAnswer(null, null, "|ID|a|:E", "a", delete = false, packageName = "pkg"))
    }

    @Test
    fun theBroadcastRoadComesFirstWhenPlayServicesHasAReceiver() {
        assertEquals(listOf(GoogleRegistration.Road.Broadcast, GoogleRegistration.Road.Service), GoogleRegistration.roadsFor(hasReceiver = true, hasService = true))
        assertEquals(listOf(GoogleRegistration.Road.Broadcast), GoogleRegistration.roadsFor(hasReceiver = true, hasService = false))
    }

    @Test
    fun theServiceRoadIsTheOnlyOneWhenThereIsNoReceiver() {
        assertEquals(listOf(GoogleRegistration.Road.Service), GoogleRegistration.roadsFor(hasReceiver = false, hasService = true))
    }

    @Test
    fun whenNothingResolvesBothAreTriedBroadcastFirst() {
        assertEquals(listOf(GoogleRegistration.Road.Broadcast, GoogleRegistration.Road.Service), GoogleRegistration.roadsFor(hasReceiver = false, hasService = false))
    }

    @Test
    fun theWaitIsSharedBetweenTheRoadsAndAddsUp() {
        assertEquals(30_000L, GoogleRegistration.shareMs(30_000L, 0, 1))
        assertEquals(15_000L, GoogleRegistration.shareMs(30_000L, 0, 2))
        assertEquals(15_000L, GoogleRegistration.shareMs(30_000L, 1, 2))
        assertEquals(5_000L + 5_001L, GoogleRegistration.shareMs(10_001L, 0, 2) + GoogleRegistration.shareMs(10_001L, 1, 2))
    }

    @Test
    fun theDiagnosticNamesTheVersionAndEveryRoad() {
        val text = GoogleRegistration.diagnostic(
            244735035L,
            listOf(
                GoogleRegistration.Attempt(GoogleRegistration.Road.Broadcast, GoogleRegistration.NO_ANSWER),
                GoogleRegistration.Attempt(GoogleRegistration.Road.Service, "threw SecurityException"),
            ),
        )
        assertEquals("Play services 244735035; broadcast: no answer; service: threw SecurityException", text)
        assertEquals("Play services unknown; broadcast: no receiver", GoogleRegistration.diagnostic(null, listOf(GoogleRegistration.Attempt(GoogleRegistration.Road.Broadcast, GoogleRegistration.NO_RECEIVER))))
    }

    @Test
    fun onlyARoadThatWasSentCountsAsAsked() {
        assertTrue(GoogleRegistration.Attempt(GoogleRegistration.Road.Broadcast, GoogleRegistration.NO_ANSWER).sent)
        assertFalse(GoogleRegistration.Attempt(GoogleRegistration.Road.Service, GoogleRegistration.NO_SERVICE).sent)
        assertFalse(GoogleRegistration.Attempt(GoogleRegistration.Road.Service, "threw IllegalStateException").sent)
        assertFalse(GoogleRegistration.Attempt(GoogleRegistration.Road.Broadcast, GoogleRegistration.NO_RECEIVER).sent)
    }

    @Test
    fun `a reply without the colon after the kid is read as Google's own library reads it`() {
        assertEquals(RegistrationReply.Token("acct1", "abc"), GoogleRegistration.parseReply("|ID|acct1|abc", null, "p"))
    }

    @Test
    fun `an answer that ended nothing shows on the unanswered road, without its content`() {
        assertEquals("no answer", GoogleRegistration.unansweredText(null))
        val word = GoogleRegistration.unmatchedWord(RegistrationReply.Token("other", "secret-token"), hadRegistrationId = true)
        assertEquals("an answer for another request", word)
        assertEquals("an answer in an unknown form", GoogleRegistration.unmatchedWord(RegistrationReply.Unknown, hadRegistrationId = true))
        assertEquals("an empty answer", GoogleRegistration.unmatchedWord(RegistrationReply.Unknown, hadRegistrationId = false))
        val attempt = GoogleRegistration.Attempt(GoogleRegistration.Road.Broadcast, GoogleRegistration.unansweredText(word))
        assertEquals("no answer (got an answer for another request)", attempt.text)
        assertTrue(attempt.sent)
    }

    @Test
    fun onlyPlayServicesIsBelievedAsTheSender() {
        val gms = GoogleRegistration.GMS_PACKAGE
        val gsf = GoogleRegistration.GSF_PACKAGE
        val t = { owner: String?, signed: Boolean, system: Boolean, from: String? -> GoogleRegistration.senderTrusted(owner, signed, system, from) }
        assertTrue(t(gms, false, false, null))
        assertTrue(t(gms, false, false, gms))
        assertTrue("the services framework, a system app, defines it on some phones", t(gsf, false, true, null))
        assertTrue(t(gsf, true, false, gsf))
        assertFalse("the framework's name alone is not enough", t(gsf, false, false, null))
        assertTrue("a package signed like Play services", t("com.google.android.other", true, false, null))
        assertTrue("a system app", t("com.vendor.push", false, true, null))
        assertFalse("another app defined the permission", t("com.evil", false, false, null))
        assertFalse("the permission is not defined", t(null, true, true, null))
        assertFalse("Android names another sender", t(gms, false, false, "com.evil"))
    }
}
