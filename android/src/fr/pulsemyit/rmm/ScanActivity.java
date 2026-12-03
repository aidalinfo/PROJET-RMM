package fr.pulsemyit.rmm;

import android.Manifest;
import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.ImageFormat;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.params.OutputConfiguration;
import android.hardware.camera2.params.SessionConfiguration;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.media.Image;
import android.media.ImageReader;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.util.Size;
import android.view.Gravity;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.WindowManager;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.util.Arrays;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/**
 * Scan du QR code d'enrôlement dans l'application (ADR 0028) : aperçu plein écran de la caméra
 * arrière (Camera2) ; le plan Y de chaque image d'analyse ({@code ImageReader} en
 * {@code YUV_420_888}) part au cœur Rust ({@link Native#scanQr}), qui ne retient qu'un lien
 * d'enrôlement valide.
 *
 * <p>Au premier lien, l'activité le rend à {@link MainActivity} ({@link #EXTRA_LINK}), qui
 * pré-remplit le champ comme un lien ouvert par intent : rien n'est relié sans « Relier ». Les images
 * ne sont ni enregistrées ni envoyées ; le lien (qui porte le jeton) n'est pas journalisé.
 *
 * <p>La caméra, l'analyse et la fermeture passent toutes par le même fil ({@link #handler}) : une
 * image n'est jamais fermée pendant que le cœur la lit.
 */
public class ScanActivity extends Activity {
    static final String EXTRA_LINK = "link";
    /** Rendu quand la caméra ne peut pas s'ouvrir (absente, occupée, permission retirée). */
    static final int RESULT_UNAVAILABLE = RESULT_FIRST_USER;

    /** Résolution d'analyse visée : assez fine pour un QR code de la console, assez légère. */
    private static final int TARGET_PIXELS = 1280 * 720;
    private static final int MAX_PIXELS = 1920 * 1080;

    private String cameraId;
    private Size size;
    private boolean continuousFocus;
    private SurfaceView preview;
    private TextView status;
    private volatile boolean surfaceReady;
    private volatile boolean finished;

    private HandlerThread thread;
    private Handler handler;
    // Champs suivants : fil de la caméra seulement.
    private boolean wanted;
    private CameraDevice camera;
    private CameraCaptureSession session;
    private ImageReader reader;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        getWindow().setStatusBarColor(Color.BLACK);
        int sensor;
        try {
            sensor = chooseCamera();
        } catch (CameraAccessException | RuntimeException e) {
            sensor = -1;
        }
        if (sensor < 0) {
            unavailable();
            return;
        }
        setContentView(Ui.fitSystemBars(layout(sensor)));
    }

    /** Choisit la caméra arrière (à défaut la première) et la taille d'analyse ; rend l'orientation du capteur, -1 sans caméra. */
    private int chooseCamera() throws CameraAccessException {
        CameraManager manager = getSystemService(CameraManager.class);
        String[] ids = manager == null ? new String[0] : manager.getCameraIdList();
        for (String id : ids) {
            CameraCharacteristics c = manager.getCameraCharacteristics(id);
            Integer facing = c.get(CameraCharacteristics.LENS_FACING);
            if (cameraId == null || (facing != null && facing == CameraCharacteristics.LENS_FACING_BACK)) {
                StreamConfigurationMap map = c.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
                Size chosen = map == null ? null : chooseSize(map);
                if (chosen == null) {
                    continue;
                }
                cameraId = id;
                size = chosen;
                int[] modes = c.get(CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES);
                continuousFocus = false;
                for (int mode : modes == null ? new int[0] : modes) {
                    continuousFocus |= mode == CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE;
                }
                Integer orientation = c.get(CameraCharacteristics.SENSOR_ORIENTATION);
                if (facing != null && facing == CameraCharacteristics.LENS_FACING_BACK) {
                    return orientation == null ? 90 : orientation;
                }
            }
        }
        return cameraId == null ? -1 : 90;
    }

    /** Taille en YUV, acceptée aussi par l'aperçu, la plus proche de {@link #TARGET_PIXELS}. */
    private static Size chooseSize(StreamConfigurationMap map) {
        Size[] yuv = map.getOutputSizes(ImageFormat.YUV_420_888);
        Size[] surfaces = map.getOutputSizes(SurfaceHolder.class);
        if (yuv == null || surfaces == null) {
            return null;
        }
        Size best = null;
        for (Size s : yuv) {
            long pixels = (long) s.getWidth() * s.getHeight();
            if (pixels > MAX_PIXELS || !Arrays.asList(surfaces).contains(s)) {
                continue;
            }
            if (best == null || Math.abs(pixels - TARGET_PIXELS)
                    < Math.abs((long) best.getWidth() * best.getHeight() - TARGET_PIXELS)) {
                best = s;
            }
        }
        return best;
    }

    private View layout(int sensorOrientation) {
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(Color.BLACK);

        // Aperçu au format de l'image, tourné comme l'écran (le capteur est souvent en paysage).
        @SuppressWarnings("deprecation")
        int rotation = getWindowManager().getDefaultDisplay().getRotation();
        int degrees = rotation * 90;
        boolean swap = ((sensorOrientation - degrees + 360) % 360) % 180 != 0;
        preview = new SurfaceView(this);
        preview.getHolder().setFixedSize(size.getWidth(), size.getHeight());
        preview.getHolder().addCallback(new SurfaceHolder.Callback() {
            @Override
            public void surfaceCreated(SurfaceHolder holder) {
                surfaceReady = true;
                open();
            }

            @Override
            public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {}

            @Override
            public void surfaceDestroyed(SurfaceHolder holder) {
                surfaceReady = false;
                release();
            }
        });
        Fit fit = new Fit(this, swap ? size.getHeight() : size.getWidth(), swap ? size.getWidth() : size.getHeight());
        fit.addView(preview);
        root.addView(fit, new FrameLayout.LayoutParams(-1, -1));

        LinearLayout panel = Ui.column(this, 8);
        panel.setBackgroundColor(Ui.PANEL);
        panel.setPadding(Ui.dp(this, 20), Ui.dp(this, 16), Ui.dp(this, 20), Ui.dp(this, 20));
        panel.addView(Ui.text(this, getString(R.string.scan_title), 18, Color.WHITE, true));
        panel.addView(Ui.text(this, getString(R.string.scan_hint), 13, Ui.DARK_MUTED, false));
        status = Ui.text(this, "", 13, Ui.DANGER_TEXT, false);
        status.setVisibility(View.GONE);
        panel.addView(status);
        TextView cancel = Ui.pill(this, getString(R.string.cancel), Color.TRANSPARENT, Color.WHITE, Ui.DARK_LINE, 44);
        cancel.setOnClickListener(v -> finish());
        panel.addView(cancel, Ui.fill(this, 44));
        root.addView(panel, new FrameLayout.LayoutParams(-1, -2, Gravity.BOTTOM));
        return root;
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (cameraId == null) {
            return;
        }
        thread = new HandlerThread("rmm-scan");
        thread.start();
        handler = new Handler(thread.getLooper());
        open();
    }

    @Override
    protected void onPause() {
        release();
        if (thread != null) {
            thread.quitSafely();
            thread = null;
            handler = null;
        }
        super.onPause();
    }

    /** Ouvre la caméra quand l'activité est au premier plan et la surface prête. */
    private void open() {
        Handler h = handler;
        if (h != null && surfaceReady) {
            h.post(this::openCamera);
        }
    }

    /** Ferme la caméra sur son fil et attend la fin (une image en cours d'analyse se termine d'abord). */
    private void release() {
        Handler h = handler;
        if (h == null) {
            return;
        }
        CountDownLatch closed = new CountDownLatch(1);
        h.post(() -> {
            closeCamera();
            closed.countDown();
        });
        try {
            if (!closed.await(2, TimeUnit.SECONDS)) {
                android.util.Log.w("RmmAgent", "fermeture de la caméra non confirmée");
            }
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }

    private void openCamera() {
        if (wanted || finished) {
            return;
        }
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            runOnUiThread(this::unavailable);
            return;
        }
        wanted = true;
        try {
            getSystemService(CameraManager.class).openCamera(cameraId, new CameraDevice.StateCallback() {
                @Override
                public void onOpened(CameraDevice device) {
                    if (!wanted) {
                        device.close();
                        return;
                    }
                    camera = device;
                    startSession();
                }

                @Override
                public void onDisconnected(CameraDevice device) {
                    device.close();
                    if (camera == device) {
                        camera = null;
                    }
                }

                @Override
                public void onError(CameraDevice device, int error) {
                    android.util.Log.w("RmmAgent", "caméra indisponible : erreur " + error);
                    device.close();
                    if (camera == device) {
                        camera = null;
                    }
                    runOnUiThread(ScanActivity.this::unavailable);
                }
            }, handler);
        } catch (CameraAccessException | RuntimeException e) {
            android.util.Log.w("RmmAgent", "caméra indisponible : " + e);
            wanted = false;
            runOnUiThread(this::unavailable);
        }
    }

    private void startSession() {
        reader = ImageReader.newInstance(size.getWidth(), size.getHeight(), ImageFormat.YUV_420_888, 2);
        reader.setOnImageAvailableListener(this::analyze, handler);
        Surface shown = preview.getHolder().getSurface();
        Surface analysed = reader.getSurface();
        SessionConfiguration config = new SessionConfiguration(SessionConfiguration.SESSION_REGULAR,
                Arrays.asList(new OutputConfiguration(shown), new OutputConfiguration(analysed)),
                handler::post,
                new CameraCaptureSession.StateCallback() {
                    @Override
                    public void onConfigured(CameraCaptureSession configured) {
                        if (camera == null) {
                            configured.close();
                            return;
                        }
                        session = configured;
                        try {
                            CaptureRequest.Builder request = camera.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
                            request.addTarget(shown);
                            request.addTarget(analysed);
                            if (continuousFocus) {
                                request.set(CaptureRequest.CONTROL_AF_MODE,
                                        CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE);
                            }
                            configured.setRepeatingRequest(request.build(), null, handler);
                        } catch (CameraAccessException | RuntimeException e) {
                            android.util.Log.w("RmmAgent", "aperçu de la caméra refusé : " + e);
                            runOnUiThread(ScanActivity.this::unavailable);
                        }
                    }

                    @Override
                    public void onConfigureFailed(CameraCaptureSession failed) {
                        android.util.Log.w("RmmAgent", "session de la caméra refusée");
                        runOnUiThread(ScanActivity.this::unavailable);
                    }
                });
        try {
            camera.createCaptureSession(config);
        } catch (CameraAccessException | RuntimeException e) {
            android.util.Log.w("RmmAgent", "session de la caméra refusée : " + e);
            runOnUiThread(this::unavailable);
        }
    }

    private void closeCamera() {
        wanted = false;
        if (session != null) {
            session.close();
            session = null;
        }
        if (camera != null) {
            camera.close();
            camera = null;
        }
        if (reader != null) {
            reader.close();
            reader = null;
        }
    }

    /** Analyse la dernière image (les précédentes sont jetées) : une seule à la fois, sur le fil de la caméra. */
    private void analyze(ImageReader source) {
        Image image = source.acquireLatestImage();
        if (image == null) {
            return;
        }
        String answer;
        try {
            if (finished) {
                return;
            }
            Image.Plane luma = image.getPlanes()[0];
            answer = Native.scanQr(luma.getBuffer(), image.getWidth(), image.getHeight(), luma.getRowStride());
        } finally {
            image.close();
        }
        if (answer == null || answer.isEmpty()) {
            return;
        }
        if (answer.startsWith("link:")) {
            finished = true;
            String link = answer.substring("link:".length());
            runOnUiThread(() -> {
                setResult(RESULT_OK, new Intent().putExtra(EXTRA_LINK, link));
                finish();
            });
        } else {
            runOnUiThread(() -> {
                status.setText(R.string.scan_rejected);
                status.setVisibility(View.VISIBLE);
            });
        }
    }

    private void unavailable() {
        if (isFinishing()) {
            return;
        }
        finished = true;
        setResult(RESULT_UNAVAILABLE);
        finish();
    }

    /** Centre son enfant au plus grand format {@code ratioWidth:ratioHeight} qui tient dans l'écran. */
    private static final class Fit extends FrameLayout {
        private final int ratioWidth;
        private final int ratioHeight;

        Fit(Context context, int ratioWidth, int ratioHeight) {
            super(context);
            this.ratioWidth = ratioWidth;
            this.ratioHeight = ratioHeight;
        }

        @Override
        protected void onMeasure(int widthSpec, int heightSpec) {
            int width = MeasureSpec.getSize(widthSpec);
            int height = MeasureSpec.getSize(heightSpec);
            setMeasuredDimension(width, height);
            int childWidth = width;
            int childHeight = (int) ((long) width * ratioHeight / ratioWidth);
            if (childHeight > height) {
                childHeight = height;
                childWidth = (int) ((long) height * ratioWidth / ratioHeight);
            }
            for (int i = 0; i < getChildCount(); i++) {
                getChildAt(i).measure(MeasureSpec.makeMeasureSpec(childWidth, MeasureSpec.EXACTLY),
                        MeasureSpec.makeMeasureSpec(childHeight, MeasureSpec.EXACTLY));
            }
        }

        @Override
        protected void onLayout(boolean changed, int left, int top, int right, int bottom) {
            for (int i = 0; i < getChildCount(); i++) {
                View child = getChildAt(i);
                int x = (right - left - child.getMeasuredWidth()) / 2;
                int y = (bottom - top - child.getMeasuredHeight()) / 2;
                child.layout(x, y, x + child.getMeasuredWidth(), y + child.getMeasuredHeight());
            }
        }
    }
}
