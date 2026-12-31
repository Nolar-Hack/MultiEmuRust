# PocketDS Extra : laisser MultiEmuRust choisir le profil

À faire dans `lineage-24-src/device/ayaneo/pocket_ds/parts` (paquet `org.lineageos.pocketds.parts`).
Le côté MultiEmuRust est déjà fait (commit dc889e5). Ne pas lancer de compilation du système sans l'accord du joueur.

## Le message envoyé par MultiEmuRust

- Action : `org.lineageos.pocketds.parts.SET_PROFILE`, envoyée directement au composant trouvé par `queryBroadcastReceivers`.
- Extra `profile` (texte) : `eco`, `balanced`, `streaming`, `gaming`, `max`.
  Vide : fin de la demande, revenir au profil d'avant.
- Quand : au lancement d'un jeu, au retour à l'accueil, à l'entrée dans l'application ; vide quand on la quitte.

MultiEmuRust ne montre son réglage « Profil de la Pocket DS » que s'il trouve ce récepteur.
Il doit donc être déclaré dans le manifeste et exporté : un `registerReceiver` dans le code ne suffit pas.

## Manifeste

```xml
<receiver android:name=".ProfileReceiver" android:exported="true">
    <intent-filter>
        <action android:name="org.lineageos.pocketds.parts.SET_PROFILE" />
    </intent-filter>
</receiver>
```

## ProfileReceiver.java

`current()` et `apply(...)` sont à remplacer par ce que fait déjà `PerformanceController`
quand une application a son propre profil, puis quand on la quitte.

```java
package org.lineageos.pocketds.parts;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import java.util.Set;

/** Profil demandé par un émulateur, le temps d'un jeu. N'accepte que des noms connus. */
public class ProfileReceiver extends BroadcastReceiver {
    static final String ACTION = "org.lineageos.pocketds.parts.SET_PROFILE";
    private static final Set<String> KNOWN = Set.of("eco", "balanced", "streaming", "gaming", "max");
    /** Profil d'avant la demande ; null s'il n'y en a pas en cours. L'application est persistante. */
    private static String before;

    @Override public void onReceive(Context c, Intent i) {
        if (!ACTION.equals(i.getAction())) return;
        String want = i.getStringExtra("profile");
        if (want == null || want.isEmpty()) {
            if (before != null) apply(c, before);
            before = null;
        } else if (KNOWN.contains(want)) {
            if (before == null) before = current(c);
            apply(c, want);
        }
    }

    // À relier à PerformanceController / PerformanceProfiles.
    private static String current(Context c) { throw new UnsupportedOperationException(); }
    private static void apply(Context c, String profile) { throw new UnsupportedOperationException(); }
}
```

## Points à vérifier dans le code existant

- La demande ne doit pas remplacer le profil enregistré par le joueur : elle est temporaire.
- Si MultiEmuRust a aussi un profil dans « Profiles », la demande passe devant tant qu'elle dure.
- Si MultiEmuRust s'arrête brutalement, aucun message vide n'arrive : rendre le profil d'avant quand
  `org.multirust.app` n'est plus l'application affichée.
- Un choix fait avec le bouton bleu passe devant, jusqu'à la demande suivante.
- La notification et le panneau doivent montrer le profil réellement en service.

## Essai

1. `adb shell cmd package query-receivers -a org.lineageos.pocketds.parts.SET_PROFILE` doit citer `ProfileReceiver`.
2. `adb shell am broadcast -n org.lineageos.pocketds.parts/.ProfileReceiver -a org.lineageos.pocketds.parts.SET_PROFILE --es profile balanced`
   puis lire `/sys/devices/system/cpu/cpu3/cpufreq/scaling_max_freq` : 1536000 en Balanced, 1171200 en ECO (réglages du 31/12/2026).
3. Dans MultiEmuRust : Crash 2 donne Balanced, un jeu Game Boy donne ECO, quitter rend le profil d'avant.
