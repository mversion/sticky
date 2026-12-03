package com.mversion.sticky

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.security.SecureRandom
import java.time.LocalDateTime
import java.time.OffsetDateTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter

/**
 * The phone's copy of your items, kept like the Windows app's items.json: every item is the same
 * JSON object, so fields the phone doesn't know about (steps, tags, repeat…) survive untouched.
 *
 * Every change goes through [update]: the items it touched get a sync id, the change time and
 * "still to send", and deleted ones are remembered so other devices drop them too.
 */
object Store {
    private val lock = Any()
    private lateinit var file: File
    private val _version = MutableStateFlow(0L)
    /** Bumps on every change, for the UI, reminders and sync to follow. */
    val version: StateFlow<Long> = _version
    /** Set by [update] (not by sync), so a change here is sent soon. */
    @Volatile var changedHere = 0L

    fun init(context: Context) {
        if (!::file.isInitialized) file = File(context.filesDir, "items.json")
    }

    fun load(): Data = synchronized(lock) {
        val o = try {
            if (file.exists()) JSONObject(file.readText()) else JSONObject()
        } catch (e: Exception) {
            file.copyTo(File(file.parentFile, "items.bad-${System.currentTimeMillis()}.json"), overwrite = true)
            JSONObject()
        }
        Data(o)
    }

    /** Change, stamp and save. */
    fun <R> update(f: (Data) -> R): R = updateWith(true, f)

    /** For sync: save what came from the server without stamping it as a change here. */
    fun <R> updateSynced(f: (Data) -> R): R = updateWith(false, f)

    private fun <R> updateWith(stamp: Boolean, f: (Data) -> R): R = synchronized(lock) {
        val d = load()
        val before = if (stamp) d.items.associate { it.id to it.json.toString() } else emptyMap()
        val uids = if (stamp) d.items.mapNotNull { it.uid.ifEmpty { null } } else emptyList()
        val r = f(d)
        if (stamp) {
            val now = System.currentTimeMillis()
            var any = false
            for (i in d.items.filter { it.syncs }) {
                if (before[i.id] != i.json.toString()) {
                    if (i.uid.isEmpty()) i.uid = newUid()
                    i.updated = maxOf(now, i.updated + 1)
                    i.dirty = true
                    any = true
                }
            }
            for (u in uids) {
                if (d.items.none { it.uid == u } && d.gone.none { it.first == u }) {
                    d.gone.add(u to now)
                    any = true
                }
            }
            if (any) changedHere = now
        }
        save(d)
        _version.value = _version.value + 1
        r
    }

    private fun save(d: Data) {
        d.json.put("saved", Time.format(OffsetDateTime.now()))
        val tmp = File(file.parentFile, "items.json.tmp")
        tmp.writeText(d.toJson().toString(1))
        tmp.renameTo(file)
    }

    fun newUid(): String {
        val b = ByteArray(16)
        SecureRandom().nextBytes(b)
        return b.joinToString("") { "%02x".format(it) }
    }
}

/** items.json, read into editable objects. */
class Data(val json: JSONObject) {
    val items: MutableList<Item> = json.optJSONArray("items")?.let { a ->
        (0 until a.length()).mapNotNull { a.optJSONObject(it) }.map { Item(it) }.toMutableList()
    } ?: mutableListOf()
    /** Deletes still to send: uid to the time it was deleted. */
    val gone: MutableList<Pair<String, Long>> = json.optJSONArray("gone")?.let { a ->
        (0 until a.length()).mapNotNull { a.optJSONObject(it) }.map { it.optString("uid") to it.optLong("at") }.toMutableList()
    } ?: mutableListOf()

    var nextId: Long
        get() = json.optLong("next_id", 1)
        set(v) { json.put("next_id", v) }

    fun get(id: Long) = items.firstOrNull { it.id == id }
    fun byUid(uid: String) = items.firstOrNull { it.uid == uid }

    /** Add a new item at the top. Returns its id. */
    fun add(item: Item): Long {
        item.id = maxOf(nextId, (items.maxOfOrNull { it.id } ?: 0) + 1)
        nextId = item.id + 1
        item.order = (items.minOfOrNull { it.order } ?: 0) - 1
        items.add(item)
        return item.id
    }

    /** Put a synced item in with the next local number, keeping its place. */
    fun insert(item: Item) {
        item.id = maxOf(nextId, (items.maxOfOrNull { it.id } ?: 0) + 1)
        nextId = item.id + 1
        items.add(item)
    }

    fun toJson(): JSONObject {
        json.put("next_id", nextId)
        json.put("items", JSONArray().apply { items.forEach { put(it.json) } })
        if (gone.isEmpty()) json.remove("gone")
        else json.put("gone", JSONArray().apply { gone.forEach { (u, at) -> put(JSONObject().put("uid", u).put("at", at)) } })
        return json
    }
}

/** One item, as the Windows app writes it. */
class Item(val json: JSONObject) {
    var id: Long
        get() = json.optLong("id")
        set(v) { json.put("id", v) }
    var text: String
        get() = json.optString("text")
        set(v) { json.put("text", v) }
    /** "task" or "note" */
    var kind: String
        get() = json.optString("kind", "task")
        set(v) { json.put("kind", v) }
    val isNote get() = kind == "note"
    var done: Boolean
        get() = json.optBoolean("done")
        set(v) { json.put("done", v) }
    var doneAt: OffsetDateTime?
        get() = Time.parse(json.optString("done_at"))
        set(v) { json.put("done_at", v?.let { Time.format(it) } ?: JSONObject.NULL) }
    val created: OffsetDateTime? get() = Time.parse(json.optString("created"))
    var due: OffsetDateTime?
        get() = Time.parse(json.optString("due"))
        set(v) { json.put("due", v?.let { Time.format(it) } ?: JSONObject.NULL) }
    var allDay: Boolean
        get() = json.optBoolean("all_day")
        set(v) { json.put("all_day", v) }
    var remind: Boolean
        get() = json.optBoolean("remind")
        set(v) { json.put("remind", v) }
    var fired: Boolean
        get() = json.optBoolean("fired")
        set(v) { json.put("fired", v) }
    var snoozedUntil: OffsetDateTime?
        get() = Time.parse(json.optString("snoozed_until"))
        set(v) { json.put("snoozed_until", v?.let { Time.format(it) } ?: JSONObject.NULL) }
    /** The repeat code ("daily", "every 2 weeks on mon"), or null */
    val repeat: String? get() = json.optString("repeat").takeIf { it.isNotEmpty() && it != "null" }
    /** "none", "low", "medium", "high" */
    var priority: String
        get() = json.optString("priority", "none")
        set(v) { json.put("priority", v) }
    var category: String
        get() = json.optString("category")
        set(v) { json.put("category", v) }
    var notes: String
        get() = json.optString("notes")
        set(v) { if (v.isEmpty()) json.remove("notes") else json.put("notes", v) }
    val detail: String get() = json.optString("detail")
    var pinned: Boolean
        get() = json.optBoolean("pinned")
        set(v) { json.put("pinned", v) }
    var order: Long
        get() = json.optLong("order")
        set(v) { json.put("order", v) }
    val source: String get() = json.optString("source")
    val tags: List<String> get() = json.optJSONArray("tags")?.let { a -> (0 until a.length()).map { a.optString(it) } } ?: emptyList()
    val stepCount: Int get() = json.optJSONArray("steps")?.length() ?: 0
    val stepsDone: Int get() = json.optJSONArray("steps")?.let { a -> (0 until a.length()).count { a.optJSONObject(it)?.optBoolean("done") == true } } ?: 0

    var uid: String
        get() = json.optString("uid")
        set(v) { json.put("uid", v) }
    var updated: Long
        get() = json.optLong("updated")
        set(v) { json.put("updated", v) }
    var dirty: Boolean
        get() = json.optBoolean("dirty")
        set(v) { if (v) json.put("dirty", true) else json.remove("dirty") }

    /** Alerts (printer, doorbell, chats) belong to the PC that showed them. */
    val syncs get() = source.isEmpty()

    /** Shows in this folder's list: its own folder, and Today also gathers anything due today. */
    fun inFolder(folder: String): Boolean =
        category.equals(folder, true) ||
            (folder.equals("today", true) && due?.toLocalDate() == OffsetDateTime.now().toLocalDate())

    /**
     * Search, the same way as the Windows app: every word typed must appear somewhere in the text,
     * notes, steps, folder, tags or alert detail. Punctuation counts as a space, so "ai pet" finds
     * "ai-pet", and "aipet" finds it too.
     */
    fun matches(query: String): Boolean {
        val words = Search.normalise(query).split(' ').filter { it.isNotEmpty() }
        if (words.isEmpty()) return true
        val steps = json.optJSONArray("steps")?.let { a -> (0 until a.length()).map { a.optJSONObject(it)?.optString("text").orEmpty() } } ?: emptyList()
        val hay = Search.normalise((listOf(text, notes, detail, category, source) + tags + steps).joinToString(" "))
        val joined = hay.replace(" ", "")
        return words.all { hay.contains(it) || joined.contains(it) }
    }

    /** When the next notification is due, if any. */
    fun alarmAt(): OffsetDateTime? {
        if (done || !remind) return null
        snoozedUntil?.let { return it }
        if (fired) return null
        return due
    }

    fun isOverdue(now: OffsetDateTime = OffsetDateTime.now()): Boolean {
        if (done) return false
        val d = due ?: return false
        return if (allDay) d.toLocalDate().isBefore(now.toLocalDate()) else d.isBefore(now)
    }

    companion object {
        /** A new item with every field the Windows app expects. */
        fun create(text: String, category: String): Item {
            val now = Time.format(OffsetDateTime.now())
            val o = JSONObject()
                .put("id", 0).put("text", text).put("kind", "task").put("done", false)
                .put("created", now).put("done_at", JSONObject.NULL).put("due", JSONObject.NULL)
                .put("all_day", false).put("remind", false).put("fired", false)
                .put("snoozed_until", JSONObject.NULL).put("repeat", JSONObject.NULL)
                .put("priority", "none").put("category", category).put("tags", JSONArray())
                .put("pinned", false).put("order", 0)
            return Item(o)
        }
    }
}

object Search {
    /** Letters and digits lowercased; everything else a single space. */
    fun normalise(s: String): String {
        val b = StringBuilder(s.length)
        for (c in s) {
            if (c.isLetterOrDigit()) b.append(c.lowercaseChar())
            else if (b.isNotEmpty() && b.last() != ' ') b.append(' ')
        }
        return b.toString().trimEnd()
    }
}

object Time {
    // seconds always written: the Windows app's reader needs them
    private val out = DateTimeFormatter.ofPattern("yyyy-MM-dd'T'HH:mm:ss.SSSXXX")
    val naive: DateTimeFormatter = DateTimeFormatter.ofPattern("yyyy-MM-dd'T'HH:mm:ss")

    fun format(t: OffsetDateTime): String = t.format(out)

    fun parse(s: String?): OffsetDateTime? {
        if (s.isNullOrEmpty() || s == "null") return null
        return try {
            OffsetDateTime.parse(s)
        } catch (e: Exception) {
            null
        }
    }

    /** A local "2026-12-01T16:00:00" (from the server's parser) as a time here. */
    fun fromNaive(s: String?): OffsetDateTime? {
        if (s.isNullOrEmpty() || s == "null") return null
        return try {
            LocalDateTime.parse(s, naive).atZone(ZoneId.systemDefault()).toOffsetDateTime()
        } catch (e: Exception) {
            null
        }
    }

    fun naiveNow(): String = LocalDateTime.now().format(naive)
    fun toNaive(t: OffsetDateTime): String = t.atZoneSameInstant(ZoneId.systemDefault()).toLocalDateTime().format(naive)
}
