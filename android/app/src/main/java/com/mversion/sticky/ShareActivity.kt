package com.mversion.sticky

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import java.time.OffsetDateTime

/**
 * "Share to Sticky" from any app (a web page, a message, a YouTube link): a small sheet over the
 * app you're in, with the shared text as the task, links kept in its notes.
 */
class ShareActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        StickyApp.ready(this)
        val shared = Shared.from(intent?.getStringExtra(Intent.EXTRA_SUBJECT), intent?.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString())
        if (shared == null) {
            Toast.makeText(this, "Nothing to add", Toast.LENGTH_SHORT).show()
            finish()
            return
        }
        setContent {
            StickyTheme {
                ShareSheet(shared, onDone = { added ->
                    if (added) Toast.makeText(this, "Added to Sticky", Toast.LENGTH_SHORT).show()
                    finish()
                })
            }
        }
    }
}

/** Shared text split into a short title and notes (the rest of the text, then any links). */
object Shared {
    data class Content(val title: String, val notes: String)

    private val link = Regex("""https?://\S+""")

    fun from(subject: String?, text: String?): Content? {
        val t = text?.trim().orEmpty()
        val s = subject?.trim().orEmpty()
        if (t.isEmpty() && s.isEmpty()) return null
        val links = link.findAll(t).map { it.value.trimEnd('.', ',', ';', ':', '!', '?', ')', ']', '"', '\'') }.distinct().toList()
        val lines = link.replace(t, " ").lines().map { it.trim() }.filter { it.isNotEmpty() }
        var title: String
        var body: String
        if (s.isNotEmpty()) {
            title = s
            body = lines.joinToString("\n").takeIf { it != s }.orEmpty()
        } else {
            title = lines.firstOrNull().orEmpty()
            body = lines.drop(1).joinToString("\n")
        }
        // a long first line: shorten it for the title, keep it whole in the notes
        if (title.length > 140) {
            body = listOf(title, body).filter { it.isNotBlank() }.joinToString("\n")
            title = title.take(120).substringBeforeLast(' ').trimEnd(',', '.', ';', ':') + "…"
        }
        if (title.isEmpty()) title = links.firstOrNull()?.let { Uri.parse(it).host?.removePrefix("www.") } ?: "Shared"
        val notes = listOf(body, links.joinToString("\n")).filter { it.isNotBlank() }.joinToString("\n\n")
        return Content(title, notes)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ShareSheet(shared: Shared.Content, onDone: (Boolean) -> Unit) {
    val scope = rememberCoroutineScope()
    val folders = remember { Account.folders }
    var text by remember { mutableStateOf(shared.title) }
    var notes by remember { mutableStateOf(shared.notes) }
    var note by remember { mutableStateOf(false) }
    var picked by remember { mutableStateOf<String?>(null) }
    var folderMenu by remember { mutableStateOf(false) }
    var preview by remember { mutableStateOf<Actions.Parsed?>(null) }
    var busy by remember { mutableStateOf(false) }
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)

    // apps like Reddit share only the link: look up the real title in place of the site's name
    val link = remember { Regex("""https?://\S+""").find(shared.notes)?.value }
    var looking by remember { mutableStateOf(link != null && Titles.weak(shared.title, link)) }
    LaunchedEffect(Unit) {
        if (!looking || link == null) return@LaunchedEffect
        val t = withContext(Dispatchers.IO) { Titles.lookup(link) }
        if (t != null && text == shared.title) text = t
        looking = false
    }

    // same reading as the add box: "tomorrow 4pm", "#later", "!high" in the title mean something
    LaunchedEffect(text) {
        preview = null
        if (text.isBlank()) return@LaunchedEffect
        delay(300)
        preview = withContext(Dispatchers.IO) { Actions.parse(text) }
    }
    val p = preview?.takeIf { it.understood }
    val today = folders.firstOrNull { it.name.equals("today", true) }?.name
    // the folder last shared to (if it still exists), unless the text names one with #folder
    val last = remember { Account.shareFolder?.let { l -> folders.firstOrNull { it.name.equals(l, true) }?.name } }
    val autoFolder = p?.category
        ?: last
        ?: if (p?.due != null && today != null && p.due.toLocalDate() == OffsetDateTime.now().toLocalDate()) today else null
        ?: folders.firstOrNull { it.name.equals("up next", true) }?.name
        ?: folders.firstOrNull()?.name ?: "Up next"
    val folder = picked ?: autoFolder

    fun add() {
        if (busy || text.isBlank()) return
        busy = true
        scope.launch {
            // Add pressed while the title is still being looked up: give it a moment
            if (looking && text == shared.title) withTimeoutOrNull(3000) { while (looking) delay(100) }
            // (the preview resets whenever the text changes, so it always matches what's there)
            val (title, pre) = text to preview
            withContext(Dispatchers.IO) {
                val parsed = (pre ?: Actions.parse(title)).let { if (note) it.copy(kind = "note", remind = false) else it }
                Actions.add(parsed.copy(category = folder), null, notes.trim())
                Account.shareFolder = folder
            }
            onDone(true)
        }
    }

    ModalBottomSheet(onDismissRequest = { onDone(false) }, sheetState = sheet) {
        Column(Modifier.padding(horizontal = 20.dp).padding(bottom = 20.dp).navigationBarsPadding().imePadding(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text("Add to Sticky", style = MaterialTheme.typography.titleMedium)
            OutlinedTextField(text, { text = it }, Modifier.fillMaxWidth(), label = { Text((if (note) "Note" else "Task") + if (looking) " · finding the title…" else "") }, maxLines = 4)
            p?.let { pp ->
                val chips = buildList {
                    if (!note) pp.due?.let { add((if (pp.remind) "⏰ " else "") + Actions.describe(it, pp.allDay)) }
                    pp.repeatLabel?.let { add(it) }
                    if (pp.priority != "none") add(pp.priority.replaceFirstChar { it.uppercase() })
                }
                if (chips.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) { chips.forEach { Chip(it) } }
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(!note, { note = false }, { Text("Task") })
                FilterChip(note, { note = true }, { Text("Note") })
                Spacer(Modifier.weight(1f))
                Box {
                    OutlinedButton(onClick = { folderMenu = true }) {
                        Icon(Icons.Outlined.Folder, null, Modifier.size(18.dp)); Spacer(Modifier.width(8.dp)); Text(folder)
                    }
                    DropdownMenu(folderMenu, { folderMenu = false }) {
                        for (f in folders) DropdownMenuItem(text = { Text(f.name) }, onClick = { picked = f.name; folderMenu = false })
                    }
                }
            }
            OutlinedTextField(notes, { notes = it }, Modifier.fillMaxWidth().heightIn(min = 80.dp), label = { Text("Notes") }, maxLines = 6)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { add() }, enabled = !busy && text.isNotBlank()) { Text(if (busy) "Adding…" else "Add") }
                TextButton(onClick = { onDone(false) }) { Text("Cancel") }
            }
        }
    }
}
