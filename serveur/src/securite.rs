//! Tout ce qui touche aux secrets : mots de passe, jetons de session, clé des messages.
//!
//! Règles (issues des recommandations OWASP) :
//! - mots de passe : Argon2id, jamais stockés en clair ni chiffrés réversiblement ;
//! - jetons de session : 256 bits aléatoires, on ne garde en base que leur empreinte SHA-256,
//!   donc une fuite de la base ne donne aucune session utilisable ;
//! - messages de salon : XChaCha20-Poly1305 avec une clé gardée HORS de la base.

use argon2::password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};
use std::path::Path;

use crate::util::aleatoire;

// ───────────────────────────── Mots de passe ─────────────────────────────

fn argon2(m_kib: u32, t: u32) -> Result<Argon2<'static>, String> {
    let params = Params::new(m_kib, t, 1, None).map_err(|e| format!("paramètres Argon2 : {e}"))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

/// Hache un mot de passe (format PHC : `$argon2id$v=19$m=…,t=…,p=…$sel$empreinte`).
pub fn hacher_mdp(mdp: &str, m_kib: u32, t: u32) -> Result<String, String> {
    let sel = SaltString::generate(&mut OsRng);
    argon2(m_kib, t)?
        .hash_password(mdp.as_bytes(), &sel)
        .map(|h| h.to_string())
        .map_err(|e| format!("hachage : {e}"))
}

/// Vérifie un mot de passe. Les paramètres sont relus dans l'empreinte elle-même,
/// donc on peut renforcer la configuration plus tard sans casser les anciens comptes.
pub fn verifier_mdp(mdp: &str, empreinte: &str) -> bool {
    match PasswordHash::new(empreinte) {
        Ok(h) => Argon2::default().verify_password(mdp.as_bytes(), &h).is_ok(),
        Err(_) => false,
    }
}

/// Règles sur les mots de passe : longueur plutôt que complexité (recommandation NIST/OWASP).
pub fn verifier_politique_mdp(mdp: &str, pseudo: &str) -> Result<(), String> {
    use concord_protocole::limites::{MDP_MAX, MDP_MIN};
    let n = mdp.chars().count();
    if n < MDP_MIN {
        return Err(format!("Le mot de passe doit faire au moins {MDP_MIN} caractères."));
    }
    if n > MDP_MAX {
        return Err(format!("Le mot de passe ne doit pas dépasser {MDP_MAX} caractères."));
    }
    let bas = mdp.to_lowercase();
    if bas == pseudo.to_lowercase() || (pseudo.chars().count() >= 4 && bas.contains(&pseudo.to_lowercase())) {
        return Err("Le mot de passe ne doit pas contenir ton pseudo.".into());
    }
    let premier = mdp.chars().next();
    if mdp.chars().all(|c| Some(c) == premier) {
        return Err("Ce mot de passe est trop simple.".into());
    }
    if MOTS_DE_PASSE_FRAGILES.contains(&bas.as_str()) {
        return Err("Ce mot de passe est trop courant. Choisis-en un autre.".into());
    }
    Ok(())
}

/// Un échantillon des mots de passe les plus utilisés (de 10 caractères ou plus).
const MOTS_DE_PASSE_FRAGILES: &[&str] = &[
    "1234567890", "0123456789", "12345678910", "123456789012", "1234567891", "0987654321",
    "password12", "password123", "password1234", "motdepasse", "motdepasse1", "motdepasse123",
    "azertyuiop", "azertyuiop1", "azerty1234", "azerty12345", "qwertyuiop", "qwerty1234",
    "qwerty12345", "iloveyou12", "iloveyou123", "abcdefghij", "abcd123456", "a1b2c3d4e5",
    "1q2w3e4r5t", "1qaz2wsx3edc", "letmein123", "welcome123", "changeme123", "administrator",
    "passw0rd123", "p@ssw0rd123", "football123", "monkey1234", "dragon1234", "superman123",
    "trustno1234", "concord1234", "concord12345",
];

pub fn pseudo_valide(pseudo: &str) -> Result<(), String> {
    use concord_protocole::limites::{PSEUDO_MAX, PSEUDO_MIN};
    let n = pseudo.chars().count();
    if !(PSEUDO_MIN..=PSEUDO_MAX).contains(&n) {
        return Err(format!("Le pseudo doit faire entre {PSEUDO_MIN} et {PSEUDO_MAX} caractères."));
    }
    // ASCII seulement : évite les faux pseudos qui ressemblent à un vrai (ex. « а » cyrillique).
    if !pseudo.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.') {
        return Err("Le pseudo ne peut contenir que des lettres sans accent, chiffres, « _ », « - » et « . ».".into());
    }
    let bas = pseudo.to_ascii_lowercase();
    if RESERVES.contains(&bas.as_str()) {
        return Err("Ce pseudo est réservé.".into());
    }
    Ok(())
}

const RESERVES: &[&str] = &[
    "admin", "administrateur", "administrator", "root", "system", "systeme", "concord", "moderateur",
    "moderator", "everyone", "here", "support", "staff", "supprime",
];

// ───────────────────────────── Jetons de session ─────────────────────────────

/// 256 bits aléatoires, en base64 « URL-safe » (43 caractères).
pub fn nouveau_jeton() -> String {
    URL_SAFE_NO_PAD.encode(aleatoire::<32>())
}

/// Ce qu'on garde en base : l'empreinte SHA-256 du jeton.
pub fn empreinte_jeton(jeton: &str) -> String {
    hex(&Sha256::digest(jeton.as_bytes()))
}

pub fn hex(octets: &[u8]) -> String {
    let mut s = String::with_capacity(octets.len() * 2);
    for o in octets {
        s.push_str(&format!("{o:02x}"));
    }
    s
}

/// Codes d'invitation lisibles (sans 0/O/1/I/L), 10 caractères = 50 bits.
pub fn nouveau_code_invitation() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let alea = aleatoire::<10>();
    let mut s = String::with_capacity(10);
    for o in alea {
        // Rejeter-échantillonner serait plus pur ; ici le biais (31 ≠ diviseur de 256)
        // est négligeable pour un code de 50 bits protégé par limitation de débit.
        s.push(ALPHABET[(o as usize) % ALPHABET.len()] as char);
    }
    s
}

/// Normalise ce que tape l'utilisateur (« abcd-efghij », minuscules…).
pub fn normaliser_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

// ───────────────────────────── Code de secours ─────────────────────────────

/// 20 caractères pris dans 32 (alphabet de Crockford : pas de I, L, O, U) = 100 bits d'aléa,
/// montrés par groupes de 4 : `AB12-CD34-EF56-GH78-JK90`. 32 divise 256, donc aucun biais.
pub fn nouveau_code_secours() -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let alea = aleatoire::<20>();
    let mut s = String::with_capacity(24);
    for (i, o) in alea.iter().enumerate() {
        if i > 0 && i % 4 == 0 {
            s.push('-');
        }
        s.push(ALPHABET[(*o & 31) as usize] as char);
    }
    s
}

/// Ce que la personne a tapé → forme canonique (majuscules, sans tirets ni espaces, O→0, I et L→1).
/// Renvoie `None` si la forme n'a pas exactement 20 caractères valides.
pub fn normaliser_code_secours(saisie: &str) -> Option<String> {
    const VALIDES: &str = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut s = String::with_capacity(20);
    for c in saisie.chars().filter(|c| !c.is_whitespace() && *c != '-') {
        let c = match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            autre => autre,
        };
        if !VALIDES.contains(c) {
            return None;
        }
        s.push(c);
    }
    (s.len() == 20).then_some(s)
}

/// Ce qu'on garde en base. Le code a 100 bits d'aléa (contrairement à un mot de passe choisi
/// par un humain) : une empreinte SHA-256 suffit, il n'y a rien à deviner par essais.
pub fn empreinte_code_secours(code_normalise: &str) -> String {
    hex(&Sha256::digest(format!("concord-secours|{code_normalise}").as_bytes()))
}

/// Comparaison en temps constant de deux empreintes hexadécimales.
pub fn egal_temps_constant(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

// ───────────────────────────── Clé des messages ─────────────────────────────

#[derive(Clone)]
pub struct CleServeur([u8; 32]);

impl std::fmt::Debug for CleServeur {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CleServeur(***)")
    }
}

impl CleServeur {
    /// Lit la clé dans `fichier`, ou la crée (droits 0600) si elle n'existe pas encore.
    pub fn charger_ou_creer(fichier: &Path) -> Result<CleServeur, String> {
        if fichier.exists() {
            let txt = std::fs::read_to_string(fichier).map_err(|e| format!("lecture de la clé : {e}"))?;
            let octets = STANDARD_NO_PAD
                .decode(txt.trim())
                .map_err(|e| format!("clé illisible : {e}"))?;
            let tab: [u8; 32] = octets.try_into().map_err(|_| "la clé doit faire 32 octets".to_string())?;
            return Ok(CleServeur(tab));
        }
        let cle = aleatoire::<32>();
        ecrire_prive(fichier, STANDARD_NO_PAD.encode(cle).as_bytes())?;
        Ok(CleServeur(cle))
    }

    pub fn pour_tests() -> CleServeur {
        CleServeur(aleatoire::<32>())
    }

    /// Chiffre `clair`. `lien` (ex. id du message + id du salon) est authentifié :
    /// recopier un texte chiffré dans une autre ligne de la base le rend illisible.
    pub fn sceller(&self, lien: &[u8], clair: &[u8]) -> Result<([u8; 24], Vec<u8>), String> {
        let nonce = aleatoire::<24>();
        let chiffre = XChaCha20Poly1305::new((&self.0).into())
            .encrypt(XNonce::from_slice(&nonce), Payload { msg: clair, aad: lien })
            .map_err(|_| "chiffrement impossible".to_string())?;
        Ok((nonce, chiffre))
    }

    pub fn ouvrir(&self, lien: &[u8], nonce: &[u8], chiffre: &[u8]) -> Option<Vec<u8>> {
        if nonce.len() != 24 {
            return None;
        }
        XChaCha20Poly1305::new((&self.0).into())
            .decrypt(XNonce::from_slice(nonce), Payload { msg: chiffre, aad: lien })
            .ok()
    }
}

/// Écrit un fichier lisible par le seul propriétaire (0600 sous Unix).
pub fn ecrire_prive(fichier: &Path, contenu: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(fichier).map_err(|e| format!("création de {} : {e}", fichier.display()))?;
    f.write_all(contenu).map_err(|e| format!("écriture : {e}"))?;
    f.sync_all().map_err(|e| format!("écriture : {e}"))?;
    Ok(())
}

/// Comparaison en temps constant (évite de révéler un secret par le temps de réponse).
pub fn egal_constant(a: &[u8], b: &[u8]) -> bool {
    use subtle::ConstantTimeEq;
    a.len() == b.len() && a.ct_eq(b).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mot_de_passe_aller_retour() {
        let h = hacher_mdp("un-mot-de-passe-solide", 8, 1).unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verifier_mdp("un-mot-de-passe-solide", &h));
        assert!(!verifier_mdp("un-mot-de-passe-solidE", &h));
        assert!(!verifier_mdp("", &h));
        assert!(!verifier_mdp("x", "pas une empreinte"));
    }

    #[test]
    fn deux_hachages_du_meme_mot_de_passe_different() {
        let a = hacher_mdp("meme-mot-de-passe", 8, 1).unwrap();
        let b = hacher_mdp("meme-mot-de-passe", 8, 1).unwrap();
        assert_ne!(a, b, "le sel doit être aléatoire");
    }

    #[test]
    fn parametres_argon2_de_production_respectent_owasp() {
        // Minimum OWASP : 19 Mio, 2 passes, 1 voie.
        let c = crate::config::Config::depuis_env().unwrap();
        assert!(c.argon2_m_kib >= 19 * 1024);
        assert!(c.argon2_t >= 2);
    }

    #[test]
    fn politique_de_mot_de_passe() {
        assert!(verifier_politique_mdp("court", "alex").is_err());
        assert!(verifier_politique_mdp("aaaaaaaaaaaa", "alex").is_err());
        assert!(verifier_politique_mdp("password123", "alex").is_err());
        assert!(verifier_politique_mdp("Mon-alex-secret!", "alex").is_err());
        assert!(verifier_politique_mdp(&"x".repeat(129), "alex").is_err());
        assert!(verifier_politique_mdp("une phrase de passe longue", "alex").is_ok());
        // les caractères non ASCII comptent pour un seul
        assert!(verifier_politique_mdp("éééééééééé", "alex").is_err()); // 10 identiques
        assert!(verifier_politique_mdp("éàèùçâêîôû", "alex").is_ok());
    }

    #[test]
    fn pseudos() {
        assert!(pseudo_valide("Marius_42").is_ok());
        assert!(pseudo_valide("ab").is_err());
        assert!(pseudo_valide(&"a".repeat(25)).is_err());
        assert!(pseudo_valide("espace ici").is_err());
        assert!(pseudo_valide("аlex").is_err(), "a cyrillique refusé");
        assert!(pseudo_valide("Admin").is_err());
        assert!(pseudo_valide("<script>").is_err());
    }

    #[test]
    fn jetons() {
        let a = nouveau_jeton();
        let b = nouveau_jeton();
        assert_eq!(a.len(), 43);
        assert_ne!(a, b);
        assert_eq!(empreinte_jeton(&a).len(), 64);
        assert_ne!(empreinte_jeton(&a), a);
    }

    #[test]
    fn codes_d_invitation() {
        let c = nouveau_code_invitation();
        assert_eq!(c.len(), 10);
        assert!(!c.contains(['0', 'O', '1', 'I', 'L']));
        assert_eq!(normaliser_code(" abcd-efgh 12 "), "ABCDEFGH12");
    }

    #[test]
    fn chiffrement_des_messages() {
        let k = CleServeur::pour_tests();
        let (n, c) = k.sceller(b"msg1|salon1", "bonjour é".as_bytes()).unwrap();
        assert_ne!(c, "bonjour é".as_bytes());
        assert_eq!(k.ouvrir(b"msg1|salon1", &n, &c).unwrap(), "bonjour é".as_bytes());
        // lien différent (texte recopié dans une autre ligne) → refusé
        assert!(k.ouvrir(b"msg2|salon1", &n, &c).is_none());
        // altération → refusée
        let mut c2 = c.clone();
        c2[0] ^= 1;
        assert!(k.ouvrir(b"msg1|salon1", &n, &c2).is_none());
        // autre clé → refusée
        assert!(CleServeur::pour_tests().ouvrir(b"msg1|salon1", &n, &c).is_none());
        // deux chiffrements du même texte diffèrent
        let (n2, c3) = k.sceller(b"msg1|salon1", "bonjour é".as_bytes()).unwrap();
        assert!(n != n2 && c != c3);
    }

    #[test]
    fn la_cle_est_creee_avec_des_droits_prives() {
        let d = std::env::temp_dir().join(format!("concord-test-cle-{}", crate::util::nouvel_id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("cle.key");
        let k1 = CleServeur::charger_ou_creer(&f).unwrap();
        let k2 = CleServeur::charger_ou_creer(&f).unwrap();
        let (n, c) = k1.sceller(b"x", b"secret").unwrap();
        assert_eq!(k2.ouvrir(b"x", &n, &c).unwrap(), b"secret");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&f).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn le_code_de_secours_se_retape_a_la_main() {
        let c = nouveau_code_secours();
        assert_eq!(c.len(), 24);
        assert_eq!(c.matches('-').count(), 4);
        let n = normaliser_code_secours(&c).expect("un code généré est toujours valide");
        // minuscules, espaces et confusions classiques sont pardonnés
        let tape = c.to_lowercase().replace('-', " ").replace('0', "o").replace('1', "l");
        assert_eq!(normaliser_code_secours(&tape).as_deref(), Some(n.as_str()));
        assert_eq!(empreinte_code_secours(&n), empreinte_code_secours(&n));
        // trop court, trop long, caractère étranger
        assert!(normaliser_code_secours("ABCD-1234").is_none());
        assert!(normaliser_code_secours(&format!("{c}A")).is_none());
        assert!(normaliser_code_secours("UUUU-UUUU-UUUU-UUUU-UUUU").is_none());
        // deux codes ne se ressemblent pas
        assert_ne!(c, nouveau_code_secours());
    }

    #[test]
    fn comparaison_en_temps_constant() {
        assert!(egal_temps_constant("abc", "abc"));
        assert!(!egal_temps_constant("abc", "abd"));
        assert!(!egal_temps_constant("abc", "ab"));
    }
}
