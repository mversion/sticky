package com.mversion.sticky

import android.net.Uri
import android.text.Html
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

/** The real title of a shared link, for apps (Reddit and others) that share only the address. */
object Titles {
    private const val UA = "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36"

    private fun host(link: String) = Uri.parse(link).host?.lowercase()?.removePrefix("www.")?.removePrefix("m.")?.removePrefix("old.")

    /** The title says no more than the link: the site's name, the link itself, or nothing. */
    fun weak(title: String, link: String): Boolean {
        val t = title.trim().lowercase().removePrefix("www.")
        if (t.isEmpty() || t == "shared" || t == link.lowercase()) return true
        val h = host(link) ?: return false
        val site = h.substringBeforeLast('.').substringAfterLast('.')
        return t == h || t == site || t.replace(" ", "") == h
    }

    /** Fetch a link's title (a few seconds at most), or null. Call off the main thread. */
    fun lookup(link: String): String? = runCatching {
        var url = link
        var h = host(url) ?: return null
        // Reddit's app shares short /s/ links: follow them to the post first
        if ((h.endsWith("reddit.com") && "/s/" in url) || h == "redd.it") {
            get(url, 1)?.let { url = it.first; h = host(url) ?: h }
        }
        val enc = URLEncoder.encode(url, "UTF-8")
        val t = when {
            h.endsWith("reddit.com") -> get("https://www.reddit.com/oembed?url=$enc", 64_000)?.second?.let { JSONObject(it).optString("title") }
            h.endsWith("youtube.com") || h == "youtu.be" -> get("https://www.youtube.com/oembed?url=$enc&format=json", 64_000)?.second?.let { JSONObject(it).optString("title") }
            else -> get(url, 400_000)?.second?.let { page(it) }
        }
        t?.let { clean(it) }?.takeIf { it.isNotEmpty() && !weak(it, url) }
    }.getOrNull()

    /** og:title, then twitter:title, then <title> */
    private fun page(html: String): String? {
        for (p in listOf("og:title", "twitter:title")) {
            Regex("""<meta[^>]+(?:property|name)\s*=\s*["']$p["'][^>]*>""", RegexOption.IGNORE_CASE).find(html)?.let { m ->
                Regex("""content\s*=\s*"([^"]*)"|content\s*=\s*'([^']*)'""", RegexOption.IGNORE_CASE).find(m.value)?.let { c ->
                    return c.groupValues[1].ifEmpty { c.groupValues[2] }
                }
            }
        }
        return Regex("""<title[^>]*>([\s\S]*?)</title>""", RegexOption.IGNORE_CASE).find(html)?.groupValues?.get(1)
    }

    private fun clean(s: String): String =
        Html.fromHtml(s, Html.FROM_HTML_MODE_LEGACY).toString().replace(Regex("""\s+"""), " ").trim().let {
            if (it.length > 200) it.take(180).substringBeforeLast(' ') + "…" else it
        }

    /** GET a page (following redirects): the final address and up to `max` bytes of it */
    private fun get(url: String, max: Int): Pair<String, String>? {
        val c = URL(url).openConnection() as HttpURLConnection
        try {
            c.connectTimeout = 4000
            c.readTimeout = 4000
            c.instanceFollowRedirects = true
            c.setRequestProperty("User-Agent", UA)
            c.setRequestProperty("Accept-Language", "en")
            if (c.responseCode !in 200..299) return null
            val bytes = c.inputStream.use { s ->
                val out = java.io.ByteArrayOutputStream()
                val buf = ByteArray(8192)
                while (out.size() < max) {
                    val n = s.read(buf); if (n < 0) break; out.write(buf, 0, n)
                }
                out.toByteArray()
            }
            return c.url.toString() to String(bytes, Charsets.UTF_8)
        } finally {
            c.disconnect()
        }
    }
}
