//! Petits outils : horloge, identifiants.

use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Millisecondes depuis 1970.
pub fn maintenant_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

static COMPTEUR: AtomicU16 = AtomicU16::new(0);

/// Identifiant de 32 caractères hexadécimaux : 6 octets d'heure, 2 octets de compteur
/// et 8 octets aléatoires.
///
/// Triable par ordre de création (pratique pour paginer), et impossible à deviner
/// grâce à la partie aléatoire.
pub fn nouvel_id() -> String {
    let ms = maintenant_ms() as u64;
    let c = COMPTEUR.fetch_add(1, Ordering::Relaxed);
    let mut alea = [0u8; 8];
    getrandom::fill(&mut alea).expect("générateur aléatoire du système indisponible");
    let mut s = String::with_capacity(32);
    for o in &ms.to_be_bytes()[2..] {
        s.push_str(&format!("{o:02x}"));
    }
    for o in c.to_be_bytes().iter().chain(alea.iter()) {
        s.push_str(&format!("{o:02x}"));
    }
    s
}

/// `n` octets aléatoires venant du système d'exploitation.
pub fn aleatoire<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("générateur aléatoire du système indisponible");
    b
}

/// Compte les vrais caractères (pas les octets) : « é » compte pour 1.
pub fn nb_caracteres(s: &str) -> usize {
    s.chars().count()
}

pub use concord_protocole::texte_propre;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_identifiants_sont_uniques_et_ordonnes() {
        let a = nouvel_id();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let b = nouvel_id();
        assert_eq!(a.len(), 32);
        assert!(a < b, "un id plus récent doit être plus grand");
        let mut vus = std::collections::HashSet::new();
        for _ in 0..10_000 {
            assert!(vus.insert(nouvel_id()));
        }
    }

    #[test]
    fn texte_propre_refuse_les_controles() {
        assert!(texte_propre("bonjour é 😀", false));
        assert!(!texte_propre("a\u{0}b", true));
        assert!(!texte_propre("a\nb", false));
        assert!(texte_propre("a\nb", true));
        assert!(!texte_propre("a\u{7}b", true));
    }

    #[test]
    fn texte_propre_refuse_les_caracteres_trompeurs() {
        assert!(!texte_propre("Admin\u{200B}", false), "espace de largeur nulle");
        assert!(!texte_propre("a\u{202E}b", true), "forçage de direction");
        assert!(!texte_propre("a\u{2066}b", true), "isolat de direction");
        assert!(!texte_propre("a\u{E0041}b", true), "caractère étiquette (texte caché)");
        assert!(!texte_propre("a\u{FEFF}b", true));
        // Les emojis composés et l'écriture arabe/hébraïque restent permis.
        assert!(texte_propre("👩\u{200D}💻 et 👍🏽 et ❤️", true));
        assert!(texte_propre("مرحبا بالعالم שלום", true));
    }
}
