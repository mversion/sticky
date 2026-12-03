package com.mversion.sticky

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.MenuBook
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp

/**
 * Folders, the same as on Windows: add, rename, colour, icon, order, delete. The list lives in
 * [Account.folders] and goes to the server on the next sync; an item's folder is its `category`.
 */
object Folders {
    /** The Windows app's colours (mid tones that read on light and dark). */
    val colours = listOf(
        "Red" to "#E5534B", "Orange" to "#F0883E", "Yellow" to "#E3B341", "Green" to "#57AB5A", "Teal" to "#2FB5A8",
        "Blue" to "#539BF5", "Purple" to "#986EE2", "Pink" to "#E275AD", "Brown" to "#B08968", "Grey" to "#8B949E",
    )

    /** The Windows app's icon names, each with the closest Android icon. */
    val icons: List<Pair<String, ImageVector>> = listOf(
        "folder" to Icons.Outlined.Folder, "star" to Icons.Outlined.StarOutline, "heart" to Icons.Outlined.FavoriteBorder,
        "home" to Icons.Outlined.Home, "work" to Icons.Outlined.Work, "cart" to Icons.Outlined.ShoppingCart,
        "mail" to Icons.Outlined.Email, "phone" to Icons.Outlined.Phone, "calendar" to Icons.Outlined.CalendarToday,
        "flag" to Icons.Outlined.Flag, "idea" to Icons.Outlined.Lightbulb, "people" to Icons.Outlined.People,
        "money" to Icons.Outlined.AttachMoney, "travel" to Icons.Outlined.Flight, "car" to Icons.Outlined.DirectionsCar,
        "music" to Icons.Outlined.MusicNote, "camera" to Icons.Outlined.PhotoCamera, "code" to Icons.Outlined.Code,
        "tools" to Icons.Outlined.Build, "print" to Icons.Outlined.Print, "web" to Icons.Outlined.Public,
        "pin" to Icons.Outlined.PushPin, "urgent" to Icons.Outlined.ReportProblem, "gift" to Icons.Outlined.CardGiftcard,
        "study" to Icons.Outlined.School, "games" to Icons.Outlined.SportsEsports, "tag" to Icons.Outlined.LocalOffer,
        "private" to Icons.Outlined.Lock, "time" to Icons.Outlined.Schedule, "document" to Icons.Outlined.Description,
        "stock" to Icons.Outlined.Inventory2, "bug" to Icons.Outlined.BugReport, "coffee" to Icons.Outlined.LocalCafe,
        "marketing" to Icons.Outlined.Campaign, "health" to Icons.Outlined.LocalHospital, "exercise" to Icons.Outlined.FitnessCenter,
        "garden" to Icons.Outlined.Yard, "reports" to Icons.Outlined.Assessment, "cloud" to Icons.Outlined.Cloud,
        "power" to Icons.Outlined.Power, "video" to Icons.Outlined.Videocam, "reading" to Icons.AutoMirrored.Outlined.MenuBook,
        "fun" to Icons.Outlined.EmojiEmotions, "access" to Icons.Outlined.VpnKey, "design" to Icons.Outlined.Brush,
        "security" to Icons.Outlined.Security, "3d print" to Icons.Outlined.ViewInAr, "projects" to Icons.Outlined.AccountTree,
    )

    private val aliases = mapOf("briefcase" to "work", "shopping" to "cart", "dollar" to "money", "today" to "calendar", "book" to "reading")

    fun icon(name: String): ImageVector {
        val n = name.lowercase().let { aliases[it] ?: it }
        return icons.firstOrNull { it.first == n }?.second ?: Icons.Outlined.Folder
    }

    fun taken(name: String, except: String? = null) =
        Account.folders.any { it.name.equals(name, true) && !it.name.equals(except, true) }

    fun openCount(name: String) = Store.load().items.count { !it.done && it.category.equals(name, true) }

    fun add(name: String, color: String, icon: String): Boolean {
        val n = name.trim()
        if (n.isEmpty() || taken(n)) return false
        Account.folders = Account.folders + Folder(n, color, icon)
        return true
    }

    /** Save a folder's name and look; a new name carries its items with it. */
    fun save(old: String, name: String, color: String, icon: String): Boolean {
        val n = name.trim()
        if (n.isEmpty() || taken(n, except = old)) return false
        Account.folders = Account.folders.map { if (it.name == old) Folder(n, color, icon) else it }
        if (n != old) Store.update { d -> d.items.filter { it.category.equals(old, true) }.forEach { it.category = n } }
        return true
    }

    fun move(from: Int, to: Int) {
        val l = Account.folders.toMutableList()
        if (from !in l.indices || to !in l.indices) return
        l.add(to, l.removeAt(from))
        Account.folders = l
    }

    /** Where a deleted folder's items go: Up next, else the first folder left. */
    fun fallbackFor(name: String): String? {
        val rest = Account.folders.filter { it.name != name }
        return (rest.firstOrNull { it.name.equals("up next", true) } ?: rest.firstOrNull())?.name
    }

    /** Delete a folder; its items move to [fallbackFor]. The last folder can't go. */
    fun delete(name: String): Boolean {
        val to = fallbackFor(name) ?: return false
        Account.folders = Account.folders.filter { it.name != name }
        Store.update { d -> d.items.filter { it.category.equals(name, true) }.forEach { it.category = to } }
        return true
    }
}

/** Your folders: tap one to change it, arrows to reorder, New folder to add one. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FoldersSheet(onClose: () -> Unit, onChanged: (old: String?, new: String?) -> Unit) {
    var tick by remember { mutableIntStateOf(0) }
    val folders = remember(tick) { Account.folders }
    val counts = remember(tick) { folders.associate { it.name to Folders.openCount(it.name) } }
    var editing by remember { mutableStateOf<String?>(null) } // "" for a new one
    val muted = MaterialTheme.colorScheme.onSurfaceVariant

    ModalBottomSheet(onDismissRequest = onClose, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.padding(horizontal = 20.dp).padding(bottom = 24.dp).navigationBarsPadding().verticalScroll(rememberScrollState())) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Folders", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                TextButton(onClick = { editing = "" }) {
                    Icon(Icons.Filled.Add, null, Modifier.size(18.dp)); Spacer(Modifier.width(6.dp)); Text("New folder")
                }
            }
            Text("Tap a folder to rename it or change its colour and icon. Changes reach your PCs on the next sync.",
                style = MaterialTheme.typography.bodySmall, color = muted)
            Spacer(Modifier.height(8.dp))
            folders.forEachIndexed { n, f ->
                Row(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).clickable { editing = f.name }.padding(start = 8.dp, top = 2.dp, bottom = 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Folders.icon(f.icon), null, tint = folderColor(f.color) ?: muted)
                    Spacer(Modifier.width(14.dp))
                    Column(Modifier.weight(1f)) {
                        Text(f.name, style = MaterialTheme.typography.bodyLarge)
                        val c = counts[f.name] ?: 0
                        Text(if (c == 0) "Empty" else "$c open", style = MaterialTheme.typography.bodySmall, color = muted)
                    }
                    IconButton(enabled = n > 0, onClick = { Folders.move(n, n - 1); tick++; onChanged(null, null) }) {
                        Icon(Icons.Filled.KeyboardArrowUp, "Move ${f.name} up")
                    }
                    IconButton(enabled = n < folders.size - 1, onClick = { Folders.move(n, n + 1); tick++; onChanged(null, null) }) {
                        Icon(Icons.Filled.KeyboardArrowDown, "Move ${f.name} down")
                    }
                }
            }
        }
    }

    editing?.let { name ->
        FolderDialog(
            folder = folders.firstOrNull { it.name == name && name.isNotEmpty() },
            onClose = { editing = null },
            onChanged = { old, new -> tick++; onChanged(old, new) },
        )
    }
}

/** New folder (folder = null) or change one: name, colour, icon, delete. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun FolderDialog(folder: Folder?, onClose: () -> Unit, onChanged: (old: String?, new: String?) -> Unit) {
    var name by remember { mutableStateOf(folder?.name.orEmpty()) }
    var color by remember { mutableStateOf(folder?.color.orEmpty()) }
    var icon by remember { mutableStateOf(folder?.icon.orEmpty()) }
    var confirmDelete by remember { mutableStateOf(false) }
    val clash = name.isNotBlank() && Folders.taken(name.trim(), except = folder?.name)
    val canSave = name.isNotBlank() && !clash
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    val red = Color(0xFFE5484D)

    if (confirmDelete && folder != null) {
        val n = Folders.openCount(folder.name)
        val to = Folders.fallbackFor(folder.name)
        AlertDialog(
            onDismissRequest = { confirmDelete = false },
            title = { Text("Delete ${folder.name}?") },
            text = { Text(if (n == 0) "It's empty." else "Its $n open item${if (n == 1) "" else "s"} move to $to.") },
            confirmButton = {
                TextButton(onClick = {
                    if (Folders.delete(folder.name)) onChanged(folder.name, null)
                    onClose()
                }) { Text("Delete", color = red) }
            },
            dismissButton = { TextButton(onClick = { confirmDelete = false }) { Text("Cancel") } },
        )
        return
    }

    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(if (folder == null) "New folder" else "Edit folder") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedTextField(
                    name, { name = it }, Modifier.fillMaxWidth(), label = { Text("Name") }, singleLine = true,
                    isError = clash, supportingText = if (clash) ({ Text("There's already a folder called that") }) else null,
                )
                Text("Colour", style = MaterialTheme.typography.labelMedium, color = muted)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    val none = MaterialTheme.colorScheme.surfaceContainerHigh
                    (listOf("None" to "") + Folders.colours).forEach { (label, hex) ->
                        val sel = color.equals(hex, true)
                        Box(
                            Modifier.size(30.dp).clip(CircleShape).background(folderColor(hex) ?: none)
                                .border(if (sel) 2.dp else 0.dp, if (sel) MaterialTheme.colorScheme.onSurface else Color.Transparent, CircleShape)
                                .clickable { color = hex },
                            contentAlignment = Alignment.Center,
                        ) { if (hex.isEmpty()) Text("–", color = muted) }
                    }
                }
                Text("Icon", style = MaterialTheme.typography.labelMedium, color = muted)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    val tint = folderColor(color) ?: MaterialTheme.colorScheme.onSurface
                    Folders.icons.forEachIndexed { k, (n, v) ->
                        val sel = icon == n || (icon.isEmpty() && k == 0)
                        Box(
                            Modifier.size(38.dp).clip(RoundedCornerShape(8.dp))
                                .background(if (sel) MaterialTheme.colorScheme.primary.copy(alpha = 0.18f) else Color.Transparent)
                                .clickable { icon = if (k == 0) "" else n },
                            contentAlignment = Alignment.Center,
                        ) { Icon(v, n, Modifier.size(22.dp), tint = tint) }
                    }
                }
                if (folder != null && Account.folders.size > 1) {
                    TextButton(onClick = { confirmDelete = true }, contentPadding = PaddingValues(0.dp)) { Text("Delete folder", color = red) }
                }
            }
        },
        confirmButton = {
            TextButton(enabled = canSave, onClick = {
                val ok = if (folder == null) Folders.add(name, color, icon) else Folders.save(folder.name, name, color, icon)
                if (ok) onChanged(folder?.name, name.trim())
                onClose()
            }) { Text(if (folder == null) "Add" else "Save") }
        },
        dismissButton = { TextButton(onClick = onClose) { Text("Cancel") } },
    )
}
