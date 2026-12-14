package vn.velo.trail.ui

import kotlin.math.roundToInt

object VeloFormatters {
    fun formatDistanceKm(meters: Double, valid: Boolean): String {
        if (!valid || meters.isNaN() || meters < 5.0) return "—"
        return String.format("%.2f", meters / 1000.0).replace('.', ',')
    }

    fun formatDuration(activeMs: Long): String {
        val totalSecs = (activeMs / 1000L).coerceAtLeast(0L)
        val hrs = totalSecs / 3600L
        val mins = (totalSecs % 3600L) / 60L
        val secs = totalSecs % 60L
        return if (hrs > 0) {
            String.format("%d:%02d:%02d", hrs, mins, secs)
        } else {
            String.format("%02d:%02d", mins, secs)
        }
    }

    fun formatPaceOrSpeed(
        profile: String,
        avgSpeedKmh: Double?,
        walkPaceMinPerKm: Double?
    ): String {
        return if (profile == "bike") {
            if (avgSpeedKmh == null || avgSpeedKmh.isNaN()) "—"
            else String.format("%.1f km/h", avgSpeedKmh).replace('.', ',')
        } else {
            if (walkPaceMinPerKm == null || walkPaceMinPerKm.isNaN() || walkPaceMinPerKm > 99.0) "—"
            else {
                val totalSec = (walkPaceMinPerKm * 60.0).roundToInt()
                val m = totalSec / 60
                val s = totalSec % 60
                String.format("%d:%02d /km", m, s)
            }
        }
    }

    fun formatManeuverDistance(meters: Double): String {
        return if (meters >= 1000.0) {
            String.format("%.1f km", meters / 1000.0).replace('.', ',')
        } else {
            "${meters.roundToInt()} m"
        }
    }
}
