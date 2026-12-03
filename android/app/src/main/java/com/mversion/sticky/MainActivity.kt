package com.mversion.sticky

import android.Manifest
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Notes
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.credentials.CredentialManager
import androidx.credentials.GetCredentialRequest
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import com.google.android.libraries.identity.googleid.GetSignInWithGoogleOption
import com.google.android.libraries.identity.googleid.GoogleIdTokenCredential
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.OffsetDateTime
import java.time.ZoneId

val Accent = Color(0xFFFFC83D)

class MainActivity : ComponentActivity() {
    private val editRequest = mutableStateOf<Long?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        StickyApp.ready(this)
        enableEdgeToEdge()
        editRequest.value = intent.getLongExtra("edit", -1).takeIf { it > 0 }
        setContent { StickyTheme { App(editRequest) } }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        intent.getLongExtra("edit", -1).takeIf { it > 0 }?.let { editRequest.value = it }
    }
}

@Composable
fun StickyTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val scheme = if (dark) darkColorScheme(
        primary = Accent, onPrimary = Color(0xFF231A00), secondary = Accent,
        background = Color(0xFF14161B), surface = Color(0xFF14161B), surfaceContainer = Color(0xFF1C1F26),
        surfaceContainerHigh = Color(0xFF22262E), surfaceContainerLow = Color(0xFF181A20),
    ) else lightColorScheme(primary = Color(0xFF8A6400), onPrimary = Color.White, secondary = Color(0xFF8A6400))
    MaterialTheme(colorScheme = scheme, content = content)
}

sealed class View(val title: String) {
    data object Open : View("All open")
    data class InFolder(val name: String) : View(name)
    data object Reminders : View("Reminders")
    data object Notes : View("Notes")
    data object Done : View("Done")
    data object Settings : View("Settings")
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun App(editRequest: MutableState<Long?>) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val version by Store.version.collectAsState()
    var view by remember { mutableStateOf<View>(View.Open) }
    val drawer = rememberDrawerState(DrawerValue.Closed)
    var editing by remember { mutableStateOf<Long?>(null) }
    var syncing by remember { mutableStateOf(false) }
    var tick by remember { mutableIntStateOf(0) }
    val data = remember(version, tick) { Store.load() }
    val folders = remember(version, tick) { Account.folders }
    var update by remember { mutableStateOf<Pair<String, String>?>(null) }
    var managingFolders by remember { mutableStateOf(false) }
    var searchOpen by remember { mutableStateOf(false) }
    var query by remember { mutableStateOf("") }
    val searchFocus = remember { FocusRequester() }
    fun closeSearch() { searchOpen = false; query = "" }
    BackHandler(enabled = searchOpen) { closeSearch() }
    LaunchedEffect(searchOpen) { if (searchOpen) searchFocus.requestFocus() }

    LaunchedEffect(editRequest.value) {
        editRequest.value?.let { editing = it; editRequest.value = null }
    }

    // notifications need asking for on Android 13+
    val askNotify = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    LaunchedEffect(Unit) {
        if (Build.VERSION.SDK_INT >= 33) askNotify.launch(Manifest.permission.POST_NOTIFICATIONS)
        update = withContext(Dispatchers.IO) { checkUpdate() }
    }

    // while the app is open: sync every 30 seconds
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(Unit) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            while (true) {
                if (Account.signedIn) {
                    withContext(Dispatchers.IO) { Sync.once(context) }
                    tick++
                }
                delay(30_000)
            }
        }
    }

    ModalNavigationDrawer(drawerState = drawer, drawerContent = {
        ModalDrawerSheet {
            Spacer(Modifier.height(16.dp))
            Row(Modifier.padding(horizontal = 24.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(22.dp).clip(RoundedCornerShape(6.dp)).background(Accent))
                Spacer(Modifier.width(12.dp))
                Text("Sticky", style = MaterialTheme.typography.titleLarge)
            }
            Spacer(Modifier.height(8.dp))
            fun go(v: View) { view = v; closeSearch(); scope.launch { drawer.close() } }
            val open = data.items.count { !it.done && !it.isNote }
            NavItem("All open", Icons.Outlined.Inbox, view == View.Open, open) { go(View.Open) }
            Row(Modifier.padding(start = 28.dp, end = 16.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("FOLDERS", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
                IconButton(onClick = { managingFolders = true; scope.launch { drawer.close() } }) {
                    Icon(Icons.Outlined.Edit, "Manage folders", Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            for (f in folders) {
                val n = data.items.count { !it.done && it.inFolder(f.name) }
                NavItem(f.name, folderIcon(f.icon), view == View.InFolder(f.name), n, tint = folderColor(f.color)) { go(View.InFolder(f.name)) }
            }
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            NavItem("Reminders", Icons.Outlined.Notifications, view == View.Reminders) { go(View.Reminders) }
            NavItem("Notes", Icons.AutoMirrored.Filled.Notes, view == View.Notes) { go(View.Notes) }
            NavItem("Done", Icons.Outlined.CheckCircle, view == View.Done) { go(View.Done) }
            NavItem("Settings", Icons.Outlined.Settings, view == View.Settings) { go(View.Settings) }
        }
    }) {
        Scaffold(
            topBar = {
                TopAppBar(
                    title = {
                        if (searchOpen) {
                            TextField(
                                query, { query = it }, Modifier.fillMaxWidth().focusRequester(searchFocus),
                                placeholder = { Text("Search everything") }, singleLine = true,
                                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                                colors = TextFieldDefaults.colors(
                                    focusedContainerColor = Color.Transparent, unfocusedContainerColor = Color.Transparent,
                                    focusedIndicatorColor = Color.Transparent, unfocusedIndicatorColor = Color.Transparent,
                                ),
                            )
                        } else Text(view.title)
                    },
                    navigationIcon = {
                        if (searchOpen) IconButton(onClick = { closeSearch() }) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Close search") }
                        else IconButton(onClick = { scope.launch { drawer.open() } }) { Icon(Icons.Filled.Menu, "Menu") }
                    },
                    actions = {
                        if (searchOpen) {
                            if (query.isNotEmpty()) IconButton(onClick = { query = "" }) { Icon(Icons.Filled.Close, "Clear") }
                        } else if (view != View.Settings) {
                            IconButton(onClick = { searchOpen = true }) { Icon(Icons.Filled.Search, "Search") }
                        }
                        if (!searchOpen && Account.signedIn && view != View.Settings) {
                            IconButton(enabled = !syncing, onClick = {
                                syncing = true
                                scope.launch {
                                    withContext(Dispatchers.IO) { Sync.once(context) }
                                    syncing = false
                                    tick++
                                }
                            }) { if (syncing) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) else Icon(Icons.Filled.Sync, "Sync now") }
                        }
                    },
                )
            },
            bottomBar = { if (!searchOpen && view != View.Settings && view != View.Done) QuickAdd((view as? View.InFolder)?.name, view == View.Notes) },
        ) { pad ->
            Column(Modifier.padding(pad).fillMaxSize()) {
                update?.let { (name, url) ->
                    Surface(color = MaterialTheme.colorScheme.secondaryContainer, modifier = Modifier.fillMaxWidth().clickable {
                        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
                    }) {
                        Text("Sticky $name is out. Tap to download it.", Modifier.padding(16.dp, 10.dp), style = MaterialTheme.typography.bodyMedium)
                    }
                }
                if (searchOpen && query.isNotBlank()) SearchResults(data, query, onOpen = { editing = it }, onChanged = { tick++ })
                else if (view == View.Settings) SettingsScreen(onChanged = { tick++ })
                else ItemList(data, view, onOpen = { editing = it }, onChanged = { tick++ })
            }
        }
    }

    if (managingFolders) {
        FoldersSheet(onClose = { managingFolders = false; tick++ }, onChanged = { old, new ->
            // follow a renamed folder; leave a deleted one
            if (old != null && view == View.InFolder(old)) view = new?.let { View.InFolder(it) } ?: View.Open
            tick++
        })
    }

    editing?.let { id ->
        data.get(id)?.let { EditSheet(it, folders, onClose = { editing = null; tick++ }) } ?: run { editing = null }
    }
}

@Composable
fun NavItem(label: String, icon: ImageVector, selected: Boolean, count: Int = 0, tint: Color? = null, onClick: () -> Unit) {
    NavigationDrawerItem(
        label = { Text(label) },
        icon = { Icon(icon, null, tint = tint ?: LocalContentColor.current) },
        selected = selected,
        onClick = onClick,
        badge = { if (count > 0) Text("$count") },
        modifier = Modifier.padding(horizontal = 12.dp),
    )
}

fun folderColor(hex: String): Color? = try {
    if (hex.length == 7 && hex.startsWith("#")) Color(0xFF000000 or hex.substring(1).toLong(16)) else null
} catch (e: Exception) {
    null
}

fun folderIcon(name: String): ImageVector = Folders.icon(name)

/** The Windows app's order: pinned, then by time, then your order. */
val openOrder = compareByDescending<Item> { it.pinned }
    .thenBy { it.due == null }
    .thenBy { it.due?.toInstant() ?: Instant.MAX }
    .thenBy { it.order }

/** The items for the view, in the Windows app's order. */
fun itemsFor(d: Data, v: View): List<Item> {
    val open = d.items.filter { !it.done }
    val sorted = openOrder
    return when (v) {
        View.Open -> open.filter { !it.isNote }.sortedWith(sorted)
        is View.InFolder -> open.filter { it.inFolder(v.name) }.sortedWith(sorted)
        View.Reminders -> open.filter { it.remind && it.due != null }.sortedBy { it.due!!.toInstant() }
        View.Notes -> open.filter { it.isNote }.sortedWith(sorted)
        View.Done -> d.items.filter { it.done }.sortedByDescending { it.doneAt?.toInstant() ?: Instant.MIN }.take(200)
        View.Settings -> emptyList()
    }
}

@Composable
fun ItemList(d: Data, v: View, onOpen: (Long) -> Unit, onChanged: () -> Unit) {
    val list = itemsFor(d, v)
    val scope = rememberCoroutineScope()
    if (list.isEmpty()) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            Text(
                if (v == View.Done) "Nothing finished yet" else "Nothing here. Type below to add something.",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        return
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(vertical = 4.dp)) {
        items(list, key = { it.id }) { item ->
            // Today also lists items due today from other folders: show which folder each is in
            val showFolder = v !is View.InFolder || (v.name.equals("today", true) && !item.category.equals(v.name, true))
            ItemRow(item, showFolder = showFolder, onToggle = {
                scope.launch {
                    withContext(Dispatchers.IO) { Actions.setDone(item.id, !item.done) }
                    onChanged()
                }
            }, onOpen = { onOpen(item.id) }, onMoved = onChanged)
        }
    }
}

/** Everything that matches the search, wherever it lives: open first, then done (newest first). */
@Composable
fun SearchResults(d: Data, query: String, onOpen: (Long) -> Unit, onChanged: () -> Unit) {
    val scope = rememberCoroutineScope()
    val hits = remember(d, query) { d.items.filter { it.matches(query) } }
    val open = hits.filter { !it.done }.sortedWith(openOrder)
    val done = hits.filter { it.done }.sortedByDescending { it.doneAt?.toInstant() ?: Instant.MIN }.take(200)
    if (open.isEmpty() && done.isEmpty()) {
        Box(Modifier.fillMaxSize().padding(32.dp), contentAlignment = Alignment.Center) {
            Text(
                "Nothing matches. Search looks in the text, notes, steps, folders and tags.",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        return
    }
    fun toggle(item: Item) = scope.launch {
        withContext(Dispatchers.IO) { Actions.setDone(item.id, !item.done) }
        onChanged()
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(vertical = 4.dp)) {
        for ((label, list) in listOf("Open" to open, "Done" to done)) {
            if (list.isEmpty()) continue
            item(key = "h-$label") {
                Text(
                    "$label  ${list.size}", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(start = 20.dp, top = 12.dp, bottom = 4.dp),
                )
            }
            items(list, key = { it.id }) { item ->
                ItemRow(item, showFolder = true, onToggle = { toggle(item) }, onOpen = { onOpen(item.id) }, onMoved = onChanged)
            }
        }
    }
}

/** A row: tap to open, the circle ticks it off, a long press moves it to another folder. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun ItemRow(item: Item, showFolder: Boolean, onToggle: () -> Unit, onOpen: () -> Unit, onMoved: () -> Unit = {}) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    val haptic = LocalHapticFeedback.current
    var moveMenu by remember { mutableStateOf(false) }
    Box {
    DropdownMenu(moveMenu, { moveMenu = false }) {
        Text("Move to", style = MaterialTheme.typography.labelMedium, color = muted, modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp))
        for (f in Account.folders) {
            val here = item.category.equals(f.name, true)
            DropdownMenuItem(
                text = { Text(f.name, fontWeight = if (here) FontWeight.SemiBold else null) },
                leadingIcon = { Icon(folderIcon(f.icon), null, tint = folderColor(f.color) ?: muted) },
                trailingIcon = { if (here) Icon(Icons.Filled.Check, "Here now", Modifier.size(18.dp)) },
                onClick = {
                    moveMenu = false
                    if (!here) { Actions.edit(item.id) { it.category = f.name }; onMoved() }
                },
            )
        }
    }
    Row(
        Modifier.fillMaxWidth()
            .combinedClickable(onClick = onOpen, onLongClick = { haptic.performHapticFeedback(HapticFeedbackType.LongPress); moveMenu = true })
            .padding(start = 8.dp, end = 16.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (item.isNote) {
            Box(Modifier.size(48.dp), contentAlignment = Alignment.Center) { Icon(Icons.AutoMirrored.Filled.Notes, null, tint = muted) }
        } else {
            IconButton(onClick = onToggle) {
                if (item.done) Icon(Icons.Filled.CheckCircle, "Reopen", tint = Accent)
                else Icon(Icons.Outlined.Circle, "Tick off", tint = if (item.priority == "high") Color(0xFFE5484D) else muted)
            }
        }
        Column(Modifier.weight(1f)) {
            Text(
                item.text, style = MaterialTheme.typography.bodyLarge, maxLines = 3, overflow = TextOverflow.Ellipsis,
                textDecoration = if (item.done) TextDecoration.LineThrough else null,
                color = if (item.done) muted else MaterialTheme.colorScheme.onSurface,
            )
            val bits = buildList {
                item.due?.let { add((if (item.remind) "⏰ " else "") + Actions.describe(it, item.allDay)) }
                if (item.repeat != null) add("↻")
                if (item.stepCount > 0) add("${item.stepsDone}/${item.stepCount}")
                if (showFolder && item.category.isNotEmpty()) add(item.category)
                if (item.notes.isNotBlank()) add("✎")
            }
            if (bits.isNotEmpty()) {
                Text(
                    bits.joinToString("  ·  "), style = MaterialTheme.typography.bodySmall,
                    color = if (item.isOverdue()) Color(0xFFE5484D) else muted, maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (item.pinned) Icon(Icons.Filled.PushPin, "Pinned", Modifier.size(16.dp), tint = muted)
    }
    }
}

/** The add box: type it the Sticky way ("call Bob at 4pm #later"); chips show what it means. */
@Composable
fun QuickAdd(folder: String?, notes: Boolean) {
    val scope = rememberCoroutineScope()
    var text by remember { mutableStateOf("") }
    var preview by remember { mutableStateOf<Actions.Parsed?>(null) }
    LaunchedEffect(text) {
        preview = null
        if (text.isBlank()) return@LaunchedEffect
        delay(350)
        preview = withContext(Dispatchers.IO) { Actions.parse(if (notes && !text.startsWith("n:", true)) "n: $text" else text) }
    }
    fun add() {
        val t = text.trim()
        if (t.isEmpty()) return
        text = ""
        scope.launch(Dispatchers.IO) {
            val p = Actions.parse(if (notes && !t.startsWith("n:", true)) "n: $t" else t)
            Actions.add(p, folder)
        }
    }
    Surface(tonalElevation = 3.dp, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.navigationBarsPadding().imePadding().padding(12.dp, 8.dp)) {
            preview?.takeIf { it.understood }?.let { p ->
                Row(Modifier.padding(bottom = 6.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Chip(if (p.kind == "note") "Note" else if (p.remind) "Reminder" else "Task")
                    p.due?.let { Chip(Actions.describe(it, p.allDay)) }
                    p.repeatLabel?.let { Chip(it) }
                    (p.category ?: folder)?.let { Chip(it) }
                    if (p.priority != "none") Chip(p.priority.replaceFirstChar { it.uppercase() })
                }
            }
            OutlinedTextField(
                value = text, onValueChange = { text = it }, modifier = Modifier.fillMaxWidth(),
                placeholder = { Text(if (notes) "Add a note…" else "Add a task, note or reminder…") },
                singleLine = true, shape = RoundedCornerShape(24.dp),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { add() }),
                trailingIcon = { IconButton(onClick = { add() }, enabled = text.isNotBlank()) { Icon(Icons.AutoMirrored.Filled.Send, "Add") } },
            )
        }
    }
}

@Composable
fun Chip(label: String) {
    Text(
        label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurface,
        modifier = Modifier.clip(RoundedCornerShape(8.dp)).background(MaterialTheme.colorScheme.surfaceContainerHigh).padding(8.dp, 4.dp),
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EditSheet(item: Item, folders: List<Folder>, onClose: () -> Unit) {
    val id = item.id
    var text by remember(id) { mutableStateOf(item.text) }
    var notes by remember(id) { mutableStateOf(item.notes) }
    var folder by remember(id) { mutableStateOf(item.category) }
    var due by remember(id) { mutableStateOf(item.due) }
    var remind by remember(id) { mutableStateOf(item.remind) }
    var pinned by remember(id) { mutableStateOf(item.pinned) }
    var priority by remember(id) { mutableStateOf(item.priority) }
    var pickDate by remember { mutableStateOf(false) }
    var pickTime by remember { mutableStateOf(false) }
    var folderMenu by remember { mutableStateOf(false) }
    var confirmDelete by remember { mutableStateOf(false) }
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)

    fun save() {
        Actions.edit(id) {
            it.text = text.trim().ifEmpty { item.text }
            it.notes = notes
            it.category = folder
            if (it.due != due) {
                it.due = due
                it.fired = false
                it.snoozedUntil = null
                if (due == null) it.allDay = false
            }
            it.remind = remind && due != null
            it.pinned = pinned
            it.priority = priority
        }
        onClose()
    }

    ModalBottomSheet(onDismissRequest = { save() }, sheetState = sheet) {
        Column(Modifier.padding(horizontal = 20.dp).padding(bottom = 24.dp).navigationBarsPadding().imePadding(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            OutlinedTextField(text, { text = it }, Modifier.fillMaxWidth(), label = { Text(if (item.isNote) "Note" else "Task") })
            if (item.detail.isNotEmpty()) Text(item.detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Box {
                OutlinedButton(onClick = { folderMenu = true }) {
                    Icon(Icons.Outlined.Folder, null, Modifier.size(18.dp)); Spacer(Modifier.width(8.dp)); Text(folder.ifEmpty { "No folder" })
                }
                DropdownMenu(folderMenu, { folderMenu = false }) {
                    for (f in folders) DropdownMenuItem(text = { Text(f.name) }, onClick = { folder = f.name; folderMenu = false })
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = { pickDate = true }) {
                    Icon(Icons.Outlined.Event, null, Modifier.size(18.dp)); Spacer(Modifier.width(8.dp))
                    Text(due?.let { Actions.describe(it, false) } ?: "Add a time")
                }
                if (due != null) {
                    IconButton(onClick = { due = null; remind = false }) { Icon(Icons.Filled.Close, "Clear the time") }
                }
            }
            if (due != null && !item.isNote) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Remind me", Modifier.weight(1f))
                    Switch(remind, { remind = it })
                }
            }
            if (item.repeat != null) Text("Repeats (change it on Windows)", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((p, l) in listOf("none" to "No priority", "low" to "Low", "medium" to "Medium", "high" to "High")) {
                    FilterChip(priority == p, { priority = p }, { Text(l) })
                }
            }
            OutlinedTextField(notes, { notes = it }, Modifier.fillMaxWidth().heightIn(min = 100.dp), label = { Text("Notes") })
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Pin to the top", Modifier.weight(1f))
                Switch(pinned, { pinned = it })
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { save() }) { Text("Save") }
                TextButton(onClick = { confirmDelete = true }) { Text("Delete", color = Color(0xFFE5484D)) }
            }
        }
    }

    if (pickDate) {
        val state = rememberDatePickerState(initialSelectedDateMillis = (due ?: OffsetDateTime.now()).toLocalDate().atStartOfDay(ZoneId.of("UTC")).toInstant().toEpochMilli())
        DatePickerDialog(onDismissRequest = { pickDate = false }, confirmButton = {
            TextButton(onClick = {
                val ms = state.selectedDateMillis
                pickDate = false
                if (ms != null) {
                    val day = Instant.ofEpochMilli(ms).atZone(ZoneId.of("UTC")).toLocalDate()
                    val time = due?.toLocalTime() ?: LocalTime.of(9, 0)
                    due = day.atTime(time).atZone(ZoneId.systemDefault()).toOffsetDateTime()
                    pickTime = true
                }
            }) { Text("Next") }
        }) { DatePicker(state) }
    }
    if (pickTime) {
        val start = due ?: OffsetDateTime.now()
        val state = rememberTimePickerState(start.hour, start.minute, false)
        AlertDialog(onDismissRequest = { pickTime = false }, confirmButton = {
            TextButton(onClick = {
                val d = (due ?: OffsetDateTime.now()).toLocalDate()
                due = d.atTime(state.hour, state.minute).atZone(ZoneId.systemDefault()).toOffsetDateTime()
                if (!item.isNote) remind = true
                pickTime = false
            }) { Text("OK") }
        }, text = { TimePicker(state) })
    }
    if (confirmDelete) {
        AlertDialog(onDismissRequest = { confirmDelete = false }, title = { Text("Delete this?") }, text = { Text(item.text) },
            confirmButton = { TextButton(onClick = { confirmDelete = false; Actions.delete(id); onClose() }) { Text("Delete") } },
            dismissButton = { TextButton(onClick = { confirmDelete = false }) { Text("Cancel") } })
    }
}

@Composable
fun SettingsScreen(onChanged: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var msg by remember { mutableStateOf("") }
    var tick by remember { mutableIntStateOf(0) }
    var server by remember { mutableStateOf(Account.server) }
    LaunchedEffect(Unit) { while (true) { delay(2000); tick++ } }
    key(tick) {
        Column(Modifier.fillMaxSize().padding(20.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Text("Sync", style = MaterialTheme.typography.titleMedium)
            if (Account.signedIn) {
                Text("Signed in as ${Account.email}")
                val ago = (System.currentTimeMillis() - Account.syncedAt) / 1000
                val word = if (Account.state == "error") "Can't sync" else "Synced"
                val whenText = if (Account.syncedAt == 0L) "" else if (ago < 60) " · just now" else if (ago < 3600) " · ${ago / 60} min ago" else ""
                Text("$word: ${Account.detail}$whenText", style = MaterialTheme.typography.bodySmall,
                    color = if (Account.state == "error") Color(0xFFE5484D) else MaterialTheme.colorScheme.onSurfaceVariant)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(enabled = !busy, onClick = {
                        busy = true
                        scope.launch { withContext(Dispatchers.IO) { Sync.once(context) }; busy = false; onChanged() }
                    }) { Text(if (busy) "Syncing…" else "Sync now") }
                    OutlinedButton(enabled = !busy, onClick = {
                        scope.launch { withContext(Dispatchers.IO) { Sync.signOut() }; msg = "Signed out. Your items stay on this phone."; onChanged() }
                    }) { Text("Sign out") }
                }
            } else {
                Text("Sign in with Google to keep your tasks, notes and folders the same here and on your PCs.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                Button(enabled = !busy, onClick = {
                    busy = true
                    msg = ""
                    Account.server = server
                    scope.launch {
                        msg = signIn(context as ComponentActivity)
                        busy = false
                        onChanged()
                    }
                }) { Text(if (busy) "Signing in…" else "Sign in with Google") }
                OutlinedTextField(server, { server = it }, label = { Text("Server") }, singleLine = true, modifier = Modifier.fillMaxWidth())
            }
            if (msg.isNotEmpty()) Text(msg, style = MaterialTheme.typography.bodySmall)
            HorizontalDivider()
            Text("Reminders", style = MaterialTheme.typography.titleMedium)
            Text("Reminders pop up as notifications with Done and Snooze. Changes made on a PC reach the phone within 15 minutes in the background, or straight away while Sticky is open.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            HorizontalDivider()
            Text("Sticky ${BuildConfig.VERSION_NAME}", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/** Google's account picker, then the server signs the phone in. Returns a message to show. */
suspend fun signIn(activity: ComponentActivity): String {
    val cfg = withContext(Dispatchers.IO) { Api.call("GET", "/api/auth/config", token = null) }
    if (!cfg.ok) return cfg.error()
    val clientId = cfg.json().optString("web_client_id")
    if (clientId.isEmpty()) return "Google sign-in isn't set up on the server"
    return try {
        val option = GetSignInWithGoogleOption.Builder(clientId).build()
        val res = CredentialManager.create(activity).getCredential(activity, GetCredentialRequest.Builder().addCredentialOption(option).build())
        val idToken = GoogleIdTokenCredential.createFrom(res.credential.data).idToken
        val r = withContext(Dispatchers.IO) { Sync.signInWithIdToken(idToken) }
        r.fold({ email ->
            withContext(Dispatchers.IO) { Sync.once(activity) }
            "Signed in as $email"
        }, { it.message ?: "Sign-in failed" })
    } catch (e: Exception) {
        "Sign-in didn't finish: ${e.message ?: e.javaClass.simpleName}"
    }
}

/** A newer APK on the server: its name and download address. */
fun checkUpdate(): Pair<String, String>? {
    val r = Api.call("GET", "/app/android/latest.json", token = null)
    if (!r.ok) return null
    val j = r.json()
    if (j.optInt("versionCode") <= BuildConfig.VERSION_CODE) return null
    return j.optString("versionName") to "${Account.server}/app/android/${j.optString("file")}"
}
