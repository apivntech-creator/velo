package vn.velo.trail.nativebridge

import org.json.JSONArray
import org.json.JSONObject

data class TrackerSnapshotDto(
    val sessionId: String,
    val cmdSeq: Long,
    val state: String,
    val profile: String,
    val distanceM: Double,
    val activeMs: Long,
    val segmentCount: Int,
    val pointCount: Long,
    val avgSpeedKmh: Double?,
    val walkPaceMinPerKm: Double?,
    val lastLat: Double?,
    val lastLon: Double?,
    val lastAccuracyM: Double?,
    val lastBearingDeg: Double?,
    val lastSpeedMps: Double?,
    val hasReliableFix: Boolean,
    val startedUtcMs: Long?,
    val lastFixMs: Long = -1L
)

data class TrackPointDto(
    val tripId: String,
    val seq: Long,
    val segmentIdx: Int,
    val monotonicMs: Long,
    val utcMs: Long,
    val lat: Double,
    val lon: Double,
    val accuracyM: Double,
    val speedMps: Double?,
    val bearingDeg: Double?,
    val cumDistanceM: Double
)

data class IngestResultDto(
    val snapshot: TrackerSnapshotDto,
    val appendedPoints: List<TrackPointDto>,
    val rejectedCount: Int
)

data class SearchPlaceDto(
    val id: String,
    val name: String,
    val kind: String,
    val lat: Double,
    val lon: Double,
    val subtitle: String,
    val zoomTarget: Double
)

data class ManeuverDto(
    val index: Int,
    val instructionVi: String,
    val streetName: String,
    val distanceM: Double,
    val lat: Double,
    val lon: Double,
    val bearingAfter: Double
)

data class RouteResultDto(
    val ok: Boolean,
    val errorCode: String?,
    val messageVi: String?,
    val profile: String,
    val distanceM: Double,
    val durationS: Double,
    val coordinates: List<Pair<Double, Double>>, // lon, lat
    val maneuvers: List<ManeuverDto>,
    val rawJson: String,
    val previewOnly: Boolean = false
)

data class MatchStateDto(
    val onRoute: Boolean,
    val distanceToRouteM: Double,
    val alongRouteM: Double,
    val remainingM: Double,
    val activeManeuverIdx: Int,
    val distanceToNextManeuverM: Double,
    val nextInstructionVi: String,
    val voicePromptVi: String?,
    val rerouteNeeded: Boolean,
    val arrived: Boolean
)

data class CameraPoseDto(
    val lat: Double,
    val lon: Double,
    val zoom: Double,
    val pitch: Double,
    val bearing: Double,
    val paddingTopDp: Double,
    val paddingBottomDp: Double,
    val paddingLeftDp: Double,
    val paddingRightDp: Double
)

data class Tile3dDto(
    val shadowsGeoJson: String,
    val roofsGeoJson: String,
    val facadesGeoJson: String,
    val foliageGeoJson: String,
    val buildingCount: Int
)

data class ReplayFrameDto(
    val pointIdx: Int,
    val segmentIdx: Int,
    val lat: Double,
    val lon: Double,
    val bearingDeg: Double,
    val elapsedActiveMs: Long,
    val totalActiveMs: Long,
    val progress: Double,
    val distanceM: Double,
    val finished: Boolean
)

object VeloNative {
    @Volatile
    private var loaded = false

    fun ensureLoaded() {
        if (!loaded) {
            synchronized(this) {
                if (!loaded) {
                    System.loadLibrary("velo_android")
                    loaded = true
                }
            }
        }
    }

    external fun nativeInit(
        vnIslandsJson: String,
        vnCitiesJson: String,
        hanoiSearchJson: String,
        routeGraphBytes: ByteArray?
    ): String

    external fun nativeValidateVietnam(islandsJson: String): String
    external fun nativeSha256(bytes: ByteArray): String
    external fun nativeSearchPlaces(query: String, limit: Int): String
    external fun nativeDisplayOnly(lat: Double, lon: Double): Boolean
    external fun nativeRegional(profile: String, window: ByteArray, lat: Double, lon: Double, destLat: Double, destLon: Double, zoom: Double): String
    external fun nativeComputeRoute(
        profile: String,
        startLat: Double,
        startLon: Double,
        endLat: Double,
        endLon: Double
    ): String

    external fun nativeMatcherCreate(routeJson: String): Long
    external fun nativeMatcherUpdate(
        handle: Long,
        monotonicMs: Long,
        lat: Double,
        lon: Double,
        accuracyM: Double,
        hasHeading: Boolean,
        headingDeg: Double
    ): String

    external fun nativeMatcherDestroy(handle: Long)

    external fun nativeTrackerCreate(checkpointJson: String?): Long
    external fun nativeTrackerCommand(
        handle: Long,
        cmd: String,
        sessionId: String,
        profile: String,
        monotonicMs: Long,
        utcMs: Long
    ): String

    external fun nativeTrackerIngestBatch(handle: Long, fixesJson: String): String
    external fun nativeTrackerCheckpoint(handle: Long): String
    external fun nativeTrackerSnapshot(handle: Long, monotonicMs: Long): String
    external fun nativeTrackerDestroy(handle: Long)

    external fun nativeCameraVietnamOverview(
        widthDp: Double,
        heightDp: Double,
        topDp: Double,
        bottomDp: Double,
        leftDp: Double,
        rightDp: Double
    ): String

    external fun nativeCameraSmoothHeading(
        currentDeg: Double,
        hasTarget: Boolean,
        targetDeg: Double,
        hasSpeed: Boolean,
        speedMps: Double,
        accuracyM: Double,
        alpha: Double
    ): Double

    external fun nativeCameraFollowPadding(
        heightDp: Double,
        topDp: Double,
        bottomDp: Double
    ): DoubleArray

    external fun nativeProcessTile3d(
        tileBytes: ByteArray,
        tileZ: Int,
        x: Int,
        y: Int,
        viewZoom: Double,
        isNight: Boolean,
        lowDetail: Boolean,
        hasTurn: Boolean,
        turnLat: Double,
        turnLon: Double
    ): String

    external fun nativeReplayCreate(pointsJson: String): Long
    external fun nativeReplayFrame(handle: Long, activeMs: Long): String
    external fun nativeReplayDestroy(handle: Long)
    external fun nativeExportGpx(tripName: String, profile: String, pointsJson: String): String

    fun parseSnapshot(jsonStr: String): TrackerSnapshotDto {
        val o = JSONObject(jsonStr)
        fun optD(k: String): Double? = if (o.isNull(k)) null else o.optDouble(k)
        fun optL(k: String): Long? = if (o.isNull(k)) null else o.optLong(k)
        return TrackerSnapshotDto(
            sessionId = o.optString("session_id"),
            cmdSeq = o.optLong("cmd_seq"),
            state = o.optString("state", "idle"),
            profile = o.optString("profile", "walk"),
            distanceM = o.optDouble("distance_m", 0.0),
            activeMs = o.optLong("active_ms", 0L),
            segmentCount = o.optInt("segment_count", 0),
            pointCount = o.optLong("point_count", 0L),
            avgSpeedKmh = optD("avg_speed_kmh"),
            walkPaceMinPerKm = optD("walk_pace_min_per_km"),
            lastLat = optD("last_lat"),
            lastLon = optD("last_lon"),
            lastAccuracyM = optD("last_accuracy_m"),
            lastBearingDeg = optD("last_bearing_deg"),
            lastSpeedMps = optD("last_speed_mps"),
            hasReliableFix = o.optBoolean("has_reliable_fix", false),
            startedUtcMs = optL("started_utc_ms"),
            lastFixMs = optL("last_fix_ms") ?: -1L
        )
    }

    fun parseIngestResult(jsonStr: String): IngestResultDto {
        val o = JSONObject(jsonStr)
        val snap = parseSnapshot(o.getJSONObject("snapshot").toString())
        val arr = o.getJSONArray("appended_points")
        val pts = ArrayList<TrackPointDto>(arr.length())
        for (i in 0 until arr.length()) {
            val p = arr.getJSONObject(i)
            pts.add(
                TrackPointDto(
                    tripId = p.getString("trip_id"),
                    seq = p.getLong("seq"),
                    segmentIdx = p.getInt("segment_idx"),
                    monotonicMs = p.getLong("monotonic_ms"),
                    utcMs = p.getLong("utc_ms"),
                    lat = p.getDouble("lat"),
                    lon = p.getDouble("lon"),
                    accuracyM = p.getDouble("accuracy_m"),
                    speedMps = if (p.isNull("speed_mps")) null else p.optDouble("speed_mps"),
                    bearingDeg = if (p.isNull("bearing_deg")) null else p.optDouble("bearing_deg"),
                    cumDistanceM = p.optDouble("cum_distance_m", 0.0)
                )
            )
        }
        return IngestResultDto(snap, pts, o.optInt("rejected_count", 0))
    }

    fun parseSearchPlaces(jsonStr: String): List<SearchPlaceDto> {
        val arr = JSONArray(jsonStr)
        val out = ArrayList<SearchPlaceDto>(arr.length())
        for (i in 0 until arr.length()) {
            val o = arr.getJSONObject(i)
            out.add(
                SearchPlaceDto(
                    id = o.getString("id"),
                    name = o.getString("name"),
                    kind = o.getString("kind"),
                    lat = o.getDouble("lat"),
                    lon = o.getDouble("lon"),
                    subtitle = o.optString("subtitle"),
                    zoomTarget = o.optDouble("zoom_target", 14.0)
                )
            )
        }
        return out
    }

    fun parseRouteResult(jsonStr: String): RouteResultDto {
        val o = JSONObject(jsonStr)
        val coordsArr = o.optJSONArray("coordinates") ?: JSONArray()
        val coords = ArrayList<Pair<Double, Double>>(coordsArr.length())
        for (i in 0 until coordsArr.length()) {
            val pt = coordsArr.getJSONArray(i)
            coords.add(pt.getDouble(0) to pt.getDouble(1))
        }
        val manArr = o.optJSONArray("maneuvers") ?: JSONArray()
        val mans = ArrayList<ManeuverDto>(manArr.length())
        for (i in 0 until manArr.length()) {
            val m = manArr.getJSONObject(i)
            mans.add(
                ManeuverDto(
                    index = m.getInt("index"),
                    instructionVi = m.getString("instruction_vi"),
                    streetName = m.optString("street_name"),
                    distanceM = m.optDouble("distance_m", 0.0),
                    lat = m.getDouble("lat"),
                    lon = m.getDouble("lon"),
                    bearingAfter = m.optDouble("bearing_after", 0.0)
                )
            )
        }
        return RouteResultDto(
            ok = o.optBoolean("ok", false),
            errorCode = if (o.isNull("error_code")) null else o.optString("error_code"),
            messageVi = if (o.isNull("message_vi")) null else o.optString("message_vi"),
            profile = o.optString("profile", "walk"),
            distanceM = o.optDouble("distance_m", 0.0),
            durationS = o.optDouble("duration_s", 0.0),
            coordinates = coords,
            maneuvers = mans,
            rawJson = jsonStr,
            previewOnly = o.optBoolean("preview_only", false)
        )
    }

    fun parseMatchState(jsonStr: String): MatchStateDto {
        val o = JSONObject(jsonStr)
        return MatchStateDto(
            onRoute = o.optBoolean("on_route", false),
            distanceToRouteM = o.optDouble("distance_to_route_m", 0.0),
            alongRouteM = o.optDouble("along_route_m", 0.0),
            remainingM = o.optDouble("remaining_m", 0.0),
            activeManeuverIdx = o.optInt("active_maneuver_idx", 0),
            distanceToNextManeuverM = o.optDouble("distance_to_next_maneuver_m", 0.0),
            nextInstructionVi = o.optString("next_instruction_vi", ""),
            voicePromptVi = if (o.isNull("voice_prompt_vi")) null else o.optString("voice_prompt_vi"),
            rerouteNeeded = o.optBoolean("reroute_needed", false),
            arrived = o.optBoolean("arrived", false)
        )
    }

    fun parseCameraPose(jsonStr: String): CameraPoseDto {
        val o = JSONObject(jsonStr)
        return CameraPoseDto(
            lat = o.getDouble("lat"),
            lon = o.getDouble("lon"),
            zoom = o.getDouble("zoom"),
            pitch = o.getDouble("pitch"),
            bearing = o.getDouble("bearing"),
            paddingTopDp = o.optDouble("padding_top_dp", 0.0),
            paddingBottomDp = o.optDouble("padding_bottom_dp", 0.0),
            paddingLeftDp = o.optDouble("padding_left_dp", 0.0),
            paddingRightDp = o.optDouble("padding_right_dp", 0.0)
        )
    }

    fun parseTile3d(jsonStr: String): Tile3dDto {
        val o = JSONObject(jsonStr)
        return Tile3dDto(
            shadowsGeoJson = o.getString("shadows_geojson"),
            roofsGeoJson = o.getString("roofs_geojson"),
            facadesGeoJson = o.getString("facades_geojson"),
            foliageGeoJson = o.getString("foliage_geojson"),
            buildingCount = o.optInt("building_count", 0)
        )
    }

    fun parseReplayFrame(jsonStr: String): ReplayFrameDto {
        val o = JSONObject(jsonStr)
        return ReplayFrameDto(
            pointIdx = o.getInt("point_idx"),
            segmentIdx = o.getInt("segment_idx"),
            lat = o.getDouble("lat"),
            lon = o.getDouble("lon"),
            bearingDeg = o.optDouble("bearing_deg", 0.0),
            elapsedActiveMs = o.optLong("elapsed_active_ms", 0L),
            totalActiveMs = o.optLong("total_active_ms", 0L),
            progress = o.optDouble("progress_0_to_1", 0.0),
            distanceM = o.optDouble("distance_m", 0.0),
            finished = o.optBoolean("finished", false)
        )
    }
}
