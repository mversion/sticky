package com.mversion.sticky

import org.json.JSONArray
import org.json.JSONObject
import java.time.OffsetDateTime

/** What you can do to items, shared by the screens and the notification buttons. */
object Actions {
    /** What typed text turns into (from the server's copy of the Windows parser). */
    data class Parsed(
        val text: String,
        val kind: String = "task",
        val due: OffsetDateTime? = null,
        val allDay: Boolean = false,
        val remind: Boolean = false,
        val priority: String = "none",
        val category: String? = null,
        val tags: List<String> = emptyList(),
        val repeat: String? = null,
        val repeatLabel: String? = null,
        /** False when the server couldn't be asked: the text is taken as it is */
        val understood: Boolean = true,
    )

    /** Ask the server what the text means. Falls back to plain text (offline, signed out). */
    fun parse(text: String): Parsed {
        val plain = Parsed(text.trim(), understood = false)
        if (!Account.signedIn || text.isBlank()) return plain
        val body = JSONObject().put("text", text).put("now", Time.naiveNow())
            .put("categories", JSONArray(Account.folders.map { it.name })).put("remind_when_timed", true).put("default_time", "09:00")
        val r = Api.call("POST", "/api/parse", body)
        if (!r.ok) return plain
        val j = r.json()
        return Parsed(
            text = j.optString("text").ifEmpty { text.trim() },
            kind = j.optString("kind", "task"),
            due = Time.fromNaive(j.optString("due")),
            allDay = j.optBoolean("all_day"),
            remind = j.optBoolean("remind"),
            priority = j.optString("priority", "none"),
            category = j.optString("category").takeIf { it.isNotEmpty() && it != "null" },
            tags = j.optJSONArray("tags")?.let { a -> (0 until a.length()).map { a.optString(it) } } ?: emptyList(),
            repeat = j.optString("repeat").takeIf { it.isNotEmpty() && it != "null" },
            repeatLabel = j.optString("repeat_label").takeIf { it.isNotEmpty() && it != "null" },
        )
    }

    /** Add what was typed. `folder` is the folder on screen, used when the text names none. */
    fun add(p: Parsed, folder: String?, notes: String = ""): Long {
        val folders = Account.folders.map { it.name }
        val today = folders.firstOrNull { it.equals("today", true) }
        val due = p.due
        // a #folder typed in the text, else the folder on screen, else Today when it's due today
        val category = p.category
            ?: folder
            ?: if (due != null && today != null && due.toLocalDate() == OffsetDateTime.now().toLocalDate()) today else null
            ?: folders.firstOrNull { it.equals("up next", true) }
            ?: folders.firstOrNull() ?: "Up next"
        val item = Item.create(p.text, category)
        item.kind = p.kind
        item.due = due
        item.allDay = p.allDay
        item.remind = p.remind
        item.priority = p.priority
        if (notes.isNotEmpty()) item.notes = notes
        if (p.tags.isNotEmpty()) item.json.put("tags", JSONArray(p.tags))
        p.repeat?.let { item.json.put("repeat", it) }
        return Store.update { it.add(item) }
    }

    /**
     * Tick off (or reopen). A repeating item moves on to its next time instead, worked out by the
     * server; offline it's just ticked.
     */
    fun setDone(id: Long, done: Boolean) {
        val item = Store.load().get(id) ?: return
        val rep = item.repeat
        val due = item.due
        if (done && rep != null && due != null && Account.signedIn) {
            val r = Api.call("POST", "/api/next", JSONObject().put("repeat", rep).put("due", Time.toNaive(due)).put("now", Time.naiveNow()))
            val next = if (r.ok) Time.fromNaive(r.json().optString("due")) else null
            if (next != null) {
                Store.update { d ->
                    d.get(id)?.let {
                        it.due = next
                        it.fired = false
                        it.snoozedUntil = null
                        it.json.optJSONArray("steps")?.let { a -> for (n in 0 until a.length()) a.optJSONObject(n)?.put("done", false) }
                    }
                }
                return
            }
        }
        Store.update { d ->
            d.get(id)?.let {
                it.done = done
                it.doneAt = if (done) OffsetDateTime.now() else null
                if (done) it.snoozedUntil = null
            }
        }
    }

    fun snooze(id: Long, minutes: Long) = Store.update { d -> d.get(id)?.snoozedUntil = OffsetDateTime.now().plusMinutes(minutes) }

    /** The notification was shown. */
    fun fired(id: Long) = Store.update { d -> d.get(id)?.let { it.fired = true; it.snoozedUntil = null } }

    fun delete(id: Long) = Store.update { d -> d.items.removeAll { it.id == id } }

    fun edit(id: Long, f: (Item) -> Unit) = Store.update { d -> d.get(id)?.let(f) }

    /** Plain words for a due time: "4:00 pm", "Tomorrow 9:00 am", "Fri 26 Dec". */
    fun describe(t: OffsetDateTime, allDay: Boolean): String {
        val now = OffsetDateTime.now()
        val days = java.time.temporal.ChronoUnit.DAYS.between(now.toLocalDate(), t.toLocalDate())
        val time = t.format(java.time.format.DateTimeFormatter.ofPattern("h:mm a")).lowercase()
        val day = when (days) {
            0L -> "Today"
            1L -> "Tomorrow"
            -1L -> "Yesterday"
            in 2..6 -> t.format(java.time.format.DateTimeFormatter.ofPattern("EEEE"))
            else -> if (t.year == now.year) t.format(java.time.format.DateTimeFormatter.ofPattern("EEE d MMM")) else t.format(java.time.format.DateTimeFormatter.ofPattern("d MMM yyyy"))
        }
        return when {
            allDay -> day
            days == 0L -> time
            else -> "$day $time"
        }
    }
}
