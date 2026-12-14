package vn.velo.trail

import android.app.Application
import okhttp3.OkHttpClient
import org.maplibre.android.MapLibre
import org.maplibre.android.module.http.HttpRequestUtil
import vn.velo.trail.map.VeloTileInterceptor
import vn.velo.trail.nativebridge.VeloNative
import java.util.concurrent.TimeUnit

open class VeloApp : Application() {
    lateinit var tileInterceptor: VeloTileInterceptor
        private set

    override fun onCreate() {
        super.onCreate()
        VeloNative.ensureLoaded()

        tileInterceptor = VeloTileInterceptor(this)
        configureRenderer()

        val islandsJson = assets.open("data/vn_islands.geojson").bufferedReader().use { it.readText() }
        val citiesJson = assets.open("data/vn_cities.geojson").bufferedReader().use { it.readText() }
        val hanoiSearchJson = assets.open("data/hanoi_search.json").bufferedReader().use { it.readText() }
        val graphBytes = assets.open("routing/hanoi_pilot.velograph").use { it.readBytes() }
        VeloNative.nativeInit(islandsJson, citiesJson, hanoiSearchJson, graphBytes)
    }

    protected open fun configureRenderer() {
        MapLibre.getInstance(this)

        val okClient = OkHttpClient.Builder()
            .addInterceptor(tileInterceptor)
            .connectTimeout(8, TimeUnit.SECONDS)
            .readTimeout(12, TimeUnit.SECONDS)
            .build()
        HttpRequestUtil.setOkHttpClient(okClient)
    }
}
