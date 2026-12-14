package vn.velo.trail.data

import org.json.JSONObject
import android.content.ContentResolver
import android.net.Uri
import android.provider.OpenableColumns
import vn.velo.trail.nativebridge.VeloNative
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.InputStream
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import java.util.zip.ZipFile
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min

/** A local-only, opt-in road atlas. The preview only trusts archives pinned in its APK.
 * Never extract filenames or expand the country file on disk. Call off the UI thread. */
class RoadArchive(private val directory: File) {
    data class Edition(val title: String, val size: Long, val sha256: String)
    companion object {
        val vietnam = Edition("Việt Nam · 13/12/2026", 262719909L, "ba45eb58ef90ce8832a95aaa591ef38d645f001b3700dfeacadbae58e3afa484")
        val known = listOf(vietnam)
        private const val MAX_WINDOW = 6 * 1024 * 1024
        private val gate = Any()
        private val partNames = (1..3).map { "Velo-VietNam.velo.p0$it" }
        private const val CHUNK = 90_000_000L

        private fun MessageDigest.hex() = digest().joinToString("") { "%02x".format(it.toInt() and 0xff) }

        private fun copyPart(input: InputStream, sink: FileOutputStream?, hash: MessageDigest,
                             expected: Long, progress: ((Int) -> Unit)? = null) {
            var n = 0L
            var sent = 0
            val buf = ByteArray(128 * 1024)
            while (true) {
                val read = input.read(buf)
                if (read < 0) break
                n += read
                require(read > 0 && n <= expected) { "Tệp vượt giới hạn hoặc bị lỗi." }
                hash.update(buf, 0, read)
                sink?.write(buf, 0, read)
                if (progress != null) {
                    val percent = (n * 100L / expected).toInt()
                    if (percent >= sent + 5 && percent < 100) {
                        progress(percent)
                        sent = percent
                    }
                }
            }
            require(n == expected) { "Tệp chưa đủ dữ liệu. Hãy tải lại." }
        }
    }

    private val atlas = File(directory, "roads.vr01")
    @Volatile private var verified: Edition? = null
    val installed: Boolean get() = atlas.isFile
    val title: String? get() = known.firstOrNull { it.size == atlas.length() }?.title

    /** Accept the original file or exactly three consecutive parts. Document
     * provider paths are never opened as files, persisted or used as destinations. */
    fun installDocuments(resolver: ContentResolver, uris: List<Uri>): Edition {
        require(uris.size == 1 || uris.size == 3) { "Chọn một gói đầy đủ hoặc cả ba phần .p01, .p02, .p03." }
        require(uris.distinct().size == uris.size && uris.all { it.scheme == "content" }) {
            "Tệp trùng hoặc không hợp lệ."
        }
        fun open(uri: Uri) = requireNotNull(resolver.openInputStream(uri)) { "Không mở được tệp." }
        if (uris.size == 1) return open(uris.single()).use { install(it) }
        val named = uris.associateBy { uri ->
            val col = OpenableColumns.DISPLAY_NAME
            resolver.query(uri, arrayOf(col), null, null, null)?.use { cursor ->
                val index = cursor.getColumnIndex(col)
                if (index >= 0 && cursor.moveToFirst()) cursor.getString(index) else null
            } ?: uri.lastPathSegment?.substringAfterLast('/')
        }
        require(named.keys == partNames.toSet()) { "Cần đúng ba tệp Velo-VietNam.velo.p01, .p02 và .p03." }
        return replace { out, hash ->
            for ((i, name) in partNames.withIndex()) {
                val bytes = if (i < 2) CHUNK else vietnam.size - 2 * CHUNK
                open(requireNotNull(named[name])).use { copyPart(it, out, hash, bytes) }
            }
        }
    }

    /** Copy the signed debug asset once. The existing private edition is
     * checked before reopening the asset, including after an app upgrade. */
    fun prepareEmbedded(open: () -> InputStream, progress: (Int) -> Unit): Edition = synchronized(gate) {
        if (installed && runCatching { verify() }.isSuccess) return@synchronized vietnam
        replace { out, hash ->
            open().use { copyPart(it, out, hash, vietnam.size, progress) }
        }
    }

    fun install(input: InputStream): Edition =
        replace { out, hash -> copyPart(input, out, hash, vietnam.size) }

    private fun replace(write: (FileOutputStream, MessageDigest) -> Unit): Edition = synchronized(gate) {
        check(directory.isDirectory || directory.mkdirs()) { "Không tạo được thư mục gói." }
        val stage = File(directory, "roads.partial")
        try {
            // An interrupted first run may have left a large incomplete stage.
            check(!stage.exists() || stage.delete()) { "Không dọn được tệp chưa hoàn tất." }
            check(directory.usableSpace >= vietnam.size + 24L * 1024 * 1024) { "Không đủ dung lượng trống." }
            val hash = MessageDigest.getInstance("SHA-256")
            FileOutputStream(stage).use {
                write(it, hash)
                it.fd.sync()
            }
            require(hash.hex() == vietnam.sha256 && stage.length() == vietnam.size) {
                "Sai gói hoặc gói bị hỏng. Chưa thay dữ liệu cũ."
            }
            ZipFile(stage).use { require(it.getEntry("catalog.json") != null) }
            Files.move(stage.toPath(), atlas.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
            verified = vietnam
            vietnam
        } finally {
            stage.delete()
        }
    }

    fun remove(): Boolean = synchronized(gate) {
        verified = null
        !installed || atlas.delete()
    }

    private fun verify() {
        val expected = known.singleOrNull { it.size == atlas.length() }
        requireNotNull(expected) { "Thiếu gói đường hoặc gói không khớp phiên bản." }
        if (verified != expected) {
            val hash = MessageDigest.getInstance("SHA-256")
            atlas.inputStream().use { copyPart(it, null, hash, expected.size) }
            require(hash.hex() == expected.sha256) { "Gói đường bị hỏng, hãy nhập lại." }
            verified = expected
        }
    }

    /** One bounded detour attempt. Never move either endpoint, change mode,
     * increase snap tolerance, retry a bad input, or expand a dense window. */
    fun route(mode: String, a: Pair<Double,Double>, b: Pair<Double,Double>): String {
        fun query(wider: Boolean): String {
            val bytes = window(a, b, wider = wider)
            return VeloNative.nativeRegional(mode, bytes, a.first, a.second, b.first, b.second, 0.0)
        }
        val first = query(false)
        if (JSONObject(first).optString("error_code") != "unreachable") return first
        return try {
            val retry = query(true)
            if (JSONObject(retry).optBoolean("ok", false)) retry else first
        } catch (_: IllegalArgumentException) {
            // The optional wider crop exceeds the local memory/cell budget.
            first
        }
    }

    /** Only inflate local cells. Absent cells are empty within the pinned sparse atlas.
     * A rejected or oversized query must never fall through to unrelated pilot data. */
    fun window(a: Pair<Double, Double>, b: Pair<Double, Double>, zoom: Double = 0.0, wider: Boolean = false): ByteArray =
        synchronized(gate) {
            require(!VeloNative.nativeDisplayOnly(a.first, a.second) && !VeloNative.nativeDisplayOnly(b.first, b.second)) {
                "Quần đảo chỉ có bản đồ tổng quan. Chưa hỗ trợ chỉ đường đi bộ hoặc xe đạp."
            }
            verify()
            require(listOf(a,b).all { it.first in 4.0..25.0 && it.second in 99.0..119.0 }) { "Ngoài vùng dữ liệu." }
            val pad = if (zoom > 0.0) (0.020 * Math.pow(2.0, 14.0 - zoom)).coerceIn(0.0018,0.025) + 0.012
                      else if (wider) 0.050 else 0.016
            fun span(x: Double, y: Double) =
                floor((min(x,y)-pad)*40).toInt()..floor((max(x,y)+pad)*40).toInt()
            val xs = span(a.second,b.second)
            val ys = span(a.first,b.first)
            require(xs.count()*ys.count() <= 64 && xs.count() <= 12 && ys.count() <= 12) {
                "Tuyến vượt giới hạn xử lý cục bộ. Hãy chọn chặng ngắn hơn."
            }
            ZipFile(atlas).use { zip ->
                val parts = xs.flatMap { x -> ys.mapNotNull { y -> zip.getEntry("roads/$x"+"_$y") } }
                val total = parts.sumOf { it.size + 4L }
                require(parts.isNotEmpty()) { "Chưa có đường trong vùng này." }
                val limit = if (wider) MAX_WINDOW / 2 else MAX_WINDOW
                require(total in 1L..limit.toLong() && parts.all { it.size in 9L..MAX_WINDOW.toLong() }) {
                    "Khu vực quá dày, hãy chọn chặng ngắn hơn."
                }
                val data = ByteArrayOutputStream(total.toInt())
                for (part in parts) {
                    repeat(4) { data.write((part.size shr (it*8)).toInt() and 0xff) }
                    zip.getInputStream(part).use { check(it.copyTo(data) == part.size) }
                }
                data.toByteArray()
            }
        }
}
