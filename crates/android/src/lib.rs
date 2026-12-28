//! Bibliothèque chargée par l'activité Java (`android/java`). Tout le reste est
//! dans `multirust_app` : ici, seulement les deux points d'entrée d'Android.
#![cfg(target_os = "android")]

use jni::EnvUnowned;
use jni::objects::{JClass, JString};
use winit::platform::android::activity::AndroidApp;

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    multirust_app::android::main(app);
}

/// `MainActivity.send(String)` : manette, écran tactile, jeu à lancer...
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_multirust_app_MainActivity_send<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, text: JString<'a>) {
    env.with_env(|env| -> jni::errors::Result<()> {
        multirust_app::android::receive(&text.try_to_string(env)?);
        Ok(())
    })
    .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}
