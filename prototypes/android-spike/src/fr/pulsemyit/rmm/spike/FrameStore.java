package fr.pulsemyit.rmm.spike;

/** Dernière image JPEG produite, taille réelle de l'écran et compteurs de mesure. */
final class FrameStore {
    private static final Object LOCK = new Object();
    private static byte[] jpeg;
    private static long sequence;
    private static long encodedFrames;
    private static long encodeNanos;
    private static long windowStart = System.nanoTime();
    private static long windowFrames;
    private static double fps;

    /** Taille de l'écran en pixels : les gestes s'expriment dans cet espace. */
    static volatile int screenWidth;
    static volatile int screenHeight;
    static volatile int captureWidth;
    static volatile int captureHeight;

    private FrameStore() {}

    static void publish(byte[] frame, long nanos) {
        synchronized (LOCK) {
            jpeg = frame;
            sequence++;
            encodedFrames++;
            encodeNanos += nanos;
            windowFrames++;
            long now = System.nanoTime();
            if (now - windowStart >= 1_000_000_000L) {
                fps = windowFrames * 1e9 / (now - windowStart);
                windowStart = now;
                windowFrames = 0;
            }
            LOCK.notifyAll();
        }
    }

    static void clear() {
        synchronized (LOCK) {
            jpeg = null;
            LOCK.notifyAll();
        }
    }

    /** Attend une image plus récente que {@code after} ; rend la dernière au bout du délai. */
    static Frame await(long after, long timeoutMs) throws InterruptedException {
        synchronized (LOCK) {
            long deadline = System.currentTimeMillis() + timeoutMs;
            while (sequence <= after && jpeg != null) {
                long left = deadline - System.currentTimeMillis();
                if (left <= 0) {
                    break;
                }
                LOCK.wait(left);
            }
            return jpeg == null ? null : new Frame(jpeg, sequence);
        }
    }

    static String statsJson() {
        synchronized (LOCK) {
            // Sans image nouvelle (écran immobile), le débit mesuré retombe à zéro.
            boolean stale = System.nanoTime() - windowStart > 2_000_000_000L;
            double avgMs = encodedFrames == 0 ? 0 : encodeNanos / 1e6 / encodedFrames;
            return String.format(java.util.Locale.ROOT,
                    "{\"fps\":%.1f,\"frames\":%d,\"avg_encode_ms\":%.1f,\"last_jpeg_bytes\":%d,"
                            + "\"screen\":[%d,%d],\"capture\":[%d,%d],\"control\":%b,\"capturing\":%b}",
                    stale ? 0.0 : fps, encodedFrames, avgMs, jpeg == null ? 0 : jpeg.length,
                    screenWidth, screenHeight, captureWidth, captureHeight,
                    ControlService.instance != null, CaptureService.running);
        }
    }

    static final class Frame {
        final byte[] jpeg;
        final long sequence;

        Frame(byte[] jpeg, long sequence) {
            this.jpeg = jpeg;
            this.sequence = sequence;
        }
    }
}
