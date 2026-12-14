package vn.velo.trail.data

import android.content.Context
import android.os.StatFs
import okhttp3.OkHttpClient
import okhttp3.Request
import org.json.JSONObject
import vn.velo.trail.nativebridge.VeloNative
import java.io.File
import java.io.FileOutputStream

data class PackVerification(
    val id: String,
    val version: String,
    val bytes: Long,
    val verified: Boolean,
    val detail: String
)

class OfflinePackManager(
    private val context: Context,
    private val db: VeloDatabase
) {
    private val packsDir = File(context.filesDir, "offline_packs").apply { mkdirs() }

    /**
     * Verifies bundled assets against packs_manifest.json SHA-256 checksums.
     */
    fun verifyBundledAssets(): List<PackVerification> {
        val out = mutableListOf<PackVerification>()
        val manifestStr = context.assets.open("packs_manifest.json").bufferedReader().use { it.readText() }
        val packs = JSONObject(manifestStr).getJSONArray("packs")
        for (i in 0 until packs.length()) {
            val p = packs.getJSONObject(i)
            val id = p.getString("id")
            val path = p.getString("asset_path")
            val ver = p.getString("version")
            val expectedSha = p.getString("sha256")
            val bytes = context.assets.open(path).use { it.readBytes() }
            val actualSha = VeloNative.nativeSha256(bytes)
            val ok = actualSha.equals(expectedSha, ignoreCase = true)
            out.add(
                PackVerification(
                    id = id,
                    version = ver,
                    bytes = bytes.size.toLong(),
                    verified = ok,
                    detail = if (ok) "Đã xác thực SHA-256" else "Lỗi chữ ký gói"
                )
            )
        }
        return out
    }

    fun availableFreeBytes(): Long {
        val stat = StatFs(context.filesDir.absolutePath)
        return stat.availableBytes
    }

    /**
     * Downloads an optional regional pack with version, free-space check, SHA-256 verification, and atomic rollback.
     */
    fun installRemotePack(
        packId: String,
        version: String,
        url: String,
        expectedSha256: String,
        expectedBytes: Long
    ): Result<File> {
        if (availableFreeBytes() < expectedBytes + 20L * 1024L * 1024L) {
            return Result.failure(IllegalStateException("Không đủ dung lượng trống để tải gói ngoại tuyến"))
        }
        val target = File(packsDir, "$packId-$version.pack")
        val staging = File(packsDir, "$packId-$version.tmp")
        return try {
            val client = OkHttpClient()
            val req = Request.Builder().url(url).build()
            client.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) {
                    throw IllegalStateException("HTTP ${resp.code}")
                }
                val body = resp.body?.bytes() ?: throw IllegalStateException("Empty body")
                val sha = VeloNative.nativeSha256(body)
                if (!sha.equals(expectedSha256, ignoreCase = true)) {
                    throw IllegalStateException("SHA-256 mismatch")
                }
                FileOutputStream(staging).use { it.write(body) }
            }
            if (target.exists()) target.delete()
            if (!staging.renameTo(target)) {
                throw IllegalStateException("Atomic rename failed")
            }
            db.recordOfflinePack(packId, version, expectedSha256, target.length(), target.absolutePath)
            Result.success(target)
        } catch (t: Throwable) {
            if (staging.exists()) staging.delete()
            Result.failure(t)
        }
    }

    fun deletePack(packId: String) {
        packsDir.listFiles()?.filter { it.name.startsWith("$packId-") }?.forEach { it.delete() }
    }
}
