package com.mversion.sticky

import android.graphics.Bitmap
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.FormatListBulleted
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.AddPhotoAlternate
import androidx.compose.material.icons.outlined.CheckBox
import androidx.compose.material.icons.outlined.CheckBoxOutlineBlank
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private data class Palette(val text: Color, val dim: Color, val faint: Color, val accent: Color, val link: Color, val codeBg: Color)

@Composable
private fun palette(): Palette {
    val cs = MaterialTheme.colorScheme
    return Palette(cs.onSurface, cs.onSurfaceVariant, cs.onSurfaceVariant.copy(alpha = 0.55f), cs.primary, Color(0xFF3B82F6), cs.surfaceContainerHighest)
}

private fun headingSize(level: Int) = when (level) { 1 -> 1.45.em; 2 -> 1.25.em; else -> 1.1.em }

/** One line's text with its styles (marks dropped when `edit` is false). */
private fun AnnotatedString.Builder.inline(body: String, pal: Palette, edit: Boolean, done: Boolean = false, dim: Boolean = false) {
    for (sp in Md.spans(body)) {
        val f = sp.fmt
        if (f.marker && !edit) continue
        val t = body.substring(sp.start, sp.end)
        val style = SpanStyle(
            color = when {
                f.marker -> pal.faint
                f.link -> pal.link
                done || dim -> pal.dim
                else -> Color.Unspecified
            },
            fontWeight = if (f.bold && !f.marker) FontWeight.SemiBold else null,
            fontStyle = if (f.italic && !f.marker) FontStyle.Italic else null,
            fontFamily = if (f.code) FontFamily.Monospace else null,
            background = if (f.code) pal.codeBg else Color.Unspecified,
            textDecoration = when {
                f.marker -> null
                f.link -> TextDecoration.Underline
                f.strike || done -> TextDecoration.LineThrough
                else -> null
            },
        )
        if (sp.url != null && !edit) {
            withLink(LinkAnnotation.Url(sp.url, TextLinkStyles(style))) { append(t) }
        } else {
            withStyle(style) { append(t) }
        }
    }
}

/** Styles the notes box's Markdown as you type; the text itself is unchanged. */
private class MdStyling(val pal: Palette) : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText {
        val out = buildAnnotatedString {
            val lines = text.text.split('\n')
            lines.forEachIndexed { n, l ->
                val p = Md.line(l)
                when (val k = p.kind) {
                    is Md.Kind.Picture, Md.Kind.Rule -> withStyle(SpanStyle(color = pal.faint, fontSize = 0.85.em)) { append(l) }
                    is Md.Kind.Heading -> withStyle(SpanStyle(fontSize = headingSize(k.level), fontWeight = FontWeight.SemiBold)) {
                        withStyle(SpanStyle(color = pal.faint)) { append(p.prefix) }
                        inline(p.body, pal, edit = true)
                    }
                    else -> {
                        withStyle(SpanStyle(color = if (k == Md.Kind.Quote) pal.faint else pal.accent)) { append(p.prefix) }
                        inline(p.body, pal, edit = true, done = k == Md.Kind.Check(true), dim = k == Md.Kind.Quote)
                    }
                }
                if (n < lines.size - 1) append('\n')
            }
        }
        return TransformedText(out, OffsetMapping.Identity)
    }
}

@Composable
private fun Picture(name: String, onOpen: (Bitmap) -> Unit) {
    val context = LocalContext.current
    // not on the phone yet: look again now and then (the next sync brings it)
    val bmp by produceState<Bitmap?>(null, name) {
        while (value == null) {
            value = withContext(Dispatchers.IO) { Pictures.bitmap(context, name) }
            if (value == null) delay(4000)
        }
    }
    val b = bmp
    if (b == null) {
        Text("Picture still to come from another device", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    } else {
        Image(
            b.asImageBitmap(), "Picture",
            Modifier.fillMaxWidth().heightIn(max = 360.dp).clip(RoundedCornerShape(8.dp)).clickable { onOpen(b) },
            contentScale = ContentScale.Fit, alignment = Alignment.CenterStart,
        )
    }
}

/** The notes, formatted. Tapping a blank part opens them for typing. */
@Composable
fun NotesView(text: String, onToggle: (Int) -> Unit, onEdit: () -> Unit) {
    val pal = palette()
    var big by remember { mutableStateOf<Bitmap?>(null) }
    val body = MaterialTheme.typography.bodyLarge
    Column(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp))
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(8.dp))
            .clickable { onEdit() }.padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        text.split('\n').forEachIndexed { n, l ->
            val p = Md.line(l)
            val pad = (p.indent * 18).dp
            when (val k = p.kind) {
                Md.Kind.Blank -> Spacer(Modifier.height(4.dp))
                is Md.Kind.Heading -> Text(buildAnnotatedString { inline(p.body, pal, false) }, style = body.copy(fontSize = body.fontSize * headingSize(k.level).value, fontWeight = FontWeight.SemiBold))
                Md.Kind.Text -> Text(buildAnnotatedString { inline(p.body, pal, false) }, style = body)
                Md.Kind.Rule -> HorizontalDivider()
                Md.Kind.Quote -> Text(
                    buildAnnotatedString { inline(p.body, pal, false, dim = true) }, style = body,
                    modifier = Modifier.drawBehind { drawLine(pal.faint, Offset(2f, 0f), Offset(2f, size.height), 6f) }.padding(start = 12.dp),
                )
                is Md.Kind.Picture -> Picture(k.name) { big = it }
                else -> Row(Modifier.padding(start = pad), verticalAlignment = Alignment.Top) {
                    when (k) {
                        is Md.Kind.Check -> Icon(
                            if (k.done) Icons.Outlined.CheckBox else Icons.Outlined.CheckBoxOutlineBlank, if (k.done) "Untick" else "Tick",
                            Modifier.padding(top = 2.dp, end = 6.dp).size(20.dp).clip(RoundedCornerShape(4.dp)).clickable { onToggle(n) },
                            tint = pal.accent,
                        )
                        is Md.Kind.Number -> Text("${k.n}${k.mark}", style = body, color = pal.accent, modifier = Modifier.padding(end = 6.dp))
                        else -> Text(if (p.indent % 2 == 1) "◦" else "•", style = body, color = pal.accent, modifier = Modifier.padding(end = 8.dp))
                    }
                    Text(buildAnnotatedString { inline(p.body, pal, false, done = k == Md.Kind.Check(true)) }, style = body)
                }
            }
        }
    }
    big?.let { b ->
        Dialog(onDismissRequest = { big = null }, properties = DialogProperties(usePlatformDefaultWidth = false)) {
            Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.92f)).clickable { big = null }, contentAlignment = Alignment.Center) {
                Image(b.asImageBitmap(), "Picture", Modifier.fillMaxWidth(), contentScale = ContentScale.Fit)
            }
        }
    }
}

/**
 * Notes on an item: formatted, or (tapped, or still empty) a box styled as you type with
 * buttons for headings, bold, italic, lists, checklists and pictures.
 */
@Composable
fun NotesEditor(value: TextFieldValue, onChange: (TextFieldValue) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val pal = palette()
    var editing by remember { mutableStateOf(value.text.isBlank()) }
    val latest by rememberUpdatedState(value)
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(10)) { uris ->
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        scope.launch {
            val names = withContext(Dispatchers.IO) { uris.mapNotNull { Pictures.fromUri(context, it) } }
            var v = latest
            var c = if (editing) v.selection.max else v.text.length
            var t = v.text
            for (n in names) {
                val (nt, nc) = Md.insertPicture(t, c, n)
                t = nt
                c = nc
            }
            v = TextFieldValue(t, TextRange(c))
            onChange(v)
            editing = false
        }
    }

    if (!editing && value.text.isNotBlank()) {
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text("Notes", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            NotesView(value.text, onToggle = { n -> onChange(value.copy(text = Md.toggleCheck(value.text, n))) }, onEdit = { editing = true })
        }
        return
    }

    fun wrap(m: String) {
        val (t, a, b) = Md.toggleWrap(value.text, value.selection.start, value.selection.end, m)
        onChange(TextFieldValue(t, TextRange(a, b)))
    }
    fun lines(s: Md.LineStyle) {
        val (t, a, b) = Md.toggleLines(value.text, value.selection.start, value.selection.end, s)
        onChange(TextFieldValue(t, TextRange(a, b)))
    }
    Column {
        Row(Modifier.horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
            IconButton({ lines(Md.LineStyle.Heading) }) { Icon(Icons.Filled.Title, "Heading") }
            IconButton({ wrap("**") }) { Icon(Icons.Filled.FormatBold, "Bold") }
            IconButton({ wrap("*") }) { Icon(Icons.Filled.FormatItalic, "Italic") }
            IconButton({ wrap("~~") }) { Icon(Icons.Filled.FormatStrikethrough, "Strike through") }
            IconButton({ lines(Md.LineStyle.Bullet) }) { Icon(Icons.AutoMirrored.Filled.FormatListBulleted, "Bullets") }
            IconButton({ lines(Md.LineStyle.Number) }) { Icon(Icons.Filled.FormatListNumbered, "Numbered list") }
            IconButton({ lines(Md.LineStyle.Check) }) { Icon(Icons.Outlined.CheckBox, "Checklist") }
            IconButton({ pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }) { Icon(Icons.Outlined.AddPhotoAlternate, "Add a picture") }
            if (value.text.isNotBlank()) TextButton({ editing = false }) { Text("Done") }
        }
        val styling = remember(pal) { MdStyling(pal) }
        OutlinedTextField(
            value,
            { nv ->
                // Enter in a list carries the list on (or ends it on an empty item)
                val old = value
                val typedEnter = nv.text.length == old.text.length + 1 && nv.selection.collapsed && nv.selection.start > 0 &&
                    nv.text[nv.selection.start - 1] == '\n' && old.selection.collapsed && old.selection.start == nv.selection.start - 1
                val next = if (typedEnter) Md.continueList(nv.text, nv.selection.start)?.let { (t, c) -> TextFieldValue(t, TextRange(c)) } else null
                onChange(next ?: nv)
            },
            Modifier.fillMaxWidth().heightIn(min = 100.dp),
            label = { Text("Notes") },
            placeholder = { Text("# heading, **bold**, - bullets, - [ ] checklist") },
            visualTransformation = styling,
        )
        val pics = Md.pictures(value.text)
        if (pics.isNotEmpty()) {
            Text("${pics.size} picture${if (pics.size == 1) "" else "s"}: tap Done to see ${if (pics.size == 1) "it" else "them"} in place", style = MaterialTheme.typography.bodySmall, color = pal.dim, modifier = Modifier.padding(top = 4.dp))
        }
    }
}
