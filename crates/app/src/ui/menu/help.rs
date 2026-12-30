//! Les questions que se pose quelqu'un qui n'a jamais utilisé d'émulateur, avec
//! les boutons tels qu'ils sont réglés chez lui.

use super::{icon, readable};
use emu_core::Settings;

/// « R2 », ou où choisir un bouton s'il n'y en a pas.
fn button(s: &Settings, pad: &str, key: &str) -> String {
    let name = |k: &str| Some(s.text(k)).filter(|t| !t.is_empty()).map(readable);
    match (name(pad), name(key)) {
        _ if cfg!(target_os = "android") && pad == "hot.menu_pad" => "la touche Retour".into(),
        (Some(p), Some(k)) if !cfg!(target_os = "android") => format!("{p} (ou {k} au clavier)"),
        (Some(b), _) | (_, Some(b)) => b,
        _ => "le bouton choisi dans Boutons, « Boutons raccourcis »".into(),
    }
}

pub(super) fn list(s: &Settings) -> Vec<(&'static str, &'static str, String)> {
    let menu = button(s, "hot.menu_pad", "hot.menu");
    let keep = if s.bool("emu.auto_state") { "La partie est gardée toute seule, et reprendra exactement au même endroit." } else { "Attention : « Reprendre où l'on s'est arrêté » est coupé. Rallumez-le dans l'onglet Confort pour que la partie soit gardée toute seule." };
    let back = if s.bool("emu.rewind") { format!("Gardez {} appuyé : le jeu recule, comme un film à l'envers. Relâchez au bon moment.", button(s, "hot.rewind_pad", "hot.rewind")) } else { "Le retour en arrière est coupé : rallumez-le dans l'onglet Confort.".into() };
    vec![
        (icon::PLAY, "Lancer un jeu", "Sur l'accueil, choisissez-le et appuyez sur A, ou touchez-le. La grande carte reprend votre dernière partie.".into()),
        (icon::HOME, "Arrêter de jouer sans rien perdre", format!("Ouvrez le menu avec {menu}, puis « Retour à l'accueil ». {keep}")),
        (icon::BACK, "Effacer une erreur", format!("{back} Pour remonter plus loin, l'onglet Moments de l'écran du bas montre des instants gardés tout seuls.")),
        (icon::SAVE, "Garder plusieurs parties", format!("Ouvrez le menu avec {menu}, onglet Sauvegardes : il y a dix places par jeu. Vous pouvez revenir à chacune quand vous voulez.")),
        (icon::FAST, "Passer un moment trop long", format!("Gardez {} appuyé : le jeu accélère.", button(s, "hot.fast_pad", "hot.fast"))),
        (icon::TABLET, "À quoi sert l'écran du bas ?", "C'est le compagnon. Pendant le jeu, il montre la carte, votre inventaire, votre équipe, vos vies… selon ce que ce jeu permet. Touchez ses onglets pour changer. Dans « Mes jeux », l'onglet « Compagnon complet » réunit ceux qu'il connaît le mieux.".into()),
        (icon::SLIDERS, "Régler une console, ou un seul jeu", "Dans la colonne de gauche, « Tous les jeux » est la règle générale. Choisissez une console pour qu'elle fasse autrement, puis « Un seul jeu… » si un jeu doit être à part. Le reste ne bouge pas.".into()),
        (icon::PLUS, "Ajouter des jeux", "« Mes jeux », puis « Ajouter » : choisissez le dossier où ils sont. MultiEmuRust reconnaît chaque console tout seul.".into()),
        (icon::SCREEN, "Avoir les images des boîtes", "« Mes jeux », « Ajouter », puis « Télécharger les jaquettes ». Il faut internet ; seuls les titres des jeux sont envoyés.".into()),
        (icon::RESET, "J'ai tout déréglé !", "Onglet Outils, « Remettre à zéro » : un jeu, une console ou tout. Vos sauvegardes ne sont pas touchées, et vous pouvez annuler.".into()),
    ]
}
