# Keep explicit JNI native bridge
-keep class vn.velo.trail.nativebridge.VeloNative { *; }
-keepclassmembers class vn.velo.trail.nativebridge.VeloNative {
    native <methods>;
    *;
}

# Keep MapLibre GL Native JNI bindings and style classes
-keep class org.maplibre.android.** { *; }
-keepclassmembers class org.maplibre.android.** {
    native <methods>;
    *;
}
-keepattributes *Annotation*,Signature,InnerClasses,EnclosingMethod
-keepclassmembers public class org.maplibre.android.style.** {
    public static **valueOf(java.lang.String);
    public static **[] values();
}
