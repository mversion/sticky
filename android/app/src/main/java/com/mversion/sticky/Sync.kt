package com.mversion.sticky

import android.content.Context
import android.os.Build
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONArray
import org.json.JSONObject

/**
 * The same sync as the Windows app: send items changed here (and deletes, and folder changes),
 * get back what changed elsewhere since the last sync. Newest change to an item wins.
 */
object Sync {
    private val mutex = Mutex()

    val device: String get() = "${Build.MANUFACTURER} ${Build.MODEL}".trim()

    /** Sign in with a Google ID token (from Credential Manager). */
    fun signInWithIdToken(idToken: String): Result<String> {
        val r = Api.call("POST", "/api/auth/idtoken", JSONObject().put("id_token", idToken).put("device", device), token = null)
        if (!r.ok) return Result.failure(Exception(r.error()))
        val j = r.json()
        Account.token = j.optString("token")
        Account.email = j.optString("email")
        Account.seq = 0
        Account.foldersSeen = JSONObject()
        Account.state = "ok"
        Account.detail = "Signed in, first sync next"
        Account.syncedAt = 0
        // everything here goes up and merges with what's there
        Store.updateSynced { d ->
            val now = System.currentTimeMillis()
            for (i in d.items.filter { it.syncs }) {
                if (i.uid.isEmpty()) i.uid = Store.newUid()
                if (i.updated == 0L) i.updated = now
                i.dirty = true
            }
        }
        return Result.success(Account.email)
    }

    fun signOut() {
        if (Account.signedIn) Api.call("POST", "/api/auth/signout", JSONObject())
        Account.signOut()
    }

    private fun folderDocs(): LinkedHashMap<String, JSONObject> {
        val m = LinkedHashMap<String, JSONObject>()
        Account.folders.forEachIndexed { n, f ->
            m[f.name.lowercase()] = JSONObject().put("name", f.name).put("order", n).put("color", f.color).put("icon", f.icon)
        }
        return m
    }

    private fun same(a: JSONObject?, b: JSONObject?): Boolean =
        a != null && b != null && a.optString("name") == b.optString("name") && a.optLong("order") == b.optLong("order") &&
            a.optString("color") == b.optString("color") && a.optString("icon") == b.optString("icon")

    /** One round. Returns (sent, received). */
    suspend fun once(context: Context): Result<Pair<Int, Int>> = mutex.withLock {
        if (!Account.signedIn) return Result.failure(Exception("Not signed in"))
        // items from before sign-in get their id now
        if (Store.load().items.any { it.syncs && it.uid.isEmpty() }) {
            Store.updateSynced { d ->
                val now = System.currentTimeMillis()
                d.items.filter { it.syncs && it.uid.isEmpty() }.forEach { it.uid = Store.newUid(); it.updated = maxOf(it.updated, now); it.dirty = true }
            }
        }
        val data = Store.load()
        val changes = JSONArray()
        val sentItems = mutableListOf<Pair<String, Long>>()
        for (i in data.items.filter { it.syncs && it.dirty && it.uid.isNotEmpty() }) {
            val doc = JSONObject(i.json.toString()).apply { remove("id"); remove("dirty") }
            changes.put(JSONObject().put("uid", i.uid).put("kind", "item").put("updated", i.updated).put("deleted", false).put("data", doc))
            sentItems.add(i.uid to i.updated)
        }
        val sentGone = data.gone.toList()
        for ((uid, at) in sentGone) changes.put(JSONObject().put("uid", uid).put("kind", "item").put("updated", at).put("deleted", true))

        val seen = Account.foldersSeen
        val now = folderDocs()
        val at = System.currentTimeMillis()
        val foldersSent = mutableMapOf<String, JSONObject?>()
        // the first sync only takes the account's folders (the phone's are just the defaults)
        val first = Account.syncedAt == 0L
        for ((k, v) in now.filter { !first }) {
            if (!same(seen.optJSONObject(k), v)) {
                changes.put(JSONObject().put("uid", "folder:$k").put("kind", "folder").put("updated", at).put("data", v))
                foldersSent[k] = v
            }
        }
        for (k in seen.keys()) {
            if (!first && !now.containsKey(k)) {
                changes.put(JSONObject().put("uid", "folder:$k").put("kind", "folder").put("updated", at).put("deleted", true))
                foldersSent[k] = null
            }
        }

        val r = Api.call("POST", "/api/sync", JSONObject().put("since", Account.seq).put("changes", changes))
        if (!r.ok) {
            Account.state = "error"
            Account.detail = r.error()
            if (r.code == 401) Account.detail = "Signed out on the server: sign in again"
            return Result.failure(Exception(Account.detail))
        }
        val reply = r.json()
        val recs = reply.optJSONArray("changes") ?: JSONArray()
        val foldersIn = mutableMapOf<String, JSONObject?>()

        val received = Store.updateSynced { d ->
            for (i in d.items) if (i.dirty && sentItems.any { it.first == i.uid && it.second == i.updated }) i.dirty = false
            d.gone.removeAll { g -> sentGone.any { it == g } }
            var n = 0
            for (x in 0 until recs.length()) {
                val rec = recs.optJSONObject(x) ?: continue
                val uid = rec.optString("uid")
                val updated = rec.optLong("updated")
                val deleted = rec.optBoolean("deleted")
                if (rec.optString("kind") == "folder") {
                    val k = uid.removePrefix("folder:")
                    if (updated == at && foldersSent.containsKey(k)) continue // our own change back
                    foldersIn[k] = if (deleted) null else rec.optJSONObject("data")
                    continue
                }
                if (uid.isEmpty()) continue
                val local = d.byUid(uid)
                if (local != null && local.dirty && local.updated > updated) continue // newer here, not sent yet
                if (deleted) {
                    if (local != null) { d.items.remove(local); n++ }
                    d.gone.removeAll { it.first == uid }
                    continue
                }
                if (local == null && d.gone.any { it.first == uid && it.second >= updated }) continue // deleted here since
                val doc = rec.optJSONObject("data") ?: continue
                doc.put("uid", uid).put("updated", updated)
                doc.remove("dirty")
                val item = Item(doc)
                if (local != null) {
                    item.id = local.id
                    val same = JSONObject(local.json.toString()).apply { remove("dirty") }.toString() == doc.toString()
                    d.items[d.items.indexOf(local)] = item
                    if (!same) n++
                } else {
                    d.insert(item)
                    n++
                }
            }
            n
        }

        // folders
        for ((k, v) in foldersSent + foldersIn) if (v == null) seen.remove(k) else seen.put(k, v)
        if (foldersIn.isNotEmpty()) {
            // first sync: the account's folders replace the phone's defaults
            val m = if (first) LinkedHashMap() else folderDocs()
            for ((k, v) in foldersIn) if (v == null) m.remove(k) else m[k] = v
            val list = m.values.sortedWith(compareBy<JSONObject>({ it.optLong("order") }, { it.optString("name") }))
            Account.folders = list.map { Folder(it.optString("name"), it.optString("color"), it.optString("icon")) }.filter { it.name.isNotEmpty() }
        }
        Account.foldersSeen = seen
        Account.seq = reply.optLong("seq", Account.seq)
        val sent = changes.length()
        val got = received + foldersIn.size
        Account.state = "ok"
        Account.detail = when {
            sent == 0 && got == 0 -> "Up to date"
            got == 0 -> "Sent $sent change${if (sent == 1) "" else "s"}"
            sent == 0 -> "Got $got change${if (got == 1) "" else "s"}"
            else -> "Sent $sent, got $got"
        }
        Account.syncedAt = System.currentTimeMillis()
        Pictures.sync(context)
        Reminders.schedule(context)
        Result.success(sent to got)
    }
}
