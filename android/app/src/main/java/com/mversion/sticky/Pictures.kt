package com.mversion.sticky

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/**
 * Pictures in notes: files in the app's own storage named by their contents (the start of their
 * SHA-256), the same names the Windows app uses, synced through the Sticky server.
 */
object Pictures {
    private const val MAX_W = 2400
    private val tried = mutableMapOf<String, Long>()

    fun dir(c: Context) = File(c.filesDir, "images").apply { mkdirs() }
    fun file(c: Context, name: String) = File(dir(c), name)

    private fun keep(c: Context, bytes: ByteArray, ext: String): String {
        val hex = MessageDigest.getInstance("SHA-256").digest(bytes).take(12).joinToString("") { "%02x".format(it) }
        val name = "$hex.$ext"
        val f = file(c, name)
        if (!f.exists()) {
            val tmp = File(f.path + ".tmp")
            tmp.writeBytes(bytes)
            tmp.renameTo(f)
        }
        return name
    }

    /** A picture chosen on the phone. Small PNG and JPEG files go in as they are; a big or turned
     * photo is scaled to 2400 wide, the right way up, as JPEG. Returns its name. */
    fun fromUri(c: Context, uri: Uri): String? = try {
        val bytes = c.contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: return null
        val png = bytes.size > 4 && bytes[0] == 0x89.toByte() && bytes[1] == 'P'.code.toByte()
        val jpg = bytes.size > 2 && bytes[0] == 0xFF.toByte() && bytes[1] == 0xD8.toByte()
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        val turn = if (jpg) when (ExifInterface(ByteArrayInputStream(bytes)).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)) {
            ExifInterface.ORIENTATION_ROTATE_90 -> 90f
            ExifInterface.ORIENTATION_ROTATE_180 -> 180f
            ExifInterface.ORIENTATION_ROTATE_270 -> 270f
            else -> 0f
        } else 0f
        if ((png || jpg) && turn == 0f && bounds.outWidth in 1..MAX_W && bytes.size <= 3_000_000) {
            keep(c, bytes, if (png) "png" else "jpg")
        } else {
            var sample = 1
            while (bounds.outWidth / (sample * 2) >= MAX_W) sample *= 2
            var bmp = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample }) ?: return null
            if (bmp.width > MAX_W) bmp = Bitmap.createScaledBitmap(bmp, MAX_W, (bmp.height.toLong() * MAX_W / bmp.width).toInt().coerceAtLeast(1), true)
            if (turn != 0f) bmp = Bitmap.createBitmap(bmp, 0, 0, bmp.width, bmp.height, Matrix().apply { postRotate(turn) }, true)
            val out = ByteArrayOutputStream()
            if (png) bmp.compress(Bitmap.CompressFormat.PNG, 100, out) else bmp.compress(Bitmap.CompressFormat.JPEG, 85, out)
            keep(c, out.toByteArray(), if (png) "png" else "jpg")
        }
    } catch (e: Exception) {
        null
    }

    /** The picture, scaled down to about `maxW` wide, or null when it isn't on the phone yet. */
    fun bitmap(c: Context, name: String, maxW: Int = 1400): Bitmap? {
        val f = file(c, name)
        if (!f.exists()) return null
        val b = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(f.path, b)
        var sample = 1
        while (b.outWidth / (sample * 2) >= maxW) sample *= 2
        return BitmapFactory.decodeFile(f.path, BitmapFactory.Options().apply { inSampleSize = sample })
    }

    private fun http(method: String, name: String, body: ByteArray? = null): Pair<Int, ByteArray> = try {
        val c = URL("${Account.server}/api/files/$name").openConnection() as HttpURLConnection
        c.requestMethod = method
        c.connectTimeout = 15000
        c.readTimeout = 60000
        c.setRequestProperty("Authorization", "Bearer ${Account.token}")
        if (body != null) {
            c.doOutput = true
            c.setRequestProperty("Content-Type", "application/octet-stream")
            c.setFixedLengthStreamingMode(body.size)
            c.outputStream.use { it.write(body) }
        }
        val code = c.responseCode
        val bytes = if (code in 200..299) c.inputStream.use { it.readBytes() } else ByteArray(0)
        code to bytes
    } catch (e: Exception) {
        0 to ByteArray(0)
    }

    /** Send pictures added here, fetch the ones other devices added. Runs after each sync. */
    fun sync(c: Context) {
        if (!Account.signedIn) return
        val names = Store.load().items.filter { it.syncs }.flatMap { Md.pictures(it.notes) }.distinct()
        val have = Account.pictures.toMutableSet()
        val before = have.toSet()
        for (n in names) {
            val f = file(c, n)
            if (f.exists()) {
                if (n in have) continue
                val (code, _) = http("PUT", n, f.readBytes())
                if (code == 0) break // offline: next time
                if (code == 200) have.add(n)
                continue
            }
            if ((tried[n] ?: 0L) > System.currentTimeMillis() - 120_000) continue
            val (code, bytes) = http("GET", n)
            if (code == 0) break
            if (code == 200 && bytes.isNotEmpty()) {
                val tmp = File(f.path + ".part")
                tmp.writeBytes(bytes)
                tmp.renameTo(f)
                have.add(n)
            } else {
                tried[n] = System.currentTimeMillis()
            }
        }
        if (have != before) Account.pictures = have
    }
}
