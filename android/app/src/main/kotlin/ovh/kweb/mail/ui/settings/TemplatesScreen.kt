package ovh.kweb.mail.ui.settings

import android.app.Application
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.accounts.AccountScopeHeader
import ovh.kweb.mail.accounts.AccountSession
import ovh.kweb.mail.ui.list.Groups
import uniffi.kweb_core.ComposeTemplate
import uniffi.kweb_core.Exception as CoreException

/** Which way an entry moves in the list. */
internal fun <T> moved(list: List<T>, index: Int, up: Boolean): List<T> {
    val to = if (up) index - 1 else index + 1
    if (index !in list.indices || to !in list.indices) return list
    return list.toMutableList().also { java.util.Collections.swap(it, index, to) }
}

/** Every write to a template list goes through this lock, from any screen: read, change, write, one at a time. */
internal val templateWriteLock = Mutex()

/**
 * The saved sentence templates of the account that is shown. Every change is a read-modify-write against the core
 * (under [templateWriteLock]), applied by id, so a screen that was kept while another one changed the list never writes
 * its old copy back.
 */
open class TemplatesViewModel(app: Application, protected val session: AccountSession) : AndroidViewModel(app) {
    private val listFlow = MutableStateFlow<List<ComposeTemplate>?>(null)
    private val errorFlow = MutableStateFlow<String?>(null)
    private val loadFailedFlow = MutableStateFlow(false)

    /** The list could not be read and nothing is known yet: drawn as an error with Retry, never as an empty list. */
    val loadFailed: StateFlow<Boolean> get() = loadFailedFlow

    val templates: StateFlow<List<ComposeTemplate>?> get() = listFlow

    /** Why the last change was refused (the core's own words, or a plain message), or null. */
    val error: StateFlow<String?> get() = errorFlow

    /** Reads the list from the core. */
    protected open fun read(): List<ComposeTemplate> = session.core.composeTemplates()

    /** Writes the whole list to the core and returns it as kept. */
    protected open fun store(list: List<ComposeTemplate>): List<ComposeTemplate> = session.core.saveComposeTemplates(list)

    /** The longest text the core keeps, for the form's counter. */
    open val textMax: Int get() = 20_000

    /** The most entries the core keeps. */
    open val countMax: Int get() = 100

    init {
        refresh()
    }

    /** Reads the list again (the screen came back to the top, or another screen may have changed it). */
    fun refresh() {
        viewModelScope.launch {
            templateWriteLock.withLock {
                val read = withContext(Dispatchers.IO) {
                    try { read() } catch (e: CancellationException) { throw e } catch (e: Exception) { null }
                }
                if (read != null) listFlow.value = read
                loadFailedFlow.value = read == null && listFlow.value == null
            }
        }
    }

    fun clearError() {
        errorFlow.value = null
    }

    /** Reads the core's list, applies [change] to it and writes the result. On a refusal nothing changes and [error] says why. */
    private suspend fun mutate(change: (List<ComposeTemplate>) -> List<ComposeTemplate>): Boolean = templateWriteLock.withLock {
        withContext(Dispatchers.IO) {
            try {
                listFlow.value = store(change(read()))
                errorFlow.value = null
                true
            } catch (e: CancellationException) {
                throw e
            } catch (e: CoreException) {
                errorFlow.value = e.message ?: getApplication<Application>().getString(R.string.templates_failed)
                false
            } catch (e: Exception) {
                // Never the exception's text: it could hold the template's.
                errorFlow.value = getApplication<Application>().getString(R.string.templates_failed)
                false
            }
        }
    }

    /** Keeps [template] (new when its id is empty) at its place, or at the end when it is new. [done] gets whether it was kept. */
    fun save(template: ComposeTemplate, done: (Boolean) -> Unit) {
        viewModelScope.launch { done(mutate { TemplateEdits.upsert(it, template) }) }
    }

    fun delete(id: String) {
        // An old refusal is not the reason for this change.
        errorFlow.value = null
        viewModelScope.launch { mutate { TemplateEdits.remove(it, id) } }
    }

    fun move(id: String, up: Boolean) {
        errorFlow.value = null
        viewModelScope.launch { mutate { TemplateEdits.moveId(it, id, up) } }
    }
}

/** The assistant's prompt templates of the account that is shown (same list handling, its own list in the core). */
class PromptTemplatesViewModel(app: Application, session: AccountSession) : TemplatesViewModel(app, session) {
    override fun read(): List<ComposeTemplate> = session.core.aiPromptTemplates()
    override fun store(list: List<ComposeTemplate>): List<ComposeTemplate> = session.core.saveAiPromptTemplates(list)
    override val textMax: Int get() = 4_000
    override val countMax: Int get() = 50
}

private val TemplateSaver = listSaver<ComposeTemplate?, String>(
    save = { t -> if (t == null) emptyList() else listOf(t.id, t.name, t.text) },
    restore = { l -> if (l.size == 3) ComposeTemplate(l[0], l[1], l[2]) else null },
)

/** "Templates": the list with its order, and a form to add or change one. They stay on this phone. */
@Composable
fun TemplatesScreen(onBack: () -> Unit, vm: TemplatesViewModel = viewModel()) {
    TemplatesList(onBack, vm, R.string.templates_title, R.string.templates_note)
}

/** "Prompt templates" of the assistant: the same list, kept on its own. They stay on this phone. */
@Composable
fun PromptTemplatesScreen(onBack: () -> Unit, vm: PromptTemplatesViewModel = viewModel()) {
    TemplatesList(onBack, vm, R.string.prompt_templates_title, R.string.prompt_templates_note)
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TemplatesList(onBack: () -> Unit, vm: TemplatesViewModel, title: Int, note: Int) {
    val templates by vm.templates.collectAsStateWithLifecycle()
    val error by vm.error.collectAsStateWithLifecycle()
    val loadFailed by vm.loadFailed.collectAsStateWithLifecycle()
    // Coming back to this screen from another one puts it into the composition again: read the core's list afresh.
    LaunchedEffect(vm) { vm.refresh() }
    // The entry being edited ("" id: a new one), or null.
    var editing by rememberSaveable(stateSaver = TemplateSaver) { mutableStateOf<ComposeTemplate?>(null) }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(title)) },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.back))
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
            )
        },
        containerColor = MaterialTheme.colorScheme.background,
    ) { padding ->
        val colors = MaterialTheme.colorScheme
        Column(Modifier.padding(padding).fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
            AccountScopeHeader()
            val list = templates.orEmpty()
            if (templates == null && loadFailed) {
                Text(
                    stringResource(R.string.read_failed_retry),
                    modifier = Modifier.fillMaxWidth().padding(start = 32.dp, end = 32.dp, top = 24.dp),
                    color = colors.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyMedium,
                )
                TextButton(onClick = { vm.refresh() }, modifier = Modifier.padding(horizontal = 24.dp)) { Text(stringResource(R.string.retry)) }
            } else Group {
                list.forEachIndexed { index, template ->
                    TemplateRow(Groups.shape(index, list.size + 1), template, index, list.size, vm, onClick = { vm.clearError(); editing = template })
                }
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clip(Groups.shape(list.size, list.size + 1))
                        .background(colors.surfaceContainerLow)
                        .clickable(role = Role.Button, enabled = list.size < vm.countMax) { vm.clearError(); editing = ComposeTemplate("", "", "") }
                        .heightIn(min = 64.dp)
                        .padding(horizontal = 20.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    val full = list.size >= vm.countMax
                    val tint = if (full) colors.onSurfaceVariant else colors.primary
                    Icon(Icons.Filled.Add, contentDescription = null, tint = tint)
                    Text(
                        if (full) stringResource(R.string.templates_full, vm.countMax) else stringResource(R.string.templates_add),
                        modifier = Modifier.padding(start = 16.dp),
                        color = tint,
                        style = MaterialTheme.typography.bodyLarge,
                    )
                }
            }
            // A refused delete or move (the form is closed by then): said here, not in the next form.
            if (editing == null && error != null) {
                Text(
                    error.orEmpty(),
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 32.dp, vertical = 8.dp),
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.error,
                )
            }
            Text(
                stringResource(note),
                modifier = Modifier.fillMaxWidth().padding(horizontal = 32.dp, vertical = 12.dp),
                style = MaterialTheme.typography.bodyMedium,
                color = colors.onSurfaceVariant,
            )
        }
    }
    editing?.let { current ->
        TemplateForm(
            initial = current,
            error = error,
            textMax = vm.textMax,
            full = current.id.isEmpty() && (templates?.size ?: 0) >= vm.countMax,
            countMax = vm.countMax,
            onSave = { saved -> vm.save(saved) { kept -> if (kept) editing = null } },
            onDelete = if (current.id.isNotEmpty()) { { vm.delete(current.id); editing = null } } else null,
            onDismiss = {
                vm.clearError()
                editing = null
            },
        )
    }
}

@Composable
private fun TemplateRow(
    shape: androidx.compose.ui.graphics.Shape,
    template: ComposeTemplate,
    index: Int,
    count: Int,
    vm: TemplatesViewModel,
    onClick: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surfaceContainerLow)
            .clickable(role = Role.Button, onClick = onClick)
            .heightIn(min = 64.dp)
            .padding(start = 20.dp, end = 4.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(template.name, color = colors.onSurface, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(template.text, color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        IconButton(onClick = { vm.move(template.id, true) }, enabled = index > 0) {
            Icon(Icons.Filled.KeyboardArrowUp, contentDescription = stringResource(R.string.templates_move_up, template.name))
        }
        IconButton(onClick = { vm.move(template.id, false) }, enabled = index < count - 1) {
            Icon(Icons.Filled.KeyboardArrowDown, contentDescription = stringResource(R.string.templates_move_down, template.name))
        }
    }
}

/** One template's name and text; Delete only for one that exists. */
@Composable
internal fun TemplateForm(
    initial: ComposeTemplate,
    error: String?,
    textMax: Int,
    /** The text given was longer than [textMax] and was cut: said in the form. */
    wasCut: Boolean = false,
    /** A new template does not fit: the list is full. */
    full: Boolean = false,
    countMax: Int = 0,
    onSave: (ComposeTemplate) -> Unit,
    onDelete: (() -> Unit)?,
    onDismiss: () -> Unit,
) {
    var name by rememberSaveable { mutableStateOf(initial.name) }
    var text by rememberSaveable { mutableStateOf(initial.text) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(if (initial.id.isEmpty()) R.string.templates_add else R.string.templates_edit)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it.replace("\n", " ") },
                    label = { Text(stringResource(R.string.templates_name)) },
                    singleLine = true,
                    shape = RoundedCornerShape(12.dp),
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = text,
                    onValueChange = { text = TemplateEdits.cut(it, textMax) },
                    label = { Text(stringResource(R.string.templates_text)) },
                    supportingText = { Text(stringResource(R.string.prompt_templates_count, text.length, textMax)) },
                    minLines = 3,
                    maxLines = 8,
                    shape = RoundedCornerShape(12.dp),
                    modifier = Modifier.fillMaxWidth(),
                )
                if (wasCut) Text(stringResource(R.string.prompt_templates_clipped, textMax), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                if (full) Text(stringResource(R.string.templates_full, countMax), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
                if (error != null) Text(error, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
            }
        },
        confirmButton = {
            TextButton(onClick = { onSave(initial.copy(name = name, text = text)) }, enabled = name.isNotBlank() && text.isNotBlank() && !full) {
                Text(stringResource(R.string.templates_save))
            }
        },
        dismissButton = {
            Row {
                if (onDelete != null) TextButton(onClick = onDelete) { Text(stringResource(R.string.templates_delete), color = MaterialTheme.colorScheme.error) }
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) }
            }
        },
    )
}
