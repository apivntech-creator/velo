package vn.velo.trail.service

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.Looper
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import vn.velo.trail.R
import vn.velo.trail.data.VeloDatabase
import vn.velo.trail.nativebridge.TrackPointDto
import vn.velo.trail.nativebridge.TrackerSnapshotDto
import vn.velo.trail.nativebridge.VeloNative
import vn.velo.trail.ui.MainActivity
import java.util.UUID
import java.util.concurrent.CopyOnWriteArraySet

object SessionStateBus {
    interface Listener {
        fun onSnapshotUpdated(snapshot: TrackerSnapshotDto, points: List<TrackPointDto>, storageError: Boolean)
    }

    private val listeners = CopyOnWriteArraySet<Listener>()
    private val mainHandler = Handler(Looper.getMainLooper())

    @Volatile
    var latestSnapshot: TrackerSnapshotDto? = null
        private set

    @Volatile
    var latestPoints: List<TrackPointDto> = emptyList()
        private set

    @Volatile
    var storageWarning: Boolean = false
        private set

    fun addListener(l: Listener) {
        listeners.add(l)
        latestSnapshot?.let { snap ->
            l.onSnapshotUpdated(snap, latestPoints, storageWarning)
        }
    }

    fun removeListener(l: Listener) {
        listeners.remove(l)
    }

    fun publish(snapshot: TrackerSnapshotDto, points: List<TrackPointDto>, storageErr: Boolean) {
        latestSnapshot = snapshot
        latestPoints = points
        storageWarning = storageErr
        mainHandler.post {
            for (l in listeners) {
                l.onSnapshotUpdated(snapshot, points, storageErr)
            }
        }
    }
}

class TrackingForegroundService : Service() {

    private lateinit var workerThread: HandlerThread
    private lateinit var workerHandler: Handler
    private lateinit var db: VeloDatabase
    private var locationManager: LocationManager? = null

    private var trackerHandle: Long = 0L
    private var listeningLocations = false
    private val currentPoints = mutableListOf<TrackPointDto>()

    private val locationListener = object : LocationListener {
        override fun onLocationChanged(location: Location) {
            enqueueFix(location)
        }

        @Deprecated("Deprecated in Android API")
        override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) {}
        override fun onProviderEnabled(provider: String) {}
        override fun onProviderDisabled(provider: String) {}
    }

    private val ticker = object : Runnable {
        override fun run() {
            if (trackerHandle != 0L) {
                val nowMono = SystemClock.elapsedRealtime()
                val snapJson = VeloNative.nativeTrackerCommand(
                    trackerHandle,
                    "tick",
                    "",
                    "walk",
                    nowMono,
                    System.currentTimeMillis()
                )
                val snap = VeloNative.parseSnapshot(snapJson)
                if (snap.state == "recording" || snap.state == "acquiring" || snap.state == "signal_lost" || snap.state == "paused") {
                    updateNotification(snap)
                    SessionStateBus.publish(snap, currentPoints.toList(), SessionStateBus.storageWarning)
                    workerHandler.postDelayed(this, 1000L)
                }
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        VeloNative.ensureLoaded()
        db = VeloDatabase(this)
        locationManager = getSystemService(Context.LOCATION_SERVICE) as LocationManager
        workerThread = HandlerThread("VeloTrackerWorker").apply { start() }
        workerHandler = Handler(workerThread.looper)
        ensureChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val action = intent?.action ?: return START_NOT_STICKY
        val profile = intent.getStringExtra(EXTRA_PROFILE) ?: "walk"
        val checkpointJson = intent.getStringExtra(EXTRA_CHECKPOINT_JSON)
        val mockFixJson = intent.getStringExtra(EXTRA_MOCK_FIX_JSON)

        if (action == ACTION_START || action == ACTION_RECOVER_RESUME) {
            if (!hasAnyLocationPermission()) {
                stopSelf()
                return START_NOT_STICKY
            }
            promoteForeground("Đang chờ tín hiệu GPS…")
        }

        workerHandler.post {
            when (action) {
                ACTION_START -> handleStart(profile)
                ACTION_RECOVER_RESUME -> handleRecoverResume(checkpointJson)
                ACTION_PAUSE -> handleCommand("pause", profile)
                ACTION_RESUME -> handleCommand("resume", profile)
                ACTION_FINISH -> handleFinish()
                ACTION_SET_PROFILE -> handleCommand("set_profile", profile)
                ACTION_INJECT_FIX -> if (mockFixJson != null) handleRawFixBatch(mockFixJson)
            }
        }
        return START_NOT_STICKY
    }

    private fun handleStart(profile: String) {
        if (trackerHandle == 0L) {
            trackerHandle = VeloNative.nativeTrackerCreate(null)
            currentPoints.clear()
        }
        val sid = "trip_" + UUID.randomUUID().toString().replace("-", "").take(12)
        val snap = VeloNative.parseSnapshot(
            VeloNative.nativeTrackerCommand(
                trackerHandle,
                "start",
                sid,
                profile,
                SystemClock.elapsedRealtime(),
                System.currentTimeMillis()
            )
        )
        val cpJson = VeloNative.nativeTrackerCheckpoint(trackerHandle)
        val ok = db.persistDelta(snap, emptyList(), cpJson)
        startLocationListening()
        updateNotification(snap)
        SessionStateBus.publish(snap, currentPoints.toList(), !ok)
        workerHandler.removeCallbacks(ticker)
        workerHandler.postDelayed(ticker, 1000L)
    }

    private fun handleRecoverResume(checkpointJson: String?) {
        if (trackerHandle != 0L) {
            VeloNative.nativeTrackerDestroy(trackerHandle)
            trackerHandle = 0L
        }
        val cp = checkpointJson ?: db.getInterruptedCheckpoint()?.checkpointJson
        trackerHandle = VeloNative.nativeTrackerCreate(cp)
        val snap = VeloNative.parseSnapshot(
            VeloNative.nativeTrackerCommand(
                trackerHandle,
                "recover_resume",
                "",
                "walk",
                SystemClock.elapsedRealtime(),
                System.currentTimeMillis()
            )
        )
        currentPoints.clear()
        if (snap.sessionId.isNotEmpty()) {
            currentPoints.addAll(db.getTripPoints(snap.sessionId))
        }
        val newCp = VeloNative.nativeTrackerCheckpoint(trackerHandle)
        val ok = db.persistDelta(snap, emptyList(), newCp)
        startLocationListening()
        updateNotification(snap)
        SessionStateBus.publish(snap, currentPoints.toList(), !ok)
        workerHandler.removeCallbacks(ticker)
        workerHandler.postDelayed(ticker, 1000L)
    }

    private fun handleCommand(cmd: String, profile: String) {
        if (trackerHandle == 0L) return
        val snap = VeloNative.parseSnapshot(
            VeloNative.nativeTrackerCommand(
                trackerHandle,
                cmd,
                "",
                profile,
                SystemClock.elapsedRealtime(),
                System.currentTimeMillis()
            )
        )
        val cp = VeloNative.nativeTrackerCheckpoint(trackerHandle)
        val ok = db.persistDelta(snap, emptyList(), cp)
        updateNotification(snap)
        SessionStateBus.publish(snap, currentPoints.toList(), !ok)
    }

    private fun handleFinish() {
        workerHandler.removeCallbacks(ticker)
        stopLocationListening()
        if (trackerHandle != 0L) {
            val snap = VeloNative.parseSnapshot(
                VeloNative.nativeTrackerCommand(
                    trackerHandle,
                    "finish",
                    "",
                    "walk",
                    SystemClock.elapsedRealtime(),
                    System.currentTimeMillis()
                )
            )
            db.persistDelta(snap, emptyList(), null)
            SessionStateBus.publish(snap, currentPoints.toList(), SessionStateBus.storageWarning)
            VeloNative.nativeTrackerDestroy(trackerHandle)
            trackerHandle = 0L
        }
        currentPoints.clear()
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun enqueueFix(loc: Location) {
        val monoMs = (loc.elapsedRealtimeNanos / 1_000_000L).takeIf { it > 0 } ?: SystemClock.elapsedRealtime()
        val arr = JSONArray().put(JSONObject().apply {
            put("monotonic_ms", monoMs)
            put("utc_ms", loc.time.takeIf { it > 0 } ?: System.currentTimeMillis())
            put("lat", loc.latitude)
            put("lon", loc.longitude)
            put("accuracy_m", if (loc.hasAccuracy()) loc.accuracy.toDouble() else 20.0)
            put("speed_mps", if (loc.hasSpeed()) loc.speed.toDouble() else JSONObject.NULL)
            put("bearing_deg", if (loc.hasBearing()) loc.bearing.toDouble() else JSONObject.NULL)
        })
        workerHandler.post { handleRawFixBatch(arr.toString()) }
    }

    private fun handleRawFixBatch(fixesJson: String) {
        if (trackerHandle == 0L) return
        val res = VeloNative.parseIngestResult(
            VeloNative.nativeTrackerIngestBatch(trackerHandle, fixesJson)
        )
        if (res.appendedPoints.isNotEmpty()) {
            currentPoints.addAll(res.appendedPoints)
        }
        val cp = VeloNative.nativeTrackerCheckpoint(trackerHandle)
        val ok = db.persistDelta(res.snapshot, res.appendedPoints, cp)
        updateNotification(res.snapshot)
        SessionStateBus.publish(res.snapshot, currentPoints.toList(), !ok)
    }

    @SuppressLint("MissingPermission")
    private fun startLocationListening() {
        if (listeningLocations || !hasAnyLocationPermission()) return
        val lm = locationManager ?: return
        try {
            if (lm.isProviderEnabled(LocationManager.GPS_PROVIDER)) {
                lm.requestLocationUpdates(LocationManager.GPS_PROVIDER, 1000L, 1.5f, locationListener, Looper.getMainLooper())
            }
            if (lm.isProviderEnabled(LocationManager.NETWORK_PROVIDER)) {
                lm.requestLocationUpdates(LocationManager.NETWORK_PROVIDER, 3000L, 5f, locationListener, Looper.getMainLooper())
            }
            listeningLocations = true
        } catch (_: SecurityException) {
            listeningLocations = false
        }
    }

    private fun stopLocationListening() {
        if (!listeningLocations) return
        try {
            locationManager?.removeUpdates(locationListener)
        } catch (_: Throwable) {
        }
        listeningLocations = false
    }

    private fun hasAnyLocationPermission(): Boolean {
        val fine = ContextCompat.checkSelfPermission(this, Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED
        val coarse = ContextCompat.checkSelfPermission(this, Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED
        return fine || coarse
    }

    private fun promoteForeground(initialText: String) {
        val notif = buildNotification(initialText, isPaused = false)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION)
        } else {
            startForeground(NOTIF_ID, notif)
        }
    }

    private fun updateNotification(snap: TrackerSnapshotDto) {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val distKm = String.format("%.2f km", snap.distanceM / 1000.0)
        val secs = snap.activeMs / 1000L
        val timeStr = String.format("%02d:%02d", secs / 60L, secs % 60L)
        val status = when (snap.state) {
            "acquiring" -> "Đang tìm GPS…"
            "paused" -> "Đang tạm dừng · $distKm · $timeStr"
            "signal_lost" -> "Mất tín hiệu GPS · $distKm · $timeStr"
            else -> "Đang ghi hành trình · $distKm · $timeStr"
        }
        nm.notify(NOTIF_ID, buildNotification(status, snap.state == "paused"))
    }

    private fun buildNotification(content: String, isPaused: Boolean): Notification {
        val openIntent = PendingIntent.getActivity(
            this,
            1,
            Intent(this, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP
            },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val toggleAction = if (isPaused) ACTION_RESUME else ACTION_PAUSE
        val toggleTitle = if (isPaused) "Tiếp tục" else "Tạm dừng"
        val togglePi = PendingIntent.getService(
            this,
            2,
            Intent(this, TrackingForegroundService::class.java).setAction(toggleAction),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val finishPi = PendingIntent.getService(
            this,
            3,
            Intent(this, TrackingForegroundService::class.java).setAction(ACTION_FINISH),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_velo_notif)
            .setContentTitle("Velo")
            .setContentText(content)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(openIntent)
            .addAction(0, toggleTitle, togglePi)
            .addAction(0, "Kết thúc", finishPi)
            .build()
    }

    private fun ensureChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            val ch = NotificationChannel(
                CHANNEL_ID,
                "Ghi hành trình GPS",
                NotificationManager.IMPORTANCE_LOW
            ).apply {
                description = "Hiển thị trạng thái ghi hành trình đi bộ và đạp xe của Velo"
            }
            nm.createNotificationChannel(ch)
        }
    }

    override fun onDestroy() {
        stopLocationListening()
        workerHandler.removeCallbacks(ticker)
        if (trackerHandle != 0L) {
            VeloNative.nativeTrackerDestroy(trackerHandle)
            trackerHandle = 0L
        }
        workerThread.quitSafely()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        private const val CHANNEL_ID = "velo_tracking_channel"
        private const val NOTIF_ID = 4102

        const val ACTION_START = "vn.velo.trail.action.START"
        const val ACTION_PAUSE = "vn.velo.trail.action.PAUSE"
        const val ACTION_RESUME = "vn.velo.trail.action.RESUME"
        const val ACTION_FINISH = "vn.velo.trail.action.FINISH"
        const val ACTION_SET_PROFILE = "vn.velo.trail.action.SET_PROFILE"
        const val ACTION_RECOVER_RESUME = "vn.velo.trail.action.RECOVER_RESUME"
        const val ACTION_INJECT_FIX = "vn.velo.trail.action.INJECT_FIX"

        const val EXTRA_PROFILE = "profile"
        const val EXTRA_CHECKPOINT_JSON = "checkpoint_json"
        const val EXTRA_MOCK_FIX_JSON = "mock_fix_json"
    }
}
