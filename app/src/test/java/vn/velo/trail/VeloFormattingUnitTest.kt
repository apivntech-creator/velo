package vn.velo.trail

import org.junit.Assert.assertEquals
import org.junit.Test
import vn.velo.trail.ui.VeloFormatters

class VeloFormattingUnitTest {
    @Test
    fun testDashUntilValidAndFormatting() {
        assertEquals("—", VeloFormatters.formatDistanceKm(0.0, false))
        assertEquals("—", VeloFormatters.formatDistanceKm(3.2, true))
        assertEquals("1,25", VeloFormatters.formatDistanceKm(1250.0, true))

        assertEquals("00:00", VeloFormatters.formatDuration(0L))
        assertEquals("14:10", VeloFormatters.formatDuration(850_000L))
        assertEquals("1:02:05", VeloFormatters.formatDuration(3_725_000L))

        assertEquals("—", VeloFormatters.formatPaceOrSpeed("walk", null, null))
        assertEquals("11:20 /km", VeloFormatters.formatPaceOrSpeed("walk", 5.29, 11.3333))
        assertEquals("19,2 km/h", VeloFormatters.formatPaceOrSpeed("bike", 19.2, null))
        assertEquals("80 m", VeloFormatters.formatManeuverDistance(80.4))
        assertEquals("1,4 km", VeloFormatters.formatManeuverDistance(1420.0))
    }
}
