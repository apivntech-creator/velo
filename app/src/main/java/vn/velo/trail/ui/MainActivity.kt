package vn.velo.trail.ui

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Color
import android.location.LocationManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.speech.tts.TextToSpeech
import android.text.Editable
import android.text.TextWatcher
import android.view.View
import android.view.ViewGroup
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.SeekBar
import android.widget.TextView
import android.widget.Toast
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import okhttp3.OkHttpClient
import okhttp3.Request
import org.json.JSONArray
import org.json.JSONObject
import vn.velo.trail.R
import vn.velo.trail.VeloApp
import vn.velo.trail.data.OfflinePackManager
import vn.velo.trail.data.SavedTripSummary
import vn.velo.trail.data.VeloDatabase
import vn.velo.trail.map.MapController
import vn.velo.trail.map.VeloStyleBuilder
import vn.velo.trail.map.VeloTileInterceptor
import vn.velo.trail.nativebridge.RouteResultDto
import vn.velo.trail.nativebridge.SearchPlaceDto
import vn.velo.trail.nativebridge.TrackPointDto
import vn.velo.trail.nativebridge.TrackerSnapshotDto
import vn.velo.trail.nativebridge.VeloNative
import vn.velo.trail.service.SessionStateBus
import vn.velo.trail.service.TrackingForegroundService
import java.io.File
import vn.velo.trail.data.RoadArchive
import java.net.URLEncoder
import java.util.Locale
import java.util.concurrent.Executors

class MainActivity : AppCompatActivity(), SessionStateBus.Listener {

    lateinit var mapController: MapController
        private set
    private lateinit var db: VeloDatabase
    private lateinit var packManager: OfflinePackManager
    private lateinit var tileInterceptor: VeloTileInterceptor

    private lateinit var topOverlay: LinearLayout
    private lateinit var bottomContainer: LinearLayout
    private lateinit var rightRail: LinearLayout
    private lateinit var btnSearchBar: LinearLayout
    private lateinit var txtBrand: TextView
    private lateinit var txtSearchPrompt: TextView
    private lateinit var btnHistory: ImageButton
    private lateinit var profilePill: LinearLayout
    private lateinit var btnWalk: Button
    private lateinit var btnBike: Button
    private lateinit var maneuverBanner: LinearLayout
    private lateinit var txtManeuverDist: TextView
    private lateinit var txtManeuverInstr: TextView
    private lateinit var btnTtsToggle: Button
    private lateinit var txtStatusPill: TextView

    private lateinit var btnLayers: ImageButton
    private lateinit var btnToggle2d: Button
    private lateinit var btnLocate: ImageButton

    private lateinit var routeCard: LinearLayout
    private lateinit var txtRouteSummary: TextView
    private lateinit var btnStartNav: Button
    private lateinit var btnReturnStart: Button
    private lateinit var btnCancelRoute: Button

    private lateinit var replayCard: LinearLayout
    private lateinit var txtReplayTitle: TextView
    private lateinit var btnReplaySpeed: Button
    private lateinit var btnReplayClose: Button
    private lateinit var btnReplayPlay: Button
    private lateinit var seekReplay: SeekBar

    private lateinit var bottomPanel: LinearLayout
    private lateinit var txtPanelHeader: TextView
    private lateinit var btnMiniPause: Button
    private lateinit var btnMiniFinish: Button
    private lateinit var btnCollapsePanel: Button
    private lateinit var panelBody: LinearLayout
    private lateinit var txtDistVal: TextView
    private lateinit var txtDistLabel: TextView
    private lateinit var txtTimeVal: TextView
    private lateinit var txtTimeLabel: TextView
    private lateinit var txtRateVal: TextView
    private lateinit var txtRateLabel: TextView
    private lateinit var idleActions: LinearLayout
    private lateinit var btnStartGps: Button
    private lateinit var btnDemo: Button
    private lateinit var activeActions: LinearLayout
    private lateinit var btnPauseResume: Button
    private lateinit var btnFinishTrip: Button
    private lateinit var btnReturnPrevCam: Button
    private lateinit var txtAttribution: TextView

    private val mainHandler = Handler(Looper.getMainLooper())
    private val bgPool = Executors.newSingleThreadExecutor()

    private val roadArchive by lazy { RoadArchive(File(filesDir, "regional")) }
    private val bundledRoads by lazy {
        assets.list("regional")?.contains("Velo-VietNam.velo") == true
    }
    private var atlasProgress: Int? = null
    private var atlasIssue: String? = null

    private fun startEmbeddedRoads() {
        if (atlasProgress != null) return
        atlasProgress = 0
        atlasIssue = null
        refreshStatusPill()
        bgPool.execute {
            val outcome = runCatching {
                roadArchive.prepareEmbedded({
                    assets.open("regional/Velo-VietNam.velo", android.content.res.AssetManager.ACCESS_STREAMING)
                }) { percent ->
                    runOnUiThread {
                        if (!isDestroyed && !isFinishing) {
                            atlasProgress = percent
                            refreshStatusPill()
                        }
                    }
                }
            }
            runOnUiThread {
                if (isFinishing || isDestroyed) return@runOnUiThread
                atlasProgress = null
                if (outcome.isFailure) {
                    atlasIssue = "Không mở được gói đường · Thử lại trong Lớp bản đồ"
                    toast("Cần trống khoảng 290 MB để mở gói Việt Nam. Kiểm tra dung lượng rồi thử lại.")
                }
                refreshRoads()
            }
        }
    }

    private var selectedOrigin: Pair<Double,Double>? = null
    private var routeGeneration = 0L
    private var viewGeneration = 0L
    private var routing = false
    private var lastMatched = -1L
    private var lastRetry = -1L
    private val importRoads = registerForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) {
            toast("Đang kiểm tra gói ngoại tuyến...")
            bgPool.execute {
                val result = runCatching {
                    roadArchive.installDocuments(contentResolver, uris)
                }
                runOnUiThread {
                    if (isFinishing || isDestroyed) return@runOnUiThread
                    result.onSuccess {
                        clearNavigationAndRoute()
                        selectedOrigin = null
                        refreshRoads()
                        toast("Đã nhập " + it.title + ". Phóng to, nhấn giữ đường để chọn điểm đi và đích.")
                    }.onFailure {
                        toast(if (it is IllegalArgumentException || it is IllegalStateException)
                            it.message ?: "Tệp không hợp lệ." else "Không nhập được gói. Kiểm tra tệp và dung lượng trống.")
                    }
                }
            }
        }
    }

    private fun toast(text: String) {
        Toast.makeText(this, text, Toast.LENGTH_LONG).show()
    }

    private fun refreshRoads() {
        refreshStatusPill()
        val request = ++viewGeneration
        val camera = mapController.map?.cameraPosition
        val fallback = mapController.fallbackView
        val zoom = camera?.zoom ?: fallback?.zoom ?: return
        val point = camera?.target?.let { it.latitude to it.longitude }
            ?: fallback?.let { it.centerLat to it.centerLon } ?: return
        if (atlasProgress != null || atlasIssue != null || !roadArchive.installed || zoom < 13) {
            mapController.displayOfflineRoads(VeloStyleBuilder.EMPTY_FC)
            return
        }
        val mode = currentProfile
        mainHandler.postDelayed({
            if (request == viewGeneration && !isFinishing && !isDestroyed) {
                bgPool.execute {
                    val json = runCatching {
                        val data = roadArchive.window(point, point, zoom)
                        VeloNative.nativeRegional(mode, data, point.first, point.second, 0.0, 0.0, zoom)
                            .takeIf { it.startsWith("{\"type\":\"FeatureCollection\"") }
                    }.getOrNull() ?: VeloStyleBuilder.EMPTY_FC
                    val lines = if (fallback == null) emptyList() else runCatching {
                        val features = JSONObject(json).getJSONArray("features")
                        List(features.length()) { i ->
                            val xy = features.getJSONObject(i).getJSONObject("geometry").getJSONArray("coordinates")
                            DoubleArray(xy.length() * 2) { j -> xy.getJSONArray(j / 2).getDouble(j % 2) }
                        }
                    }.getOrDefault(emptyList())
                    runOnUiThread {
                        if (request == viewGeneration && !isDestroyed && !isFinishing) {
                            mapController.displayOfflineRoads(json, lines)
                        }
                    }
                }
            }
        }, 160)
    }

    private fun currentFix(): TrackerSnapshotDto? = SessionStateBus.latestSnapshot?.takeIf {
        it.state == "recording" && it.profile == currentProfile && it.hasReliableFix &&
            it.lastLat != null && it.lastLon != null && (it.lastAccuracyM ?: 999.0) <= 25.0 &&
            it.lastFixMs > 0 && SystemClock.elapsedRealtime() - it.lastFixMs in 0L..12000L
    }

    private fun chooseRoadPoint(lat: Double, lon: Double) {
        if (VeloNative.nativeDisplayOnly(lat, lon)) {
            toast("Quần đảo chỉ có bản đồ tổng quan. Chưa hỗ trợ chỉ đường đi bộ hoặc xe đạp.")
            return
        }
        val choices = mutableListOf("Đặt làm điểm đi", "Chọn làm đích")
        if (selectedOrigin != null) choices.add("Xóa điểm đi đã chọn")
        AlertDialog.Builder(this).setTitle("Điểm trên bản đồ")
            .setItems(choices.toTypedArray()) { _, index ->
                when (index) {
                    0 -> {
                        clearNavigationAndRoute()
                        selectedOrigin = lat to lon
                        refreshStatusPill()
                        toast("Đã chọn điểm đi. Nhấn giữ một đường khác để chọn đích.")
                    }
                    1 -> computeAndPreviewRouteTo(lat,lon,"Điểm đã chọn")
                    else -> { clearNavigationAndRoute(); selectedOrigin = null; refreshStatusPill(); toast("Đã xóa điểm đi.") }
                }
            }.show()
    }


    private var currentProfile = "walk"
    private var panelCollapsed = false
    private var isNightTheme = false
    private var isLowDetail = false
    private var isOfflineBanner = false
    private var pendingActionAfterPermission: (() -> Unit)? = null

    // Route & Guidance state
    private var activeRoute: RouteResultDto? = null
    private var routeOrigin: Pair<Double, Double>? = null
    private var routeDestination: Pair<Double, Double>? = null
    private var isNavigating = false
    private var matcherHandle: Long = 0L
    private var ttsEnabled = false
    private var tts: TextToSpeech? = null
    private var ttsReady = false
    private var onlineSearchConsented = false

    // Isolated Demo ("Đi thử") state — never saved to SQLite
    private var demoRunning = false
    private var demoCoords: List<Pair<Double, Double>> = emptyList()
    private var demoIdx = 0
    private var demoDistM = 0.0
    private var demoActiveMs = 0L

    // Replay state
    private var replayHandle: Long = 0L
    private var replayTotalMs: Long = 0L
    private var replayCurrentMs: Long = 0L
    private var replayPlaying = false
    private var replaySpeed = 1
    private var replayLastTickMs = 0L

    // SAF GPX export pending payload
    private var pendingGpxPayload: String? = null

    private val permLauncher = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions()
    ) { grants ->
        val fine = grants[Manifest.permission.ACCESS_FINE_LOCATION] == true
        val coarse = grants[Manifest.permission.ACCESS_COARSE_LOCATION] == true
        if (fine || coarse) {
            if (!fine) {
                Toast.makeText(this, "Đang dùng vị trí gần đúng. Hãy cấp vị trí chính xác để đo chuẩn hơn.", Toast.LENGTH_SHORT).show()
            }
            pendingActionAfterPermission?.invoke()
        } else {
            Toast.makeText(this, "Cần quyền vị trí để dùng tính năng này. Bạn vẫn có thể xem bản đồ và Đi thử.", Toast.LENGTH_LONG).show()
        }
        pendingActionAfterPermission = null
    }

    private val gpxExportLauncher = registerForActivityResult(
        ActivityResultContracts.CreateDocument("application/gpx+xml")
    ) { uri ->
        val payload = pendingGpxPayload
        pendingGpxPayload = null
        if (uri != null && payload != null) {
            try {
                contentResolver.openOutputStream(uri)?.use { os ->
                    os.write(payload.toByteArray(Charsets.UTF_8))
                }
                Toast.makeText(this, "Đã xuất tệp GPX thành công", Toast.LENGTH_SHORT).show()
            } catch (_: Throwable) {
                Toast.makeText(this, "Không thể ghi tệp GPX", Toast.LENGTH_SHORT).show()
            }
        }
    }

    private val demoRunnable = object : Runnable {
        override fun run() {
            if (!demoRunning || demoCoords.isEmpty()) return
            val prev = demoCoords[demoIdx]
            demoIdx = (demoIdx + 1) % demoCoords.size
            val next = demoCoords[demoIdx]
            if (demoIdx == 0) {
                demoDistM = 0.0
                demoActiveMs = 0L
            } else {
                demoDistM += approxMeters(prev.first, prev.second, next.first, next.second)
                demoActiveMs += 2000L
            }
            val brg = approxBearing(prev.first, prev.second, next.first, next.second)
            val spd = if (currentProfile == "bike") 4.8 else 1.4
            mapController.updateUserLocation(next.first, next.second, 4.0, brg, spd)
            val trace = demoCoords.take(demoIdx + 1)
            mapController.setRecordedSegments(listOf(trace))
            updateDemoMetrics()
            mainHandler.postDelayed(this, 800L)
        }
    }

    private val replayRunnable = object : Runnable {
        override fun run() {
            if (!replayPlaying || replayHandle == 0L) return
            val now = SystemClock.elapsedRealtime()
            val dt = ((now - replayLastTickMs).coerceIn(16L, 250L)) * replaySpeed
            replayLastTickMs = now
            replayCurrentMs = (replayCurrentMs + dt).coerceAtMost(replayTotalMs)
            renderReplayAt(replayCurrentMs)
            if (replayCurrentMs >= replayTotalMs) {
                replayPlaying = false
                btnReplayPlay.text = "Phát lại"
            } else {
                mainHandler.postDelayed(this, 50L)
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        db = VeloDatabase(this)
        packManager = OfflinePackManager(this, db)
        tileInterceptor = (application as VeloApp).tileInterceptor
        tileInterceptor.onNetworkStateChanged = { offline ->
            if (isOfflineBanner != offline) {
                isOfflineBanner = offline
                mainHandler.post { refreshStatusPill() }
            }
        }

        bindViews()
        setupInsets()
        setupListeners()
        initTts()

        val nightExtra = intent?.getStringExtra(EXTRA_THEME)
        isNightTheme = nightExtra == "night"
        val mode2DExtra = intent?.getBooleanExtra(EXTRA_MODE_2D, false) ?: false
        val forceFallback = intent?.getBooleanExtra(EXTRA_FORCE_FALLBACK, false) ?: false
        tileInterceptor.forceOffline = true // Offline road preview: no background tile requests.

        val hasCamExtra = intent?.hasExtra(EXTRA_CAMERA_LAT) == true &&
            intent.hasExtra(EXTRA_CAMERA_LON) &&
            intent.hasExtra(EXTRA_CAMERA_ZOOM)
        val initLat = if (hasCamExtra) intent.getDoubleExtra(EXTRA_CAMERA_LAT, 21.03155) else null
        val initLon = if (hasCamExtra) intent.getDoubleExtra(EXTRA_CAMERA_LON, 105.8525) else null
        val initZoom = if (hasCamExtra) intent.getDoubleExtra(EXTRA_CAMERA_ZOOM, 17.45) else null
        val initPitch = if (hasCamExtra) intent.getDoubleExtra(EXTRA_CAMERA_PITCH, 58.0) else null
        val initBearing = if (hasCamExtra) intent.getDoubleExtra(EXTRA_CAMERA_BEARING, 118.0) else null

        val mapContainer = findViewById<FrameLayout>(R.id.mapContainer)
        mapController = MapController(this, mapContainer, tileInterceptor, VeloStyleBuilder(this), forceFallback)
        mapController.profile = currentProfile
        mapController.onMapReady = {
            refreshRoads()
            if (intent?.getBooleanExtra(EXTRA_SHOW_DEMO_ROUTE, false) == true) {
                loadDemoLoopOverlay()
            }
            if (intent?.getBooleanExtra(EXTRA_OPEN_VIETNAM, false) == true) {
                mapController.frameVietnamOverview(animated = false, pushPrevious = false)
            }
            SessionStateBus.latestSnapshot?.let { snap ->
                onSnapshotUpdated(snap, SessionStateBus.latestPoints, SessionStateBus.storageWarning)
            }
        }
        mapController.onLongPressDestination = { lat, lon ->
            chooseRoadPoint(lat, lon)
        }
        mapController.onArchipelagoSelected = { _, name ->
            toast("$name · Bản đồ tổng quan. Chưa hỗ trợ chỉ đường đi bộ hoặc xe đạp.")
            btnReturnPrevCam.visibility = if (mapController.hasSavedCamera()) View.VISIBLE else View.GONE
        }
        mapController.onCameraMoved = {
            refreshRoads()
            btnReturnPrevCam.visibility = if (mapController.hasSavedCamera()) View.VISIBLE else View.GONE
        }

        if (bundledRoads) startEmbeddedRoads()
        mapController.attach(initLat, initLon, initZoom, initPitch, initBearing, isNightTheme, mode2DExtra)
        applyChromeTheme(isNightTheme)
        updateProfileUi()
        btnToggle2d.text = if (mode2DExtra) "3D" else "2D"

        if (savedInstanceState == null) {
            checkInterruptedSession()
        }
    }

    private fun bindViews() {
        topOverlay = findViewById(R.id.topOverlay)
        bottomContainer = findViewById(R.id.bottomContainer)
        rightRail = findViewById(R.id.rightRail)
        btnSearchBar = findViewById(R.id.btnSearchBar)
        txtBrand = findViewById(R.id.txtBrand)
        txtSearchPrompt = findViewById(R.id.txtSearchPrompt)
        btnHistory = findViewById(R.id.btnHistory)
        profilePill = findViewById(R.id.profilePill)
        btnWalk = findViewById(R.id.btnWalk)
        btnBike = findViewById(R.id.btnBike)
        maneuverBanner = findViewById(R.id.maneuverBanner)
        txtManeuverDist = findViewById(R.id.txtManeuverDist)
        txtManeuverInstr = findViewById(R.id.txtManeuverInstr)
        btnTtsToggle = findViewById(R.id.btnTtsToggle)
        txtStatusPill = findViewById(R.id.txtStatusPill)

        btnLayers = findViewById(R.id.btnLayers)
        btnToggle2d = findViewById(R.id.btnToggle2d)
        btnLocate = findViewById(R.id.btnLocate)

        routeCard = findViewById(R.id.routeCard)
        txtRouteSummary = findViewById(R.id.txtRouteSummary)
        btnStartNav = findViewById(R.id.btnStartNav)
        btnReturnStart = findViewById(R.id.btnReturnStart)
        btnCancelRoute = findViewById(R.id.btnCancelRoute)

        replayCard = findViewById(R.id.replayCard)
        txtReplayTitle = findViewById(R.id.txtReplayTitle)
        btnReplaySpeed = findViewById(R.id.btnReplaySpeed)
        btnReplayClose = findViewById(R.id.btnReplayClose)
        btnReplayPlay = findViewById(R.id.btnReplayPlay)
        seekReplay = findViewById(R.id.seekReplay)

        bottomPanel = findViewById(R.id.bottomPanel)
        txtPanelHeader = findViewById(R.id.txtPanelHeader)
        btnMiniPause = findViewById(R.id.btnMiniPause)
        btnMiniFinish = findViewById(R.id.btnMiniFinish)
        btnCollapsePanel = findViewById(R.id.btnCollapsePanel)
        panelBody = findViewById(R.id.panelBody)
        txtDistVal = findViewById(R.id.txtDistVal)
        txtDistLabel = findViewById(R.id.txtDistLabel)
        txtTimeVal = findViewById(R.id.txtTimeVal)
        txtTimeLabel = findViewById(R.id.txtTimeLabel)
        txtRateVal = findViewById(R.id.txtRateVal)
        txtRateLabel = findViewById(R.id.txtRateLabel)
        idleActions = findViewById(R.id.idleActions)
        btnStartGps = findViewById(R.id.btnStartGps)
        btnDemo = findViewById(R.id.btnDemo)
        activeActions = findViewById(R.id.activeActions)
        btnPauseResume = findViewById(R.id.btnPauseResume)
        btnFinishTrip = findViewById(R.id.btnFinishTrip)
        btnReturnPrevCam = findViewById(R.id.btnReturnPrevCam)
        txtAttribution = findViewById(R.id.txtAttribution)
    }

    private fun setupInsets() {
        val root = findViewById<View>(R.id.rootLayout)
        val dp12 = (12 * resources.displayMetrics.density).toInt()
        val dp6 = (6 * resources.displayMetrics.density).toInt()
        ViewCompat.setOnApplyWindowInsetsListener(root) { _, insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
            topOverlay.setPadding(bars.left + dp12, bars.top + dp12, bars.right + dp12, 0)
            bottomContainer.setPadding(bars.left + dp12, 0, bars.right + dp12, bars.bottom + dp6)
            updateRightRailMargin(bars.right + dp12)
            insets
        }
        bottomContainer.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ ->
            updateRightRailMargin(dp12)
        }
    }

    private fun updateRightRailMargin(endPx: Int) {
        val lp = rightRail.layoutParams as FrameLayout.LayoutParams
        val bottomGap = (bottomContainer.height + (12 * resources.displayMetrics.density).toInt())
            .coerceAtLeast((170 * resources.displayMetrics.density).toInt())
        if (lp.bottomMargin != bottomGap || lp.marginEnd != endPx) {
            lp.bottomMargin = bottomGap
            lp.marginEnd = endPx
            rightRail.layoutParams = lp
        }
    }

    private fun setupListeners() {
        btnSearchBar.setOnClickListener { showSearchDialog() }
        btnHistory.setOnClickListener { showHistoryDialog() }

        btnWalk.setOnClickListener { switchProfile("walk") }
        btnBike.setOnClickListener { switchProfile("bike") }

        btnLayers.setOnClickListener { showLayersDialog() }
        btnToggle2d.setOnClickListener {
            val now2d = mapController.toggle2D3D()
            btnToggle2d.text = if (now2d) "3D" else "2D"
        }
        btnLocate.setOnClickListener { recenterOrRequestLocation() }

        btnCollapsePanel.setOnClickListener {
            panelCollapsed = !panelCollapsed
            panelBody.visibility = if (panelCollapsed) View.GONE else View.VISIBLE
            btnCollapsePanel.text = if (panelCollapsed) "Mở rộng" else "Thu gọn"
            syncMiniControls(SessionStateBus.latestSnapshot)
        }

        btnStartGps.setOnClickListener { onStartGpsClicked() }
        btnDemo.setOnClickListener { toggleDemoSimulation() }

        val togglePause = View.OnClickListener {
            val st = SessionStateBus.latestSnapshot?.state
            val act = if (st == "paused") TrackingForegroundService.ACTION_RESUME else TrackingForegroundService.ACTION_PAUSE
            sendServiceAction(act)
        }
        btnPauseResume.setOnClickListener(togglePause)
        btnMiniPause.setOnClickListener(togglePause)

        val finishListener = View.OnClickListener {
            sendServiceAction(TrackingForegroundService.ACTION_FINISH)
        }
        btnFinishTrip.setOnClickListener(finishListener)
        btnMiniFinish.setOnClickListener(finishListener)

        btnReturnPrevCam.setOnClickListener {
            mapController.returnToPreviousCamera()
            btnReturnPrevCam.visibility = if (mapController.hasSavedCamera()) View.VISIBLE else View.GONE
        }

        btnStartNav.setOnClickListener { startNavigationGuidance() }
        btnReturnStart.setOnClickListener { computeReturnToStart() }
        btnCancelRoute.setOnClickListener { clearNavigationAndRoute() }
        btnTtsToggle.setOnClickListener {
            ttsEnabled = !ttsEnabled
            btnTtsToggle.text = if (ttsEnabled) "Loa: Bật" else "Loa: Tắt"
        }

        btnReplayPlay.setOnClickListener { toggleReplayPlay() }
        btnReplayClose.setOnClickListener { stopReplay() }
        btnReplaySpeed.setOnClickListener {
            replaySpeed = when (replaySpeed) {
                1 -> 2
                2 -> 5
                5 -> 10
                else -> 1
            }
            btnReplaySpeed.text = "${replaySpeed}×"
        }
        seekReplay.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(sb: SeekBar?, progress: Int, fromUser: Boolean) {
                if (fromUser && replayTotalMs > 0) {
                    replayCurrentMs = (replayTotalMs * progress) / 1000L
                    renderReplayAt(replayCurrentMs)
                }
            }
            override fun onStartTrackingTouch(sb: SeekBar?) {}
            override fun onStopTrackingTouch(sb: SeekBar?) {}
        })
    }

    private fun initTts() {
        tts = TextToSpeech(this) { status ->
            if (status == TextToSpeech.SUCCESS) {
                val res = tts?.setLanguage(Locale("vi", "VN"))
                ttsReady = res != TextToSpeech.LANG_MISSING_DATA && res != TextToSpeech.LANG_NOT_SUPPORTED
            }
        }
    }

    private fun switchProfile(profile: String) {
        if (currentProfile == profile) return
        if (SessionStateBus.latestSnapshot?.state in setOf("recording","acquiring","paused","signal_lost")) {
            toast("Hãy kết thúc hành trình trước khi đổi chế độ.")
            return
        }
        val dest = routeDestination
        val origin = routeOrigin
        clearNavigationAndRoute()
        currentProfile = profile
        mapController.profile = profile
        updateProfileUi()
        refreshRoads()
        if (origin != null && dest != null) requestRoute(origin,dest,"Đích đến")
    }

    private fun updateProfileUi() {
        val walkSelected = currentProfile == "walk"
        val activeBg = Color.parseColor(if (isNightTheme) "#66FFDD" else "#103B3E")
        val activeTxt = Color.parseColor(if (isNightTheme) "#0B1B2E" else "#FFFFFF")
        val inactiveTxt = Color.parseColor(if (isNightTheme) "#CFE6EE" else "#103B3E")

        btnWalk.backgroundTintList = ColorStateList.valueOf(if (walkSelected) activeBg else Color.TRANSPARENT)
        btnWalk.setTextColor(if (walkSelected) activeTxt else inactiveTxt)
        btnBike.backgroundTintList = ColorStateList.valueOf(if (!walkSelected) activeBg else Color.TRANSPARENT)
        btnBike.setTextColor(if (!walkSelected) activeTxt else inactiveTxt)
        txtRateLabel.text = if (walkSelected) "Nhịp độ · phút/km" else "TB · km/h"
    }

    private fun applyChromeTheme(night: Boolean) {
        WindowCompat.getInsetsController(window, window.decorView).apply {
            isAppearanceLightStatusBars = !night
            isAppearanceLightNavigationBars = !night
        }
        val surface = Color.parseColor(if (night) "#E610233A" else "#FAFFFFFF")
        val ink = Color.parseColor(if (night) "#E6F4F8" else "#103B3E")
        val muted = Color.parseColor(if (night) "#99CFE6EE" else "#88103B3E")
        val accent = Color.parseColor(if (night) "#66FFDD" else "#008864")

        btnSearchBar.backgroundTintList = ColorStateList.valueOf(surface)
        profilePill.backgroundTintList = ColorStateList.valueOf(surface)
        bottomPanel.backgroundTintList = ColorStateList.valueOf(surface)
        routeCard.backgroundTintList = ColorStateList.valueOf(surface)
        replayCard.backgroundTintList = ColorStateList.valueOf(surface)
        btnHistory.backgroundTintList = ColorStateList.valueOf(surface)
        btnLayers.backgroundTintList = ColorStateList.valueOf(surface)
        btnToggle2d.backgroundTintList = ColorStateList.valueOf(surface)
        btnLocate.backgroundTintList = ColorStateList.valueOf(surface)
        btnHistory.setColorFilter(ink)
        btnLayers.setColorFilter(ink)
        btnLocate.setColorFilter(ink)
        btnToggle2d.setTextColor(ink)

        txtBrand.setTextColor(accent)
        txtSearchPrompt.setTextColor(muted)
        txtPanelHeader.setTextColor(ink)
        txtDistVal.setTextColor(ink)
        txtDistLabel.setTextColor(muted)
        txtTimeVal.setTextColor(ink)
        txtTimeLabel.setTextColor(muted)
        txtRateVal.setTextColor(ink)
        txtRateLabel.setTextColor(muted)
        txtRouteSummary.setTextColor(ink)
        txtReplayTitle.setTextColor(ink)
        txtAttribution.setBackgroundColor(Color.parseColor(if (night) "#B80B1B2E" else "#B8FFFFFF"))
        txtAttribution.setTextColor(ink)
        updateProfileUi()
    }

    private fun onStartGpsClicked() {
        if (demoRunning) stopDemoSimulation()
        ensureLocationPermissions {
            val intent = Intent(this, TrackingForegroundService::class.java).apply {
                action = TrackingForegroundService.ACTION_START
                putExtra(TrackingForegroundService.EXTRA_PROFILE, currentProfile)
            }
            ContextCompat.startForegroundService(this, intent)
            mapController.followUser = true
        }
    }

    private fun sendServiceAction(action: String) {
        val intent = Intent(this, TrackingForegroundService::class.java).setAction(action)
        startService(intent)
    }

    private fun ensureLocationPermissions(onGranted: () -> Unit) {
        val fine = ContextCompat.checkSelfPermission(this, Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED
        val coarse = ContextCompat.checkSelfPermission(this, Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED
        val notifOk = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
        } else true

        if ((fine || coarse) && notifOk) {
            onGranted()
            return
        }
        pendingActionAfterPermission = onGranted
        val perms = mutableListOf(
            Manifest.permission.ACCESS_FINE_LOCATION,
            Manifest.permission.ACCESS_COARSE_LOCATION
        )
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && !notifOk) {
            perms.add(Manifest.permission.POST_NOTIFICATIONS)
        }
        permLauncher.launch(perms.toTypedArray())
    }

    @SuppressLint("MissingPermission")
    private fun recenterOrRequestLocation() {
        val snap = SessionStateBus.latestSnapshot
        if (snap?.lastLat != null && snap.lastLon != null) {
            mapController.recenterOn(snap.lastLat, snap.lastLon)
            return
        }
        if (demoRunning && demoCoords.isNotEmpty()) {
            val p = demoCoords[demoIdx]
            mapController.recenterOn(p.first, p.second)
            return
        }
        ensureLocationPermissions {
            val lm = getSystemService(Context.LOCATION_SERVICE) as LocationManager
            val loc = try {
                lm.getLastKnownLocation(LocationManager.GPS_PROVIDER)
                    ?: lm.getLastKnownLocation(LocationManager.NETWORK_PROVIDER)
            } catch (_: SecurityException) {
                null
            }
            if (loc != null) {
                mapController.updateUserLocation(loc.latitude, loc.longitude, loc.accuracy.toDouble(), null, null)
                mapController.recenterOn(loc.latitude, loc.longitude)
            } else {
                Toast.makeText(this, "Chưa có vị trí GPS. Đang hiển thị bản đồ Việt Nam.", Toast.LENGTH_SHORT).show()
                mapController.frameVietnamOverview(animated = true, pushPrevious = false)
            }
        }
    }

    // -------------------------------------------------------------------------
    // Tracking Snapshot Observer (Restores UI cleanly on Activity recreation)
    // -------------------------------------------------------------------------
    override fun onSnapshotUpdated(
        snapshot: TrackerSnapshotDto,
        points: List<TrackPointDto>,
        storageError: Boolean
    ) {
        if (demoRunning) return
        val active = snapshot.state in setOf("acquiring", "recording", "paused", "signal_lost")
        idleActions.visibility = if (active) View.GONE else View.VISIBLE
        activeActions.visibility = if (active) View.VISIBLE else View.GONE
        syncMiniControls(snapshot)

        if (active && snapshot.profile != currentProfile) {
            clearNavigationAndRoute()
            currentProfile = snapshot.profile
            mapController.profile = currentProfile
            updateProfileUi()
            refreshRoads()
        }
        if (isNavigating && !active) clearNavigationAndRoute()
        if (active) {
            txtPanelHeader.text = when (snapshot.state) {
                "acquiring" -> "Đang tìm tín hiệu GPS…"
                "paused" -> "Đang tạm dừng ghi"
                "signal_lost" -> "Mất tín hiệu GPS — đang chờ"
                else -> "Đang ghi · ${if (snapshot.profile == "bike") "Xe đạp" else "Đi bộ"}"
            }
            btnPauseResume.text = if (snapshot.state == "paused") getString(R.string.resume) else getString(R.string.pause)
            btnMiniPause.text = btnPauseResume.text
            val validMetrics = snapshot.distanceM >= 5.0 && snapshot.activeMs > 0L
            txtDistVal.text = VeloFormatters.formatDistanceKm(snapshot.distanceM, validMetrics)
            txtTimeVal.text = VeloFormatters.formatDuration(snapshot.activeMs)
            txtRateVal.text = VeloFormatters.formatPaceOrSpeed(snapshot.profile, snapshot.avgSpeedKmh, snapshot.walkPaceMinPerKm)
        } else {
            txtPanelHeader.text = if (snapshot.state == "saved") "Đã lưu hành trình vào thiết bị" else "Sẵn sàng ghi hành trình"
            if (snapshot.state == "idle") {
                txtDistVal.text = "—"
                txtTimeVal.text = "00:00"
                txtRateVal.text = "—"
            }
        }

        if (points.isNotEmpty()) {
            mapController.setRecordedPoints(points)
        }
        if (snapshot.lastLat != null && snapshot.lastLon != null) {
            mapController.updateUserLocation(
                snapshot.lastLat,
                snapshot.lastLon,
                snapshot.lastAccuracyM ?: 10.0,
                snapshot.lastBearingDeg,
                snapshot.lastSpeedMps
            )
            if (isNavigating && currentFix() == null) {
                txtManeuverInstr.text = "Đang chờ GPS mới"
                txtManeuverDist.text = "—"
                tts?.stop()
            } else if (isNavigating && matcherHandle != 0L) {
                updateNavigationMatch(snapshot.lastLat, snapshot.lastLon, snapshot.lastAccuracyM ?: 10.0, snapshot.lastBearingDeg)
            }
        }
        if (storageError) {
            Toast.makeText(this, "Bộ nhớ thiết bị gần đầy — không thể ghi thêm điểm GPS", Toast.LENGTH_LONG).show()
        }
        refreshStatusPill()
    }

    private fun syncMiniControls(snap: TrackerSnapshotDto?) {
        val active = snap?.state in setOf("acquiring", "recording", "paused", "signal_lost")
        val showMini = active && panelCollapsed
        btnMiniPause.visibility = if (showMini) View.VISIBLE else View.GONE
        btnMiniFinish.visibility = if (showMini) View.VISIBLE else View.GONE
    }

    private fun refreshStatusPill() {
        val msg = when {
            atlasProgress != null -> "Đang mở đường Việt Nam · $atlasProgress%"
            atlasIssue != null -> atlasIssue
            demoRunning -> "Đi thử · Mô phỏng Hồ Gươm (không lưu lịch sử)"
            mapController.isUsingFallback -> "Chế độ bản đồ dự phòng 2D"
            selectedOrigin != null && activeRoute == null -> "Đã chọn điểm đi · Nhấn giữ để chọn đích"
            roadArchive.installed -> "Ngoại tuyến · Đường thử nghiệm"
            isOfflineBanner -> "Ngoại tuyến · Đang dùng dữ liệu trên máy"
            else -> null
        }
        if (msg == null) {
            txtStatusPill.visibility = View.GONE
        } else {
            txtStatusPill.text = msg
            txtStatusPill.visibility = View.VISIBLE
        }
    }

    // -------------------------------------------------------------------------
    // Isolated Simulation ("Đi thử")
    // -------------------------------------------------------------------------
    private fun loadDemoLoopOverlay() {
        val raw = assets.open("data/demo_hoan_kiem.geojson").bufferedReader().use { it.readText() }
        val coords = JSONObject(raw).getJSONObject("geometry").getJSONArray("coordinates")
        val pts = ArrayList<Pair<Double, Double>>(coords.length())
        for (i in 0 until coords.length()) {
            val c = coords.getJSONArray(i)
            pts.add(c.getDouble(1) to c.getDouble(0))
        }
        demoCoords = pts
        mapController.setRecordedSegments(listOf(pts))
    }

    private fun toggleDemoSimulation() {
        if (demoRunning) {
            stopDemoSimulation()
            return
        }
        loadDemoLoopOverlay()
        if (demoCoords.isEmpty()) return
        demoRunning = true
        demoIdx = 0
        demoDistM = 0.0
        demoActiveMs = 0L
        btnDemo.text = "Dừng thử"
        val first = demoCoords[0]
        mapController.recenterOn(first.first, first.second)
        mapController.updateUserLocation(first.first, first.second, 4.0, 118.0, 1.4)
        updateDemoMetrics()
        refreshStatusPill()
        mainHandler.postDelayed(demoRunnable, 800L)
    }

    private fun stopDemoSimulation() {
        demoRunning = false
        mainHandler.removeCallbacks(demoRunnable)
        btnDemo.text = getString(R.string.demo_walk)
        mapController.setRecordedSegments(emptyList())
        txtDistVal.text = "—"
        txtTimeVal.text = "00:00"
        txtRateVal.text = "—"
        refreshStatusPill()
    }

    private fun updateDemoMetrics() {
        val valid = demoDistM >= 5.0 && demoActiveMs > 0L
        txtPanelHeader.text = "Đi thử (mô phỏng · không lưu)"
        txtDistVal.text = VeloFormatters.formatDistanceKm(demoDistM, valid)
        txtTimeVal.text = VeloFormatters.formatDuration(demoActiveMs)
        val spdKmh = if (valid) 3.6 * demoDistM / (demoActiveMs / 1000.0) else null
        val pace = if (valid) (demoActiveMs / 60000.0) / (demoDistM / 1000.0) else null
        txtRateVal.text = VeloFormatters.formatPaceOrSpeed(currentProfile, spdKmh, pace)
    }

    // -------------------------------------------------------------------------
    // Layers Menu (Toàn Việt Nam, Day/Night, Detail, Offline Packs, Credits)
    // -------------------------------------------------------------------------
    private fun showLayersDialog() {
        val items = arrayOf(
            "Toàn Việt Nam (bao gồm Hoàng Sa & Trường Sa)",
            if (isNightTheme) "Chuyển giao diện Ban ngày" else "Chuyển giao diện Ban đêm",
            if (isLowDetail) "Chi tiết 3D: Tiết kiệm → Đầy đủ" else "Chi tiết 3D: Đầy đủ → Tiết kiệm",
            "Gói dữ liệu ngoại tuyến & Kiểm tra SHA-256",
            "Nguồn dữ liệu & Giấy phép (OSM / ODbL)"
        )
        AlertDialog.Builder(this)
            .setTitle("Lớp bản đồ & Tùy chọn")
            .setItems(items) { _, which ->
                when (which) {
                    0 -> {
                        mapController.frameVietnamOverview(animated = true, pushPrevious = true)
                        btnReturnPrevCam.visibility = if (mapController.hasSavedCamera()) View.VISIBLE else View.GONE
                    }
                    1 -> {
                        isNightTheme = !isNightTheme
                        mapController.applyStyle(isNightTheme, isLowDetail)
                        applyChromeTheme(isNightTheme)
                    }
                    2 -> {
                        isLowDetail = !isLowDetail
                        mapController.applyStyle(isNightTheme, isLowDetail)
                    }
                    3 -> showOfflinePacksDialog()
                    4 -> showCreditsDialog()
                }
            }
            .setNegativeButton("Đóng", null)
            .show()
    }

    private fun showOfflinePacksDialog() {
        val freeMb = packManager.availableFreeBytes() / (1024L * 1024L)
        if (bundledRoads) {
            val state = atlasProgress?.let { "Đang chuẩn bị: $it%" } ?: atlasIssue
                ?: "Đã có sẵn: ${RoadArchive.vietnam.title}"
            val dialog = AlertDialog.Builder(this).setTitle("Đường ngoại tuyến")
                .setMessage("$state\n\nĐã tích hợp trong ứng dụng. Không cần nhập tệp. Trống $freeMb MB.\n\nPhóng to đến đường phố và nhấn giữ để chọn điểm đi và đích. Chỉ hỗ trợ chặng ngắn; có thể thiếu lối vào và lệnh cấm rẽ. Ưu tiên biển báo thực tế.\n\n© OpenStreetMap contributors · ODbL 1.0\nopenstreetmap.org/copyright")
                .setNegativeButton("Đóng", null)
            if (atlasIssue != null) dialog.setPositiveButton("Thử lại") { _, _ -> startEmbeddedRoads() }
            dialog.show()
            return
        }
        val status = if (!roadArchive.installed) "Chỉ có gói có sẵn ở trung tâm Hà Nội."
                     else "Đang dùng: " + (roadArchive.title ?: "Tệp bị lỗi, cần nhập lại.")
        val builder = AlertDialog.Builder(this)
            .setTitle("Đường ngoại tuyến")
            .setMessage("$status\n\nTrống $freeMb MB. Chọn một tệp .velo đầy đủ hoặc nhấn giữ để chọn cùng lúc cả ba tệp .p01, .p02, .p03 đã tải về máy. Gói mới thay gói cũ sau khi xác thực.\n\nPhóng to tới đường phố rồi nhấn giữ để chọn điểm đi và đích. Chỉ hỗ trợ chặng ngắn trên đường đã có dữ liệu. Chưa có đủ lệnh cấm rẽ và lối vào. Ưu tiên biển báo thực tế.\n\n© OpenStreetMap contributors · ODbL 1.0\nopenstreetmap.org/copyright")
            .setPositiveButton("Nhập tệp") { _, _ -> importRoads.launch(arrayOf("*/*")) }
            .setNegativeButton("Đóng", null)
        if (roadArchive.installed) {
            builder.setNeutralButton("Gỡ gói") { _, _ ->
                AlertDialog.Builder(this).setMessage("Gỡ gói đường đã nhập? Lịch sử vẫn được giữ.")
                    .setPositiveButton("Gỡ") { _, _ ->
                        bgPool.execute {
                            val ok = roadArchive.remove()
                            runOnUiThread {
                                if (isFinishing || isDestroyed) return@runOnUiThread
                                if (ok) { clearNavigationAndRoute(); refreshRoads() }
                                toast(if (ok) "Đã gỡ gói đường." else "Chưa thể gỡ gói.")
                            }
                        }
                    }.setNegativeButton("Hủy", null).show()
            }
        }
        builder.show()
    }



    private fun showCreditsDialog() {
        val msg = """
            • Dữ liệu bản đồ & định tuyến: © OpenStreetMap contributors (ODbL - openstreetmap.org/copyright)
            • Gói đường: Geofabrik Việt Nam · 13/12/2026 · opendatacommons.org/licenses/odbl/1-0/
            • Vector Tiles & Font SDF: OpenFreeMap (snapshot 20261122_124456_pt), OpenMapTiles, Noto Sans (SIL OFL 1.1)
            • Tổng quan quốc gia: Natural Earth 1:10m (Public Domain / CC0)
            • Quần đảo Hoàng Sa (TP. Đà Nẵng) & Quần đảo Trường Sa (Tỉnh Khánh Hòa): Đối chiếu theo hệ tọa độ WGS84 và tài liệu địa lý Việt Nam.
            • Quyền riêng tư: Lịch sử chuyến đi lưu hoàn toàn trên thiết bị, không phân tích người dùng, không tải lộ trình cá nhân lên máy chủ.
        """.trimIndent()
        AlertDialog.Builder(this)
            .setTitle("Nguồn dữ liệu & Quyền riêng tư")
            .setMessage(msg)
            .setPositiveButton("Đóng", null)
            .show()
    }

    // -------------------------------------------------------------------------
    // Search (Offline accented/unaccented + Opt-in Online Nominatim)
    // -------------------------------------------------------------------------
    private fun showSearchDialog() {
        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(36, 20, 36, 12)
        }
        val input = EditText(this).apply {
            hint = "Nhập tên đảo, thành phố, đường phố…"
            minHeight = (48 * resources.displayMetrics.density).toInt()
        }
        val btnOnline = Button(this).apply {
            text = "Tìm trực tuyến (Nominatim OSM)"
            isAllCaps = false
        }
        val listView = ListView(this).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, (300 * resources.displayMetrics.density).toInt())
        }
        container.addView(input)
        container.addView(btnOnline)
        container.addView(listView)

        var currentResults = VeloNative.parseSearchPlaces(VeloNative.nativeSearchPlaces("", 20))
        val adapter = ArrayAdapter(this, android.R.layout.simple_list_item_2, android.R.id.text1, mutableListOf<String>())
        fun refreshList(results: List<SearchPlaceDto>) {
            currentResults = results
            adapter.clear()
            for (r in results) {
                val badge = when (r.kind) {
                    "archipelago" -> "[Quần đảo]"
                    "city" -> "[Thành phố]"
                    "street" -> "[Đường phố]"
                    else -> "[Địa điểm]"
                }
                adapter.add("${r.name}  $badge\n${r.subtitle}")
            }
            adapter.notifyDataSetChanged()
        }
        listView.adapter = adapter
        refreshList(currentResults)

        val dlg = AlertDialog.Builder(this)
            .setTitle("Tìm địa điểm (Ngoại tuyến)")
            .setView(container)
            .setNegativeButton("Đóng", null)
            .create()

        input.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                val res = VeloNative.parseSearchPlaces(VeloNative.nativeSearchPlaces(s?.toString() ?: "", 20))
                refreshList(res)
            }
            override fun afterTextChanged(s: Editable?) {}
        })

        listView.setOnItemClickListener { _, _, pos, _ ->
            val place = currentResults.getOrNull(pos) ?: return@setOnItemClickListener
            dlg.dismiss()
            if (place.kind == "archipelago") {
                mapController.zoomToArchipelago(place.id)
            } else {
                mapController.flyTo(place.lat, place.lon, if (roadArchive.installed && place.kind == "city") 15.0 else place.zoomTarget, if (place.kind == "city") 0.0 else 48.0, 0.0)
                if (place.kind != "city") {
                    computeAndPreviewRouteTo(place.lat, place.lon, place.name)
                }
            }
        }

        btnOnline.setOnClickListener {
            val q = input.text.toString().trim()
            if (q.length < 2) {
                Toast.makeText(this, "Nhập ít nhất 2 ký tự để tìm trực tuyến", Toast.LENGTH_SHORT).show()
                return@setOnClickListener
            }
            val performOnline = {
                bgPool.execute {
                    try {
                        val enc = URLEncoder.encode(q, "UTF-8")
                        val url = "https://nominatim.openstreetmap.org/search?format=json&limit=8&countrycodes=vn&accept-language=vi&q=$enc"
                        val req = Request.Builder().url(url).header("User-Agent", "VeloAndroid/0.5.0").build()
                        val body = OkHttpClient().newCall(req).execute().use { it.body?.string() ?: "[]" }
                        val arr = JSONArray(body)
                        val online = mutableListOf<SearchPlaceDto>()
                        for (i in 0 until arr.length()) {
                            val o = arr.getJSONObject(i)
                            online.add(
                                SearchPlaceDto(
                                    id = "osm.${o.optString("place_id")}",
                                    name = o.optString("display_name").substringBefore(","),
                                    kind = "poi",
                                    lat = o.getDouble("lat"),
                                    lon = o.getDouble("lon"),
                                    subtitle = o.optString("display_name"),
                                    zoomTarget = 16.5
                                )
                            )
                        }
                        mainHandler.post { refreshList(online) }
                    } catch (_: Throwable) {
                        mainHandler.post { Toast.makeText(this, "Không thể kết nối tìm kiếm trực tuyến", Toast.LENGTH_SHORT).show() }
                    }
                }
            }
            if (onlineSearchConsented) {
                performOnline()
            } else {
                AlertDialog.Builder(this)
                    .setTitle("Xác nhận gửi truy vấn")
                    .setMessage("Tìm kiếm trực tuyến sẽ gửi từ khóa tìm kiếm tới máy chủ OpenStreetMap Nominatim (không gửi lịch sử hay vị trí cá nhân). Bạn có đồng ý?")
                    .setPositiveButton("Đồng ý") { _, _ ->
                        onlineSearchConsented = true
                        performOnline()
                    }
                    .setNegativeButton("Hủy", null)
                    .show()
            }
        }

        dlg.show()
    }

    // -------------------------------------------------------------------------
    // Routing & Turn-by-turn Guidance
    // -------------------------------------------------------------------------
    private fun computeAndPreviewRouteTo(destLat: Double, destLon: Double, label: String) {
        val fix = currentFix()
        val origin = selectedOrigin ?: fix?.let { it.lastLat!! to it.lastLon!! }
        if (origin == null) {
            toast("Chưa có vị trí GPS mới. Nhấn giữ một đường trên bản đồ để đặt điểm đi.")
            return
        }
        requestRoute(origin, destLat to destLon, label)
    }

    private fun requestRoute(origin: Pair<Double,Double>, dest: Pair<Double,Double>, label: String, retry: Boolean = false) {
        if (atlasProgress != null) {
            toast("Đang chuẩn bị đường Việt Nam, vui lòng đợi.")
            return
        }
        if (!retry) clearNavigationAndRoute()
        val request = ++routeGeneration
        val mode = currentProfile
        val regional = roadArchive.installed
        routing = true
        bgPool.execute {
            val result = runCatching {
                val json = if (regional) {
                    roadArchive.route(mode, origin, dest)
                } else VeloNative.nativeComputeRoute(mode,origin.first,origin.second,dest.first,dest.second)
                val res = VeloNative.parseRouteResult(json)
                require(res.ok && res.coordinates.size >= 2 && res.distanceM > 0.0 && res.profile == mode) {
                    if (!regional) res.messageVi ?: "Chỉ có dữ liệu thử nghiệm tại Hà Nội."
                    else when (JSONObject(json).optString("error")) {
                        "overview_only" -> "Quần đảo chỉ có bản đồ tổng quan."
                        "off_road" -> "Điểm cách đường quá xa. Hãy chọn điểm trên đường."
                        "window_limit", "route_limit" -> "Hãy chọn chặng ngắn hơn."
                        else -> "Chưa tìm được đường phù hợp trong vùng này. Hãy thử điểm khác hoặc chặng ngắn hơn."
                    }
                }
                res
            }
            runOnUiThread {
                if (isFinishing || isDestroyed || request != routeGeneration || currentProfile != mode) return@runOnUiThread
                routing = false
                result.onFailure { err ->
                    if (retry) txtManeuverInstr.text = "Chưa tìm được đường mới"
                    toast(if (err is IllegalArgumentException) err.message ?: "Chưa có dữ liệu." else "Không đọc được dữ liệu đường.")
                }.onSuccess { res ->
                    if (retry && res.previewOnly) clearNavigationAndRoute()
                    routeOrigin = origin
                    routeDestination = dest
                    activeRoute = res
                    mapController.setPlannedRoute(res.coordinates, res.coordinates, res.maneuvers.firstOrNull()?.let { it.lat to it.lon })
                    val dist = if (res.distanceM >= 1000) String.format("%.2f km", res.distanceM / 1000.0) else res.distanceM.toInt().toString() + " m"
                    val minutes = (res.durationS/60).toInt().coerceAtLeast(1)
                    val modeVi = if (mode=="bike") "Xe đạp" else "Đi bộ"
                    btnStartNav.isEnabled = !res.previewOnly
                    txtRouteSummary.text = if (res.previewOnly) {
                        toast("Đường vòng quá xa, có thể thiếu dữ liệu qua cầu hoặc lối vào. Chưa hỗ trợ dẫn đường.")
                        "$modeVi · Vòng xa $dist · Chỉ xem trước"
                    } else "$label · $modeVi: $dist · Khoảng $minutes phút"
                    routeCard.visibility = View.VISIBLE
                    refreshStatusPill()
                    if (retry && !res.previewOnly) startNavigationGuidance()
                }
            }
        }
    }


    private fun startNavigationGuidance() {
        val route = activeRoute ?: return
        if (route.previewOnly) return
        val fix = currentFix()
        if (fix == null) {
            toast("Chỉ đang xem trước. Bật ghi GPS và đợi tín hiệu chính xác để dẫn đường.")
            return
        }
        val live = fix.lastLat!! to fix.lastLon!!
        val origin = route.coordinates.firstOrNull() ?: return
        val gap = FloatArray(1)
        android.location.Location.distanceBetween(live.first,live.second,origin.second,origin.first,gap)
        if (gap[0] > 35f) {
            val dest = routeDestination ?: return
            selectedOrigin = null
            toast("Điểm đi khác vị trí hiện tại. Đang tính lại từ GPS, hãy kiểm tra rồi bắt đầu.")
            requestRoute(live,dest,"Từ vị trí của tôi")
            return
        }
        if (matcherHandle != 0L) {
            VeloNative.nativeMatcherDestroy(matcherHandle)
        }
        matcherHandle = VeloNative.nativeMatcherCreate(route.rawJson)
        if (matcherHandle == 0L) { isNavigating = false; toast("Không thể bắt đầu dẫn đường."); return }
        selectedOrigin = null
        isNavigating = true
        lastMatched = -1L
        maneuverBanner.visibility = View.VISIBLE
        val first = route.maneuvers.firstOrNull()
        txtManeuverDist.text = VeloFormatters.formatManeuverDistance(first?.distanceM ?: route.distanceM)
        txtManeuverInstr.text = first?.instructionVi ?: "Đi thẳng theo lộ trình"
        route.coordinates.firstOrNull()?.let { (lon, lat) ->
            mapController.recenterOn(lat, lon)
        }
    }

    private fun updateNavigationMatch(lat: Double, lon: Double, acc: Double, bearing: Double?) {
        if (matcherHandle == 0L) return
        val now = currentFix()?.lastFixMs ?: return
        if (now <= lastMatched) return
        lastMatched = now
        val m = VeloNative.parseMatchState(
            VeloNative.nativeMatcherUpdate(
                matcherHandle,
                now,
                lat,
                lon,
                acc,
                bearing != null,
                bearing ?: 0.0
            )
        )
        txtManeuverDist.text = VeloFormatters.formatManeuverDistance(m.distanceToNextManeuverM)
        txtManeuverInstr.text = m.nextInstructionVi
        if (ttsEnabled && ttsReady && m.voicePromptVi != null) {
            tts?.speak(m.voicePromptVi, TextToSpeech.QUEUE_FLUSH, null, "velo_cue_${m.activeManeuverIdx}")
        }
        if (m.arrived) {
            clearNavigationAndRoute()
            toast("Bạn đã đến đích.")
        } else if (m.rerouteNeeded && !routing && now - lastRetry > 12000) {
            lastRetry = now
            requestRoute(lat to lon, routeDestination ?: return, "Định tuyến lại", retry = true)
        }
    }

    private fun computeReturnToStart() {
        val from = routeDestination ?: return
        val to = routeOrigin ?: return
        selectedOrigin = from
        requestRoute(from, to, "Quay về xuất phát")
    }

    private fun clearNavigationAndRoute() {
        ++routeGeneration
        routing = false
        routeOrigin = null
        tts?.stop()
        isNavigating = false
        if (matcherHandle != 0L) {
            VeloNative.nativeMatcherDestroy(matcherHandle)
            matcherHandle = 0L
        }
        activeRoute = null
        routeDestination = null
        maneuverBanner.visibility = View.GONE
        routeCard.visibility = View.GONE
        mapController.clearRoute()
    }

    // -------------------------------------------------------------------------
    // History, Recovery, Replay & Segmented GPX Export
    // -------------------------------------------------------------------------
    private fun checkInterruptedSession() {
        val cp = db.getInterruptedCheckpoint() ?: return
        val engJson = JSONObject(cp.checkpointJson)
        val distStr = String.format("%.2f km", engJson.optDouble("distance_m", 0.0) / 1000.0)
        AlertDialog.Builder(this)
            .setTitle("Phát hiện hành trình chưa hoàn tất")
            .setMessage("Có một hành trình ($distStr) bị gián đoạn trước đó. Bạn muốn tiếp tục trong đoạn mới, lưu phần đã đi, hay hủy bỏ?")
            .setPositiveButton("Tiếp tục (đoạn mới)") { _, _ ->
                ensureLocationPermissions {
                    val intent = Intent(this, TrackingForegroundService::class.java).apply {
                        action = TrackingForegroundService.ACTION_RECOVER_RESUME
                        putExtra(TrackingForegroundService.EXTRA_CHECKPOINT_JSON, cp.checkpointJson)
                    }
                    ContextCompat.startForegroundService(this, intent)
                }
            }
            .setNeutralButton("Lưu phần đã đi") { _, _ ->
                val h = VeloNative.nativeTrackerCreate(cp.checkpointJson)
                val snap = VeloNative.parseSnapshot(
                    VeloNative.nativeTrackerCommand(h, "recover_save", "", "walk", SystemClock.elapsedRealtime(), System.currentTimeMillis())
                )
                VeloNative.nativeTrackerDestroy(h)
                db.persistDelta(snap, emptyList(), null)
                Toast.makeText(this, "Đã lưu phần hành trình", Toast.LENGTH_SHORT).show()
            }
            .setNegativeButton("Hủy bỏ") { _, _ ->
                AlertDialog.Builder(this)
                    .setTitle("Xác nhận xóa")
                    .setMessage("Bạn chắc chắn muốn hủy bỏ hành trình chưa lưu này?")
                    .setPositiveButton("Xóa") { _, _ ->
                        db.deleteTrip(cp.tripId)
                        db.clearCheckpoint()
                    }
                    .setNegativeButton("Quay lại", null)
                    .show()
            }
            .show()
    }

    private fun showHistoryDialog() {
        val trips = db.listSavedTrips()
        if (trips.isEmpty()) {
            AlertDialog.Builder(this)
                .setTitle("Lịch sử hành trình")
                .setMessage("Chưa có hành trình thực tế nào được lưu.\n(Các lần Đi thử mô phỏng không lưu vào lịch sử).")
                .setPositiveButton("Đóng", null)
                .show()
            return
        }
        val labels = trips.map { t ->
            val dKm = String.format("%.2f km", t.distanceM / 1000.0)
            val dur = VeloFormatters.formatDuration(t.activeMs)
            "${t.name}\n$dKm · $dur · ${t.segmentCount} đoạn"
        }.toTypedArray()

        AlertDialog.Builder(this)
            .setTitle("Lịch sử (${trips.size} hành trình)")
            .setItems(labels) { _, idx ->
                showTripActionsDialog(trips[idx])
            }
            .setNeutralButton("Xóa tất cả") { _, _ ->
                AlertDialog.Builder(this)
                    .setTitle("Xác nhận xóa toàn bộ lịch sử")
                    .setMessage("Thao tác này sẽ xóa vĩnh viễn tất cả ${trips.size} hành trình trên thiết bị.")
                    .setPositiveButton("Xóa hết") { _, _ ->
                        db.clearAllSavedTrips()
                        Toast.makeText(this, "Đã xóa lịch sử", Toast.LENGTH_SHORT).show()
                    }
                    .setNegativeButton("Hủy", null)
                    .show()
            }
            .setPositiveButton("Đóng", null)
            .show()
    }

    private fun showTripActionsDialog(trip: SavedTripSummary) {
        val opts = arrayOf("Phát lại hành trình (Replay)", "Xuất tệp GPX", "Xóa hành trình này")
        AlertDialog.Builder(this)
            .setTitle(trip.name)
            .setItems(opts) { _, which ->
                when (which) {
                    0 -> startReplay(trip)
                    1 -> {
                        val ptsJson = db.getTripPointsJson(trip.tripId)
                        pendingGpxPayload = VeloNative.nativeExportGpx(trip.name, trip.profile, ptsJson)
                        gpxExportLauncher.launch("${trip.tripId}.gpx")
                    }
                    2 -> {
                        db.deleteTrip(trip.tripId)
                        Toast.makeText(this, "Đã xóa ${trip.name}", Toast.LENGTH_SHORT).show()
                    }
                }
            }
            .setNegativeButton("Đóng", null)
            .show()
    }

    private fun startReplay(trip: SavedTripSummary) {
        stopReplay()
        val pts = db.getTripPoints(trip.tripId)
        if (pts.isEmpty()) {
            Toast.makeText(this, "Hành trình không có điểm tọa độ", Toast.LENGTH_SHORT).show()
            return
        }
        val ptsJson = db.getTripPointsJson(trip.tripId)
        replayHandle = VeloNative.nativeReplayCreate(ptsJson)
        val lastFrame = VeloNative.parseReplayFrame(VeloNative.nativeReplayFrame(replayHandle, Long.MAX_VALUE / 2))
        replayTotalMs = lastFrame.totalActiveMs
        replayCurrentMs = 0L
        replayPlaying = true
        replaySpeed = 1
        replayLastTickMs = SystemClock.elapsedRealtime()

        mapController.setRecordedPoints(pts)
        mapController.flyTo(pts.first().lat, pts.first().lon, 16.8, 45.0, 0.0)
        replayCard.visibility = View.VISIBLE
        btnReplayPlay.text = "Tạm dừng"
        btnReplaySpeed.text = "1×"
        seekReplay.max = 1000
        txtReplayTitle.text = "Phát lại: ${trip.name}"
        renderReplayAt(0L)
        mainHandler.postDelayed(replayRunnable, 50L)
    }

    private fun toggleReplayPlay() {
        if (replayHandle == 0L) return
        replayPlaying = !replayPlaying
        if (replayPlaying) {
            if (replayCurrentMs >= replayTotalMs) replayCurrentMs = 0L
            replayLastTickMs = SystemClock.elapsedRealtime()
            btnReplayPlay.text = "Tạm dừng"
            mainHandler.postDelayed(replayRunnable, 50L)
        } else {
            btnReplayPlay.text = "Phát"
            mainHandler.removeCallbacks(replayRunnable)
        }
    }

    private fun renderReplayAt(ms: Long) {
        if (replayHandle == 0L) return
        val frame = VeloNative.parseReplayFrame(VeloNative.nativeReplayFrame(replayHandle, ms))
        mapController.updateUserLocation(frame.lat, frame.lon, 4.0, frame.bearingDeg, 2.0)
        seekReplay.progress = (frame.progress * 1000.0).toInt().coerceIn(0, 1000)
        txtDistVal.text = VeloFormatters.formatDistanceKm(frame.distanceM, frame.distanceM >= 5.0)
        txtTimeVal.text = VeloFormatters.formatDuration(frame.elapsedActiveMs)
    }

    private fun stopReplay() {
        replayPlaying = false
        mainHandler.removeCallbacks(replayRunnable)
        if (replayHandle != 0L) {
            VeloNative.nativeReplayDestroy(replayHandle)
            replayHandle = 0L
        }
        replayCard.visibility = View.GONE
        mapController.setRecordedSegments(emptyList())
    }

    private fun approxMeters(lat1: Double, lon1: Double, lat2: Double, lon2: Double): Double {
        val dLat = Math.toRadians(lat2 - lat1)
        val dLon = Math.toRadians(lon2 - lon1)
        val a = kotlin.math.sin(dLat / 2) * kotlin.math.sin(dLat / 2) +
            kotlin.math.cos(Math.toRadians(lat1)) * kotlin.math.cos(Math.toRadians(lat2)) *
            kotlin.math.sin(dLon / 2) * kotlin.math.sin(dLon / 2)
        return 6371000.0 * 2.0 * kotlin.math.asin(kotlin.math.sqrt(a))
    }

    private fun approxBearing(lat1: Double, lon1: Double, lat2: Double, lon2: Double): Double {
        val p1 = Math.toRadians(lat1)
        val p2 = Math.toRadians(lat2)
        val dl = Math.toRadians(lon2 - lon1)
        val y = kotlin.math.sin(dl) * kotlin.math.cos(p2)
        val x = kotlin.math.cos(p1) * kotlin.math.sin(p2) - kotlin.math.sin(p1) * kotlin.math.cos(p2) * kotlin.math.cos(dl)
        return (Math.toDegrees(kotlin.math.atan2(y, x)) + 360.0) % 360.0
    }

    override fun onStart() {
        super.onStart()
        mapController.onStart()
        SessionStateBus.addListener(this)
    }

    override fun onResume() {
        super.onResume()
        mapController.onResume()
    }

    override fun onPause() {
        mapController.onPause()
        super.onPause()
    }

    override fun onStop() {
        SessionStateBus.removeListener(this)
        mapController.onStop()
        super.onStop()
    }

    override fun onLowMemory() {
        super.onLowMemory()
        mapController.onLowMemory()
    }

    override fun onDestroy() {
        ++routeGeneration
        ++viewGeneration
        mainHandler.removeCallbacksAndMessages(null)
        if (matcherHandle != 0L) VeloNative.nativeMatcherDestroy(matcherHandle)
        if (replayHandle != 0L) VeloNative.nativeReplayDestroy(replayHandle)
        tts?.shutdown()
        bgPool.shutdownNow()
        mapController.onDestroy()
        super.onDestroy()
    }

    companion object {
        const val EXTRA_CAMERA_LAT = "velo_cam_lat"
        const val EXTRA_CAMERA_LON = "velo_cam_lon"
        const val EXTRA_CAMERA_ZOOM = "velo_cam_zoom"
        const val EXTRA_CAMERA_PITCH = "velo_cam_pitch"
        const val EXTRA_CAMERA_BEARING = "velo_cam_bearing"
        const val EXTRA_THEME = "velo_theme"
        const val EXTRA_MODE_2D = "velo_mode_2d"
        const val EXTRA_FORCE_FALLBACK = "velo_force_fallback"
        const val EXTRA_OPEN_VIETNAM = "velo_open_vietnam"
        const val EXTRA_FORCE_OFFLINE = "velo_force_offline"
        const val EXTRA_SHOW_DEMO_ROUTE = "velo_show_demo_route"
    }
}
