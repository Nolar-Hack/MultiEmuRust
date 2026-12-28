package org.multirust.app;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.os.Handler;

/**
 * Relance l'émulateur dans un processus neuf. Un frontend qui vide la tâche
 * (`clear-task`) recrée la fenêtre dans l'ancien, où la boucle de Rust a déjà servi.
 */
public class RestartActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        int old = getIntent().getIntExtra("pid", 0);
        Intent next = getIntent().getParcelableExtra("next");
        // Le temps que l'ancien enregistre la partie en cours.
        new Handler(getMainLooper()).postDelayed(() -> {
            if (old != 0) android.os.Process.killProcess(old);
            if (next != null) startActivity(next);
            finish();
            overridePendingTransition(0, 0);
        }, 500);
    }
}
