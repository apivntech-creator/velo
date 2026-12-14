package vn.velo.trail.data

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import android.database.sqlite.SQLiteFullException
import org.json.JSONArray
import org.json.JSONObject
import vn.velo.trail.nativebridge.TrackPointDto
import vn.velo.trail.nativebridge.TrackerSnapshotDto

data class SavedTripSummary(
    val tripId: String,
    val name: String,
    val profile: String,
    val state: String,
    val startedUtcMs: Long,
    val distanceM: Double,
    val activeMs: Long,
    val segmentCount: Int,
    val pointCount: Long
)

data class ActiveCheckpoint(
    val tripId: String,
    val checkpointJson: String,
    val updatedUtcMs: Long
)

class VeloDatabase(context: Context) :
    SQLiteOpenHelper(context.applicationContext, DB_NAME, null, DB_VERSION) {

    override fun onConfigure(db: SQLiteDatabase) {
        super.onConfigure(db)
        db.enableWriteAheadLogging()
        db.setForeignKeyConstraintsEnabled(true)
    }

    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS trips (
                trip_id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                profile TEXT NOT NULL,
                state TEXT NOT NULL,
                started_utc_ms INTEGER NOT NULL,
                updated_utc_ms INTEGER NOT NULL,
                distance_m REAL NOT NULL,
                active_ms INTEGER NOT NULL,
                segment_count INTEGER NOT NULL,
                point_count INTEGER NOT NULL
            )
            """.trimIndent()
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS track_points (
                trip_id TEXT NOT NULL,
                seq INTEGER NOT NULL,
                segment_idx INTEGER NOT NULL,
                monotonic_ms INTEGER NOT NULL,
                utc_ms INTEGER NOT NULL,
                lat REAL NOT NULL,
                lon REAL NOT NULL,
                accuracy_m REAL NOT NULL,
                speed_mps REAL,
                bearing_deg REAL,
                cum_distance_m REAL NOT NULL,
                PRIMARY KEY (trip_id, seq),
                FOREIGN KEY (trip_id) REFERENCES trips(trip_id) ON DELETE CASCADE
            )
            """.trimIndent()
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS checkpoints (
                slot INTEGER PRIMARY KEY CHECK (slot = 1),
                trip_id TEXT NOT NULL,
                checkpoint_json TEXT NOT NULL,
                updated_utc_ms INTEGER NOT NULL
            )
            """.trimIndent()
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS offline_packs (
                pack_id TEXT PRIMARY KEY,
                version TEXT NOT NULL,
                sha256 TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                local_path TEXT NOT NULL,
                installed_utc_ms INTEGER NOT NULL
            )
            """.trimIndent()
        )
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
        // Initial v1 schema
    }

    /**
     * Atomically commits trip header, appended points (with UNIQUE (trip_id, seq)), and recovery checkpoint.
     * Returns false if storage is full without corrupting existing database state.
     */
    fun persistDelta(
        snapshot: TrackerSnapshotDto,
        appendedPoints: List<TrackPointDto>,
        checkpointJson: String?,
        tripTitle: String? = null
    ): Boolean {
        if (snapshot.sessionId.isBlank()) return true
        val db = writableDatabase
        val now = System.currentTimeMillis()
        val title = tripTitle ?: defaultTripName(snapshot.profile, snapshot.startedUtcMs ?: now)
        return try {
            db.beginTransaction()
            val tv = ContentValues().apply {
                put("trip_id", snapshot.sessionId)
                put("name", title)
                put("profile", snapshot.profile)
                put("state", snapshot.state)
                put("started_utc_ms", snapshot.startedUtcMs ?: now)
                put("updated_utc_ms", now)
                put("distance_m", snapshot.distanceM)
                put("active_ms", snapshot.activeMs)
                put("segment_count", snapshot.segmentCount)
                put("point_count", snapshot.pointCount)
            }
            db.insertWithOnConflict("trips", null, tv, SQLiteDatabase.CONFLICT_REPLACE)

            for (pt in appendedPoints) {
                val pv = ContentValues().apply {
                    put("trip_id", pt.tripId)
                    put("seq", pt.seq)
                    put("segment_idx", pt.segmentIdx)
                    put("monotonic_ms", pt.monotonicMs)
                    put("utc_ms", pt.utcMs)
                    put("lat", pt.lat)
                    put("lon", pt.lon)
                    put("accuracy_m", pt.accuracyM)
                    if (pt.speedMps != null) put("speed_mps", pt.speedMps) else putNull("speed_mps")
                    if (pt.bearingDeg != null) put("bearing_deg", pt.bearingDeg) else putNull("bearing_deg")
                    put("cum_distance_m", pt.cumDistanceM)
                }
                db.insertWithOnConflict("track_points", null, pv, SQLiteDatabase.CONFLICT_IGNORE)
            }

            if (checkpointJson != null && snapshot.state != "saved" && snapshot.state != "idle") {
                val cv = ContentValues().apply {
                    put("slot", 1)
                    put("trip_id", snapshot.sessionId)
                    put("checkpoint_json", checkpointJson)
                    put("updated_utc_ms", now)
                }
                db.insertWithOnConflict("checkpoints", null, cv, SQLiteDatabase.CONFLICT_REPLACE)
            } else if (snapshot.state == "saved" || snapshot.state == "idle") {
                db.delete("checkpoints", "slot = 1", null)
            }

            db.setTransactionSuccessful()
            true
        } catch (_: SQLiteFullException) {
            false
        } finally {
            if (db.inTransaction()) db.endTransaction()
        }
    }

    fun getInterruptedCheckpoint(): ActiveCheckpoint? {
        val db = readableDatabase
        db.rawQuery(
            "SELECT trip_id, checkpoint_json, updated_utc_ms FROM checkpoints WHERE slot = 1 LIMIT 1",
            null
        ).use { c ->
            if (c.moveToFirst()) {
                return ActiveCheckpoint(
                    tripId = c.getString(0),
                    checkpointJson = c.getString(1),
                    updatedUtcMs = c.getLong(2)
                )
            }
        }
        return null
    }

    fun clearCheckpoint() {
        writableDatabase.delete("checkpoints", "slot = 1", null)
    }

    fun listSavedTrips(): List<SavedTripSummary> {
        val out = mutableListOf<SavedTripSummary>()
        readableDatabase.rawQuery(
            """
            SELECT trip_id, name, profile, state, started_utc_ms, distance_m, active_ms, segment_count, point_count
            FROM trips
            WHERE state = 'saved'
            ORDER BY started_utc_ms DESC
            """.trimIndent(),
            null
        ).use { c ->
            while (c.moveToNext()) {
                out.add(
                    SavedTripSummary(
                        tripId = c.getString(0),
                        name = c.getString(1),
                        profile = c.getString(2),
                        state = c.getString(3),
                        startedUtcMs = c.getLong(4),
                        distanceM = c.getDouble(5),
                        activeMs = c.getLong(6),
                        segmentCount = c.getInt(7),
                        pointCount = c.getLong(8)
                    )
                )
            }
        }
        return out
    }

    fun getTripPoints(tripId: String): List<TrackPointDto> {
        val out = mutableListOf<TrackPointDto>()
        readableDatabase.rawQuery(
            """
            SELECT trip_id, seq, segment_idx, monotonic_ms, utc_ms, lat, lon, accuracy_m, speed_mps, bearing_deg, cum_distance_m
            FROM track_points
            WHERE trip_id = ?
            ORDER BY seq ASC
            """.trimIndent(),
            arrayOf(tripId)
        ).use { c ->
            while (c.moveToNext()) {
                out.add(
                    TrackPointDto(
                        tripId = c.getString(0),
                        seq = c.getLong(1),
                        segmentIdx = c.getInt(2),
                        monotonicMs = c.getLong(3),
                        utcMs = c.getLong(4),
                        lat = c.getDouble(5),
                        lon = c.getDouble(6),
                        accuracyM = c.getDouble(7),
                        speedMps = if (c.isNull(8)) null else c.getDouble(8),
                        bearingDeg = if (c.isNull(9)) null else c.getDouble(9),
                        cumDistanceM = c.getDouble(10)
                    )
                )
            }
        }
        return out
    }

    fun getTripPointsJson(tripId: String): String {
        val pts = getTripPoints(tripId)
        val arr = JSONArray()
        for (p in pts) {
            arr.put(JSONObject().apply {
                put("trip_id", p.tripId)
                put("seq", p.seq)
                put("segment_idx", p.segmentIdx)
                put("monotonic_ms", p.monotonicMs)
                put("utc_ms", p.utcMs)
                put("lat", p.lat)
                put("lon", p.lon)
                put("accuracy_m", p.accuracyM)
                put("speed_mps", p.speedMps ?: JSONObject.NULL)
                put("bearing_deg", p.bearingDeg ?: JSONObject.NULL)
                put("cum_distance_m", p.cumDistanceM)
            })
        }
        return arr.toString()
    }

    fun deleteTrip(tripId: String) {
        val db = writableDatabase
        db.beginTransaction()
        try {
            db.delete("checkpoints", "trip_id = ?", arrayOf(tripId))
            db.delete("track_points", "trip_id = ?", arrayOf(tripId))
            db.delete("trips", "trip_id = ?", arrayOf(tripId))
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    fun clearAllSavedTrips() {
        val db = writableDatabase
        db.beginTransaction()
        try {
            db.delete("track_points", "trip_id IN (SELECT trip_id FROM trips WHERE state = 'saved')", null)
            db.delete("trips", "state = 'saved'", null)
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    fun recordOfflinePack(packId: String, version: String, sha256: String, sizeBytes: Long, path: String) {
        val cv = ContentValues().apply {
            put("pack_id", packId)
            put("version", version)
            put("sha256", sha256)
            put("size_bytes", sizeBytes)
            put("local_path", path)
            put("installed_utc_ms", System.currentTimeMillis())
        }
        writableDatabase.insertWithOnConflict("offline_packs", null, cv, SQLiteDatabase.CONFLICT_REPLACE)
    }

    fun getInstalledPacks(): Map<String, Pair<String, String>> {
        val map = mutableMapOf<String, Pair<String, String>>()
        readableDatabase.rawQuery("SELECT pack_id, version, local_path FROM offline_packs", null).use { c ->
            while (c.moveToNext()) {
                map[c.getString(0)] = c.getString(1) to c.getString(2)
            }
        }
        return map
    }

    private fun defaultTripName(profile: String, utcMs: Long): String {
        val cal = java.util.Calendar.getInstance().apply { timeInMillis = utcMs }
        val d = cal.get(java.util.Calendar.DAY_OF_MONTH)
        val m = cal.get(java.util.Calendar.MONTH) + 1
        val hh = cal.get(java.util.Calendar.HOUR_OF_DAY)
        val mm = cal.get(java.util.Calendar.MINUTE)
        val kind = if (profile == "bike") "Đạp xe" else "Đi bộ"
        return String.format("%s %02d/%02d %02d:%02d", kind, d, m, hh, mm)
    }

    companion object {
        private const val DB_NAME = "velo_history.db"
        private const val DB_VERSION = 1
    }
}
