package fr.pulsemyit.rmm.spike;

import android.content.res.AssetManager;
import android.util.Log;
import java.io.BufferedReader;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.net.URLDecoder;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;

/**
 * Visualiseur HTTP minimal du prototype, en lieu et place du relais du produit. Écoute sur la seule
 * boucle locale du téléphone : on l'atteint depuis le poste par {@code adb forward}, jamais par le
 * réseau. Servi par le service d'accessibilité, il répond avant toute capture : le technicien y
 * envoie sa demande, comme il le ferait par le relais.
 */
final class ViewerServer {
    static final int PORT = 8765;
    private static final String TAG = "RmmSpike";
    private static final String BOUNDARY = "rmmframe";

    private final AssetManager assets;
    private volatile ServerSocket socket;

    ViewerServer(AssetManager assets) {
        this.assets = assets;
    }

    void start() throws IOException {
        socket = new ServerSocket(PORT, 8, InetAddress.getLoopbackAddress());
        Thread acceptor = new Thread(this::acceptLoop, "viewer-accept");
        acceptor.setDaemon(true);
        acceptor.start();
    }

    void stop() {
        ServerSocket current = socket;
        socket = null;
        if (current != null) {
            try {
                current.close();
            } catch (IOException e) {
                Log.w(TAG, "fermeture du visualiseur", e);
            }
        }
    }

    private void acceptLoop() {
        ServerSocket current;
        while ((current = socket) != null) {
            try {
                Socket client = current.accept();
                Thread worker = new Thread(() -> serve(client), "viewer-client");
                worker.setDaemon(true);
                worker.start();
            } catch (IOException e) {
                if (socket != null) {
                    Log.w(TAG, "accept", e);
                }
            }
        }
    }

    private void serve(Socket client) {
        try (Socket s = client) {
            BufferedReader in = new BufferedReader(
                    new InputStreamReader(s.getInputStream(), StandardCharsets.UTF_8));
            String requestLine = in.readLine();
            if (requestLine == null) {
                return;
            }
            String line;
            while ((line = in.readLine()) != null && !line.isEmpty()) {
                // En-têtes ignorés.
            }
            String[] parts = requestLine.split(" ");
            String target = parts.length > 1 ? parts[1] : "/";
            int q = target.indexOf('?');
            String path = q < 0 ? target : target.substring(0, q);
            Map<String, String> query = parseQuery(q < 0 ? "" : target.substring(q + 1));
            OutputStream out = s.getOutputStream();
            switch (path) {
                case "/":
                    respond(out, 200, "text/html; charset=utf-8", readAsset("viewer.html"));
                    break;
                case "/stream":
                    stream(out);
                    break;
                case "/stats":
                    respond(out, 200, "application/json", utf8(FrameStore.statsJson()));
                    break;
                case "/input":
                    String result = input(query);
                    respond(out, result.equals("ok") ? 200 : 409, "text/plain", utf8(result));
                    break;
                case "/session":
                    respond(out, 200, "application/json", utf8(SessionState.stateJson()));
                    break;
                case "/request":
                    String answer = request(query);
                    respond(out, answer.equals("ok") ? 200 : 409, "text/plain", utf8(answer));
                    break;
                case "/message":
                    String sent = message(query);
                    respond(out, sent.equals("ok") ? 200 : 409, "text/plain", utf8(sent));
                    break;
                case "/end":
                    ControlService service = ControlService.instance;
                    if (service != null) {
                        service.endSession(SessionState.EndReason.TECHNICIAN);
                    }
                    respond(out, 200, "text/plain", utf8("ok"));
                    break;
                default:
                    respond(out, 404, "text/plain", utf8("not_found"));
            }
        } catch (IOException e) {
            // Client parti (onglet fermé) : rien à faire.
            Log.d(TAG, "client", e);
        }
    }

    private void stream(OutputStream out) throws IOException {
        out.write(utf8("HTTP/1.1 200 OK\r\nCache-Control: no-store\r\nConnection: close\r\n"
                + "Content-Type: multipart/x-mixed-replace; boundary=" + BOUNDARY + "\r\n\r\n"));
        long last = 0;
        int idle = 0;
        while (socket != null) {
            FrameStore.Frame frame;
            try {
                frame = FrameStore.await(last, 1000);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                return;
            }
            if (frame == null) {
                // Pas encore de capture (demande en attente) : on patiente, borné à dix minutes.
                if (++idle > 600) {
                    return;
                }
                try {
                    Thread.sleep(1000);
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    return;
                }
                continue;
            }
            idle = 0;
            if (frame.sequence == last) {
                continue;
            }
            last = frame.sequence;
            out.write(utf8("--" + BOUNDARY + "\r\nContent-Type: image/jpeg\r\nContent-Length: "
                    + frame.jpeg.length + "\r\n\r\n"));
            out.write(frame.jpeg);
            out.write(utf8("\r\n"));
            out.flush();
        }
    }

    private static String request(Map<String, String> q) {
        ControlService control = ControlService.instance;
        if (control == null) {
            return "accessibility_disabled";
        }
        String answer = SessionState.request(q.get("tech"), "view".equals(q.get("mode")));
        if (answer.equals("ok")) {
            SessionState.helpRequested = false;
            control.onRequest();
        }
        return answer;
    }

    private static String message(Map<String, String> q) {
        ControlService control = ControlService.instance;
        String text = q.getOrDefault("text", "").trim();
        if (control == null || !SessionState.active()) {
            return "no_session";
        }
        if (text.isEmpty() || text.length() > 280) {
            return "bad_text";
        }
        SessionState.message = text;
        control.onMessage();
        return "ok";
    }

    private static String input(Map<String, String> q) {
        ControlService control = ControlService.instance;
        if (control == null) {
            return "accessibility_disabled";
        }
        // Le contrôle n'est permis que dans une session acceptée en mode contrôle, hors pause.
        switch (SessionState.mode) {
            case CONTROL:
                break;
            case VIEW:
                return "view_only";
            case PAUSED:
                return "paused";
            default:
                return "no_session";
        }
        try {
            String type = q.getOrDefault("type", "");
            switch (type) {
                case "tap":
                    SessionState.gestures++;
                    return ok(control.press(f(q, "x"), f(q, "y"), 50));
                case "long":
                    SessionState.gestures++;
                    return ok(control.press(f(q, "x"), f(q, "y"), 800));
                case "swipe":
                    long ms = Math.min(2000, Math.max(50, Long.parseLong(q.getOrDefault("ms", "300"))));
                    SessionState.gestures++;
                    return ok(control.swipe(f(q, "x1"), f(q, "y1"), f(q, "x2"), f(q, "y2"), ms));
                case "global":
                    SessionState.gestures++;
                    return ok(control.global(q.getOrDefault("action", "")));
                case "text":
                    String typed = control.setText(q.getOrDefault("value", ""));
                    if (typed.equals("ok")) {
                        SessionState.texts++;
                    }
                    return typed;
                default:
                    return "unknown_type";
            }
        } catch (NumberFormatException e) {
            return "bad_number";
        }
    }

    private static String ok(boolean done) {
        return done ? "ok" : "refused";
    }

    private static float f(Map<String, String> q, String key) {
        String value = q.get(key);
        if (value == null) {
            throw new NumberFormatException(key);
        }
        return Float.parseFloat(value);
    }

    private static Map<String, String> parseQuery(String raw) {
        Map<String, String> map = new HashMap<>();
        for (String pair : raw.split("&")) {
            if (pair.isEmpty()) {
                continue;
            }
            int eq = pair.indexOf('=');
            try {
                String key = URLDecoder.decode(eq < 0 ? pair : pair.substring(0, eq), "UTF-8");
                String value = eq < 0 ? "" : URLDecoder.decode(pair.substring(eq + 1), "UTF-8");
                map.put(key, value);
            } catch (IllegalArgumentException | java.io.UnsupportedEncodingException e) {
                Log.w(TAG, "paramètre illisible : " + pair);
            }
        }
        return map;
    }

    private byte[] readAsset(String name) throws IOException {
        try (InputStream in = assets.open(name)) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            int n;
            while ((n = in.read(buffer)) > 0) {
                out.write(buffer, 0, n);
            }
            return out.toByteArray();
        }
    }

    private static void respond(OutputStream out, int status, String type, byte[] body)
            throws IOException {
        out.write(utf8("HTTP/1.1 " + status + " X\r\nContent-Type: " + type
                + "\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: "
                + body.length + "\r\n\r\n"));
        out.write(body);
        out.flush();
    }

    private static byte[] utf8(String s) {
        return s.getBytes(StandardCharsets.UTF_8);
    }
}
