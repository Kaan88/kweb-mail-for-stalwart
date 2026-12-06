package ovh.kweb.mail.ui.assistant.chat

import android.text.format.DateUtils
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.settings.TemplateEdits
import uniffi.kweb_core.AiChatSummary
import uniffi.kweb_core.ComposeTemplate

/**
 * The chats kept on this phone for the account, the most recently used first. A tap opens one and the next message
 * continues it; the bin takes one away. [chats] is null while the list is being read.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EarlierChatsSheet(
    chats: List<AiChatSummary>?,
    onOpen: (String) -> Unit,
    onDelete: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.navigationBarsPadding().padding(bottom = 16.dp)) {
            Text(
                stringResource(R.string.chat_earlier),
                style = MaterialTheme.typography.titleLarge,
                modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
            )
            when {
                chats == null -> CircularProgressIndicator(Modifier.padding(24.dp))
                chats.isEmpty() -> Text(
                    stringResource(R.string.chat_earlier_empty),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 24.dp, vertical = 16.dp),
                )
                else -> LazyColumn(Modifier.heightIn(max = 480.dp)) {
                    items(chats, key = { it.id }) { chat ->
                        Row(
                            Modifier.fillMaxWidth().clickable { onOpen(chat.id) }.padding(start = 24.dp, end = 8.dp, top = 8.dp, bottom = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(chat.title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyLarge)
                                val when_ = DateUtils.getRelativeTimeSpanString(chat.updatedAt * 1000L, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS).toString()
                                Text(
                                    stringResource(R.string.chat_earlier_row, when_, chat.model),
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    style = MaterialTheme.typography.bodyMedium,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                chat.aboutSubject?.takeIf { it.isNotBlank() }?.let {
                                    Text(
                                        stringResource(R.string.chat_earlier_about, it),
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        style = MaterialTheme.typography.bodySmall,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                            IconButton(onClick = { onDelete(chat.id) }) {
                                Icon(Icons.Filled.Delete, contentDescription = stringResource(R.string.chat_earlier_delete))
                            }
                        }
                    }
                }
            }
        }
    }
}

/**
 * The saved prompt templates and what the user typed in earlier chats (latest first), to pick again. A tap puts the
 * text into the field to be edited; nothing is sent. Each earlier prompt, and the text now in the input, can be saved
 * as a template; "Manage" opens the list of templates. [prompts] and [templates] are null while being read. The texts
 * stay on the phone.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PromptsSheet(
    prompts: List<String>?,
    templates: List<ComposeTemplate>?,
    input: String,
    canAdd: Boolean,
    onPick: (String) -> Unit,
    onSaveAsTemplate: (String) -> Unit,
    onManage: () -> Unit,
    onDismiss: () -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.navigationBarsPadding().padding(bottom = 16.dp)) {
            Row(Modifier.fillMaxWidth().padding(start = 24.dp, end = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    stringResource(R.string.prompt_templates_title),
                    style = MaterialTheme.typography.titleLarge,
                    modifier = Modifier.weight(1f).padding(vertical = 8.dp).semantics { heading() },
                )
                TextButton(onClick = onManage) { Text(stringResource(R.string.prompt_templates_manage)) }
            }
            if (PromptTemplateRules.canSaveInput(input)) {
                TextButton(onClick = { onSaveAsTemplate(input) }, enabled = canAdd, modifier = Modifier.padding(horizontal = 12.dp)) {
                    Text(stringResource(R.string.prompt_templates_save_input))
                }
            }
            if (!canAdd) {
                Text(
                    stringResource(R.string.templates_full, PromptTemplateRules.COUNT_MAX),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.padding(horizontal = 24.dp),
                )
            }
            LazyColumn(Modifier.heightIn(max = 480.dp)) {
                when {
                    templates == null -> item { Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() } }
                    templates.isEmpty() -> item {
                        Text(
                            stringResource(R.string.prompt_templates_empty),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
                        )
                    }
                    else -> items(templates, key = { "t" + it.id }) { template ->
                        Column(
                            Modifier
                                .fillMaxWidth()
                                .clickable(onClickLabel = stringResource(R.string.prompt_templates_put), role = Role.Button) { onPick(template.text) }
                                .padding(horizontal = 24.dp, vertical = 10.dp),
                        ) {
                            Text(template.name, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyLarge)
                            Text(
                                template.text,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
                item {
                    Text(
                        stringResource(R.string.chat_prompts_title),
                        style = MaterialTheme.typography.titleMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(start = 24.dp, end = 24.dp, top = 16.dp, bottom = 4.dp).semantics { heading() },
                    )
                }
                when {
                    prompts == null -> item { Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() } }
                    prompts.isEmpty() -> item {
                        Text(
                            stringResource(R.string.chat_prompts_empty),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
                        )
                    }
                    else -> items(prompts, key = { "p" + it }) { prompt ->
                        Row(
                            Modifier.fillMaxWidth().clickable(onClickLabel = stringResource(R.string.prompt_templates_put), role = Role.Button) { onPick(prompt) }.padding(start = 24.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                prompt,
                                maxLines = 3,
                                overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.bodyLarge,
                                modifier = Modifier.weight(1f).padding(vertical = 12.dp),
                            )
                            IconButton(onClick = { onSaveAsTemplate(prompt) }, enabled = canAdd) {
                                Icon(
                                    painterResource(R.drawable.ic_bookmark_add),
                                    contentDescription = stringResource(R.string.prompt_templates_save_as_named, TemplateEdits.cut(prompt, 30)),
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}
