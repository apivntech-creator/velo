package vn.velo.trail.map

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject

class VeloStyleBuilder(context: Context) {
    private val vnLandGeoJson = JSONObject(
        context.assets.open("data/vn_overview_land.geojson").bufferedReader().use { it.readText() }
    )
    private val vnIslandsGeoJson = JSONObject(
        context.assets.open("data/vn_islands.geojson").bufferedReader().use { it.readText() }
    )
    private val vnCitiesGeoJson = JSONObject(
        context.assets.open("data/vn_cities.geojson").bufferedReader().use { it.readText() }
    )

    companion object {
        const val SRC_OPENMAPTILES = "openmaptiles"
        const val SRC_VN_LAND = "vn-overview-land"
        const val SRC_VN_ISLANDS = "vn-islands"
        const val SRC_VN_CITIES = "vn-cities"
        const val SRC_3D_SHADOWS = "velo-3d-shadows"
        const val SRC_3D_ROOFS = "velo-3d-roofs"
        const val SRC_3D_FACADES = "velo-3d-facades"
        const val SRC_3D_FOLIAGE = "velo-3d-foliage"
        const val SRC_OFFLINE_ROADS = "velo-regional-roads"
        const val SRC_ROUTE_PLANNED = "velo-route-planned"
        const val SRC_ROUTE_REMAINING = "velo-route-remaining"
        const val SRC_TRACK_RECORDED = "velo-track-recorded"
        const val SRC_TURN_MARKER = "velo-turn-marker"
        const val SRC_USER_ACCURACY = "velo-user-accuracy"
        const val SRC_USER_POS = "velo-user-pos"

        const val EMPTY_FC = """{"type":"FeatureCollection","features":[]}"""
    }

    fun buildStyleJson(isNight: Boolean, lowDetail: Boolean): String {
        val emptyFc = JSONObject(EMPTY_FC)

        // Palette tokens strictly matched to spec
        val bgSea = if (isNight) "#0B1B2E" else "#D5ECF0"
        val landOther = if (isNight) "#0D1D30" else "#EAE7DE"
        val landVn = if (isNight) "#10233A" else "#E9F3EA"
        val coastLine = if (isNight) "#284B6E" else "#7AAEA4"
        val waterFill = if (isNight) "#0E3550" else "#62C6CE"
        val waterLine = if (isNight) "#1C5678" else "#44AEB8"
        val parkFill = if (isNight) "#13333D" else "#C2E6C5"
        val grassFill = if (isNight) "#122E38" else "#D4ECCF"
        val urbanLand = if (isNight) "#12263E" else "#F2EFE8"

        val roadCasing = if (isNight) "#091523" else "#CFD8D6"
        val roadMajor = if (isNight) "#203D5B" else "#FFF6DF"
        val roadMinor = if (isNight) "#172E47" else "#FFFFFF"
        val footwayColor = if (isNight) "#265160" else "#E2EFE7"
        val footwayEdge = if (isNight) "#336C7A" else "#4C8C77"
        val cyclewayColor = if (isNight) "#2AD1AD" else "#0E9F7F"
        val stepsColor = if (isNight) "#8AA4B8" else "#7B6B5A"

        val bldgBase = if (isNight) "#1A324D" else "#F4EFE6"
        val bldgMid = if (isNight) "#213D5D" else "#EAE0D0"
        val bldgHigh = if (isNight) "#284B70" else "#DDD2C0"
        val bldgTall = if (isNight) "#315880" else "#CBD4D2"

        val routeColor = if (isNight) "#66FFDD" else "#008864"
        val routeCasing = if (isNight) "#072629" else "#103B3E"
        val trackColor = if (isNight) "#66FFDD" else "#008864"
        val trackCasing = if (isNight) "#09212E" else "#FFFFFF"

        val inkColor = if (isNight) "#E6F4F8" else "#103B3E"
        val haloColor = if (isNight) "#0B1B2E" else "#FFFFFF"
        val islandLabelColor = if (isNight) "#FFD591" else "#103B3E"
        val islandDotColor = if (isNight) "#FFD591" else "#008864"

        val srcCountry = "vn-country-label"
        val countryLabelGeoJson = JSONObject("""{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"name_vi":"VIỆT NAM"},"geometry":{"type":"Point","coordinates":[108.2,13.8]}}]}""")
        val sources = JSONObject().apply {
            put(SRC_OPENMAPTILES, JSONObject().apply {
                put("type", "vector")
                put("tiles", JSONArray().put("https://velo.local/tiles/{z}/{x}/{y}.pbf"))
                put("minzoom", 0)
                put("maxzoom", 14)
            })
            put(SRC_VN_LAND, JSONObject().apply { put("type", "geojson"); put("data", vnLandGeoJson) })
            put(SRC_VN_ISLANDS, JSONObject().apply { put("type", "geojson"); put("data", vnIslandsGeoJson) })
            put(SRC_VN_CITIES, JSONObject().apply { put("type", "geojson"); put("data", vnCitiesGeoJson) })
            put(srcCountry, JSONObject().apply { put("type", "geojson"); put("data", countryLabelGeoJson) })
            put(SRC_3D_SHADOWS, JSONObject().apply { put("type", "geojson"); put("data", emptyFc) })
            put(SRC_3D_ROOFS, JSONObject().apply { put("type", "geojson"); put("data", emptyFc) })
            put(SRC_3D_FACADES, JSONObject().apply { put("type", "geojson"); put("data", emptyFc) })
            put(SRC_3D_FOLIAGE, JSONObject().apply { put("type", "geojson"); put("data", emptyFc) })
            put(SRC_OFFLINE_ROADS, JSONObject().apply { put("type", "geojson"); put("data", emptyFc) })
            put(SRC_ROUTE_PLANNED, JSONObject().apply { put("type", "geojson"); put("data", emptyFc) })
            put(SRC_ROUTE_REMAINING, JSONObject().apply { put("type", "geojson"); put("data", emptyFc) })
            put(SRC_TRACK_RECORDED, JSONObject().apply { put("type", "geojson"); put("data", emptyFc) })
            put(SRC_TURN_MARKER, JSONObject().apply { put("type", "geojson"); put("data", emptyFc) })
            put(SRC_USER_ACCURACY, JSONObject().apply { put("type", "geojson"); put("data", emptyFc) })
            put(SRC_USER_POS, JSONObject().apply { put("type", "geojson"); put("data", emptyFc) })
        }

        val layers = JSONArray()

        // 1. Background ocean + Licensed Natural Earth overview landmass
        layers.put(layer("bg", "background") {
            put("paint", JSONObject().put("background-color", bgSea))
        })
        layers.put(layer("vn-land-other", "fill", SRC_VN_LAND) {
            put("filter", JSONArray("""["!=",["get","is_vietnam"],true]"""))
            put("paint", JSONObject().put("fill-color", landOther).put("fill-opacity", 0.92))
        })
        layers.put(layer("vn-land-main", "fill", SRC_VN_LAND) {
            put("filter", JSONArray("""["==",["get","is_vietnam"],true]"""))
            put("paint", JSONObject().put("fill-color", landVn))
        })
        layers.put(layer("vn-land-outline", "line", SRC_VN_LAND) {
            put("filter", JSONArray("""["==",["get","is_vietnam"],true]"""))
            put("paint", JSONObject().put("line-color", coastLine).put("line-width", 1.2))
        })

        // 2. OpenMapTiles vector base (z10+)
        layers.put(layer("omt-landuse", "fill", SRC_OPENMAPTILES) {
            put("source-layer", "landuse")
            put("minzoom", 11)
            put("paint", JSONObject().put("fill-color", urbanLand).put("fill-opacity", 0.7))
        })
        layers.put(layer("omt-landcover", "fill", SRC_OPENMAPTILES) {
            put("source-layer", "landcover")
            put("minzoom", 11)
            put("paint", JSONObject().put("fill-color", grassFill).put("fill-opacity", 0.75))
        })
        layers.put(layer("omt-park", "fill", SRC_OPENMAPTILES) {
            put("source-layer", "park")
            put("minzoom", 11)
            put("paint", JSONObject().put("fill-color", parkFill).put("fill-opacity", 0.85))
        })
        layers.put(layer("omt-water", "fill", SRC_OPENMAPTILES) {
            put("source-layer", "water")
            put("minzoom", 9)
            put("paint", JSONObject().put("fill-color", waterFill))
        })
        layers.put(layer("omt-waterway", "line", SRC_OPENMAPTILES) {
            put("source-layer", "waterway")
            put("minzoom", 11)
            put("paint", JSONObject().put("line-color", waterLine).put("line-width", 2.0))
        })

        // 3. Separated Transportation Hierarchy (tunnels -> roads -> bridges -> footways -> bike -> steps)
        layers.put(layer("road-tunnel", "line", SRC_OPENMAPTILES) {
            put("source-layer", "transportation")
            put("minzoom", 12)
            put("filter", JSONArray("""["==",["get","brunnel"],"tunnel"]"""))
            put("paint", JSONObject()
                .put("line-color", roadCasing)
                .put("line-width", 4.0)
                .put("line-dasharray", JSONArray("[2,2]"))
                .put("line-opacity", 0.65))
        })
        layers.put(layer("road-minor-casing", "line", SRC_OPENMAPTILES) {
            put("source-layer", "transportation")
            put("minzoom", 13)
            put("filter", JSONArray("""["all",["!=",["get","brunnel"],"tunnel"],["match",["get","class"],["minor","service","track"],true,false]]"""))
            put("layout", JSONObject().put("line-cap", "round").put("line-join", "round"))
            put("paint", JSONObject().put("line-color", roadCasing).put("line-width", JSONArray("""["interpolate",["linear"],["zoom"],13,3.0,17,11.0]""")))
        })
        layers.put(layer("road-minor-fill", "line", SRC_OPENMAPTILES) {
            put("source-layer", "transportation")
            put("minzoom", 13)
            put("filter", JSONArray("""["all",["!=",["get","brunnel"],"tunnel"],["match",["get","class"],["minor","service","track"],true,false]]"""))
            put("layout", JSONObject().put("line-cap", "round").put("line-join", "round"))
            put("paint", JSONObject().put("line-color", roadMinor).put("line-width", JSONArray("""["interpolate",["linear"],["zoom"],13,1.8,17,8.5]""")))
        })
        layers.put(layer("road-major-casing", "line", SRC_OPENMAPTILES) {
            put("source-layer", "transportation")
            put("minzoom", 11)
            put("filter", JSONArray("""["all",["!=",["get","brunnel"],"tunnel"],["match",["get","class"],["primary","secondary","tertiary","trunk","motorway"],true,false]]"""))
            put("layout", JSONObject().put("line-cap", "round").put("line-join", "round"))
            put("paint", JSONObject().put("line-color", roadCasing).put("line-width", JSONArray("""["interpolate",["linear"],["zoom"],11,3.0,17,16.0]""")))
        })
        layers.put(layer("road-major-fill", "line", SRC_OPENMAPTILES) {
            put("source-layer", "transportation")
            put("minzoom", 11)
            put("filter", JSONArray("""["all",["!=",["get","brunnel"],"tunnel"],["match",["get","class"],["primary","secondary","tertiary","trunk","motorway"],true,false]]"""))
            put("layout", JSONObject().put("line-cap", "round").put("line-join", "round"))
            put("paint", JSONObject().put("line-color", roadMajor).put("line-width", JSONArray("""["interpolate",["linear"],["zoom"],11,2.0,17,13.0]""")))
        })
        layers.put(layer("road-bridge", "line", SRC_OPENMAPTILES) {
            put("source-layer", "transportation")
            put("minzoom", 12)
            put("filter", JSONArray("""["==",["get","brunnel"],"bridge"]"""))
            put("layout", JSONObject().put("line-cap", "butt").put("line-join", "round"))
            put("paint", JSONObject().put("line-color", if (isNight) "#4A7B9D" else inkColor).put("line-width", 1.4).put("line-gap-width", 9.0).put("line-opacity", if (isNight) 0.45 else 0.55))
        })
        // Footways / pedestrian / park paths
        layers.put(layer("path-footway", "line", SRC_OPENMAPTILES) {
            put("source-layer", "transportation")
            put("minzoom", 13)
            put("filter", JSONArray("""["all",["==",["get","class"],"path"],["!=",["get","subclass"],"steps"],["!=",["get","subclass"],"cycleway"]]"""))
            put("layout", JSONObject().put("line-cap", "round").put("line-join", "round"))
            put("paint", JSONObject()
                .put("line-color", footwayEdge)
                .put("line-width", JSONArray("""["interpolate",["linear"],["zoom"],13,1.5,17,4.2]"""))
                .put("line-dasharray", JSONArray("[2.2,1.6]")))
        })
        // Dedicated crossings
        layers.put(layer("path-crossing", "line", SRC_OPENMAPTILES) {
            put("source-layer", "transportation")
            put("minzoom", 15)
            put("filter", JSONArray("""["==",["get","subclass"],"footway"]"""))
            put("paint", JSONObject().put("line-color", footwayColor).put("line-width", 2.2))
        })
        // Cycleways
        layers.put(layer("path-cycleway", "line", SRC_OPENMAPTILES) {
            put("source-layer", "transportation")
            put("minzoom", 13)
            put("filter", JSONArray("""["==",["get","subclass"],"cycleway"]"""))
            put("layout", JSONObject().put("line-cap", "round"))
            put("paint", JSONObject().put("line-color", cyclewayColor).put("line-width", 3.5))
        })
        // Steps
        layers.put(layer("path-steps", "line", SRC_OPENMAPTILES) {
            put("source-layer", "transportation")
            put("minzoom", 15)
            put("filter", JSONArray("""["==",["get","subclass"],"steps"]"""))
            put("paint", JSONObject()
                .put("line-color", stepsColor)
                .put("line-width", 3.8)
                .put("line-dasharray", JSONArray("[0.9,0.9]")))
        })

        // 4. Rust 3D Shadows + Foliage + Extruded Buildings + Roofs + Facades
        if (!lowDetail) {
            layers.put(layer("velo-shadows", "fill", SRC_3D_SHADOWS) {
                put("minzoom", 15.5)
                put("paint", JSONObject().put("fill-color", "#103B3E").put("fill-opacity", if (isNight) 0.0 else 0.13))
            })
        }

        // Base 3D buildings (z14+)
        layers.put(layer("buildings-3d", "fill-extrusion", SRC_OPENMAPTILES) {
            put("source-layer", "building")
            put("minzoom", 14)
            put("filter", JSONArray("""["!=",["get","hide_3d"],true]"""))
            put("paint", JSONObject().apply {
                put("fill-extrusion-color", JSONArray("""["interpolate",["linear"],["coalesce",["get","render_height"],10],6,"$bldgBase",16,"$bldgMid",28,"$bldgHigh",48,"$bldgTall"]"""))
                put("fill-extrusion-height", JSONArray("""["interpolate",["linear"],["zoom"],14,0,14.5,["coalesce",["get","render_height"],9]]"""))
                put("fill-extrusion-base", JSONArray("""["interpolate",["linear"],["zoom"],14,0,14.5,["coalesce",["get","render_min_height"],0]]"""))
                put("fill-extrusion-opacity", if (lowDetail) 0.72 else 0.94)
                put("fill-extrusion-vertical-gradient", true)
            })
        })

        if (!lowDetail) {
            layers.put(layer("velo-roofs-3d", "fill-extrusion", SRC_3D_ROOFS) {
                put("minzoom", 16)
                put("paint", JSONObject().apply {
                    put("fill-extrusion-color", JSONArray("""["get","c"]"""))
                    put("fill-extrusion-height", JSONArray("""["get","h"]"""))
                    put("fill-extrusion-base", JSONArray("""["get","b"]"""))
                    put("fill-extrusion-opacity", 0.96)
                    put("fill-extrusion-vertical-gradient", true)
                })
            })
            layers.put(layer("velo-facades-3d", "fill-extrusion", SRC_3D_FACADES) {
                put("minzoom", 17)
                put("paint", JSONObject().apply {
                    put("fill-extrusion-color", JSONArray("""["get","c"]"""))
                    put("fill-extrusion-height", JSONArray("""["get","h"]"""))
                    put("fill-extrusion-base", JSONArray("""["get","b"]"""))
                    put("fill-extrusion-opacity", if (isNight) 0.72 else 0.55)
                })
            })
            layers.put(layer("velo-foliage-3d", "fill-extrusion", SRC_3D_FOLIAGE) {
                put("minzoom", 16)
                put("paint", JSONObject().apply {
                    put("fill-extrusion-color", JSONArray("""["get","c"]"""))
                    put("fill-extrusion-height", JSONArray("""["get","h"]"""))
                    put("fill-extrusion-base", JSONArray("""["get","b"]"""))
                    put("fill-extrusion-opacity", 0.85)
                    put("fill-extrusion-vertical-gradient", true)
                })
            })
        }

        // Locally generated OSM road centerlines, beneath navigation overlays.
        layers.put(layer("regional-casing", "line", SRC_OFFLINE_ROADS) {
            put("minzoom", 13)
            put("paint", JSONObject().put("line-color", roadCasing)
                .put("line-width", JSONArray("""["interpolate",["linear"],["zoom"],13,2.6,18,13]""")))
        })
        layers.put(layer("regional-roads", "line", SRC_OFFLINE_ROADS) {
            put("minzoom", 13)
            put("paint", JSONObject().put("line-color", JSONArray("""["case",[">=",["get","h"],8],"$roadMajor","$roadMinor"]"""))
                .put("line-width", JSONArray("""["interpolate",["linear"],["zoom"],13,1.3,18,10]""")))
        })
        layers.put(layer("regional-street-labels", "symbol", SRC_OFFLINE_ROADS) {
            put("minzoom", 15)
            put("layout", JSONObject().put("symbol-placement", "line").put("symbol-spacing", 280)
                .put("text-field", JSONArray("""["get","n"]""")).put("text-size", 12.0)
                .put("text-font", JSONArray("""["Noto Sans Regular"]""")))
            put("paint", JSONObject().put("text-color", if (isNight) "#F1FAFF" else "#123637")
                .put("text-halo-color", if (isNight) "#0E202A" else "#FFFFFF").put("text-halo-width", 1.4))
        })


        // 5. Route & Recorded Track Layers (ALWAYS prioritized ABOVE decorative geometry!)
        layers.put(layer("route-planned-casing", "line", SRC_ROUTE_PLANNED) {
            put("layout", JSONObject().put("line-cap", "round").put("line-join", "round"))
            put("paint", JSONObject().put("line-color", routeCasing).put("line-width", 9.0).put("line-opacity", 0.9))
        })
        layers.put(layer("route-planned-fill", "line", SRC_ROUTE_PLANNED) {
            put("layout", JSONObject().put("line-cap", "round").put("line-join", "round"))
            put("paint", JSONObject().put("line-color", routeColor).put("line-width", 5.2).put("line-opacity", 0.55))
        })
        layers.put(layer("route-remaining-fill", "line", SRC_ROUTE_REMAINING) {
            put("layout", JSONObject().put("line-cap", "round").put("line-join", "round"))
            put("paint", JSONObject().put("line-color", routeColor).put("line-width", 5.8).put("line-opacity", 1.0))
        })
        layers.put(layer("track-recorded-casing", "line", SRC_TRACK_RECORDED) {
            put("layout", JSONObject().put("line-cap", "round").put("line-join", "round"))
            put("paint", JSONObject().put("line-color", trackCasing).put("line-width", 8.0))
        })
        layers.put(layer("track-recorded-fill", "line", SRC_TRACK_RECORDED) {
            put("layout", JSONObject().put("line-cap", "round").put("line-join", "round"))
            put("paint", JSONObject().put("line-color", trackColor).put("line-width", 4.8))
        })
        layers.put(layer("turn-marker-circle", "circle", SRC_TURN_MARKER) {
            put("paint", JSONObject()
                .put("circle-radius", 8.5)
                .put("circle-color", if (isNight) "#FFD591" else "#103B3E")
                .put("circle-stroke-width", 2.5)
                .put("circle-stroke-color", "#FFFFFF"))
        })
        layers.put(layer("user-accuracy-halo", "circle", SRC_USER_ACCURACY) {
            put("paint", JSONObject()
                .put("circle-radius", JSONArray("""["coalesce",["get","radius_px"],18]"""))
                .put("circle-color", routeColor)
                .put("circle-opacity", 0.16)
                .put("circle-stroke-width", 1.2)
                .put("circle-stroke-color", routeColor)
                .put("circle-stroke-opacity", 0.45))
        })
        layers.put(layer("user-pos-dot", "circle", SRC_USER_POS) {
            put("paint", JSONObject()
                .put("circle-radius", 8.5)
                .put("circle-color", routeColor)
                .put("circle-stroke-width", 3.0)
                .put("circle-stroke-color", "#FFFFFF"))
        })
        layers.put(layer("user-pos-arrow", "symbol", SRC_USER_POS) {
            put("layout", JSONObject()
                .put("icon-image", "velo-user-arrow")
                .put("icon-size", 0.75)
                .put("icon-rotate", JSONArray("""["coalesce",["get","bearing"],0]"""))
                .put("icon-rotation-alignment", "map")
                .put("icon-allow-overlap", true)
                .put("icon-ignore-placement", true))
        })

        // 6. Labels (Street, Water, Place, Cities, and Mandatory Vietnam Islands)
        layers.put(layer("road-labels", "symbol", SRC_OPENMAPTILES) {
            put("source-layer", "transportation_name")
            put("minzoom", 14)
            put("layout", JSONObject()
                .put("symbol-placement", "line")
                .put("text-field", JSONArray("""["coalesce",["get","name:vi"],["get","name"]]"""))
                .put("text-font", JSONArray().put("Noto Sans Regular"))
                .put("text-size", 12)
                .put("text-max-angle", 30))
            put("paint", JSONObject()
                .put("text-color", inkColor)
                .put("text-halo-color", haloColor)
                .put("text-halo-width", 1.8))
        })
        layers.put(layer("water-labels", "symbol", SRC_OPENMAPTILES) {
            put("source-layer", "water_name")
            put("minzoom", 12)
            put("layout", JSONObject()
                .put("text-field", JSONArray("""["coalesce",["get","name:vi"],["get","name"]]"""))
                .put("text-font", JSONArray().put("Noto Sans Regular"))
                .put("text-size", 12))
            put("paint", JSONObject()
                .put("text-color", if (isNight) "#86D4E5" else "#0F4B57")
                .put("text-halo-color", haloColor)
                .put("text-halo-width", 1.6))
        })
        layers.put(layer("vn-city-dots", "circle", SRC_VN_CITIES) {
            put("filter", JSONArray("""["<=",["get","rank"],2]"""))
            put("maxzoom", 10.5)
            put("paint", JSONObject()
                .put("circle-radius", 4.0)
                .put("circle-color", inkColor)
                .put("circle-stroke-width", 1.5)
                .put("circle-stroke-color", haloColor))
        })
        layers.put(layer("vn-city-dots-minor", "circle", SRC_VN_CITIES) {
            put("filter", JSONArray("""[">",["get","rank"],2]"""))
            put("minzoom", 6.0)
            put("maxzoom", 10.5)
            put("paint", JSONObject()
                .put("circle-radius", 3.5)
                .put("circle-color", inkColor)
                .put("circle-stroke-width", 1.2)
                .put("circle-stroke-color", haloColor))
        })
        layers.put(layer("vn-city-labels", "symbol", SRC_VN_CITIES) {
            put("filter", JSONArray("""["<=",["get","rank"],2]"""))
            put("maxzoom", 10.5)
            put("layout", JSONObject()
                .put("text-field", JSONArray("""["get","name_vi"]"""))
                .put("text-font", JSONArray().put("Noto Sans Bold"))
                .put("text-size", 12.5)
                .put("text-offset", JSONArray("[0,-1.1]"))
                .put("symbol-sort-key", 10))
            put("paint", JSONObject()
                .put("text-color", inkColor)
                .put("text-halo-color", haloColor)
                .put("text-halo-width", 2.0))
        })
        layers.put(layer("vn-city-labels-minor", "symbol", SRC_VN_CITIES) {
            put("filter", JSONArray("""[">",["get","rank"],2]"""))
            put("minzoom", 6.0)
            put("maxzoom", 10.5)
            put("layout", JSONObject()
                .put("text-field", JSONArray("""["get","name_vi"]"""))
                .put("text-font", JSONArray().put("Noto Sans Regular"))
                .put("text-size", 11.5)
                .put("text-offset", JSONArray("[0,-1.1]"))
                .put("symbol-sort-key", 14))
            put("paint", JSONObject()
                .put("text-color", inkColor)
                .put("text-halo-color", haloColor)
                .put("text-halo-width", 1.8))
        })
        layers.put(layer("vn-country-label", "symbol", "vn-country-label") {
            put("maxzoom", 6.2)
            put("layout", JSONObject()
                .put("text-field", JSONArray("""["get","name_vi"]"""))
                .put("text-font", JSONArray().put("Noto Sans Bold"))
                .put("text-size", 14.0)
                .put("text-letter-spacing", 0.12)
                .put("symbol-sort-key", 8))
            put("paint", JSONObject()
                .put("text-color", inkColor)
                .put("text-halo-color", haloColor)
                .put("text-halo-width", 2.2))
        })
        // Individual island dots (Point markers only, never connected into polygons)
        layers.put(layer("vn-island-points", "circle", SRC_VN_ISLANDS) {
            put("filter", JSONArray("""["==",["get","kind"],"island"]"""))
            put("maxzoom", 12.0)
            put("paint", JSONObject()
                .put("circle-radius", JSONArray("""["interpolate",["linear"],["zoom"],4,2.5,8,4.8]"""))
                .put("circle-color", islandDotColor)
                .put("circle-stroke-width", 1.2)
                .put("circle-stroke-color", haloColor))
        })
        // Individual island labels at higher regional zoom (z >= 6.5)
        layers.put(layer("vn-island-detail-labels", "symbol", SRC_VN_ISLANDS) {
            put("filter", JSONArray("""["==",["get","kind"],"island"]"""))
            put("minzoom", 6.3)
            put("maxzoom", 12.0)
            put("layout", JSONObject()
                .put("text-field", JSONArray("""["get","name_vi"]"""))
                .put("text-font", JSONArray().put("Noto Sans Regular"))
                .put("text-size", 11)
                .put("text-offset", JSONArray("[0,1.0]")))
            put("paint", JSONObject()
                .put("text-color", inkColor)
                .put("text-halo-color", haloColor)
                .put("text-halo-width", 1.6))
        })
        // Mandatory Archipelago Primary Labels: Quần đảo Hoàng Sa & Quần đảo Trường Sa
        // Map-coordinate anchored, independent of detail setting, crisp line-breaks & halos,
        // leaves viewport naturally when zoomed into mainland streets outside the islands.
        layers.put(layer("vn-archipelago-labels", "symbol", SRC_VN_ISLANDS) {
            put("filter", JSONArray("""["==",["get","kind"],"archipelago"]"""))
            put("maxzoom", 11.5)
            put("layout", JSONObject()
                .put("text-field", JSONArray("""["get","label_lines"]"""))
                .put("text-font", JSONArray().put("Noto Sans Bold"))
                .put("text-size", 13.5)
                .put("text-line-height", 1.18)
                .put("text-justify", "center")
                .put("text-anchor", "center")
                .put("text-allow-overlap", true)
                .put("text-ignore-placement", true)
                .put("symbol-sort-key", 1))
            put("paint", JSONObject()
                .put("text-color", islandLabelColor)
                .put("text-halo-color", haloColor)
                .put("text-halo-width", 2.4))
        })

        val root = JSONObject().apply {
            put("version", 8)
            put("name", if (isNight) "Velo Night" else "Velo Day")
            put("glyphs", "asset://fonts/{fontstack}/{range}.pbf")
            put("light", JSONObject().apply {
                put("anchor", "viewport")
                put("color", if (isNight) "#8AB6E0" else "#FFF8EA")
                put("intensity", if (isNight) 0.35 else 0.48)
                put("position", JSONArray("[1.2, 210, 35]"))
            })
            put("sources", sources)
            put("layers", layers)
        }
        return root.toString()
    }

    private inline fun layer(
        id: String,
        type: String,
        source: String? = null,
        block: JSONObject.() -> Unit
    ): JSONObject {
        return JSONObject().apply {
            put("id", id)
            put("type", type)
            if (source != null) put("source", source)
            block()
        }
    }
}
