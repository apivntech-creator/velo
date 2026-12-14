package vn.velo.trail.map

import android.content.Context
import android.util.LruCache
import okhttp3.Interceptor
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Protocol
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import java.io.File
import java.net.URLDecoder
import java.nio.charset.StandardCharsets

class VeloTileInterceptor(private val context: Context) : Interceptor {
    private val tileCacheDir = File(context.cacheDir, "tile_cache").apply { mkdirs() }
    private val memTiles = LruCache<String, ByteArray>(96)

    @Volatile
    var forceOffline: Boolean = false

    @Volatile
    var onNetworkStateChanged: ((offline: Boolean) -> Unit)? = null

    fun getCachedTileBytes(z: Int, x: Int, y: Int): ByteArray? {
        val key = "$z/$x/$y"
        memTiles.get(key)?.let { return it }
        readBundledSeedTile(z, x, y)?.let {
            memTiles.put(key, it)
            return it
        }
        val f = File(tileCacheDir, "$z/$x/$y.pbf")
        if (f.exists() && f.length() > 0) {
            val bytes = f.readBytes()
            memTiles.put(key, bytes)
            return bytes
        }
        return null
    }

    private fun readBundledSeedTile(z: Int, x: Int, y: Int): ByteArray? {
        if (z != 14 || x !in 13008..13010 || y !in 7212..7213) return null
        return try {
            context.assets.open("seed_tiles/$z/$x/$y.pbf").use { it.readBytes() }
        } catch (_: Throwable) {
            null
        }
    }

    override fun intercept(chain: Interceptor.Chain): Response {
        val req = chain.request()
        val url = req.url

        if (url.host == "velo.local") {
            val segs = url.pathSegments
            // 1. Local Vietnamese SDF glyph PBFs: /fonts/{fontstack}/{range}.pbf
            if (segs.size >= 3 && segs[0] == "fonts") {
                val stack = URLDecoder.decode(segs[1], StandardCharsets.UTF_8.name())
                val file = segs[2]
                val assetPath = "fonts/$stack/$file"
                return try {
                    val bytes = context.assets.open(assetPath).use { it.readBytes() }
                    Response.Builder()
                        .request(req)
                        .protocol(Protocol.HTTP_1_1)
                        .code(200)
                        .message("OK")
                        .body(bytes.toResponseBody("application/x-protobuf".toMediaType()))
                        .build()
                } catch (_: Throwable) {
                    empty204(req)
                }
            }

            // 2. Vector tiles: /tiles/{z}/{x}/{y}.pbf
            if (segs.size == 4 && segs[0] == "tiles") {
                val z = segs[1].toIntOrNull() ?: return empty204(req)
                val x = segs[2].toIntOrNull() ?: return empty204(req)
                val yStr = segs[3].removeSuffix(".pbf")
                val y = yStr.toIntOrNull() ?: return empty204(req)
                val key = "$z/$x/$y"

                // Priority 1 & 2: memory / bundled seed / disk cache
                getCachedTileBytes(z, x, y)?.let { cached ->
                    return Response.Builder()
                        .request(req)
                        .protocol(Protocol.HTTP_1_1)
                        .code(200)
                        .message("OK")
                        .body(cached.toResponseBody("application/x-protobuf".toMediaType()))
                        .build()
                }

                if (forceOffline) {
                    onNetworkStateChanged?.invoke(true)
                    return empty204(req)
                }

                // Priority 3: live OpenFreeMap snapshot tile
                val remoteUrl = "https://tiles.openfreemap.org/planet/20261122_124456_pt/$z/$x/$y.pbf"
                return try {
                    val remoteReq = req.newBuilder()
                        .url(remoteUrl)
                        .header("User-Agent", "VeloAndroid/0.5.0")
                        .build()
                    val resp = chain.proceed(remoteReq)
                    if (resp.isSuccessful) {
                        val bytes = resp.body?.bytes() ?: ByteArray(0)
                        resp.close()
                        if (bytes.isNotEmpty()) {
                            memTiles.put(key, bytes)
                            writeDiskCache(z, x, y, bytes)
                            onNetworkStateChanged?.invoke(false)
                            return Response.Builder()
                                .request(req)
                                .protocol(Protocol.HTTP_1_1)
                                .code(200)
                                .message("OK")
                                .body(bytes.toResponseBody("application/x-protobuf".toMediaType()))
                                .build()
                        }
                    } else {
                        resp.close()
                    }
                    onNetworkStateChanged?.invoke(true)
                    empty204(req)
                } catch (_: Throwable) {
                    onNetworkStateChanged?.invoke(true)
                    empty204(req)
                }
            }
        }
        return chain.proceed(req)
    }

    private fun writeDiskCache(z: Int, x: Int, y: Int, bytes: ByteArray) {
        try {
            val dir = File(tileCacheDir, "$z/$x").apply { mkdirs() }
            File(dir, "$y.pbf").writeBytes(bytes)
        } catch (_: Throwable) {
        }
    }

    private fun empty204(req: okhttp3.Request): Response {
        return Response.Builder()
            .request(req)
            .protocol(Protocol.HTTP_1_1)
            .code(204)
            .message("No Content")
            .body(ByteArray(0).toResponseBody(null))
            .build()
    }
}
