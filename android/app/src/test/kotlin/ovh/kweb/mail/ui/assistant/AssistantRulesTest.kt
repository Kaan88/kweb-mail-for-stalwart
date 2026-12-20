package ovh.kweb.mail.ui.assistant

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import ovh.kweb.mail.ui.assistant.AssistantRules.Kind
import uniffi.kweb_core.AiActionMode
import uniffi.kweb_core.AiContextSize
import uniffi.kweb_core.AiEffort
import uniffi.kweb_core.AiService
import uniffi.kweb_core.AiSettings

class AssistantRulesTest {
    private fun settings(
        enabled: Boolean = true,
        serviceId: String = "s1",
        serviceName: String = "OpenAI",
        baseUrl: String = "https://api.openai.com/v1",
        model: String = "gpt-x",
        summaries: Boolean = true,
        drafts: Boolean = true,
        rewrites: Boolean = true,
        ideas: Boolean = false,
        extract: Boolean = false,
        explain: Boolean = false,
        chat: Boolean = false,
        consented: Boolean = false,
        chatConsented: Boolean = false,
        actions: AiActionMode = AiActionMode.ASK_FIRST,
        toolsUnsupported: Boolean = false,
    ) = AiSettings(
        enabled = enabled, serviceId = serviceId, serviceName = serviceName, baseUrl = baseUrl, model = model, effort = AiEffort.DEFAULT, contextSize = AiContextSize.NORMAL, hasKey = false, consented = consented,
        allowSummaries = summaries, allowDrafts = drafts, allowRewrites = rewrites, allowIdeas = ideas, allowExtract = extract, allowExplain = explain, allowChat = chat,
        chatConsented = chatConsented, actions = actions, toolsUnsupported = toolsUnsupported, instructions = "", services = emptyList(), chatgpt = false, chatgptAccount = "",
    )

    private fun entry(id: String, name: String, baseUrl: String = "https://api.openai.com/v1", model: String = "gpt-x", active: Boolean = false) =
        AiService(id = id, name = name, baseUrl = baseUrl, model = model, hasKey = true, consented = false, active = active, chatgpt = false)

    // ---- which entries show ----

    @Test fun nothingShowsBeforeTheSettingsAreKnown() = assertEquals(emptySet<Kind>(), AssistantRules.visible(null))

    @Test fun nothingShowsWhileTheAssistantIsOff() = assertEquals(emptySet<Kind>(), AssistantRules.visible(settings(enabled = false)))

    @Test fun everythingShowsWhenAllIsOn() = assertEquals(setOf(Kind.SUMMARY, Kind.DRAFT, Kind.REWRITE), AssistantRules.visible(settings()))

    @Test fun eachKindFollowsItsOwnSwitch() {
        assertEquals(setOf(Kind.DRAFT, Kind.REWRITE), AssistantRules.visible(settings(summaries = false)))
        assertEquals(setOf(Kind.SUMMARY, Kind.REWRITE), AssistantRules.visible(settings(drafts = false)))
        assertEquals(setOf(Kind.SUMMARY, Kind.DRAFT), AssistantRules.visible(settings(rewrites = false)))
    }

    @Test fun aSwitchedOffKindIsNotAllowedEvenWhenTheRestIsOn() {
        assertFalse(AssistantRules.isAllowed(settings(rewrites = false), Kind.REWRITE))
        assertTrue(AssistantRules.isAllowed(settings(rewrites = false), Kind.SUMMARY))
    }

    @Test fun theNewKindsAreOffUntilSwitchedOn() {
        // What a user of stage 1 has after the update: the three old kinds, none of the new ones.
        assertEquals(setOf(Kind.SUMMARY, Kind.DRAFT, Kind.REWRITE), AssistantRules.visible(settings()))
        assertFalse(AssistantRules.isAllowed(settings(), Kind.IDEAS))
        assertFalse(AssistantRules.isAllowed(settings(), Kind.EXTRACT))
        assertFalse(AssistantRules.isAllowed(settings(), Kind.EXPLAIN))
    }

    @Test fun eachNewKindFollowsItsOwnSwitch() {
        val none = settings(summaries = false, drafts = false, rewrites = false)
        assertEquals(setOf(Kind.IDEAS), AssistantRules.visible(none.copy(allowIdeas = true)))
        assertEquals(setOf(Kind.EXTRACT), AssistantRules.visible(none.copy(allowExtract = true)))
        assertEquals(setOf(Kind.EXPLAIN), AssistantRules.visible(none.copy(allowExplain = true)))
        assertEquals(Kind.entries.toSet(), AssistantRules.visible(settings(ideas = true, extract = true, explain = true)))
    }

    @Test fun theNewKindsDoNotShowWhileTheAssistantIsOff() =
        assertEquals(emptySet<Kind>(), AssistantRules.visible(settings(enabled = false, ideas = true, extract = true, explain = true)))

    @Test fun theChatSwitchOffersNoKindOfTheSheet() =
        assertEquals(emptySet<Kind>(), AssistantRules.visible(settings(summaries = false, drafts = false, rewrites = false, chat = true)))

    // ---- the chat's gate ----

    @Test fun theChatIsOffWhileTheSettingsAreUnknownOrTheAssistantIsOff() {
        assertEquals(AssistantRules.ChatGate.OFF, AssistantRules.chatReady(null))
        assertEquals(AssistantRules.ChatGate.OFF, AssistantRules.chatReady(settings(enabled = false, chat = true, consented = true, chatConsented = true)))
    }

    @Test fun theChatNeedsItsOwnSwitch() =
        assertEquals(AssistantRules.ChatGate.CHAT_OFF, AssistantRules.chatReady(settings(chat = false, consented = true, chatConsented = true)))

    @Test fun theChatNeedsBothAgreements() {
        assertEquals(AssistantRules.ChatGate.NOT_AGREED, AssistantRules.chatReady(settings(chat = true)))
        assertEquals(AssistantRules.ChatGate.NOT_AGREED, AssistantRules.chatReady(settings(chat = true, consented = true)))
        // The second yes without the first is no yes (the core never stores it so; the screen does not trust it either).
        assertEquals(AssistantRules.ChatGate.NOT_AGREED, AssistantRules.chatReady(settings(chat = true, chatConsented = true)))
    }

    @Test fun theChatIsReadyWithTheSwitchAndBothAgreements() =
        assertEquals(AssistantRules.ChatGate.READY, AssistantRules.chatReady(settings(chat = true, consented = true, chatConsented = true)))

    @Test fun theActionModeDoesNotGateTheChat() =
        assertEquals(AssistantRules.ChatGate.READY, AssistantRules.chatReady(settings(chat = true, consented = true, chatConsented = true, actions = AiActionMode.OFF)))

    // ---- the list of services ----

    @Test fun anEmptyStoredAddressIsPrefilled() =
        assertEquals(AssistantRules.OPENAI_ADDRESS, AssistantRules.formOf(settings(baseUrl = "")).baseUrl)

    @Test fun theFormOfANewServiceHasNoIdAndNoName() {
        val form = AssistantRules.formOf(settings(serviceId = "", serviceName = "", baseUrl = "", model = ""))
        assertEquals("", form.serviceId)
        assertEquals("", form.serviceName)
        assertEquals("", form.model)
    }

    @Test fun theNameAndIdPassThroughToTheSettings() {
        val stored = settings(serviceId = "s1", serviceName = "Work")
        val form = AssistantRules.formOf(stored)
        assertEquals("Work", form.serviceName)
        val sent = form.copy(serviceName = "  Home  ").toSettings(stored)
        assertEquals("s1", sent.serviceId)
        assertEquals("Home", sent.serviceName)
    }

    @Test fun anEmptyNameIsSentEmptySoTheCoreNamesItAfterTheAddress() {
        val stored = settings(serviceId = "", serviceName = "", baseUrl = "", model = "")
        val sent = AssistantRules.formOf(stored).toSettings(stored)
        assertEquals("", sent.serviceId)
        assertEquals("", sent.serviceName)
    }

    @Test fun theListOfServicesIsPassedOnAsItCame() {
        val stored = settings().copy(services = listOf(entry("s1", "OpenAI", active = true), entry("s2", "Local")))
        assertEquals(stored.services, AssistantRules.formOf(stored).toSettings(stored).services)
    }

    @Test fun aRenameIsAChangeButSpacesAroundTheNameAreNot() {
        val form = AssistantRules.formOf(settings(serviceName = "Work"))
        assertTrue(AssistantRules.isChanged(form.copy(serviceName = "Home"), form, keyTyped = false))
        assertFalse(AssistantRules.isChanged(form.copy(serviceName = " Work "), form, keyTyped = false))
    }

    @Test fun aRowShowsTheHostAndTheModel() {
        assertEquals("api.openai.com · gpt-x", AssistantRules.serviceDetail(entry("s1", "OpenAI")))
        assertEquals("192.168.1.20 · llama", AssistantRules.serviceDetail(entry("s2", "Home", baseUrl = "http://192.168.1.20:11434/v1", model = " llama ")))
        assertEquals("api.openai.com", AssistantRules.serviceDetail(entry("s3", "New", model = "")))
        assertEquals("", AssistantRules.serviceDetail(entry("s4", "x", baseUrl = "", model = "")))
    }

    @Test fun atMostTwentyServicesMayBeKept() {
        assertTrue(AssistantRules.canAddService(0))
        assertTrue(AssistantRules.canAddService(19))
        assertFalse(AssistantRules.canAddService(20))
    }

    @Test
    fun switchingServiceWithUnsavedEditsAsksFirst() {
        assertTrue(AssistantRules.switchNeedsAsk(changed = true, shownId = "a", target = "b"))
        assertTrue(AssistantRules.switchNeedsAsk(changed = true, shownId = "a", target = ""))
        assertFalse(AssistantRules.switchNeedsAsk(changed = false, shownId = "a", target = "b"))
        assertFalse(AssistantRules.switchNeedsAsk(changed = true, shownId = "a", target = "a"))
        assertEquals(20, AssistantRules.MAX_SERVICES)
    }

    // ---- the state line ----

    @Test fun theLineIsEmptyWhileUnknown() = assertNull(AssistantRules.stateLine(null))

    @Test fun theLineSaysOffWhenOff() = assertEquals(AssistantRules.StateLine.Off, AssistantRules.stateLine(settings(enabled = false, model = "gpt-x")))

    @Test fun theLineNamesTheModelWhenOn() =
        assertEquals(AssistantRules.StateLine.Model("gpt-x"), AssistantRules.stateLine(settings(model = " gpt-x ")))

    @Test fun theLineSaysOnWhenThereIsNoModelYet() = assertEquals(AssistantRules.StateLine.On, AssistantRules.stateLine(settings(model = " ")))

    // ---- the form ----

    @Test fun savingNeverGrantsConsent() {
        val unconsented = settings()
        assertFalse(AssistantRules.formOf(unconsented).toSettings(unconsented).consented)
    }

    @Test fun consentSurvivesChangesThatKeepTheServiceAndModel() {
        val stored = settings().also { it.consented = true }
        val form = AssistantRules.formOf(stored)
        assertTrue(form.copy(model = " gpt-x ", baseUrl = stored.baseUrl + "/ ").toSettings(stored).consented)
        assertTrue(form.copy(allowRewrites = false, enabled = false).toSettings(stored).consented)
    }

    @Test fun consentIsDroppedWhenTheModelTheAddressOrTheServiceChanges() {
        val stored = settings().also { it.consented = true }
        val form = AssistantRules.formOf(stored)
        assertFalse(form.copy(model = "other").toSettings(stored).consented)
        assertFalse(form.copy(baseUrl = "https://example.org/v1").toSettings(stored).consented)
        assertFalse(form.copy(serviceId = "s2").toSettings(stored).consented)
    }

    @Test fun savingNeverGrantsTheChatsConsentEither() {
        // Switching the chat on in the form and saving: neither yes comes out of the form.
        val stored = settings()
        val sent = AssistantRules.formOf(stored).copy(allowChat = true).toSettings(stored)
        assertTrue(sent.allowChat)
        assertFalse(sent.consented)
        assertFalse(sent.chatConsented)
        // Agreed to the service only: the chat's yes is still not given by a save.
        val agreed = settings(consented = true)
        val again = AssistantRules.formOf(agreed).copy(allowChat = true).toSettings(agreed)
        assertTrue(again.consented)
        assertFalse(again.chatConsented)
    }

    @Test fun theChatsConsentIsKeptOnlyForTheSameServiceAndModel() {
        val stored = settings(chat = true, consented = true, chatConsented = true)
        val form = AssistantRules.formOf(stored)
        assertTrue(form.copy(allowIdeas = true, actions = AiActionMode.OFF).toSettings(stored).chatConsented)
        assertFalse(form.copy(model = "other").toSettings(stored).chatConsented)
        assertFalse(form.copy(baseUrl = "https://example.org/v1").toSettings(stored).chatConsented)
        assertFalse(form.copy(serviceId = "s2").toSettings(stored).chatConsented)
    }

    @Test fun theChatsConsentNeverOutlivesTheFirst() {
        // A state the core does not store; the form does not make a yes out of it.
        val odd = settings(chat = true, consented = false, chatConsented = true)
        assertFalse(AssistantRules.formOf(odd).toSettings(odd).chatConsented)
    }

    @Test fun theFormRoundTripsTheNewSwitches() {
        val stored = settings(ideas = true, extract = false, explain = true, chat = true, actions = AiActionMode.OFF)
        val form = AssistantRules.formOf(stored)
        assertTrue(form.allowIdeas)
        assertFalse(form.allowExtract)
        assertTrue(form.allowExplain)
        assertTrue(form.allowChat)
        assertEquals(AiActionMode.OFF, form.actions)
        assertEquals(stored, form.toSettings(stored))
    }

    @Test fun theFormCarriesTheNewSwitchesToTheSettings() {
        val stored = settings()
        val sent = AssistantRules.formOf(stored).copy(allowIdeas = true, allowExtract = true, allowExplain = true, allowChat = true, actions = AiActionMode.OFF).toSettings(stored)
        assertTrue(sent.allowIdeas)
        assertTrue(sent.allowExtract)
        assertTrue(sent.allowExplain)
        assertTrue(sent.allowChat)
        assertEquals(AiActionMode.OFF, sent.actions)
    }

    @Test fun aNewSwitchOrTheActionModeIsAChange() {
        val form = AssistantRules.formOf(settings())
        assertTrue(AssistantRules.isChanged(form.copy(allowIdeas = true), form, keyTyped = false))
        assertTrue(AssistantRules.isChanged(form.copy(allowExtract = true), form, keyTyped = false))
        assertTrue(AssistantRules.isChanged(form.copy(allowExplain = true), form, keyTyped = false))
        assertTrue(AssistantRules.isChanged(form.copy(allowChat = true), form, keyTyped = false))
        assertTrue(AssistantRules.isChanged(form.copy(actions = AiActionMode.OFF), form, keyTyped = false))
    }

    @Test fun anUntouchedFormIsNotChanged() {
        val form = AssistantRules.formOf(settings())
        assertFalse(AssistantRules.isChanged(form, form, keyTyped = false))
    }

    @Test fun anEditedOrKeyedFormIsChanged() {
        val form = AssistantRules.formOf(settings())
        assertTrue(AssistantRules.isChanged(form.copy(model = "x"), form, keyTyped = false))
        assertTrue(AssistantRules.isChanged(form, form, keyTyped = true))
        assertTrue(AssistantRules.isChanged(form.copy(removeKey = true), form, keyTyped = false))
    }

    @Test fun spacesAroundTheAddressAreNotAChange() {
        val form = AssistantRules.formOf(settings())
        assertFalse(AssistantRules.isChanged(form.copy(baseUrl = form.baseUrl + " "), form, keyTyped = false))
    }

    @Test fun theKeyToSend() {
        assertEquals("sk-1", AssistantRules.keyToSend(" sk-1 ", remove = false))
        assertEquals("sk-1", AssistantRules.keyToSend("sk-1", remove = true))
        assertEquals("", AssistantRules.keyToSend("", remove = true))
        assertEquals("", AssistantRules.keyToSend("  ", remove = true)) // the model list is asked without the key being removed
        assertNull(AssistantRules.keyToSend("  ", remove = false))
    }

    // ---- switching the entry shown ----

    @Test fun switchingTakesTheOtherEntrysOwnValues() {
        val form = AssistantRules.formOf(settings(model = "gpt-x")).copy(model = "typed", serviceName = "typed name", removeKey = true)
        val other = settings(serviceId = "s2", serviceName = "Local", baseUrl = "http://192.168.1.20:11434/v1", model = "llama").copy(effort = AiEffort.HIGH)
        val after = form.showing(other)
        assertEquals("s2", after.serviceId)
        assertEquals("Local", after.serviceName)
        assertEquals("llama", after.model)
        assertEquals(AiEffort.HIGH, after.effort)
        assertEquals("http://192.168.1.20:11434/v1", after.baseUrl)
        assertFalse(after.removeKey)
    }

    @Test fun switchingKeepsTheSwitchesThatBelongToNoService() {
        val form = AssistantRules.formOf(settings(enabled = false, summaries = false)).copy(enabled = true, allowDrafts = false)
        val other = settings(serviceId = "s2", enabled = false, summaries = true, drafts = true, rewrites = true)
        val after = form.showing(other)
        assertTrue(after.enabled)
        assertFalse(after.allowSummaries)
        assertFalse(after.allowDrafts)
    }

    @Test fun switchingKeepsTheNewSwitchesAndTheActionModeAsShown() {
        val form = AssistantRules.formOf(settings()).copy(allowIdeas = true, allowExtract = true, allowExplain = true, allowChat = true, actions = AiActionMode.OFF)
        val after = form.showing(settings(serviceId = "s2"))
        assertTrue(after.allowIdeas)
        assertTrue(after.allowExtract)
        assertTrue(after.allowExplain)
        assertTrue(after.allowChat)
        assertEquals(AiActionMode.OFF, after.actions)
    }

    @Test fun addingAServiceShowsAnEmptyFormThatSavesAsNew() {
        val current = settings(serviceId = "s1", serviceName = "OpenAI", model = "gpt-x", consented = true)
        val fresh = settings(serviceId = "", serviceName = "", baseUrl = "", model = "")
        val after = AssistantRules.formOf(current).showing(fresh)
        assertEquals("", after.serviceId)
        assertEquals("", after.serviceName)
        assertEquals("", after.model)
        assertEquals(AssistantRules.OPENAI_ADDRESS, after.baseUrl) // prefilled, as for a first set-up
        assertEquals("", after.toSettings(fresh).serviceId)
        assertFalse(after.toSettings(fresh).consented)
    }

    @Test fun theFormOfTheEntryJustReadIsNotAChangeButCarriedSwitchesAre() {
        val other = settings(serviceId = "s2", serviceName = "Local", enabled = true, summaries = true)
        val initial = AssistantRules.formOf(other)
        val untouched = AssistantRules.formOf(settings()).showing(other).copy(allowSummaries = true)
        assertFalse(AssistantRules.isChanged(untouched, initial, keyTyped = false))
        val carried = AssistantRules.formOf(settings(summaries = false)).showing(other)
        assertTrue(AssistantRules.isChanged(carried, initial, keyTyped = false))
    }

    @Test fun theFormCarriesTheContextSizeAndKeepsTheConsent() {
        val stored = settings(serviceId = "s2", consented = true)
        assertEquals(AiContextSize.NORMAL, AssistantRules.formOf(stored).contextSize)
        val form = AssistantRules.formOf(stored).copy(contextSize = AiContextSize.LARGE)
        val sent = form.toSettings(stored)
        assertEquals(AiContextSize.LARGE, sent.contextSize)
        assertTrue("the size is no new service", sent.consented)
        assertTrue(AssistantRules.isChanged(form, AssistantRules.formOf(stored), keyTyped = false))
        val other = stored.copy(serviceId = "s3", contextSize = AiContextSize.SMALL)
        assertEquals(AiContextSize.SMALL, form.showing(other).contextSize)
    }

    @Test fun theFormCarriesTheEffortToTheSettings() {
        val stored = settings(serviceId = "s2")
        val form = AssistantRules.formOf(stored).copy(effort = AiEffort.MAX)
        assertEquals(AiEffort.MAX, form.toSettings(stored).effort)
        assertTrue(AssistantRules.isChanged(form, AssistantRules.formOf(stored), keyTyped = false))
    }

    @Test
    fun a_named_service_is_found_from_its_address_and_any_other_is_other() {
        assertEquals(AssistantRules.Service.OPENAI, AssistantRules.serviceOf("https://api.openai.com/v1/"))
        assertEquals(AssistantRules.Service.OPENROUTER, AssistantRules.serviceOf(" https://openrouter.ai/api/v1 "))
        assertEquals(AssistantRules.Service.GEMINI, AssistantRules.serviceOf("https://generativelanguage.googleapis.com/v1beta/openai"))
        assertEquals(AssistantRules.Service.MISTRAL, AssistantRules.serviceOf("https://api.mistral.ai/v1"))
        assertEquals(AssistantRules.Service.DEEPSEEK, AssistantRules.serviceOf("https://api.deepseek.com/v1"))
        assertEquals(AssistantRules.Service.GROQ, AssistantRules.serviceOf("https://api.groq.com/openai/v1"))
        for (other in listOf("", "http://localhost:11434/v1", "https://api.openai.com/v2", "https://example.com/v1")) {
            assertEquals(other, AssistantRules.Service.OTHER, AssistantRules.serviceOf(other))
        }
        assertNull(AssistantRules.Service.OTHER.address)
    }

    @Test
    fun picking_a_service_fills_its_address_and_other_starts_empty_only_from_a_named_one() {
        assertEquals("https://api.groq.com/openai/v1", AssistantRules.addressForService("http://localhost:11434/v1", AssistantRules.Service.GROQ))
        assertEquals("", AssistantRules.addressForService("https://api.openai.com/v1", AssistantRules.Service.OTHER))
        assertEquals("http://192.168.1.20:11434/v1", AssistantRules.addressForService("http://192.168.1.20:11434/v1", AssistantRules.Service.OTHER))
        assertEquals("", AssistantRules.addressForService("", AssistantRules.Service.OTHER))
    }

    @Test
    fun the_dropdown_shows_other_while_it_was_picked_even_for_a_named_address() {
        assertEquals(AssistantRules.Service.OPENAI, AssistantRules.shownService("https://api.openai.com/v1", pickedOther = false))
        assertEquals(AssistantRules.Service.OTHER, AssistantRules.shownService("https://api.openai.com/v1", pickedOther = true))
        assertEquals(AssistantRules.Service.OTHER, AssistantRules.shownService("http://localhost:8080/v1", pickedOther = false))
    }

    @Test
    fun the_no_key_note_is_for_this_device_and_private_networks_only() {
        for (local in listOf(
            "http://localhost:11434/v1", "http://LOCALHOST/v1", "http://127.0.0.1:1234/v1", "http://127.9.9.9/v1", "http://10.1.2.3/v1",
            "http://172.16.0.1/v1", "http://172.31.255.255/v1", "http://192.168.1.20:11434/v1", "http://[::1]:8080/v1", "http://[fc00::1]/v1",
            "http://[fd12:3456::9]/v1", "http://[fe80::1]/v1", "http://[::ffff:192.168.1.5]/v1", "http://box.local/v1", "http://llm.localhost/v1",
            "https://192.168.0.7/v1", " http://localhost./v1",
        )) {
            assertTrue(local, AssistantRules.isPrivateAddress(local))
        }
        for (public in listOf(
            "https://api.openai.com/v1", "http://8.8.8.8/v1", "http://172.32.0.1/v1", "http://172.15.0.1/v1", "http://192.169.0.1/v1",
            "http://11.0.0.1/v1", "http://[2001:db8::1]/v1", "http://[fec0::1]/v1", "http://localhost.example.com/v1", "http://[::ffff:8.8.8.8]/v1",
            "", "not an address", "http://300.1.1.1/v1",
        )) {
            assertFalse(public, AssistantRules.isPrivateAddress(public))
        }
    }

    @Test
    fun the_host_is_shown_without_scheme_port_and_path() {
        assertEquals("llm.example.org", AssistantRules.hostOf("https://llm.example.org:8443/v1"))
        assertEquals("::1", AssistantRules.hostOf("http://[::1]:8080/v1"))
        assertEquals("", AssistantRules.hostOf("nothing"))
    }

    @Test
    fun the_line_under_the_switch_follows_the_state() {
        val form = AssistantRules.formOf(settings(enabled = false, model = ""))
        assertEquals(AssistantRules.SwitchLine.NotSetUp, AssistantRules.switchLine(form))
        assertEquals(AssistantRules.SwitchLine.Off, AssistantRules.switchLine(form.copy(model = "gpt-x")))
        assertEquals(AssistantRules.SwitchLine.On, AssistantRules.switchLine(form.copy(enabled = true, model = " ")))
        assertEquals(
            AssistantRules.SwitchLine.Using("OpenAI", AssistantRules.Service.OPENAI, "api.openai.com", "gpt-x"),
            AssistantRules.switchLine(form.copy(enabled = true, model = " gpt-x ")),
        )
        assertEquals(
            AssistantRules.SwitchLine.Using("Home", AssistantRules.Service.OTHER, "192.168.1.20", "llama"),
            AssistantRules.switchLine(form.copy(enabled = true, serviceName = " Home ", baseUrl = "http://192.168.1.20:11434/v1", model = "llama")),
        )
        // No name yet: the screen falls back to the preset or the host.
        assertEquals(
            AssistantRules.SwitchLine.Using("", AssistantRules.Service.OTHER, "192.168.1.20", "llama"),
            AssistantRules.switchLine(form.copy(enabled = true, serviceName = "", baseUrl = "http://192.168.1.20:11434/v1", model = "llama")),
        )
    }

    @Test
    fun the_tools_note_shows_for_that_address_and_model_until_either_changes() {
        val stored = settings(baseUrl = "http://localhost:11434/v1", model = "small", toolsUnsupported = true)
        val fact = AssistantRules.toolsFact(stored)
        val form = AssistantRules.formOf(stored)
        assertTrue(AssistantRules.showToolsNote(fact, form))
        assertTrue(AssistantRules.showToolsNote(fact, form.copy(baseUrl = "http://localhost:11434/v1/", model = " small ")))
        assertFalse(AssistantRules.showToolsNote(fact, form.copy(model = "big")))
        assertFalse(AssistantRules.showToolsNote(fact, form.copy(baseUrl = "http://localhost:1234/v1")))
        assertNull(AssistantRules.toolsFact(settings()))
        assertFalse(AssistantRules.showToolsNote(null, form))
    }

    @Test
    fun cleartext_is_flagged() {
        assertTrue(AssistantRules.isCleartext("http://localhost:11434/v1"))
        assertTrue(AssistantRules.isCleartext(" HTTP://10.0.0.2/v1"))
        assertFalse(AssistantRules.isCleartext("https://api.openai.com/v1"))
        assertFalse(AssistantRules.isCleartext(""))
    }

    @Test
    fun aMoveToAnotherSchemeHostOrPortIsAnOriginChange() {
        assertTrue(AssistantRules.originChanged("https://api.a.com/v1", "https://api.b.com/v1"))
        assertTrue(AssistantRules.originChanged("https://a.com/v1", "http://a.com/v1"))
        assertTrue(AssistantRules.originChanged("https://a.com/v1", "https://a.com:8443/v1"))
        assertTrue(AssistantRules.originChanged("https://a.com/v1", ""))
        assertFalse(AssistantRules.originChanged("https://a.com/v1", "HTTPS://A.com:443/v2"))
        assertFalse(AssistantRules.originChanged("", "https://a.com/v1"))
    }
}
