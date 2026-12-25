//! Vérification des textes envoyés par les utilisateurs. On ne fait confiance à rien.

use concord_protocole::limites::*;

use crate::erreur::{Erreur, Res};
use crate::util::{nb_caracteres, texte_propre};

/// Nom court (communauté, salon, rôle) : 1 à `max` caractères, sans caractère de contrôle.
pub fn nom(brut: &str, max: usize, quoi: &str) -> Res<String> {
    let t = brut.trim();
    if t.is_empty() {
        return Err(Erreur::invalide(format!("{quoi} : le nom ne peut pas être vide.")));
    }
    if nb_caracteres(t) > max {
        return Err(Erreur::invalide(format!("{quoi} : {max} caractères maximum.")));
    }
    if !texte_propre(t, false) {
        return Err(Erreur::invalide(format!("{quoi} : caractères non autorisés.")));
    }
    Ok(t.to_string())
}

/// Texte facultatif court (sujet, à propos…). Peut être vide.
pub fn texte_court(brut: &str, max: usize, quoi: &str) -> Res<String> {
    let t = brut.trim();
    if nb_caracteres(t) > max {
        return Err(Erreur::invalide(format!("{quoi} : {max} caractères maximum.")));
    }
    if !texte_propre(t, false) {
        return Err(Erreur::invalide(format!("{quoi} : caractères non autorisés.")));
    }
    Ok(t.to_string())
}

pub fn texte_message(brut: &str) -> Res<String> {
    texte_message_ou_vide(brut, false)
}

/// Comme `texte_message`, mais un message qui porte des fichiers peut n'avoir aucun texte.
pub fn texte_message_ou_vide(brut: &str, vide_permis: bool) -> Res<String> {
    let t = brut.trim();
    if t.is_empty() {
        if vide_permis {
            return Ok(String::new());
        }
        return Err(Erreur::invalide("Le message est vide."));
    }
    if nb_caracteres(t) > MESSAGE_MAX {
        return Err(Erreur::invalide(format!("Message trop long ({MESSAGE_MAX} caractères maximum).")));
    }
    if !texte_propre(t, true) {
        return Err(Erreur::invalide("Le message contient des caractères non autorisés."));
    }
    Ok(t.to_string())
}

/// Texte des règles d'une communauté (plusieurs lignes permises, vide = pas de règles).
pub fn regles(brut: &str) -> Res<String> {
    let t = brut.trim();
    if nb_caracteres(t) > REGLES_MAX {
        return Err(Erreur::invalide(format!("Règles trop longues ({REGLES_MAX} caractères maximum).")));
    }
    if !texte_propre(t, true) {
        return Err(Erreur::invalide("Les règles contiennent des caractères non autorisés."));
    }
    Ok(t.to_string())
}

/// `#rrggbb` ou vide.
pub fn couleur(brut: &str) -> Res<String> {
    let t = brut.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    let ok = t.len() == 7 && t.starts_with('#') && t[1..].chars().all(|c| c.is_ascii_hexdigit());
    if !ok {
        return Err(Erreur::invalide("Couleur invalide (attendu : #rrggbb)."));
    }
    Ok(t.to_ascii_lowercase())
}

/// Un vrai emoji : court, sans lettre (sinon une « réaction » serait un mini-message),
/// sans espace, sans caractère invisible trompeur. Les chiffres, « # » et « * » ne sont
/// permis que dans une touche encadrée (1️⃣).
pub fn emoji(brut: &str) -> Res<String> {
    let t = brut.trim();
    let car: Vec<char> = t.chars().collect();
    let mut ok = !t.is_empty() && t.len() <= EMOJI_MAX_OCTETS && crate::util::texte_propre(t, false);
    for (i, &c) in car.iter().enumerate() {
        let lettre_normale = c.is_alphabetic() && !('\u{24B6}'..='\u{24E9}').contains(&c); // Ⓜ est un emoji
        let touche = c.is_ascii_digit() || c == '#' || c == '*';
        let suivi = matches!(car.get(i + 1), Some('\u{FE0F}') | Some('\u{20E3}'));
        if c.is_whitespace() || lettre_normale || (touche && !suivi) || (c.is_ascii() && !touche) {
            ok = false;
        }
    }
    if !ok {
        return Err(Erreur::invalide("Réaction invalide : il faut un emoji."));
    }
    Ok(t.to_string())
}

/// Un identifiant venant d'un chemin ou d'un corps : hexadécimal, 32 caractères.
/// (Sert surtout à éviter de traiter des textes absurdes ; la sécurité vient des requêtes paramétrées.)
pub fn id(brut: &str) -> Res<&str> {
    if brut.len() == 32 && brut.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(brut)
    } else {
        Err(Erreur::introuvable())
    }
}

/// Identifiant d'appareil choisi par le client : 8 à 64 caractères simples.
pub fn id_appareil(brut: &str) -> Res<&str> {
    let ok = (8..=64).contains(&brut.len())
        && brut.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if ok {
        Ok(brut)
    } else {
        Err(Erreur::invalide("Identifiant d'appareil invalide."))
    }
}

pub fn page(limite: Option<u32>) -> u32 {
    limite.unwrap_or(PAGE_DEFAUT).clamp(1, PAGE_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms() {
        assert_eq!(nom("  général ", 32, "Salon").unwrap(), "général");
        assert!(nom("   ", 32, "Salon").is_err());
        assert!(nom(&"a".repeat(33), 32, "Salon").is_err());
        assert!(nom("a\nb", 32, "Salon").is_err());
        assert!(nom(&"é".repeat(32), 32, "Salon").is_ok());
    }

    #[test]
    fn messages() {
        assert!(texte_message("  \n ").is_err());
        assert!(texte_message("salut\nça va ?").is_ok());
        assert!(texte_message(&"a".repeat(4001)).is_err());
        assert!(texte_message(&"é".repeat(4000)).is_ok());
        assert!(texte_message("a\u{0}b").is_err());
    }

    #[test]
    fn couleurs_et_emojis() {
        assert_eq!(couleur("#FFAA00").unwrap(), "#ffaa00");
        assert!(couleur("red").is_err());
        assert!(couleur("#12345").is_err());
        assert!(couleur("#12345g").is_err());
        assert_eq!(couleur("").unwrap(), "");
        assert!(emoji("❤️").is_ok());
        assert!(emoji("a b").is_err());
        assert!(emoji("abc").is_err(), "du texte n'est pas un emoji");
        assert!(emoji("1").is_err());
        assert!(emoji("1\u{FE0F}\u{20E3}").is_ok(), "touche encadrée");
        assert!(emoji("👍🏽").is_ok());
        assert!(emoji("🏳️\u{200D}🌈").is_ok());
        assert!(emoji("🇫🇷").is_ok());
        assert!(emoji("é").is_err());
        assert!(emoji("<script>").is_err());
        assert!(emoji("").is_err());
        assert!(emoji(&"x".repeat(17)).is_err());
    }

    #[test]
    fn ids() {
        assert!(id(&"a".repeat(32)).is_ok());
        assert!(id("' OR 1=1 --").is_err());
        assert!(id(&"g".repeat(32)).is_err());
        assert!(id_appareil("abcdefgh").is_ok());
        assert!(id_appareil("abc").is_err());
        assert!(id_appareil("abcdefgh;DROP").is_err());
    }
}
