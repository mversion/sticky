package com.mversion.sticky

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL

/** Who's signed in, the folder list and how far this phone has synced (app-private storage). */
object Account {
    private lateinit var p: SharedPreferences

    fun init(context: Context) {
        if (!::p.isInitialized) p = context.getSharedPreferences("sticky", Context.MODE_PRIVATE)
    }

    var server: String
        get() = p.getString("server", null)?.ifBlank { null } ?: BuildConfig.SERVER
        set(v) = p.edit().putString("server", v.trim().trimEnd('/')).apply()
    var email: String
        get() = p.getString("email", "") ?: ""
        set(v) = p.edit().putString("email", v).apply()
    var token: String
        get() = p.getString("token", "") ?: ""
        set(v) = p.edit().putString("token", v).apply()
    val signedIn get() = token.isNotEmpty()
    /** The folder the last shared item went to; the share sheet starts there next time. */
    var shareFolder: String?
        get() = p.getString("share_folder", null)?.ifBlank { null }
        set(v) = p.edit().putString("share_folder", v ?: "").apply()
    var seq: Long
        get() = p.getLong("seq", 0)
        set(v) = p.edit().putLong("seq", v).apply()
    /** Each folder as last synced: lower-case name to its record */
    var foldersSeen: JSONObject
        get() = JSONObject(p.getString("folders_seen", "{}") ?: "{}")
        set(v) = p.edit().putString("folders_seen", v.toString()).apply()
    /** "ok", "error", "off" and what happened */
    var state: String
        get() = p.getString("state", "off") ?: "off"
        set(v) = p.edit().putString("state", v).apply()
    var detail: String
        get() = p.getString("detail", "") ?: ""
        set(v) = p.edit().putString("detail", v).apply()
    /** Note pictures the server has (sent from here or fetched from it) */
    var pictures: Set<String>
        get() = p.getStringSet("pictures", emptySet())?.toSet() ?: emptySet()
        set(v) = p.edit().putStringSet("pictures", v).apply()
    var syncedAt: Long
        get() = p.getLong("synced_at", 0)
        set(v) = p.edit().putLong("synced_at", v).apply()

    /** Your folders, in order: name, colour and icon (as on Windows). */
    var folders: List<Folder>
        get() {
            val a = JSONArray(p.getString("folders", null) ?: DEFAULT_FOLDERS)
            return (0 until a.length()).mapNotNull { a.optJSONObject(it) }.map { Folder(it.optString("name"), it.optString("color"), it.optString("icon")) }
        }
        set(v) {
            p.edit().putString("folders", JSONArray().apply { v.forEach { put(JSONObject().put("name", it.name).put("color", it.color).put("icon", it.icon)) } }.toString()).apply()
            Store.changedHere = System.currentTimeMillis()
        }

    fun signOut() {
        p.edit().remove("token").remove("email").putLong("seq", 0).putString("folders_seen", "{}").putLong("synced_at", 0).remove("pictures")
            .putString("state", "off").putString("detail", "Signed out").apply()
    }

    private const val DEFAULT_FOLDERS = """[{"name":"Up next"},{"name":"Today"},{"name":"Later"},{"name":"Someday"}]"""
}

data class Folder(val name: String, val color: String = "", val icon: String = "")

/** Plain HTTPS to the Sticky server. */
object Api {
    class Reply(val code: Int, val body: String) {
        val ok get() = code in 200..299
        fun json(): JSONObject = try { JSONObject(body) } catch (e: Exception) { JSONObject() }
        /** The server's message, or a plain description of the failure. */
        fun error(): String = json().optString("error").ifEmpty {
            when (code) {
                0 -> "Can't reach the Sticky server"
                in 502..504, 530 -> "The Sticky server isn't reachable right now"
                else -> "The Sticky server said HTTP $code"
            }
        }
    }

    fun call(method: String, path: String, body: JSONObject? = null, token: String? = Account.token.ifEmpty { null }, server: String = Account.server): Reply {
        return try {
            val c = URL(server + path).openConnection() as HttpURLConnection
            c.requestMethod = method
            c.connectTimeout = 15000
            c.readTimeout = 30000
            if (token != null) c.setRequestProperty("Authorization", "Bearer $token")
            if (body != null) {
                c.doOutput = true
                c.setRequestProperty("Content-Type", "application/json")
                c.outputStream.use { it.write(body.toString().toByteArray()) }
            }
            val code = c.responseCode
            val text = (if (code in 200..299) c.inputStream else c.errorStream)?.bufferedReader()?.use { it.readText() } ?: ""
            Reply(code, text)
        } catch (e: Exception) {
            Reply(0, "")
        }
    }
}
