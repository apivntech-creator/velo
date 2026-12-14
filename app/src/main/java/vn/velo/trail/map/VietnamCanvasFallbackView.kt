package vn.velo.trail.map

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Typeface
import android.util.AttributeSet
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.View
import org.json.JSONObject
import vn.velo.trail.nativebridge.VeloNative
import kotlin.math.PI
import kotlin.math.atan
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sinh

/**
 * Native Canvas 2D fallback view rendering the exact same licensed Vietnam geodata,
 * verified islands (vn.hoang_sa, vn.truong_sa), cities, and recorded/planned tracks
 * when MapLibre OpenGL fails or fallback mode is active.
 */
class VietnamCanvasFallbackView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null
) : View(context, attrs) {

    private data class IslandNode(
        val id: String,
        val kind: String,
        val nameVi: String,
        val labelLines: String,
        val lat: Double,
        val lon: Double,
        val zoomTarget: Double
    )

    private data class CityNode(
        val nameVi: String,
        val rank: Int,
        val lat: Double,
        val lon: Double
    )

    private val landPolys = mutableListOf<Pair<Boolean, List<List<Pair<Double, Double>>>>>()
    private val islands = mutableListOf<IslandNode>()
    private val cities = mutableListOf<CityNode>()
    private var recordedPts: List<List<Pair<Double, Double>>> = emptyList()
    private var plannedPts: List<Pair<Double, Double>> = emptyList()

    var isNight: Boolean = false
        set(value) {
            field = value
            invalidate()
        }

    var centerLat: Double = 15.1
    var centerLon: Double = 109.7
    var zoom: Double = 4.9

    var offlineLines: List<DoubleArray> = emptyList()
    var onRoadLongPress: ((Double, Double) -> Unit)? = null
    var onRoadViewport: (() -> Unit)? = null
    var onArchipelagoTapped: ((id: String, lat: Double, lon: Double, zoom: Double) -> Unit)? = null

    private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val landPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val landStrokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 2f
    }
    private val dotPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val labelPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
        textAlign = Paint.Align.CENTER
    }
    private val haloPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
        textAlign = Paint.Align.CENTER
        style = Paint.Style.STROKE
        strokeJoin = Paint.Join.ROUND
    }
    private val routePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }

    private var archipelagoScreenRects = mutableListOf<Triple<IslandNode, Float, Float>>()

    private val scaleDetector = ScaleGestureDetector(context, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
        override fun onScale(detector: ScaleGestureDetector): Boolean {
            val factor = detector.scaleFactor.toDouble()
            zoom = (zoom + ln(factor) / ln(2.0)).coerceIn(3.5, 18.0)
            onRoadViewport?.invoke()
            invalidate()
            return true
        }
    })

    private val gestureDetector = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(e: MotionEvent) = true

        override fun onLongPress(e: MotionEvent) {
            if (scaleDetector.isInProgress) return
            val worldPx = 512.0 * 2.0.pow(zoom) * resources.displayMetrics.density
            val (cx, cy) = toMerc01(centerLat, centerLon)
            val x = cx + (e.x - width * 0.5) / worldPx
            val y = cy + (e.y - height * 0.5) / worldPx
            if (x in 0.0..1.0 && y in 0.0..1.0) {
                onRoadLongPress?.invoke(Math.toDegrees(atan(sinh(PI * (1.0 - 2.0 * y)))), x * 360.0 - 180.0)
            }
        }

        override fun onScroll(e1: MotionEvent?, e2: MotionEvent, distanceX: Float, distanceY: Float): Boolean {
            val worldPx = 512.0 * 2.0.pow(zoom) * resources.displayMetrics.density
            val (cx, cy) = toMerc01(centerLat, centerLon)
            val ncx = (cx + distanceX / worldPx).coerceIn(0.0, 1.0)
            val ncy = (cy + distanceY / worldPx).coerceIn(0.05, 0.95)
            centerLon = ncx * 360.0 - 180.0
            centerLat = Math.toDegrees(atan(sinh(PI * (1.0 - 2.0 * ncy))))
            onRoadViewport?.invoke()
            invalidate()
            return true
        }

        override fun onSingleTapConfirmed(e: MotionEvent): Boolean {
            for ((isl, sx, sy) in archipelagoScreenRects) {
                if (kotlin.math.hypot((e.x - sx).toDouble(), (e.y - sy).toDouble()) < 64.0 * resources.displayMetrics.density) {
                    centerLat = isl.lat
                    centerLon = isl.lon
                    zoom = isl.zoomTarget
                    onRoadViewport?.invoke()
                    invalidate()
                    onArchipelagoTapped?.invoke(isl.id, isl.lat, isl.lon, isl.zoomTarget)
                    return true
                }
            }
            return false
        }
    })

    init {
        loadAssets(context)
        contentDescription = "Bản đồ Việt Nam chế độ dự phòng 2D"
    }

    private fun loadAssets(context: Context) {
        try {
            val landObj = JSONObject(context.assets.open("data/vn_overview_land.geojson").bufferedReader().use { it.readText() })
            val feats = landObj.getJSONArray("features")
            for (i in 0 until feats.length()) {
                val f = feats.getJSONObject(i)
                val isVn = f.getJSONObject("properties").optBoolean("is_vietnam", false)
                val polys = f.getJSONObject("geometry").getJSONArray("coordinates")
                val rings = mutableListOf<List<Pair<Double, Double>>>()
                for (p in 0 until polys.length()) {
                    val poly = polys.getJSONArray(p)
                    val ext = poly.getJSONArray(0)
                    val pts = ArrayList<Pair<Double, Double>>(ext.length())
                    for (k in 0 until ext.length()) {
                        val c = ext.getJSONArray(k)
                        pts.add(c.getDouble(1) to c.getDouble(0)) // lat, lon
                    }
                    rings.add(pts)
                }
                landPolys.add(isVn to rings)
            }

            val islObj = JSONObject(context.assets.open("data/vn_islands.geojson").bufferedReader().use { it.readText() })
            val ifeats = islObj.getJSONArray("features")
            for (i in 0 until ifeats.length()) {
                val f = ifeats.getJSONObject(i)
                val p = f.getJSONObject("properties")
                val c = f.getJSONObject("geometry").getJSONArray("coordinates")
                islands.add(
                    IslandNode(
                        id = p.getString("id"),
                        kind = p.getString("kind"),
                        nameVi = p.getString("name_vi"),
                        labelLines = p.optString("label_lines", p.getString("name_vi")),
                        lat = c.getDouble(1),
                        lon = c.getDouble(0),
                        zoomTarget = p.optDouble("zoom_target", 7.0)
                    )
                )
            }

            val cityObj = JSONObject(context.assets.open("data/vn_cities.geojson").bufferedReader().use { it.readText() })
            val cfeats = cityObj.getJSONArray("features")
            for (i in 0 until cfeats.length()) {
                val f = cfeats.getJSONObject(i)
                val p = f.getJSONObject("properties")
                val c = f.getJSONObject("geometry").getJSONArray("coordinates")
                cities.add(CityNode(p.getString("name_vi"), p.optInt("rank", 3), c.getDouble(1), c.getDouble(0)))
            }
        } catch (_: Throwable) {
        }
    }

    fun frameVietnam(topDp: Double, bottomDp: Double, leftDp: Double, rightDp: Double) {
        val density = resources.displayMetrics.density.toDouble().coerceAtLeast(1.0)
        val wDp = (width / density).takeIf { it > 100 } ?: 412.0
        val hDp = (height / density).takeIf { it > 100 } ?: 915.0
        try {
            val pose = VeloNative.parseCameraPose(
                VeloNative.nativeCameraVietnamOverview(wDp, hDp, topDp, bottomDp, leftDp, rightDp)
            )
            centerLat = pose.lat
            centerLon = pose.lon
            zoom = pose.zoom
            onRoadViewport?.invoke()
            invalidate()
        } catch (_: Throwable) {
        }
    }

    fun setOverlays(recordedSegments: List<List<Pair<Double, Double>>>, planned: List<Pair<Double, Double>>) {
        recordedPts = recordedSegments
        plannedPts = planned
        invalidate()
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        scaleDetector.onTouchEvent(event)
        gestureDetector.onTouchEvent(event)
        return true
    }

    private fun toMerc01(lat: Double, lon: Double): Pair<Double, Double> {
        val x = (lon + 180.0) / 360.0
        val s = sin(Math.toRadians(lat.coerceIn(-85.0, 85.0)))
        val y = 0.5 - ln((1.0 + s) / (1.0 - s)) / (4.0 * PI)
        return x to y
    }

    private fun project(lat: Double, lon: Double, density: Float): Pair<Float, Float> {
        val worldPx = 512.0 * 2.0.pow(zoom) * density
        val (cx, cy) = toMerc01(centerLat, centerLon)
        val (px, py) = toMerc01(lat, lon)
        val sx = (width * 0.5 + (px - cx) * worldPx).toFloat()
        val sy = (height * 0.5 + (py - cy) * worldPx).toFloat()
        return sx to sy
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val d = resources.displayMetrics.density
        bgPaint.color = Color.parseColor(if (isNight) "#0B1B2E" else "#D5ECF0")
        canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), bgPaint)

        for ((isVn, rings) in landPolys) {
            landPaint.color = Color.parseColor(
                when {
                    isVn && isNight -> "#10233A"
                    isVn -> "#E9F3EA"
                    isNight -> "#0D1D30"
                    else -> "#EAE7DE"
                }
            )
            landStrokePaint.color = Color.parseColor(if (isNight) "#284B6E" else "#7AAEA4")
            for (ring in rings) {
                if (ring.size < 3) continue
                val path = Path()
                ring.forEachIndexed { idx, (lat, lon) ->
                    val (sx, sy) = project(lat, lon, d)
                    if (idx == 0) path.moveTo(sx, sy) else path.lineTo(sx, sy)
                }
                path.close()
                canvas.drawPath(path, landPaint)
                if (isVn) canvas.drawPath(path, landStrokePaint)
            }
        }

        if (zoom >= 13.0 && offlineLines.isNotEmpty()) {
            routePaint.strokeWidth = 2f * d
            routePaint.color = Color.parseColor(if (isNight) "#7D97AC" else "#839497")
            val roads = Path()
            for (line in offlineLines) {
                for (i in line.indices step 2) {
                    val (x, y) = project(line[i + 1], line[i], d)
                    if (i == 0) roads.moveTo(x, y) else roads.lineTo(x, y)
                }
            }
            canvas.drawPath(roads, routePaint)
        }

        // Planned & recorded paths
        routePaint.strokeWidth = 4f * d
        if (plannedPts.size >= 2) {
            routePaint.color = Color.parseColor(if (isNight) "#66FFDD" else "#008864")
            val p = Path()
            plannedPts.forEachIndexed { i, (lat, lon) ->
                val (sx, sy) = project(lat, lon, d)
                if (i == 0) p.moveTo(sx, sy) else p.lineTo(sx, sy)
            }
            canvas.drawPath(p, routePaint)
        }
        for (seg in recordedPts) {
            if (seg.size < 2) continue
            routePaint.color = Color.parseColor(if (isNight) "#66FFDD" else "#008864")
            val p = Path()
            seg.forEachIndexed { i, (lat, lon) ->
                val (sx, sy) = project(lat, lon, d)
                if (i == 0) p.moveTo(sx, sy) else p.lineTo(sx, sy)
            }
            canvas.drawPath(p, routePaint)
        }

        // Cities
        dotPaint.color = Color.parseColor(if (isNight) "#E6F4F8" else "#103B3E")
        haloPaint.color = Color.parseColor(if (isNight) "#0B1B2E" else "#FFFFFF")
        haloPaint.strokeWidth = 3.5f * d
        haloPaint.textSize = 11.5f * d
        labelPaint.color = Color.parseColor(if (isNight) "#E6F4F8" else "#103B3E")
        labelPaint.textSize = 11.5f * d
        for (c in cities) {
            if (zoom < 6.0 && c.rank > 2) continue
            val (sx, sy) = project(c.lat, c.lon, d)
            canvas.drawCircle(sx, sy, 3.5f * d, dotPaint)
            canvas.drawText(c.nameVi, sx, sy - 7f * d, haloPaint)
            canvas.drawText(c.nameVi, sx, sy - 7f * d, labelPaint)
        }

        // Islands & Mandatory Archipelagos
        archipelagoScreenRects.clear()
        for (isl in islands) {
            val (sx, sy) = project(isl.lat, isl.lon, d)
            if (isl.kind == "island") {
                dotPaint.color = Color.parseColor(if (isNight) "#FFD591" else "#008864")
                canvas.drawCircle(sx, sy, 2.8f * d, dotPaint)
            } else {
                archipelagoScreenRects.add(Triple(isl, sx, sy))
                haloPaint.textSize = 13f * d
                haloPaint.strokeWidth = 4.2f * d
                labelPaint.textSize = 13f * d
                labelPaint.color = Color.parseColor(if (isNight) "#FFD591" else "#103B3E")
                val lines = isl.labelLines.split("\n")
                var yy = sy - ((lines.size - 1) * 7.5f * d)
                for (lnStr in lines) {
                    canvas.drawText(lnStr, sx, yy, haloPaint)
                    canvas.drawText(lnStr, sx, yy, labelPaint)
                    yy += 15.5f * d
                }
            }
        }
    }
}
