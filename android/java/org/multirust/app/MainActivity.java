package org.multirust.app;

import android.app.AlertDialog;
import android.app.NativeActivity;
import android.app.Presentation;
import android.content.ClipData;
import android.content.BroadcastReceiver;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.database.Cursor;
import android.hardware.display.DisplayManager;
import android.hardware.input.InputManager;
import android.net.Uri;
import android.os.BatteryManager;
import android.os.Build;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.view.Display;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * Fenêtre Android de MultiEmuRust. L'émulateur est en Rust ; ici, seulement ce
 * qu'Android ne donne qu'à Java : manettes, extras d'un frontend, fichiers.
 */
public class MainActivity extends NativeActivity implements InputManager.InputDeviceListener {
    static { System.loadLibrary("multiemurust"); }

    private static final char SEP = '\u001f';
    private static final int PICK = 1, TREE = 2;
    /** Même ordre que dans `android.rs`. */
    private static final int[] AXES = {
        MotionEvent.AXIS_X, MotionEvent.AXIS_Y, MotionEvent.AXIS_Z, MotionEvent.AXIS_RZ,
        MotionEvent.AXIS_HAT_X, MotionEvent.AXIS_HAT_Y,
    };
    private String pickFolder = "import";
    /** Vrai dès que ce processus a servi à une fenêtre. */
    private static boolean used;
    private static boolean restarting;
    /** Vrai quand Android a supprimé la fenêtre sans que l'émulateur l'ait demandé. */
    private boolean gone;
    /** Vrai pour la fenêtre que l'émulateur dessine. */
    private boolean drawn;

    private static native void send(String message);

    private static void send(Object... parts) {
        StringBuilder b = new StringBuilder();
        for (Object p : parts) {
            if (b.length() > 0) b.append(SEP);
            b.append(p);
        }
        send(b.toString());
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (used) {
            restarting = true;
            Intent next = new Intent(getIntent()).setClass(this, MainActivity.class)
                .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK | getIntent().getFlags() & Intent.FLAG_GRANT_READ_URI_PERMISSION);
            startActivity(new Intent(this, RestartActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .putExtra("pid", android.os.Process.myPid()).putExtra("next", next));
            finish();
            return;
        }
        used = drawn = true;
        // Sans file d'entrée native, Android livre tout aux méthodes dispatch ci-dessous.
        getWindow().takeInputQueue(null);
        getSystemService(InputManager.class).registerInputDeviceListener(this, null);
        getSystemService(DisplayManager.class).registerDisplayListener(displays, null);
        // Après une recréation par Android, l'ancienne demande ne doit pas relancer le jeu.
        if (state == null) launch(getIntent());
    }

    @Override protected void onNewIntent(Intent i) {
        super.onNewIntent(i);
        setIntent(i);
        launch(i);
    }

    @Override protected void onDestroy() {
        getSystemService(InputManager.class).unregisterInputDeviceListener(this);
        getSystemService(DisplayManager.class).unregisterDisplayListener(displays);
        // Android attend ici la fin de la boucle de Rust : sans cela, un jeu demandé par un
        // frontend pendant que l'application est cachée resterait sur un écran noir.
        if (drawn) { gone = true; send("gone"); }
        stopUpdate = true;
        if (installed != null) { unregisterReceiver(installed); installed = null; }
        super.onDestroy();
    }

    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (!focused) return;
        if (android.os.Build.VERSION.SDK_INT >= 30) {
            getWindow().setDecorFitsSystemWindows(false);
            WindowInsetsController c = getWindow().getInsetsController();
            if (c != null) {
                c.hide(WindowInsets.Type.systemBars());
                c.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            }
        } else {
            getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                | View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                | View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        }
    }

    // --- Lancement par un frontend ---

    /** Le jeu vient de l'adresse de l'intent ou de l'extra `rom` ; les autres extras sont des options. */
    private void launch(Intent i) {
        if (i == null) return;
        // Un jeu demandé passe avant une mise à jour, qui fermerait l'application.
        if (i.getDataString() != null || i.hasExtra("rom")) stopUpdate = true;
        StringBuilder m = new StringBuilder("launch");
        String rom = i.getDataString();
        Bundle extras = i.getExtras();
        if (extras != null) {
            for (String key : extras.keySet()) {
                Object v = extras.get(key);
                if (v == null) continue;
                if (key.equals("rom")) rom = v.toString();
                else m.append(SEP).append(key).append(SEP).append(v);
            }
        }
        if (rom == null || rom.isEmpty()) {
            send(m.toString());
            return;
        }
        final String source = rom;
        new Thread(() -> {
            try {
                send(m.append(SEP).append("rom").append(SEP).append(open(source, "rom")).toString());
            } catch (Exception e) {
                send("error", "Jeu illisible : " + source + " (" + e.getMessage() + ")");
            }
        }).start();
    }

    /** Rend un vrai fichier : une adresse content:// est d'abord recopiée chez nous. */
    private String open(String source, String folder) throws Exception {
        Uri uri = source.startsWith("/") ? Uri.fromFile(new File(source)) : Uri.parse(source);
        if ("file".equals(uri.getScheme())) {
            File f = new File(uri.getPath());
            new FileInputStream(f).close();
            return f.getPath();
        }
        String name = null;
        try (Cursor c = getContentResolver().query(uri, new String[] { OpenableColumns.DISPLAY_NAME }, null, null, null)) {
            if (c != null && c.moveToFirst()) name = c.getString(0);
        } catch (RuntimeException e) {
            // Certains fournisseurs ne donnent pas de nom : l'adresse le contient souvent.
        }
        if (name == null || name.isEmpty()) name = uri.getLastPathSegment();
        name = new File(name == null ? "jeu" : name).getName();
        boolean rom = folder.equals("rom");
        File dir = rom ? new File(getCacheDir(), "rom") : new File(getExternalFilesDir(null), folder);
        dir.mkdirs();
        File out = new File(dir, name);
        if (rom) tidy(dir, out);
        String low = name.toLowerCase(java.util.Locale.ROOT);
        if (rom && (low.endsWith(".chd") || low.endsWith(".cue") || low.endsWith(".iso") || low.endsWith(".cso"))) disc(uri, name, out);
        else try (InputStream in = getContentResolver().openInputStream(uri); OutputStream o = new FileOutputStream(out)) {
            if (in == null) throw new java.io.IOException("fichier vide");
            byte[] b = new byte[1 << 16];
            for (int n; (n = in.read(b)) > 0; ) o.write(b, 0, n);
        }
        // Pour les réglages par dossier : la copie doit se souvenir d'où elle vient.
        try (OutputStream o = new FileOutputStream(out.getPath() + ".dossier")) {
            o.write(folderOf(uri).getBytes("UTF-8"));
        }
        return out.getPath();
    }

    /**
     * Un disque est trop gros pour être recopié : on le garde ouvert, et `out` ne contient
     * que les numéros des fichiers ouverts, que game.rs sait reprendre.
     */
    private void disc(Uri uri, String name, File out) throws Exception {
        StringBuilder m = new StringBuilder("MultiEmuRust disque\n").append(android.os.Process.myPid()).append('\n').append(uri).append('\n');
        m.append(hold(uri)).append(' ').append(name).append('\n');
        if (name.toLowerCase(java.util.Locale.ROOT).endsWith(".cue")) {
            byte[] text = new byte[1 << 16];
            int n = 0;
            try (InputStream in = getContentResolver().openInputStream(uri)) {
                for (int k; in != null && n < text.length && (k = in.read(text, n, text.length - n)) > 0; ) n += k;
            }
            java.util.regex.Matcher f = java.util.regex.Pattern.compile("(?im)^\\s*FILE\\s+(?:\"([^\"]+)\"|(\\S+))").matcher(new String(text, 0, n, "UTF-8"));
            while (f.find()) {
                String own = new File((f.group(1) != null ? f.group(1) : f.group(2)).replace('\\', '/')).getName();
                try {
                    String id = android.provider.DocumentsContract.getDocumentId(uri);
                    Uri next = android.provider.DocumentsContract.buildDocumentUriUsingTree(uri, id.substring(0, id.lastIndexOf('/') + 1) + own);
                    m.append(hold(next)).append(' ').append(own).append('\n');
                } catch (Exception e) {
                    throw new java.io.IOException("il manque « " + own + " ». Ajoutez le dossier du jeu dans la bibliothèque, puis lancez-le de là");
                }
            }
        }
        try (OutputStream o = new FileOutputStream(out)) {
            o.write(m.toString().getBytes("UTF-8"));
        }
    }

    /** Ouvre un fichier pour Rust, qui le lira tant que l'application vit. */
    private int hold(Uri uri) throws Exception {
        android.os.ParcelFileDescriptor p = getContentResolver().openFileDescriptor(uri, "r");
        if (p == null) throw new java.io.IOException("fichier introuvable");
        return p.detachFd();
    }

    /** Garde les derniers jeux ouverts, pour les relancer depuis l'accueil, sans remplir l'appareil. */
    private static void tidy(File dir, File next) {
        File[] old = dir.listFiles((d, n) -> !n.endsWith(".dossier"));
        if (old == null) return;
        java.util.Arrays.sort(old, (a, b) -> Long.compare(b.lastModified(), a.lastModified()));
        long room = 256L << 20;
        int left = 11;
        for (File f : old) {
            if (f.equals(next)) continue;
            room -= f.length();
            if (left-- > 0 && room > 0) continue;
            f.delete();
            new File(f.getPath() + ".dossier").delete();
        }
    }

    /** Dossier d'origine d'une adresse content://, ou vide si elle ne le dit pas. */
    private String folderOf(Uri uri) {
        String p = null;
        try {
            p = android.provider.DocumentsContract.getDocumentId(uri);
        } catch (RuntimeException e) {
            // Pas l'adresse d'un document : le chemin parle peut-être.
        }
        if (p == null) p = uri.getPath() == null ? "" : uri.getPath();
        if (p.startsWith("raw:")) p = p.substring(4);
        int real = p.indexOf("/storage/"), volume = p.indexOf(':');
        if (real >= 0) p = p.substring(real);
        else if (volume > 0 && p.indexOf('/') > volume) {
            String v = p.substring(0, volume);
            p = (v.equals("primary") ? "/storage/emulated/0" : "/storage/" + v) + "/" + p.substring(volume + 1);
        }
        int cut = p.lastIndexOf('/');
        // Sans vrai chemin, un numéro ne dit rien du dossier.
        return cut > 0 && p.startsWith("/storage/") ? p.substring(0, cut) : "";
    }

    // --- Second écran ---

    /** Affichage du bas : une simple surface où Rust dessine. */
    private final class Below extends Presentation implements SurfaceHolder.Callback {
        Below(Display d) { super(MainActivity.this, d, R_STYLE_FULL); }

        @Override protected void onCreate(Bundle state) {
            super.onCreate(state);
            // La manette doit rester à la fenêtre principale quand on touche cet écran.
            getWindow().addFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE | WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
                | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS);
            SurfaceView v = new SurfaceView(getContext());
            v.getHolder().addCallback(this);
            v.setSystemUiVisibility(View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY | View.SYSTEM_UI_FLAG_FULLSCREEN
                | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
            setContentView(v);
            setCancelable(false);
        }
        @Override public void surfaceCreated(SurfaceHolder h) {}
        @Override public void surfaceChanged(SurfaceHolder h, int format, int w, int hh) { surface(h.getSurface(), w, hh); }
        @Override public void surfaceDestroyed(SurfaceHolder h) { surface(null, 0, 0); }

        @Override public boolean dispatchTouchEvent(MotionEvent e) { touches("touch2", e); return true; }
        // Si Android lui donne quand même la manette, elle passe à la fenêtre principale.
        @Override public boolean dispatchKeyEvent(KeyEvent e) { return MainActivity.this.dispatchKeyEvent(e); }
        @Override public boolean dispatchGenericMotionEvent(MotionEvent e) { return MainActivity.this.dispatchGenericMotionEvent(e); }
    }

    private static final int R_STYLE_FULL = android.R.style.Theme_Black_NoTitleBar_Fullscreen;
    private static native void surface(Surface s, int width, int height);
    private Below below;
    private boolean wantBelow, visible;

    /** Ouvre ou ferme le second écran selon le réglage et la présence de l'écran. */
    private void updateBelow() {
        Display[] all = getSystemService(DisplayManager.class).getDisplays(DisplayManager.DISPLAY_CATEGORY_PRESENTATION);
        int here = getWindowManager().getDefaultDisplay().getDisplayId();
        Display found = null;
        for (Display d : all) if (d.getDisplayId() != here && found == null) found = d;
        boolean show = wantBelow && visible && found != null;
        if (below != null && (!show || below.getDisplay().getDisplayId() != found.getDisplayId())) {
            below.dismiss();
            below = null;
        }
        if (show && below == null) {
            Below b = new Below(found);
            try {
                b.show();
                below = b;
            } catch (WindowManager.InvalidDisplayException e) {
                // L'écran vient d'être débranché : on repassera ici.
            }
        }
    }

    private final DisplayManager.DisplayListener displays = new DisplayManager.DisplayListener() {
        @Override public void onDisplayAdded(int id) { updateBelow(); }
        @Override public void onDisplayRemoved(int id) { updateBelow(); }
        @Override public void onDisplayChanged(int id) {}
    };

    @Override protected void onStart() {
        super.onStart();
        visible = true;
        updateBelow();
        pads();
        send("profiles", findProfiles() ? 1 : 0);
        profile(profile);
        // Android répond aussitôt avec la charge actuelle, puis à chaque changement.
        registerReceiver(battery, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
    }
    @Override protected void onStop() {
        visible = false;
        unregisterReceiver(battery);
        updateBelow();
        // Hors de l'application, la console reprend le profil du joueur.
        String kept = profile;
        profile("");
        profile = kept;
        super.onStop();
    }

    /** L'application cache la barre d'Android : elle montre la charge elle-même. */
    private final BroadcastReceiver battery = new BroadcastReceiver() {
        @Override public void onReceive(Context c, Intent i) {
            int level = i.getIntExtra(BatteryManager.EXTRA_LEVEL, -1), scale = i.getIntExtra(BatteryManager.EXTRA_SCALE, 100);
            if (level < 0 || scale <= 0 || !i.getBooleanExtra(BatteryManager.EXTRA_PRESENT, true)) return;
            send("battery", Math.min(100, level * 100 / scale), i.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0 ? 1 : 0);
        }
    };

    // --- Profils de vitesse de la Pocket DS ---

    private static final String PROFILE = "org.lineageos.pocketds.parts.SET_PROFILE";
    /** Celui qui sait changer de profil, ou null : ancienne version, ou autre appareil. */
    private android.content.ComponentName profiles;
    /** eco, balanced, streaming, gaming, max ; vide : celui du joueur. */
    private String profile = "";

    private boolean findProfiles() {
        profiles = null;
        for (android.content.pm.ResolveInfo r : getPackageManager().queryBroadcastReceivers(new Intent(PROFILE).setPackage("org.lineageos.pocketds.parts"), 0))
            if (r.activityInfo.exported) profiles = new android.content.ComponentName(r.activityInfo.packageName, r.activityInfo.name);
        return profiles != null;
    }
    private void profile(String name) {
        profile = name;
        if (profiles != null) sendBroadcast(new Intent(PROFILE).setComponent(profiles).putExtra("profile", name));
    }

    // --- Demandes de Rust ---

    /** Appelée depuis le fil de l'émulateur. */
    /** Vibration : durée en millisecondes, puis force de 1 à 255. */
    private void buzz(String arg) {
        String[] a = arg.split(" ");
        android.os.Vibrator v = getSystemService(android.os.Vibrator.class);
        for (int id : InputDevice.getDeviceIds()) {
            InputDevice d = InputDevice.getDevice(id);
            if (d != null && (d.getSources() & InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD
                && d.getVibrator().hasVibrator()) { v = d.getVibrator(); break; }
        }
        if (v == null || !v.hasVibrator()) return;
        v.vibrate(android.os.VibrationEffect.createOneShot(Integer.parseInt(a[0]), Math.max(1, Integer.parseInt(a[1]))));
    }

    public void ask(String command, String arg) {
        runOnUiThread(() -> {
            switch (command) {
                case "pick": pick(arg); break;
                case "tree": tree(); break;
                case "scan": new Thread(() -> scan(arg.split(String.valueOf(SEP), 2))).start(); break;
                case "open": openFor(arg); break;
                case "disc": case "bios": new Thread(() -> bring(command, arg)).start(); break;
                case "lit":
                    if (arg.equals("1")) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                    else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                    break;
                case "text": write(arg.split(String.valueOf(SEP), 4)); break;
                case "second": wantBelow = arg.equals("1"); updateBelow(); break;
                case "copy":
                    getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("MultiEmuRust", arg));
                    break;
                case "buzz": buzz(arg); break;
                case "profile": profile(arg); if (!visible) { profile(""); profile = arg; } break;
                case "gallery": new Thread(() -> gallery(new File(arg), false)).start(); break;
                case "share": new Thread(() -> gallery(new File(arg), true)).start(); break;
                case "export": new Thread(() -> export(new File(arg))).start(); break;
                case "update": update(arg.split(String.valueOf(SEP), 8)); break;
                case "quit": if (!gone) finishAndRemoveTask(); exit(); break;
                case "fail":
                    new AlertDialog.Builder(this).setTitle("MultiEmuRust").setMessage(arg)
                        .setOnDismissListener(d -> { finishAndRemoveTask(); exit(); })
                        .setPositiveButton(android.R.string.ok, null).show();
                    break;
            }
        });
    }

    // --- Mise à jour de l'application ---

    private volatile boolean stopUpdate;
    private BroadcastReceiver installed;

    /** Les couleurs des menus de l'application, plutôt que le gris d'Android. */
    private void paint(AlertDialog d) {
        int pad = Math.round(20 * getResources().getDisplayMetrics().density);
        android.graphics.drawable.GradientDrawable back = new android.graphics.drawable.GradientDrawable();
        back.setColor(0xFF1A1D27);
        back.setCornerRadius(pad);
        d.getWindow().setBackgroundDrawable(new android.graphics.drawable.InsetDrawable(back, pad));
    }

    /** `a` : adresse, taille, titre, texte, « mettre à jour », « plus tard », « téléchargement », « annuler ». */
    private void update(String[] a) {
        if (gone || a.length < 8) return;
        AlertDialog d = new AlertDialog.Builder(this).setTitle(a[2]).setMessage(a[3])
            .setPositiveButton(a[4], (x, w) -> download(a))
            .setNegativeButton(a[5], (x, w) -> send("later"))
            .setOnCancelListener(x -> send("later")).create();
        paint(d);
        d.show();
        // À la manette, A accepte et B remet à plus tard.
        d.getButton(AlertDialog.BUTTON_POSITIVE).requestFocus();
    }

    private void download(String[] a) {
        stopUpdate = false;
        android.widget.ProgressBar bar = new android.widget.ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        bar.setMax(1000);
        int pad = Math.round(20 * getResources().getDisplayMetrics().density);
        bar.setPadding(pad, pad, pad, pad);
        AlertDialog d = new AlertDialog.Builder(this).setTitle(a[6]).setView(bar).setCancelable(false)
            .setNegativeButton(a[7], (x, w) -> stopUpdate = true).create();
        paint(d);
        d.show();
        new Thread(() -> {
            String error = install(a[0], Long.parseLong(a[1]), bar);
            runOnUiThread(() -> { if (!gone && d.isShowing()) d.dismiss(); });
            if (error != null) send("error", "Mise à jour : " + error);
        }).start();
    }

    /** Donne la nouvelle version à Android au fil du téléchargement. Il refuse de lui-même une autre signature. Rend l'ennui, s'il y en a un. */
    private String install(String url, long size, android.widget.ProgressBar bar) {
        android.content.pm.PackageInstaller installer = getPackageManager().getPackageInstaller();
        int id = -1;
        try {
            keepDriver();
            android.content.pm.PackageInstaller.SessionParams p = new android.content.pm.PackageInstaller.SessionParams(android.content.pm.PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            p.setAppPackageName(getPackageName());
            p.setSize(size);
            // Le joueur vient d'accepter ici : quand Android le permet, inutile de le redemander.
            if (Build.VERSION.SDK_INT >= 31) p.setRequireUserAction(android.content.pm.PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED);
            id = installer.createSession(p);
            try (android.content.pm.PackageInstaller.Session s = installer.openSession(id)) {
                javax.net.ssl.HttpsURLConnection c = (javax.net.ssl.HttpsURLConnection) new java.net.URL(url).openConnection();
                c.setConnectTimeout(15000);
                c.setReadTimeout(30000);
                c.setRequestProperty("User-Agent", "MultiEmuRust");
                long done = 0;
                try (InputStream in = c.getInputStream(); OutputStream o = s.openWrite("base", 0, size)) {
                    byte[] b = new byte[1 << 16];
                    for (int n; !stopUpdate && done <= size && (n = in.read(b)) > 0; ) {
                        o.write(b, 0, n);
                        done += n;
                        bar.setProgress((int) (done * 1000 / size));
                    }
                    s.fsync(o);
                } finally {
                    c.disconnect();
                }
                if (stopUpdate) { installer.abandonSession(id); return null; }
                // La version a changé entre-temps, ou le réseau a lâché.
                if (done != size) throw new java.io.IOException("téléchargement incomplet, réessayez plus tard");
                s.commit(answer(id));
            }
            return null;
        } catch (Exception e) {
            if (id != -1) try { installer.abandonSession(id); } catch (RuntimeException ignored) { }
            return stopUpdate ? null : e instanceof java.net.UnknownHostException ? "pas de réseau" : "" + e.getMessage();
        }
    }

    /** Où Android répondra : à nous seuls, sous un nom que personne ne devine. */
    private android.content.IntentSender answer(int id) {
        String name = getPackageName() + ".installed." + java.util.UUID.randomUUID();
        BroadcastReceiver r = new BroadcastReceiver() {
            @Override public void onReceive(Context c, Intent i) {
                int status = i.getIntExtra(android.content.pm.PackageInstaller.EXTRA_STATUS, -1);
                if (status == android.content.pm.PackageInstaller.STATUS_PENDING_USER_ACTION) {
                    Intent ask = i.getParcelableExtra(Intent.EXTRA_INTENT);
                    if (ask != null) try { startActivity(ask); } catch (RuntimeException e) { send("error", "Mise à jour : " + e.getMessage()); }
                } else if (status == android.content.pm.PackageInstaller.STATUS_FAILURE_ABORTED) {
                    send("later");
                } else if (status != android.content.pm.PackageInstaller.STATUS_SUCCESS) {
                    send("error", "Mise à jour : " + i.getStringExtra(android.content.pm.PackageInstaller.EXTRA_STATUS_MESSAGE));
                }
            }
        };
        runOnUiThread(() -> { if (installed != null) unregisterReceiver(installed); installed = r; });
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(r, new IntentFilter(name), Context.RECEIVER_NOT_EXPORTED);
        else registerReceiver(r, new IntentFilter(name));
        int flags = android.app.PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= 31 ? android.app.PendingIntent.FLAG_MUTABLE : 0);
        return android.app.PendingIntent.getBroadcast(this, id, new Intent(name).setPackage(getPackageName()), flags).getIntentSender();
    }

    /** La version publiée n'a pas le pilote Turnip : celui livré avec celle-ci est mis de côté, et servira encore. */
    private void keepDriver() throws java.io.IOException {
        File dir = new File(getFilesDir(), "pilote");
        try (java.util.zip.ZipFile z = new java.util.zip.ZipFile(getApplicationInfo().sourceDir)) {
            for (String n : new String[] { "libhardware.so", "libsync.so", "libvulkan_freedreno.so" }) {
                java.util.zip.ZipEntry e = z.getEntry("lib/arm64-v8a/" + n);
                if (e == null) return;
                dir.mkdirs();
                File to = new File(dir, n), part = new File(dir, n + ".part");
                try (InputStream in = z.getInputStream(e); OutputStream o = new FileOutputStream(part)) {
                    byte[] b = new byte[1 << 16];
                    for (int k; (k = in.read(b)) > 0; ) o.write(b, 0, k);
                }
                part.setReadOnly();
                if (!part.renameTo(to)) throw new java.io.IOException(n);
            }
        }
    }

    /** La boucle de Rust ne peut servir qu'une fois par processus : le suivant doit être neuf. */
    private void exit() {
        // Le relais s'en charge, une fois la nouvelle fenêtre prête à partir.
        new android.os.Handler(getMainLooper()).postDelayed(() -> { if (!restarting) System.exit(0); }, 300);
    }

    /** Range une image dans la galerie, et propose de l'envoyer. */
    private void gallery(File f, boolean share) {
        boolean film = f.getName().endsWith(".mp4");
        String mime = film ? "video/mp4" : "image/png";
        if (Build.VERSION.SDK_INT < 29) {
            send("note", (film ? "Vidéo créée : " : "Image créée : ") + f.getPath());
            return;
        }
        Uri to = null;
        try {
            android.content.ContentValues v = new android.content.ContentValues();
            v.put("_display_name", f.getName());
            v.put("mime_type", mime);
            v.put("relative_path", film ? "Movies/MultiEmuRust/" : "Pictures/MultiEmuRust/");
            v.put("is_pending", 1);
            to = getContentResolver().insert(film ? android.provider.MediaStore.Video.Media.EXTERNAL_CONTENT_URI : android.provider.MediaStore.Images.Media.EXTERNAL_CONTENT_URI, v);
            if (to == null) throw new java.io.IOException(f.getName());
            try (InputStream in = new FileInputStream(f); OutputStream o = getContentResolver().openOutputStream(to, "wt")) {
                byte[] b = new byte[1 << 16];
                for (int n; (n = in.read(b)) > 0; ) o.write(b, 0, n);
            }
            v.clear();
            v.put("is_pending", 0);
            getContentResolver().update(to, v, null, null);
            // Dans notre dossier caché, une seconde copie ne servirait à rien ; dans celui que le joueur a choisi, elle reste.
            File own = getExternalFilesDir(null);
            if (own != null && f.getPath().startsWith(own.getPath() + "/")) f.delete();
        } catch (Exception e) {
            // Une entrée vide ne doit pas rester dans la galerie ; l'image, elle, est toujours dans le dossier.
            if (to != null) try { getContentResolver().delete(to, null, null); } catch (Exception ignored) { }
            send("error", (film ? "Vidéo gardée dans " : "Image gardée dans ") + f.getPath() + " : " + e.getMessage());
            return;
        }
        send("note", film ? "Vidéo ajoutée à la galerie" : "Image ajoutée à la galerie");
        if (!share) return;
        Uri image = to;
        runOnUiThread(() -> {
            if (gone) return;
            Intent i = new Intent(Intent.ACTION_SEND).setType(mime).putExtra(Intent.EXTRA_STREAM, image).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            i.setClipData(android.content.ClipData.newRawUri("", image));
            try { startActivity(Intent.createChooser(i, null)); } catch (android.content.ActivityNotFoundException e) { send("error", "Aucune application pour partager"); }
        });
    }

    /** Copie les fichiers d'un dossier dans Téléchargements/MultiEmuRust, où les autres applications les voient. */
    private void export(File dir) {
        File[] files = dir.listFiles();
        if (files == null) files = new File[0];
        if (Build.VERSION.SDK_INT < 29) {
            send("note", "Fichiers créés dans " + dir.getPath());
            return;
        }
        Uri all = android.provider.MediaStore.Downloads.EXTERNAL_CONTENT_URI;
        String place = "Download/MultiEmuRust/";
        try {
            for (File f : files) {
                // On ne voit que nos propres fichiers : seuls ceux d'un précédent export sont remplacés.
                Uri to = null;
                try (Cursor c = getContentResolver().query(all, new String[] { "_id" }, "relative_path=? AND _display_name=?", new String[] { place, f.getName() }, null)) {
                    if (c != null && c.moveToFirst()) to = android.content.ContentUris.withAppendedId(all, c.getLong(0));
                }
                if (to == null) {
                    android.content.ContentValues v = new android.content.ContentValues();
                    v.put("_display_name", f.getName());
                    v.put("mime_type", "application/json");
                    v.put("relative_path", place);
                    to = getContentResolver().insert(all, v);
                }
                if (to == null) throw new java.io.IOException(f.getName());
                try (InputStream in = new FileInputStream(f); OutputStream o = getContentResolver().openOutputStream(to, "wt")) {
                    byte[] b = new byte[1 << 16];
                    for (int n; (n = in.read(b)) > 0; ) o.write(b, 0, n);
                }
            }
            send("note", files.length + " fichiers créés dans Téléchargements, dossier MultiEmuRust");
        } catch (Exception e) {
            send("error", "Fichiers non créés : " + e.getMessage());
        }
    }

    private void pick(String folder) {
        pickFolder = folder;
        Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*");
        try {
            startActivityForResult(i, PICK);
        } catch (android.content.ActivityNotFoundException e) {
            send("error", "Aucun sélecteur de fichiers sur cet appareil");
        }
    }

    // --- Bibliothèque ---

    private void tree() {
        try {
            startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), TREE);
        } catch (android.content.ActivityNotFoundException e) {
            send("error", "Aucun sélecteur de dossiers sur cet appareil");
        }
    }

    /** Liste les jeux d'un dossier et de ses sous-dossiers : dossier, nom et adresse de chacun. */
    private void scan(String[] a) {
        Uri root = Uri.parse(a[0]);
        java.util.Set<String> wanted = new java.util.HashSet<>(java.util.Arrays.asList(a[1].split(",")));
        StringBuilder m = new StringBuilder("library").append(SEP).append(a[0]);
        java.util.ArrayDeque<String[]> todo = new java.util.ArrayDeque<>();
        try {
            todo.add(new String[] { android.provider.DocumentsContract.getTreeDocumentId(root), "", "0" });
            while (!todo.isEmpty()) {
                String[] d = todo.poll();
                int depth = Integer.parseInt(d[2]);
                Uri list = android.provider.DocumentsContract.buildChildDocumentsUriUsingTree(root, d[0]);
                try (Cursor c = getContentResolver().query(list, new String[] { "document_id", "_display_name", "mime_type" }, null, null, null)) {
                    while (c != null && c.moveToNext()) {
                        String id = c.getString(0), name = c.getString(1);
                        if (name == null || name.startsWith(".") || name.indexOf('\t') >= 0) continue;
                        if (android.provider.DocumentsContract.Document.MIME_TYPE_DIR.equals(c.getString(2))) {
                            if (depth < 5) todo.add(new String[] { id, d[1] + "/" + name, "" + (depth + 1) });
                            continue;
                        }
                        if (!wanted.contains(name.substring(name.lastIndexOf('.') + 1).toLowerCase(java.util.Locale.ROOT))) continue;
                        Uri file = android.provider.DocumentsContract.buildDocumentUriUsingTree(root, id);
                        String dir = folderOf(file);
                        // Le même dossier que celui donné par un frontend : les réglages suivent.
                        m.append(SEP).append(dir.isEmpty() ? d[1] : dir).append(SEP).append(name).append(SEP).append(file);
                    }
                }
            }
        } catch (RuntimeException e) {
            send("error", "Dossier illisible : " + e.getMessage());
        }
        send(m.toString());
    }

    /** Ouvre un jeu de la bibliothèque : adresse, puis options par paires, rendues telles quelles. */
    private void openFor(String arg) {
        int cut = arg.indexOf(SEP);
        String source = cut < 0 ? arg : arg.substring(0, cut), options = cut < 0 ? "" : arg.substring(cut);
        new Thread(() -> {
            try {
                send("launch" + options + SEP + "rom" + SEP + open(source, "rom"));
            } catch (Exception e) {
                send("error", "Jeu illisible : " + Uri.decode(Uri.parse(source).getLastPathSegment()));
            }
        }).start();
    }

    /** Un autre disque du jeu en cours, ou un bios trouvé dans la bibliothèque. */
    private void bring(String what, String source) {
        try {
            String path = open(source, what.equals("disc") ? "rom" : "bios");
            if (what.equals("disc")) send("disc", path);
        } catch (Exception e) {
            if (what.equals("disc")) send("error", "Disque illisible : " + e.getMessage());
        }
    }

    /** Appelée par Rust hors du fil principal : copie un jeu, que Rust effacera après l'avoir lu. Ou « ! » et la raison. */
    public String borrow(String source) {
        try {
            Uri uri = Uri.parse(source);
            String name = new File(Uri.decode(uri.getLastPathSegment())).getName();
            File out = new File(getCacheDir(), "emprunt-" + name);
            try (InputStream in = getContentResolver().openInputStream(uri); OutputStream o = new FileOutputStream(out)) {
                if (in == null) throw new java.io.IOException("fichier vide");
                byte[] b = new byte[1 << 16];
                for (int n; (n = in.read(b)) > 0; ) o.write(b, 0, n);
            }
            return out.getPath();
        } catch (Exception e) {
            return "!" + e.getMessage();
        }
    }

    /** Appelée par Rust hors du fil principal : rend le fichier reçu, ou « ! » et la raison. */
    public String fetch(String url) {
        File file = null;
        try {
            file = File.createTempFile("reseau", null, getCacheDir());
            javax.net.ssl.HttpsURLConnection c = (javax.net.ssl.HttpsURLConnection) new java.net.URL(url).openConnection();
            c.setConnectTimeout(15000);
            c.setReadTimeout(30000);
            c.setRequestProperty("User-Agent", "MultiEmuRust");
            try (InputStream in = c.getInputStream(); OutputStream o = new FileOutputStream(file)) {
                byte[] b = new byte[1 << 16];
                for (int n; (n = in.read(b)) > 0; ) o.write(b, 0, n);
            } finally {
                c.disconnect();
            }
            return file.getPath();
        } catch (Exception e) {
            if (file != null) file.delete();
            return "!" + (e instanceof java.io.FileNotFoundException ? "image absente du serveur" : e instanceof java.net.UnknownHostException ? "pas de réseau. Si le Wi-Fi marche : Paramètres d'Android › Applications › MultiEmuRust › Données mobiles et Wi-Fi › autoriser le réseau" : "pas de réponse du serveur (" + e.getMessage() + ")");
        }
    }

    /** Comme `fetch`, pour RetroAchievements : rend « code fichier », ou « ! » et la raison. */
    public String talk(String url, String post, String agent) {
        File file = null;
        try {
            file = File.createTempFile("reseau", null, getCacheDir());
            javax.net.ssl.HttpsURLConnection c = (javax.net.ssl.HttpsURLConnection) new java.net.URL(url).openConnection();
            c.setConnectTimeout(15000);
            c.setReadTimeout(30000);
            c.setRequestProperty("User-Agent", agent);
            int code;
            try {
                if (!post.isEmpty()) {
                    c.setDoOutput(true);
                    try (OutputStream o = c.getOutputStream()) { o.write(post.getBytes("UTF-8")); }
                }
                code = c.getResponseCode();
                try (InputStream in = code >= 400 ? c.getErrorStream() : c.getInputStream(); OutputStream o = new FileOutputStream(file)) {
                    byte[] b = new byte[1 << 16];
                    if (in != null) for (int n; (n = in.read(b)) > 0; ) o.write(b, 0, n);
                }
            } finally {
                c.disconnect();
            }
            return code + " " + file.getPath();
        } catch (Exception e) {
            if (file != null) file.delete();
            return "!" + (e instanceof java.net.UnknownHostException ? "Pas de réseau. Si le Wi-Fi marche : Paramètres d'Android › Applications › MultiEmuRust › Données mobiles et Wi-Fi › autoriser le réseau." : "Pas de réponse du site (" + e.getMessage() + ")");
        }
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        if (request == TREE) {
            Uri root = result == RESULT_OK && data != null ? data.getData() : null;
            if (root == null) return;
            // L'accès doit survivre au redémarrage.
            getContentResolver().takePersistableUriPermission(root, Intent.FLAG_GRANT_READ_URI_PERMISSION);
            send("tree", root.toString());
            return;
        }
        if (request != PICK) return;
        Uri uri = result == RESULT_OK && data != null ? data.getData() : null;
        if (uri == null) {
            send("file", "");
            return;
        }
        new Thread(() -> {
            try {
                send("file", open(uri.toString(), pickFolder));
            } catch (Exception e) {
                send("file", "");
                send("error", "Fichier illisible : " + e.getMessage());
            }
        }).start();
    }

    /** Titre, exemple et texte déjà écrit. Le clavier s'ouvre tout seul, et sa touche « OK » valide. */
    private void write(String[] a) {
        EditText e = new EditText(this);
        e.setHint(a[1]);
        e.setText(a[2]);
        e.setSingleLine();
        int kind = android.text.InputType.TYPE_CLASS_TEXT;
        // Un mot de passe reste caché ; un identifiant ne doit pas être corrigé par le clavier.
        if (a[3].equals("secret")) e.setInputType(kind | android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD);
        if (a[3].equals("login")) e.setInputType(kind | android.text.InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        e.setSelectAllOnFocus(true);
        e.setImeOptions(EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI);
        android.widget.FrameLayout box = new android.widget.FrameLayout(this);
        int pad = Math.round(20 * getResources().getDisplayMetrics().density);
        box.setPadding(pad, pad / 2, pad, 0);
        box.addView(e);
        AlertDialog d = new AlertDialog.Builder(this).setTitle(a[0]).setView(box)
            .setPositiveButton("Valider", (x, w) -> send("text", e.getText().toString().replace(SEP, ' ')))
            .setNegativeButton(android.R.string.cancel, null).create();
        e.setOnEditorActionListener((v, action, key) -> {
            // Un vrai clavier envoie l'appui puis le relâchement : un seul compte.
            if (d.isShowing()) d.getButton(AlertDialog.BUTTON_POSITIVE).performClick();
            return true;
        });
        d.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
        // Les couleurs des menus de l'application, plutôt que le gris d'Android.
        android.graphics.drawable.GradientDrawable back = new android.graphics.drawable.GradientDrawable();
        back.setColor(0xFF1A1D27);
        back.setCornerRadius(pad);
        d.getWindow().setBackgroundDrawable(new android.graphics.drawable.InsetDrawable(back, pad));
        d.show();
        e.requestFocus();
    }

    // --- Manettes, clavier, écran tactile ---

    private static boolean isPad(android.view.InputEvent e) {
        return e.isFromSource(InputDevice.SOURCE_GAMEPAD) || e.isFromSource(InputDevice.SOURCE_JOYSTICK);
    }

    @Override public boolean dispatchKeyEvent(KeyEvent e) {
        int code = e.getKeyCode();
        boolean cross = code >= KeyEvent.KEYCODE_DPAD_UP && code <= KeyEvent.KEYCODE_DPAD_RIGHT;
        boolean pad = KeyEvent.isGamepadButton(code) || cross && isPad(e);
        // Le volume et les touches du système restent à Android.
        if (!pad && e.isSystem() && code != KeyEvent.KEYCODE_BACK) return super.dispatchKeyEvent(e);
        if (e.getAction() != KeyEvent.ACTION_MULTIPLE && e.getRepeatCount() == 0) {
            int down = e.getAction() == KeyEvent.ACTION_DOWN ? 1 : 0;
            if (pad) send("button", padOf(e), code, down);
            else send("key", code, down);
        }
        return true;
    }

    @Override public boolean dispatchGenericMotionEvent(MotionEvent e) {
        if (!e.isFromSource(InputDevice.SOURCE_JOYSTICK)) return super.dispatchGenericMotionEvent(e);
        StringBuilder b = new StringBuilder("axes").append(SEP).append(padOf(e));
        for (int a : AXES) b.append(SEP).append(e.getAxisValue(a));
        // Selon la manette, les gâchettes ont un nom ou l'autre.
        b.append(SEP).append(Math.max(e.getAxisValue(MotionEvent.AXIS_LTRIGGER), e.getAxisValue(MotionEvent.AXIS_BRAKE)));
        b.append(SEP).append(Math.max(e.getAxisValue(MotionEvent.AXIS_RTRIGGER), e.getAxisValue(MotionEvent.AXIS_GAS)));
        send(b.toString());
        return true;
    }

    @Override public boolean dispatchTouchEvent(MotionEvent e) {
        touches("touch", e);
        return true;
    }

    private static void touches(String screen, MotionEvent e) {
        int i = e.getActionIndex();
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
            case MotionEvent.ACTION_POINTER_DOWN: touch(screen, e, i, 'd'); break;
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_POINTER_UP: touch(screen, e, i, 'u'); break;
            case MotionEvent.ACTION_MOVE: for (int k = 0; k < e.getPointerCount(); k++) touch(screen, e, k, 'm'); break;
            case MotionEvent.ACTION_CANCEL: for (int k = 0; k < e.getPointerCount(); k++) touch(screen, e, k, 'c'); break;
        }
    }

    private static void touch(String screen, MotionEvent e, int i, char phase) {
        send(screen, e.getPointerId(i), phase, e.getX(i), e.getY(i));
    }

    @Override public void onInputDeviceRemoved(int id) { send("unplugged", id & 0xFFFF); pads(); }
    @Override public void onInputDeviceAdded(int id) { pads(); }
    @Override public void onInputDeviceChanged(int id) { pads(); }

    /** Dit s'il y a de vrais boutons, intégrés ou branchés : ceux dessinés à l'écran sont alors inutiles. */
    private void pads() {
        StringBuilder all = new StringBuilder();
        real = -1;
        for (int id : InputDevice.getDeviceIds()) {
            InputDevice d = InputDevice.getDevice(id);
            if (d == null || d.isVirtual() || (d.getSources() & InputDevice.SOURCE_GAMEPAD) != InputDevice.SOURCE_GAMEPAD) continue;
            // Certains téléphones déclarent leur lecteur d'empreintes comme une manette.
            boolean[] keys = d.hasKeys(KeyEvent.KEYCODE_BUTTON_A, KeyEvent.KEYCODE_BUTTON_B);
            if (!keys[0] || !keys[1]) continue;
            if (real < 0) real = id & 0xFFFF;
            if (all.length() > 0) all.append(',');
            all.append(id & 0xFFFF);
        }
        send("pads", all.length() == 0 ? "-" : all);
    }

    /** Première vraie manette, ou -1. */
    private int real = -1;

    /** Un appui envoyé par un logiciel vaut un appui sur la vraie manette : il ne doit pas lui prendre la place du joueur 1. */
    private int padOf(android.view.InputEvent e) {
        InputDevice d = e.getDevice();
        return real >= 0 && (d == null || d.isVirtual()) ? real : e.getDeviceId() & 0xFFFF;
    }
}
