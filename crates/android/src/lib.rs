//! Bibliothèque chargée par l'activité Java (`android/java`). Tout le reste est
//! dans `multiemurust_app` : ici, seulement les points d'entrée d'Android.
#![cfg(target_os = "android")]

use jni::EnvUnowned;
use jni::objects::{JClass, JObject, JString};
use winit::platform::android::activity::AndroidApp;

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    multiemurust_app::android::main(app);
}

/// `MainActivity.send(String)` : manette, écran tactile, jeu à lancer...
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_multirust_app_MainActivity_send<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, text: JString<'a>) {
    env.with_env(|env| -> jni::errors::Result<()> {
        multiemurust_app::android::receive(&text.try_to_string(env)?);
        Ok(())
    })
    .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

/// `MainActivity.surface(Surface, int, int)` : surface du second écran ; nulle quand elle disparaît.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_multirust_app_MainActivity_surface<'a>(env: EnvUnowned<'a>, _: JClass<'a>, surface: JObject<'a>, w: i32, h: i32) {
    if surface.is_null() {
        multiemurust_app::android::surface_lost();
    } else if w > 0 && h > 0 {
        // SAFETY : les deux viennent de l'appel en cours.
        unsafe { multiemurust_app::android::surface_changed(env.as_raw().cast(), surface.as_raw().cast(), (w as u32, h as u32)) };
    }
}
