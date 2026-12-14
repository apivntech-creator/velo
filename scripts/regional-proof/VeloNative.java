package vn.velo.trail.nativebridge;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.nio.file.Files;
import java.nio.file.Paths;

/** Test-only host entry point matching the Android JNI symbol. */
public final class VeloNative {
    public static native String nativeInit(String islands, String cities, String search, byte[] graph);
    public static native String nativeRegional(String mode, byte[] window, double a,
            double b, double c, double d, double zoom);

    public static void main(String[] args) throws Exception {
        System.load(args[0]);
        String status = nativeInit(Files.readString(Paths.get(args[1])), "{}", "[]", null);
        if (!status.contains("\"ok\":true")) throw new IllegalStateException(status);
        BufferedReader reader = new BufferedReader(new InputStreamReader(System.in));
        String line;
        while ((line = reader.readLine()) != null) {
            String[] t = line.split(" ");
            byte[] data = Files.readAllBytes(Paths.get(t[0]));
            long start = System.nanoTime();
            String result = nativeRegional(t[1], data, Double.parseDouble(t[2]),
                    Double.parseDouble(t[3]), Double.parseDouble(t[4]),
                    Double.parseDouble(t[5]), Double.parseDouble(t[6]));
            System.out.println((System.nanoTime() - start) / 1e6 + " " + result);
        }
    }
}
