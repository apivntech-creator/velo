package vn.velo.trail

import android.app.Activity
import android.content.ClipData
import android.content.Intent
import android.net.Uri
import android.os.Looper
import android.view.View
import android.widget.TextView
import android.view.ViewGroup
import android.widget.EditText
import android.widget.ListView
import androidx.core.view.descendants
import org.robolectric.shadows.ShadowToast
import androidx.appcompat.app.AlertDialog
import org.junit.Assert.*
import vn.velo.trail.map.VeloStyleBuilder
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowDialog
import org.robolectric.RobolectricTestRunner
import vn.velo.trail.data.RoadArchive
import vn.velo.trail.nativebridge.VeloNative
import vn.velo.trail.ui.MainActivity
import java.io.File

/** Android resource/UI and native-host integration, not GPU/device coverage. */
class AtlasTestApp : VeloApp() {
    override fun configureRenderer() { /* Canvas fallback for host JVM */ }
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[35], application=AtlasTestApp::class)
class RegionalUiTest {
    private val main = shadowOf(Looper.getMainLooper())
    private fun await(condition: () -> Boolean) {
        repeat(900) {
            main.idle()
            if (condition()) return
            Thread.sleep(20)
        }
        fail("UI did not transition")
    }
    private fun select(index: Int) {
        main.idle()
        val list = (ShadowDialog.getLatestDialog() as AlertDialog).listView
        list.performItemClick(list.adapter.getView(index, null, list), index, index.toLong())
        main.idle()
    }

    @Test fun importRouteSwitchAndRejectInvalidReplacement() {
        val file = File(requireNotNull(System.getenv("VELO_TEST_ARCHIVE")))
        val application = RuntimeEnvironment.getApplication()
        val intent = Intent(application, MainActivity::class.java)
            .putExtra(MainActivity.EXTRA_FORCE_FALLBACK, true)
        val owner = Robolectric.buildActivity(MainActivity::class.java, intent).setup()
        val activity = owner.get()
        val store = RoadArchive(File(activity.filesDir, "regional"))
        // Both variants should work on first launch without a network.
        val bundled = java.lang.Boolean.getBoolean("velo.expectEmbedded")
        assertEquals(bundled, activity.assets.list("regional")?.contains("Velo-VietNam.velo") == true)
        if (bundled) {
            await {
                store.installed && !activity.findViewById<TextView>(R.id.txtStatusPill).text.contains("Đang mở")
            }
            assertEquals(RoadArchive.vietnam, store.prepareEmbedded({ error("unexpected second install") }) {})
            assertNull(shadowOf(activity).nextStartedActivityForResult)
        } else assertFalse(store.installed)
        val camera = requireNotNull(activity.mapController.fallbackView)
        val style = org.json.JSONObject(VeloStyleBuilder(activity).buildStyleJson(false, false))
        assertTrue(style.getJSONObject("sources").has(VeloStyleBuilder.SRC_OFFLINE_ROADS))
        val layerIds = style.getJSONArray("layers").let { list ->
            List(list.length()) { list.getJSONObject(it).getString("id") }
        }
        assertTrue(layerIds.containsAll(listOf("vn-island-points", "vn-archipelago-labels")))
        fun checkIsland(query: String, name: String, lat: Double, lon: Double, zoom: Double) {
            activity.findViewById<View>(R.id.btnSearchBar).performClick()
            main.idle()
            val dialog = ShadowDialog.getLatestDialog() as AlertDialog
            val root = dialog.window!!.decorView as ViewGroup
            root.descendants.filterIsInstance<EditText>().first().setText(query)
            main.idle()
            val list = root.descendants.filterIsInstance<ListView>().first()
            assertTrue(list.adapter.count > 0)
            assertTrue(list.adapter.getItem(0).toString().contains("Quần đảo $name"))
            list.performItemClick(list.adapter.getView(0, null, list), 0, 0L)
            main.idle()
            assertEquals(lat, camera.centerLat, 1e-7)
            assertEquals(lon, camera.centerLon, 1e-7)
            assertEquals(zoom, camera.zoom, 1e-7)
            assertTrue(ShadowToast.getTextOfLatestToast().toString().contains("Chưa hỗ trợ"))
        }
        for (query in listOf("Hoàng Sa", "hoang sa")) {
            checkIsland(query, "Hoàng Sa", 16.5, 112.0, 8.0)
        }
        for (query in listOf("Trường Sa", "truong sa")) {
            checkIsland(query, "Trường Sa", 9.8, 114.0, 6.6)
        }
        if (bundled) {
            activity.findViewById<View>(R.id.btnLayers).performClick()
            select(3)
            val info = ShadowDialog.getLatestDialog() as AlertDialog
            assertFalse(info.getButton(AlertDialog.BUTTON_POSITIVE).isShown)
            info.dismiss()
        } else {
            activity.findViewById<View>(R.id.btnLayers).performClick()
            select(3)
            (ShadowDialog.getLatestDialog() as AlertDialog).getButton(AlertDialog.BUTTON_POSITIVE).performClick()
            main.idle()
            val pick = shadowOf(activity).nextStartedActivityForResult.intent
            assertEquals(Intent.ACTION_OPEN_DOCUMENT, pick.action)
            assertTrue(pick.getBooleanExtra(Intent.EXTRA_ALLOW_MULTIPLE, false))
            val resolver = activity.contentResolver
            val parts = listOf(3, 1, 2).map { Uri.parse("content://qa/Velo-VietNam.velo.p0$it") }
            fun registerParts(corruptFirst: Boolean = false) {
                for (i in 1..3) {
                    val part = Uri.parse("content://qa/Velo-VietNam.velo.p0$i")
                    val bytes = object : java.io.FilterInputStream(file.inputStream()) {
                        var remaining = if (i < 3) 90_000_000 else 82_719_909
                        init { require(super.skip((i - 1) * 90_000_000L) == (i - 1) * 90_000_000L) }
                        override fun read(buf: ByteArray, offset: Int, length: Int): Int {
                            if (remaining <= 0) return -1
                            val n = super.read(buf, offset, minOf(length, remaining))
                            if (i == 1 && corruptFirst && remaining == 90_000_000 && n > 0) {
                                buf[offset] = (buf[offset].toInt() xor 1).toByte()
                            }
                            remaining -= n
                            return n
                        }
                    }
                    shadowOf(resolver).registerInputStream(part, bytes)
                }
            }
            registerParts()
            val selection = ClipData.newRawUri("atlas", parts[0]).apply {
                addItem(ClipData.Item(parts[1]))
                addItem(ClipData.Item(parts[2]))
            }
            shadowOf(activity).receiveResult(pick, Activity.RESULT_OK, Intent().apply { clipData = selection })
            await { store.installed }
            val single = Uri.parse("content://qa/Velo-VietNam.velo")
            shadowOf(resolver).registerInputStream(single, file.inputStream())
            assertEquals(RoadArchive.vietnam, store.installDocuments(resolver, listOf(single)))
            assertTrue(runCatching { store.installDocuments(resolver, parts.take(2)) }.isFailure)
            assertTrue(runCatching { store.installDocuments(resolver, listOf(parts[0], parts[1], parts[1])) }.isFailure)
            assertTrue(runCatching { store.installDocuments(resolver, parts.take(2) + single) }.isFailure)
            registerParts(corruptFirst = true)
            assertTrue(runCatching { store.installDocuments(resolver, parts) }.isFailure)
            assertFalse(File(activity.filesDir, "regional/roads.partial").exists())
            val reloaded = RoadArchive(File(activity.filesDir, "regional"))
            assertTrue(reloaded.window(20.6546375 to 105.0791097, 20.6665644 to 105.084391).isNotEmpty())
        }
        val start = 20.6546375 to 105.0791097
        val end = 20.6665644 to 105.084391
        checkIsland("quan dao hoang sa", "Hoàng Sa", 16.5, 112.0, 8.0)
        checkIsland("quần đảo trường sa", "Trường Sa", 9.8, 114.0, 6.6)
        for (point in listOf(16.5 to 112.0, 9.8 to 114.0, 11.43 to 114.33)) {
            assertTrue(VeloNative.nativeDisplayOnly(point.first, point.second))
            assertTrue(runCatching { store.window(point, point) }.isFailure)
            camera.onRoadLongPress!!.invoke(point.first, point.second)
            assertTrue(ShadowToast.getTextOfLatestToast().toString().contains("Chưa hỗ trợ"))
            for (mode in listOf("walk", "bike")) {
                val error = VeloNative.nativeRegional(mode, byteArrayOf(), 16.05, 108.22,
                    point.first, point.second, 0.0)
                assertEquals("overview_only", org.json.JSONObject(error).getString("error"))
            }
        }
        activity.mapController.flyTo(start.first, start.second, 16.0)
        main.idleFor(300, java.util.concurrent.TimeUnit.MILLISECONDS)
        await { activity.mapController.fallbackView?.offlineLines?.isNotEmpty() == true }
        val line = activity.findViewById<TextView>(R.id.txtRouteSummary)
        val card = activity.findViewById<View>(R.id.routeCard)
        fun choose(point: Pair<Double,Double>, choice: Int) {
            activity.mapController.fallbackView!!.onRoadLongPress!!.invoke(point.first, point.second)
            select(choice)
        }
        choose(start,0)
        choose(end,1)
        await { card.visibility == View.VISIBLE && line.text.contains("Đi bộ") }
        activity.findViewById<View>(R.id.btnBike).performClick()
        await { card.visibility == View.VISIBLE && line.text.contains("Xe đạp") }
        activity.findViewById<View>(R.id.btnStartNav).performClick()
        main.idle()
        assertNotEquals(View.VISIBLE,activity.findViewById<View>(R.id.maneuverBanner).visibility)
        val before = store.title
        assertTrue(runCatching { store.install(byteArrayOf(1,2,3).inputStream()) }.isFailure)
        assertEquals(before,store.title)
        val data = store.window(start,end)
        for (mode in listOf("walk","bike")) {
            val raw=VeloNative.nativeRegional(mode,data,start.first,start.second,end.first,end.second,0.0)
            val route=VeloNative.parseRouteResult(raw)
            assertTrue(route.ok && route.profile == mode && route.distanceM > 1000)
            val overlay=VeloNative.nativeRegional(mode,data,start.first,start.second,0.0,0.0,16.0)
            assertTrue(org.json.JSONObject(overlay).getJSONArray("features").length()>0)
        }
        // Keep the original road anchors. A bounded second crop can include a
        // legal mapped detour; it must not drill through gated alley entrances.
        val west = 16.062076 to 108.2180519
        val east = 16.0601814 to 108.2427732
        for ((a,b) in listOf(west to east, east to west)) {
            val initial = VeloNative.nativeRegional("bike", store.window(a,b), a.first,
                a.second,b.first,b.second,0.0)
            assertEquals("unreachable", VeloNative.parseRouteResult(initial).errorCode)
            val detour = VeloNative.parseRouteResult(store.route("bike", a,b))
            assertTrue(detour.ok && detour.previewOnly && detour.profile == "bike" && detour.distanceM > 2000)
        }
        choose(west,0)
        choose(east,1)
        await { card.visibility == View.VISIBLE && line.text.contains("Chỉ xem trước") }
        assertFalse(activity.findViewById<View>(R.id.btnStartNav).isEnabled)
        val home = 10.7709017 to 106.690035
        val alley = 10.7798695 to 106.705752
        for ((a,b) in listOf(home to alley, alley to home)) {
            for (mode in listOf("walk","bike")) {
                val gated = VeloNative.parseRouteResult(store.route(mode,a,b))
                assertFalse(gated.ok)
                assertEquals("unreachable", gated.errorCode)
            }
        }
        assertTrue(runCatching { store.window(start, 10.77 to 106.70) }.isFailure)
        assertTrue(runCatching { store.window(14.0 to 113.3,14.01 to 113.31) }.isFailure)
        choose(14.0 to 113.3,1)
        await { card.visibility != View.VISIBLE }
        assertTrue(store.remove())
        assertFalse(store.installed)
        owner.pause().stop().destroy()
    }
}
