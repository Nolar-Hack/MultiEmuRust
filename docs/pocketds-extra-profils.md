# PocketDS Extra : MultiEmuRust choisit le profil

Fait et vérifié sur la console le 31/12/2026.

- MultiEmuRust envoie `org.lineageos.pocketds.parts.SET_PROFILE` avec l'extra `profile` :
  `eco`, `balanced`, `streaming`, `gaming`, `max`, ou vide pour rendre le profil d'avant.
- PocketDS Extra le reçoit dans `ProfileReceiver.java`, déclaré et exporté dans le manifeste, et
  `GameProfiles.ask` l'applique tant que `org.multirust.app` est devant. Quitter, ou un arrêt brutal, rend le profil d'avant.
- Le réglage « Profil de la Pocket DS » de MultiEmuRust reste caché si ce récepteur n'existe pas.

## Code et compilation

- Source : `ayaneo-lineage/Customization/device/ayaneo/pocket_ds/parts`. `ayaneo-lineage/src/...` en est une copie :
  ne pas la modifier, et ne pas compiler depuis elle.
- `pocketds-extra-compiler.sh` refait l'APK seul, sans compiler le système, à lancer sur la machine qui a les sources.
  Il reprend les étapes de Soong : `usesNonSdkApi` et `extractNativeLibs` dans le manifeste, puis R8 avec la configuration
  d'origine et toutes les bibliothèques. Sans R8, l'application plante au démarrage (`IPerf` introuvable).
- Avant d'installer, comparer classes et appels avec l'APK d'origine.
