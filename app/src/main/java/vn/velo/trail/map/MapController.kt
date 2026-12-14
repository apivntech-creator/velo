package vn.velo.trail.map

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.LruCache
import android.view.View
import android.widget.FrameLayout
import org.json.JSONArray
import org.json.JSONObject
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.camera.CameraUpdateFactory
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.MapView
import org.maplibre.android.maps.Style
import org.maplibre.android.style.sources.GeoJsonSource
import vn.velo.trail.nativebridge.Tile3dDto
import vn.velo.trail.nativebridge.TrackPointDto
import vn.velo.trail.nativebridge.VeloNative
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.tan

data class SavedCameraSnapshot(
    val lat: Double,
    val lon: Double,
    val zoom: Double,
    val pitch: Double,
    val bearing: Double,
    val follow: Boolean
)

class MapController(
    private val context: Context,
    private val container: FrameLayout,
    private val tileInterceptor: VeloTileInterceptor,
    private val styleBuilder: VeloStyleBuilder,
    private val forceFallback: Boolean = false
) {
    var mapView: MapView? = null
        private set
    var fallbackView: VietnamCanvasFallbackView? = null
        private set
    var map: MapLibreMap? = null
        private set

    var isUsingFallback: Boolean = false
        private set
    var isNight: Boolean = false
        private set
    var isLowDetail: Boolean = false
        private set
    var is2DMode: Boolean = false
        private set
    var followUser: Boolean = false
    var profile: String = "walk"

    private var lastBearing: Double = 0.0
    private val cameraStack = ArrayDeque<SavedCameraSnapshot>()

    // Guarded single-rebuild state across style reloads
    private val styleGeneration = AtomicInteger(0)
    var styleReloadRebuildCount: Int = 0
        private set

    private val mainHandler = Handler(Looper.getMainLooper())
    private val workerPool = Executors.newFixedThreadPool(2)
    private val tile3dCache = LruCache<String, Tile3dDto>(48)
    private val inFlightKeys = ConcurrentHashMap.newKeySet<String>()
    private val tileScanGen = AtomicInteger(0)

    // Current overlay data preserved across style reloads
    private var recordedSegments: List<List<Pair<Double, Double>>> = emptyList()
    private var plannedCoords: List<Pair<Double, Double>> = emptyList()
    private var remainingCoords: List<Pair<Double, Double>> = emptyList()
    private var turnPoint: Pair<Double, Double>? = null
    private var userLatLon: Pair<Double, Double>? = null
    private var userAccuracyM: Double = 10.0
    private var userBearing: Double = 0.0

    var onMapReady: (() -> Unit)? = null
    var onUserGestureReleaseFollow: (() -> Unit)? = null
    var onLongPressDestination: ((lat: Double, lon: Double) -> Unit)? = null
    var onArchipelagoSelected: ((id: String, name: String) -> Unit)? = null
    var onCameraMoved: (() -> Unit)? = null

    fun attach(
        initialLat: Double?,
        initialLon: Double?,
        initialZoom: Double?,
        initialPitch: Double?,
        initialBearing: Double?,
        night: Boolean,
        mode2D: Boolean
    ) {
        isNight = night
        is2DMode = mode2D
        container.removeAllViews()

        if (forceFallback) {
            activateFallback()
            return
        }

        try {
            val mv = MapView(context)
            mv.contentDescription = "Bản đồ tương tác 3D Velo"
            mv.layoutParams = FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
            container.addView(mv)
            mv.onCreate(null)
            mapView = mv

            mv.addOnDidFailLoadingMapListener {
                if (map == null && !isUsingFallback) {
                    mainHandler.post { activateFallback() }
                }
            }

            mv.getMapAsync { mlMap ->
                map = mlMap
                mlMap.uiSettings.apply {
                    isCompassEnabled = false
                    isLogoEnabled = false
                    isAttributionEnabled = false // Custom accessible attribution footer shown cleanly in UI
                    isTiltGesturesEnabled = true
                    isRotateGesturesEnabled = true
                }

                mlMap.addOnCameraMoveStartedListener { reason ->
                    if (reason == MapLibreMap.OnCameraMoveStartedListener.REASON_API_GESTURE) {
                        if (followUser) {
                            followUser = false
                            onUserGestureReleaseFollow?.invoke()
                        }
                        mlMap.cancelTransitions()
                    }
                }

                mlMap.addOnCameraIdleListener {
                    schedule3dViewportUpdate()
                    onCameraMoved?.invoke()
                }

                mlMap.addOnMapLongClickListener { latLng ->
                    onLongPressDestination?.invoke(latLng.latitude, latLng.longitude)
                    true
                }

                mlMap.addOnMapClickListener { latLng ->
                    val pt = mlMap.projection.toScreenLocation(latLng)
                    val hits = mlMap.queryRenderedFeatures(pt, "vn-archipelago-labels", "vn-island-points")
                    val first = hits.firstOrNull()
                    if (first != null) {
                        val id = first.getStringProperty("id")
                        val groupId = first.getStringProperty("group_id")
                        val targetId = if (id == "vn.hoang_sa" || groupId == "vn.hoang_sa") "vn.hoang_sa"
                        else if (id == "vn.truong_sa" || groupId == "vn.truong_sa") "vn.truong_sa"
                        else null
                        if (targetId != null) {
                            zoomToArchipelago(targetId)
                            return@addOnMapClickListener true
                        }
                    }
                    false
                }

                if (initialLat != null && initialLon != null && initialZoom != null) {
                    val pos = CameraPosition.Builder()
                        .target(LatLng(initialLat, initialLon))
                        .zoom(initialZoom)
                        .tilt(if (is2DMode) 0.0 else (initialPitch ?: 0.0))
                        .bearing(initialBearing ?: 0.0)
                        .build()
                    mlMap.moveCamera(CameraUpdateFactory.newCameraPosition(pos))
                } else {
                    frameVietnamOverview(animated = false, pushPrevious = false)
                }

                applyStyle(isNight, isLowDetail)
                onMapReady?.invoke()
            }
        } catch (_: Throwable) {
            activateFallback()
        }
    }

    fun activateFallback() {
        isUsingFallback = true
        mapView?.let {
            try {
                it.onStop()
                it.onDestroy()
            } catch (_: Throwable) {
            }
            container.removeView(it)
        }
        mapView = null
        map = null

        val fb = VietnamCanvasFallbackView(context).apply {
            layoutParams = FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
            isNight = this@MapController.isNight
            onRoadLongPress = { lat, lon -> onLongPressDestination?.invoke(lat, lon) }
            onRoadViewport = { onCameraMoved?.invoke() }
            onArchipelagoTapped = { id, _, _, _ ->
                val name = if (id == "vn.hoang_sa") "Quần đảo Hoàng Sa" else "Quần đảo Trường Sa"
                onArchipelagoSelected?.invoke(id, name)
            }
        }
        container.addView(fb)
        fallbackView = fb
        fb.post {
            fb.frameVietnam(120.0, 185.0, 16.0, 68.0)
            fb.setOverlays(recordedSegments, plannedCoords)
            onMapReady?.invoke()
        }
    }

    fun applyStyle(night: Boolean, lowDetail: Boolean) {
        isNight = night
        isLowDetail = lowDetail
        if (isUsingFallback) {
            fallbackView?.isNight = night
            return
        }
        val mlMap = map ?: return
        val gen = styleGeneration.incrementAndGet()
        val styleJson = styleBuilder.buildStyleJson(isNight = night, lowDetail = lowDetail)
        mlMap.setStyle(Style.Builder().fromJson(styleJson)) { _ ->
            if (styleGeneration.get() != gen) return@setStyle
            // Rebuilt exactly once per style reload
            styleReloadRebuildCount += 1
            syncAllOverlaysToStyle()
            tile3dCache.evictAll()
            schedule3dViewportUpdate()
        }
    }

    private var roadsGeoJson = VeloStyleBuilder.EMPTY_FC
    fun displayOfflineRoads(json: String, lines: List<DoubleArray> = emptyList()) {
        fallbackView?.apply {
            offlineLines = lines
            invalidate()
        }
        roadsGeoJson = json
        map?.style?.takeIf { it.isFullyLoaded }
            ?.getSourceAs<GeoJsonSource>(VeloStyleBuilder.SRC_OFFLINE_ROADS)?.setGeoJson(json)
    }


    private fun syncAllOverlaysToStyle() {
        displayOfflineRoads(roadsGeoJson)
        val style = map?.style ?: return
        if (!style.isFullyLoaded) return
        if (style.getImage("velo-user-arrow") == null) {
            style.addImage("velo-user-arrow", createArrowBitmap())
        }
        setLineSegmentsGeoJson(style, VeloStyleBuilder.SRC_TRACK_RECORDED, recordedSegments)
        setLineGeoJson(style, VeloStyleBuilder.SRC_ROUTE_PLANNED, plannedCoords)
        setLineGeoJson(style, VeloStyleBuilder.SRC_ROUTE_REMAINING, remainingCoords)
        setPointGeoJson(style, VeloStyleBuilder.SRC_TURN_MARKER, turnPoint, emptyMap())
        updateUserPositionLayer()
    }

    private fun createArrowBitmap(): android.graphics.Bitmap {
        val size = 48
        val bmp = android.graphics.Bitmap.createBitmap(size, size, android.graphics.Bitmap.Config.ARGB_8888)
        val canvas = android.graphics.Canvas(bmp)
        val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
            color = android.graphics.Color.WHITE
            style = android.graphics.Paint.Style.FILL
        }
        val path = android.graphics.Path().apply {
            moveTo(24f, 6f)
            lineTo(39f, 38f)
            lineTo(24f, 31f)
            lineTo(9f, 38f)
            close()
        }
        canvas.drawPath(path, paint)
        return bmp
    }

    fun setRecordedPoints(points: List<TrackPointDto>) {
        val segs = mutableListOf<MutableList<Pair<Double, Double>>>()
        var curSeg = -1
        for (p in points) {
            if (p.segmentIdx != curSeg) {
                curSeg = p.segmentIdx
                segs.add(mutableListOf())
            }
            segs.last().add(p.lat to p.lon)
        }
        recordedSegments = segs
        if (isUsingFallback) {
            fallbackView?.setOverlays(recordedSegments, plannedCoords)
            return
        }
        map?.style?.takeIf { it.isFullyLoaded }?.let {
            setLineSegmentsGeoJson(it, VeloStyleBuilder.SRC_TRACK_RECORDED, recordedSegments)
        }
    }

    fun setRecordedSegments(segments: List<List<Pair<Double, Double>>>) {
        recordedSegments = segments
        if (isUsingFallback) {
            fallbackView?.setOverlays(recordedSegments, plannedCoords)
            return
        }
        map?.style?.takeIf { it.isFullyLoaded }?.let {
            setLineSegmentsGeoJson(it, VeloStyleBuilder.SRC_TRACK_RECORDED, recordedSegments)
        }
    }

    fun setPlannedRoute(plannedLonLat: List<Pair<Double, Double>>, remainingLonLat: List<Pair<Double, Double>>, nextTurnLatLon: Pair<Double, Double>?) {
        plannedCoords = plannedLonLat.map { it.second to it.first }
        remainingCoords = remainingLonLat.map { it.second to it.first }
        turnPoint = nextTurnLatLon
        if (isUsingFallback) {
            fallbackView?.setOverlays(recordedSegments, plannedCoords)
            return
        }
        map?.style?.takeIf { it.isFullyLoaded }?.let { style ->
            setLineGeoJson(style, VeloStyleBuilder.SRC_ROUTE_PLANNED, plannedCoords)
            setLineGeoJson(style, VeloStyleBuilder.SRC_ROUTE_REMAINING, remainingCoords)
            setPointGeoJson(style, VeloStyleBuilder.SRC_TURN_MARKER, turnPoint, emptyMap())
        }
        schedule3dViewportUpdate()
    }

    fun clearRoute() {
        setPlannedRoute(emptyList(), emptyList(), null)
    }

    fun updateUserLocation(
        lat: Double,
        lon: Double,
        accuracyM: Double,
        bearingDeg: Double?,
        speedMps: Double?
    ) {
        userLatLon = lat to lon
        userAccuracyM = accuracyM
        lastBearing = VeloNative.nativeCameraSmoothHeading(
            lastBearing,
            bearingDeg != null,
            bearingDeg ?: 0.0,
            speedMps != null,
            speedMps ?: 0.0,
            accuracyM,
            0.35
        )
        userBearing = lastBearing
        updateUserPositionLayer()

        if (followUser && !isUsingFallback) {
            moveFollowCamera(lat, lon, userBearing)
        }
    }

    private fun updateUserPositionLayer() {
        val style = map?.style ?: return
        if (!style.isFullyLoaded) return
        val pt = userLatLon
        if (pt == null) {
            setPointGeoJson(style, VeloStyleBuilder.SRC_USER_POS, null, emptyMap())
            setPointGeoJson(style, VeloStyleBuilder.SRC_USER_ACCURACY, null, emptyMap())
            return
        }
        setPointGeoJson(style, VeloStyleBuilder.SRC_USER_POS, pt, mapOf("bearing" to userBearing))
        val z = map?.cameraPosition?.zoom ?: 16.0
        val mPerPx = 156543.03392 * cos(Math.toRadians(pt.first)) / 2.0.pow(z)
        val radiusPx = (userAccuracyM / mPerPx.coerceAtLeast(0.05)).coerceIn(10.0, 90.0)
        setPointGeoJson(style, VeloStyleBuilder.SRC_USER_ACCURACY, pt, mapOf("radius_px" to radiusPx))
    }

    fun moveFollowCamera(lat: Double, lon: Double, bearing: Double) {
        val mlMap = map ?: return
        val density = resourcesDensity()
        val hDp = (container.height / density).takeIf { it > 100 } ?: 915.0
        val pads = VeloNative.nativeCameraFollowPadding(hDp, 110.0, 190.0)
        val zoom = if (profile == "bike") 16.8 else 17.5
        val pitch = if (is2DMode) 0.0 else if (profile == "bike") 52.0 else 48.0
        val b = if (is2DMode) 0.0 else bearing
        val pos = CameraPosition.Builder()
            .target(LatLng(lat, lon))
            .zoom(zoom)
            .tilt(pitch)
            .bearing(b)
            .padding(0.0, pads[0] * density, 0.0, pads[1] * density)
            .build()
        mlMap.animateCamera(CameraUpdateFactory.newCameraPosition(pos), 350)
    }

    fun recenterOn(lat: Double, lon: Double, animated: Boolean = true) {
        followUser = true
        if (isUsingFallback) {
            fallbackView?.apply {
                centerLat = lat
                centerLon = lon
                zoom = 16.0
                onRoadViewport?.invoke()
                invalidate()
            }
            return
        }
        val mlMap = map ?: return
        mlMap.cancelTransitions()
        val density = resourcesDensity()
        val hDp = (container.height / density).takeIf { it > 100 } ?: 915.0
        val pads = VeloNative.nativeCameraFollowPadding(hDp, 110.0, 190.0)
        val zoom = if (profile == "bike") 16.8 else 17.5
        val pitch = if (is2DMode) 0.0 else if (profile == "bike") 52.0 else 48.0
        val pos = CameraPosition.Builder()
            .target(LatLng(lat, lon))
            .zoom(zoom)
            .tilt(pitch)
            .bearing(if (is2DMode) 0.0 else userBearing)
            .padding(0.0, pads[0] * density, 0.0, pads[1] * density)
            .build()
        if (animated) {
            mlMap.animateCamera(CameraUpdateFactory.newCameraPosition(pos), 450)
        } else {
            mlMap.moveCamera(CameraUpdateFactory.newCameraPosition(pos))
        }
    }

    fun toggle2D3D(): Boolean {
        is2DMode = !is2DMode
        val mlMap = map ?: return is2DMode
        val cur = mlMap.cameraPosition
        val targetPitch = if (is2DMode) 0.0 else if (profile == "bike") 52.0 else 48.0
        val targetBearing = if (is2DMode) 0.0 else cur.bearing
        val pos = CameraPosition.Builder(cur)
            .tilt(targetPitch)
            .bearing(targetBearing)
            .build()
        mlMap.animateCamera(CameraUpdateFactory.newCameraPosition(pos), 300)
        return is2DMode
    }

    fun flyTo(lat: Double, lon: Double, zoom: Double, pitch: Double = 0.0, bearing: Double = 0.0) {
        followUser = false
        if (isUsingFallback) {
            fallbackView?.apply {
                centerLat = lat
                centerLon = lon
                this.zoom = zoom.coerceIn(3.5, 18.0)
                onRoadViewport?.invoke()
                invalidate()
            }
            return
        }
        val mlMap = map ?: return
        mlMap.cancelTransitions()
        val pos = CameraPosition.Builder()
            .target(LatLng(lat, lon))
            .zoom(zoom)
            .tilt(if (is2DMode) 0.0 else pitch)
            .bearing(if (is2DMode) 0.0 else bearing)
            .padding(0.0, 0.0, 0.0, 0.0)
            .build()
        mlMap.moveCamera(CameraUpdateFactory.newCameraPosition(pos))
    }

    fun zoomToArchipelago(id: String) {
        followUser = false
        val (lat, lon, z, name) = if (id == "vn.hoang_sa") {
            Quad(16.50, 112.00, 8.0, "Quần đảo Hoàng Sa")
        } else {
            Quad(9.80, 114.00, 6.6, "Quần đảo Trường Sa")
        }
        if (isUsingFallback) {
            fallbackView?.apply {
                centerLat = lat
                centerLon = lon
                zoom = z
                onRoadViewport?.invoke()
                invalidate()
            }
        } else {
            map?.animateCamera(
                CameraUpdateFactory.newCameraPosition(
                    CameraPosition.Builder()
                        .target(LatLng(lat, lon))
                        .zoom(z)
                        .tilt(0.0)
                        .bearing(0.0)
                        .padding(0.0, 0.0, 0.0, 0.0)
                        .build()
                ),
                450
            )
        }
        onArchipelagoSelected?.invoke(id, name)
    }

    fun frameVietnamOverview(animated: Boolean = true, pushPrevious: Boolean = true) {
        if (pushPrevious && !isUsingFallback) {
            map?.cameraPosition?.let { cur ->
                cur.target?.let { tgt ->
                    cameraStack.addLast(
                        SavedCameraSnapshot(
                            tgt.latitude,
                            tgt.longitude,
                            cur.zoom,
                            cur.tilt,
                            cur.bearing,
                            followUser
                        )
                    )
                }
            }
        }
        followUser = false
        val density = resourcesDensity()
        val wDp = (container.width / density).takeIf { it > 100 } ?: 412.0
        val hDp = (container.height / density).takeIf { it > 100 } ?: 915.0
        if (isUsingFallback) {
            fallbackView?.frameVietnam(120.0, 185.0, 16.0, 68.0)
            return
        }
        val mlMap = map ?: return
        val pose = VeloNative.parseCameraPose(
            VeloNative.nativeCameraVietnamOverview(wDp, hDp, 120.0, 185.0, 16.0, 68.0)
        )
        val cam = CameraPosition.Builder()
            .target(LatLng(pose.lat, pose.lon))
            .zoom(pose.zoom)
            .tilt(0.0)
            .bearing(0.0)
            .padding(
                pose.paddingLeftDp * density,
                pose.paddingTopDp * density,
                pose.paddingRightDp * density,
                pose.paddingBottomDp * density
            )
            .build()
        if (animated) {
            mlMap.animateCamera(CameraUpdateFactory.newCameraPosition(cam), 450)
        } else {
            mlMap.moveCamera(CameraUpdateFactory.newCameraPosition(cam))
        }
    }

    fun hasSavedCamera(): Boolean = cameraStack.isNotEmpty()

    fun returnToPreviousCamera(): Boolean {
        val prev = cameraStack.removeLastOrNull() ?: return false
        followUser = prev.follow
        val mlMap = map ?: return true
        val pos = CameraPosition.Builder()
            .target(LatLng(prev.lat, prev.lon))
            .zoom(prev.zoom)
            .tilt(if (is2DMode) 0.0 else prev.pitch)
            .bearing(if (is2DMode) 0.0 else prev.bearing)
            .padding(0.0, 0.0, 0.0, 0.0)
            .build()
        mlMap.animateCamera(CameraUpdateFactory.newCameraPosition(pos), 400)
        return true
    }

    fun schedule3dViewportUpdate() {
        if (isUsingFallback) return
        val mlMap = map ?: return
        val cam = mlMap.cameraPosition
        val z = cam.zoom
        if (z < 16.0 || isLowDetail) {
            val style = mlMap.style ?: return
            if (style.isFullyLoaded) {
                style.getSourceAs<GeoJsonSource>(VeloStyleBuilder.SRC_3D_SHADOWS)?.setGeoJson(VeloStyleBuilder.EMPTY_FC)
                style.getSourceAs<GeoJsonSource>(VeloStyleBuilder.SRC_3D_ROOFS)?.setGeoJson(VeloStyleBuilder.EMPTY_FC)
                style.getSourceAs<GeoJsonSource>(VeloStyleBuilder.SRC_3D_FACADES)?.setGeoJson(VeloStyleBuilder.EMPTY_FC)
                style.getSourceAs<GeoJsonSource>(VeloStyleBuilder.SRC_3D_FOLIAGE)?.setGeoJson(VeloStyleBuilder.EMPTY_FC)
            }
            return
        }

        val target = cam.target ?: return
        val gen = tileScanGen.incrementAndGet()
        val tileZ = 14
        val centerTile = latLonToTile(target.latitude, target.longitude, tileZ)
        val nightSnap = isNight
        val viewZoomBucket = if (z >= 17.4) 17.5 else 16.5
        val turn = turnPoint

        // Viewport + 1-tile margin (3x3 max around center)
        val coords = mutableListOf<Pair<Int, Int>>()
        for (dx in -1..1) {
            for (dy in -1..1) {
                coords.add((centerTile.first + dx) to (centerTile.second + dy))
            }
        }

        workerPool.execute {
            val shadows = JSONArray()
            val roofs = JSONArray()
            val facades = JSONArray()
            val foliage = JSONArray()

            for ((tx, ty) in coords) {
                if (tileScanGen.get() != gen) return@execute
                val cacheKey = "$tileZ/$tx/$ty/$viewZoomBucket/$nightSnap"
                var dto = tile3dCache.get(cacheKey)
                if (dto == null) {
                    val bytes = tileInterceptor.getCachedTileBytes(tileZ, tx, ty) ?: continue
                    if (!inFlightKeys.add(cacheKey)) continue
                    try {
                        val resJson = VeloNative.nativeProcessTile3d(
                            bytes,
                            tileZ,
                            tx,
                            ty,
                            viewZoomBucket,
                            nightSnap,
                            false,
                            turn != null,
                            turn?.first ?: 0.0,
                            turn?.second ?: 0.0
                        )
                        dto = VeloNative.parseTile3d(resJson)
                        tile3dCache.put(cacheKey, dto)
                    } finally {
                        inFlightKeys.remove(cacheKey)
                    }
                }
                appendFeatures(shadows, dto.shadowsGeoJson)
                appendFeatures(roofs, dto.roofsGeoJson)
                appendFeatures(facades, dto.facadesGeoJson)
                appendFeatures(foliage, dto.foliageGeoJson)
            }

            if (tileScanGen.get() != gen) return@execute
            val sStr = wrapFc(shadows)
            val rStr = wrapFc(roofs)
            val fStr = wrapFc(facades)
            val lStr = wrapFc(foliage)

            mainHandler.post {
                if (tileScanGen.get() != gen) return@post
                val style = map?.style ?: return@post
                if (!style.isFullyLoaded) return@post
                style.getSourceAs<GeoJsonSource>(VeloStyleBuilder.SRC_3D_SHADOWS)?.setGeoJson(sStr)
                style.getSourceAs<GeoJsonSource>(VeloStyleBuilder.SRC_3D_ROOFS)?.setGeoJson(rStr)
                style.getSourceAs<GeoJsonSource>(VeloStyleBuilder.SRC_3D_FACADES)?.setGeoJson(fStr)
                style.getSourceAs<GeoJsonSource>(VeloStyleBuilder.SRC_3D_FOLIAGE)?.setGeoJson(lStr)
            }
        }
    }

    private fun appendFeatures(dst: JSONArray, fcStr: String) {
        try {
            val arr = JSONObject(fcStr).getJSONArray("features")
            for (i in 0 until arr.length()) {
                dst.put(arr.getJSONObject(i))
            }
        } catch (_: Throwable) {
        }
    }

    private fun wrapFc(feats: JSONArray): String {
        return JSONObject().apply {
            put("type", "FeatureCollection")
            put("features", feats)
        }.toString()
    }

    private fun latLonToTile(lat: Double, lon: Double, z: Int): Pair<Int, Int> {
        val n = (1 shl z).toDouble()
        val x = floor((lon + 180.0) / 360.0 * n).toInt()
        val latRad = Math.toRadians(lat.coerceIn(-85.0, 85.0))
        val y = floor((1.0 - ln(tan(latRad) + 1.0 / cos(latRad)) / PI) / 2.0 * n).toInt()
        return x to y
    }

    private fun setLineGeoJson(style: Style, srcId: String, latLons: List<Pair<Double, Double>>) {
        val src = style.getSourceAs<GeoJsonSource>(srcId) ?: return
        if (latLons.size < 2) {
            src.setGeoJson(VeloStyleBuilder.EMPTY_FC)
            return
        }
        val coords = JSONArray()
        for ((lat, lon) in latLons) {
            coords.put(JSONArray().put(lon).put(lat))
        }
        val fc = JSONObject().apply {
            put("type", "FeatureCollection")
            put("features", JSONArray().put(JSONObject().apply {
                put("type", "Feature")
                put("properties", JSONObject())
                put("geometry", JSONObject().apply {
                    put("type", "LineString")
                    put("coordinates", coords)
                })
            }))
        }
        src.setGeoJson(fc.toString())
    }

    private fun setLineSegmentsGeoJson(style: Style, srcId: String, segs: List<List<Pair<Double, Double>>>) {
        val src = style.getSourceAs<GeoJsonSource>(srcId) ?: return
        val feats = JSONArray()
        for (seg in segs) {
            if (seg.size < 2) continue
            val coords = JSONArray()
            for ((lat, lon) in seg) {
                coords.put(JSONArray().put(lon).put(lat))
            }
            feats.put(JSONObject().apply {
                put("type", "Feature")
                put("properties", JSONObject())
                put("geometry", JSONObject().apply {
                    put("type", "LineString")
                    put("coordinates", coords)
                })
            })
        }
        src.setGeoJson(JSONObject().apply {
            put("type", "FeatureCollection")
            put("features", feats)
        }.toString())
    }

    private fun setPointGeoJson(style: Style, srcId: String, pt: Pair<Double, Double>?, props: Map<String, Any>) {
        val src = style.getSourceAs<GeoJsonSource>(srcId) ?: return
        if (pt == null) {
            src.setGeoJson(VeloStyleBuilder.EMPTY_FC)
            return
        }
        val pObj = JSONObject()
        for ((k, v) in props) pObj.put(k, v)
        val fc = JSONObject().apply {
            put("type", "FeatureCollection")
            put("features", JSONArray().put(JSONObject().apply {
                put("type", "Feature")
                put("properties", pObj)
                put("geometry", JSONObject().apply {
                    put("type", "Point")
                    put("coordinates", JSONArray().put(pt.second).put(pt.first))
                })
            }))
        }
        src.setGeoJson(fc.toString())
    }

    private fun resourcesDensity(): Double =
        context.resources.displayMetrics.density.toDouble().coerceAtLeast(1.0)

    fun onStart() { mapView?.onStart() }
    fun onResume() { mapView?.onResume() }
    fun onPause() { mapView?.onPause() }
    fun onStop() { mapView?.onStop() }
    fun onLowMemory() {
        tile3dCache.evictAll()
        mapView?.onLowMemory()
    }
    fun onDestroy() {
        tileScanGen.incrementAndGet()
        workerPool.shutdownNow()
        mapView?.onDestroy()
    }

    private data class Quad<A, B, C, D>(val first: A, val second: B, val third: C, val fourth: D)
}
