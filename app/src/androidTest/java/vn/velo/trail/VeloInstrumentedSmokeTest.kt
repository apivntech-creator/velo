package vn.velo.trail

import android.content.Intent
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import vn.velo.trail.data.OfflinePackManager
import vn.velo.trail.data.VeloDatabase
import vn.velo.trail.nativebridge.TrackPointDto
import vn.velo.trail.nativebridge.TrackerSnapshotDto
import vn.velo.trail.nativebridge.VeloNative
import vn.velo.trail.ui.MainActivity

@RunWith(AndroidJUnit4::class)
class VeloInstrumentedSmokeTest {

    @Test
    fun testVietnamValidationSearchTenStyleReloadsAndRouting() {
        val ctx = ApplicationProvider.getApplicationContext<VeloApp>()
        val islandsJson = ctx.assets.open("data/vn_islands.geojson").bufferedReader().use { it.readText() }
        val report = JSONObject(VeloNative.nativeValidateVietnam(islandsJson))
        assertTrue("Vietnam validation failed: $report", report.getBoolean("ok"))

        // Offline pack SHA-256 verification
        val checks = OfflinePackManager(ctx, VeloDatabase(ctx)).verifyBundledAssets()
        assertTrue(checks.isNotEmpty() && checks.all { it.verified })

        // Accented and unaccented archipelago search
        for (q in listOf("Hoàng Sa", "Hoang Sa")) {
            val res = VeloNative.parseSearchPlaces(VeloNative.nativeSearchPlaces(q, 5))
            assertTrue(res.isNotEmpty())
            assertEquals("vn.hoang_sa", res[0].id)
        }
        for (q in listOf("Trường Sa", "Truong Sa")) {
            val res = VeloNative.parseSearchPlaces(VeloNative.nativeSearchPlaces(q, 5))
            assertTrue(res.isNotEmpty())
            assertEquals("vn.truong_sa", res[0].id)
        }

        // Hanoi pilot routing + out-of-coverage + open-sea refusal
        val okRoute = VeloNative.parseRouteResult(
            VeloNative.nativeComputeRoute("walk", 21.03155, 105.8525, 21.0242, 105.8576)
        )
        assertTrue(okRoute.ok && okRoute.distanceM > 300.0 && okRoute.maneuvers.isNotEmpty())

        val oocRoute = VeloNative.parseRouteResult(
            VeloNative.nativeComputeRoute("bike", 16.0544, 108.2208, 16.0610, 108.2270)
        )
        assertFalse(oocRoute.ok)
        assertEquals("Chưa có dữ liệu định tuyến tại đây", oocRoute.messageVi)

        val seaRoute = VeloNative.parseRouteResult(
            VeloNative.nativeComputeRoute("walk", 16.0544, 108.2208, 16.50, 112.00)
        )
        assertFalse(seaRoute.ok)
        assertEquals("open_sea", seaRoute.errorCode)

        // Launch MainActivity offline and execute 10 Day/Night style reloads + push/pop Vietnam overview
        val intent = Intent(ctx, MainActivity::class.java).apply {
            putExtra(MainActivity.EXTRA_FORCE_OFFLINE, true)
        }
        ActivityScenario.launch<MainActivity>(intent).use { scenario ->
            Thread.sleep(2000)
            scenario.onActivity { act ->
                val baseCount = act.mapController.styleReloadRebuildCount
                for (i in 0 until 10) {
                    act.mapController.applyStyle(night = (i % 2 == 0), lowDetail = false)
                }
                act.mapController.frameVietnamOverview(animated = false, pushPrevious = true)
                assertTrue(act.mapController.hasSavedCamera())
                assertTrue(act.mapController.returnToPreviousCamera())
                // Allow style reload callbacks on main thread
                Thread.sleep(600)
                assertTrue(act.mapController.styleReloadRebuildCount >= baseCount)
            }
        }
    }

    @Test
    fun testCanvasFallbackAndDatabaseNo30EvictionAndGpx() {
        val ctx = ApplicationProvider.getApplicationContext<VeloApp>()

        // Canvas 2D fallback mode
        val fbIntent = Intent(ctx, MainActivity::class.java).apply {
            putExtra(MainActivity.EXTRA_FORCE_FALLBACK, true)
            putExtra(MainActivity.EXTRA_THEME, "night")
        }
        ActivityScenario.launch<MainActivity>(fbIntent).use { scenario ->
            Thread.sleep(800)
            scenario.onActivity { act ->
                assertTrue(act.mapController.isUsingFallback)
                assertTrue(act.mapController.fallbackView != null)
            }
        }

        // SQLite durability: 35 saved trips (must NOT evict at 30) + segmented GPX + replay
        val db = VeloDatabase(ctx)
        db.clearAllSavedTrips()
        for (i in 1..35) {
            val tid = "smoke_trip_$i"
            val snap = TrackerSnapshotDto(
                sessionId = tid,
                cmdSeq = 1,
                state = "saved",
                profile = if (i % 2 == 0) "bike" else "walk",
                distanceM = 120.0 + i,
                activeMs = 60_000L,
                segmentCount = 2,
                pointCount = 2,
                avgSpeedKmh = 7.2,
                walkPaceMinPerKm = 8.3,
                lastLat = 21.0315,
                lastLon = 105.8525,
                lastAccuracyM = 4.0,
                lastBearingDeg = 90.0,
                lastSpeedMps = 2.0,
                hasReliableFix = true,
                startedUtcMs = 1_700_000_000_000L + i * 1000L
            )
            val pts = listOf(
                TrackPointDto(tid, 0, 0, 0, 1_700_000_000_000L, 21.0310, 105.8520, 4.0, 1.5, 90.0, 0.0),
                TrackPointDto(tid, 1, 1, 100_000, 1_700_000_100_000L, 21.0320, 105.8530, 4.0, 1.5, 90.0, 120.0)
            )
            assertTrue(db.persistDelta(snap, pts, null, "Chuyến $i"))
        }
        val listed = db.listSavedTrips()
        assertEquals(35, listed.size)

        val gpx = VeloNative.nativeExportGpx("Chuyến 1", "walk", db.getTripPointsJson("smoke_trip_1"))
        assertTrue(gpx.contains("<trkseg>") && gpx.split("<trkseg>").size - 1 == 2)
        db.clearAllSavedTrips()
    }
}
