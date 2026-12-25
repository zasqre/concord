//! Stockage local de l'application : clés de chiffrement des messages privés, sessions,
//! contacts et historique des messages privés déjà déchiffrés.
//!
//! * Tout ce qui est sensible (clés secrètes, sessions, texte des messages) est chiffré
//!   avec XChaCha20-Poly1305 avant d'être écrit dans le fichier SQLite.
//! * La clé qui chiffre ce fichier n'est PAS dans le fichier : elle vient d'un `Coffre`
//!   (le trousseau du système sur Mac et Windows).
//! * Chaque valeur est liée à son emplacement (données associées « AAD ») : copier une valeur
//!   chiffrée d'une ligne à une autre la rend illisible.

use crate::erreur::{Erreur, Res};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

// ───────────────────────────── Coffre : où vit la clé du fichier ─────────────────────────────

/// Fournit (et crée au besoin) la clé de 32 octets qui chiffre le stockage local.
pub trait Coffre: Send + Sync {
    fn cle(&self, etiquette: &str) -> Res<[u8; 32]>;
    /// Détruit la clé : à appeler quand le compte est supprimé, pour que plus rien ne puisse
    /// jamais rouvrir les données locales.
    fn oublier(&self, etiquette: &str) -> Res<()>;
}

fn cle_aleatoire() -> Res<[u8; 32]> {
    let mut k = [0u8; 32];
    getrandom::fill(&mut k).map_err(|e| Erreur::Chiffrement(format!("pas d'aléa système : {e}")))?;
    Ok(k)
}

/// Pour les tests : la clé reste en mémoire.
#[derive(Default)]
pub struct CoffreMemoire(Mutex<HashMap<String, [u8; 32]>>);

impl Coffre for CoffreMemoire {
    fn oublier(&self, etiquette: &str) -> Res<()> {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).remove(etiquette);
        Ok(())
    }

    fn cle(&self, etiquette: &str) -> Res<[u8; 32]> {
        let mut m = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(k) = m.get(etiquette) {
            return Ok(*k);
        }
        let k = cle_aleatoire()?;
        m.insert(etiquette.to_string(), k);
        Ok(k)
    }
}

/// Solution de repli (Linux, ou si le trousseau est indisponible) : un fichier lisible
/// seulement par l'utilisateur. Moins robuste que le trousseau : un programme qui tourne sous
/// le même compte peut le lire.
pub struct CoffreFichier {
    dossier: PathBuf,
}

impl CoffreFichier {
    pub fn nouveau(dossier: impl Into<PathBuf>) -> Self {
        CoffreFichier { dossier: dossier.into() }
    }
}

fn nom_sur(etiquette: &str) -> String {
    use sha2::{Digest, Sha256};
    let h = Sha256::digest(etiquette.as_bytes());
    h.iter().take(12).map(|b| format!("{b:02x}")).collect()
}

impl Coffre for CoffreFichier {
    fn oublier(&self, etiquette: &str) -> Res<()> {
        match std::fs::remove_file(self.dossier.join(format!("{}.cle", nom_sur(etiquette)))) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Erreur::Stockage(e.to_string())),
        }
    }

    fn cle(&self, etiquette: &str) -> Res<[u8; 32]> {
        let chemin = self.dossier.join(format!("{}.cle", nom_sur(etiquette)));
        if let Ok(octets) = std::fs::read(&chemin) {
            return <[u8; 32]>::try_from(octets.as_slice())
                .map_err(|_| Erreur::Stockage("fichier de clé corrompu".into()));
        }
        std::fs::create_dir_all(&self.dossier).map_err(|e| Erreur::Stockage(e.to_string()))?;
        let k = cle_aleatoire()?;
        ecrire_prive(&chemin, &k)?;
        Ok(k)
    }
}

#[cfg(unix)]
fn ecrire_prive(chemin: &Path, octets: &[u8]) -> Res<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(chemin)
        .map_err(|e| Erreur::Stockage(e.to_string()))?;
    f.write_all(octets).map_err(|e| Erreur::Stockage(e.to_string()))
}

#[cfg(not(unix))]
fn ecrire_prive(chemin: &Path, octets: &[u8]) -> Res<()> {
    std::fs::write(chemin, octets).map_err(|e| Erreur::Stockage(e.to_string()))
}

/// Trousseau du système (Keychain sur Mac et iPhone, Gestionnaire d'identifiants sur Windows).
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows"))]
pub struct CoffreTrousseau {
    service: String,
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows"))]
impl CoffreTrousseau {
    pub fn nouveau(service: &str) -> Self {
        CoffreTrousseau { service: service.to_string() }
    }
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows"))]
impl Coffre for CoffreTrousseau {
    fn oublier(&self, etiquette: &str) -> Res<()> {
        let entree = keyring::Entry::new(&self.service, etiquette).map_err(|e| Erreur::Stockage(format!("trousseau : {e}")))?;
        match entree.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(Erreur::Stockage(format!("trousseau : {e}"))),
        }
    }

    fn cle(&self, etiquette: &str) -> Res<[u8; 32]> {
        let entree = keyring::Entry::new(&self.service, etiquette).map_err(|e| Erreur::Stockage(format!("trousseau : {e}")))?;
        match entree.get_secret() {
            Ok(v) => <[u8; 32]>::try_from(v.as_slice()).map_err(|_| Erreur::Stockage("clé du trousseau corrompue".into())),
            Err(keyring::Error::NoEntry) => {
                let k = cle_aleatoire()?;
                entree.set_secret(&k).map_err(|e| Erreur::Stockage(format!("trousseau : {e}")))?;
                Ok(k)
            }
            Err(e) => Err(Erreur::Stockage(format!("trousseau : {e}"))),
        }
    }
}

// ───────────────────────────── Chiffrement des valeurs ─────────────────────────────

fn sceller(cle: &[u8; 32], aad: &str, clair: &[u8]) -> Res<Vec<u8>> {
    let mut nonce = [0u8; 24];
    getrandom::fill(&mut nonce).map_err(|e| Erreur::Chiffrement(e.to_string()))?;
    let c = XChaCha20Poly1305::new(Key::from_slice(cle));
    let mut sortie = nonce.to_vec();
    sortie.extend(
        c.encrypt(XNonce::from_slice(&nonce), Payload { msg: clair, aad: aad.as_bytes() })
            .map_err(|_| Erreur::Chiffrement("échec du chiffrement local".into()))?,
    );
    Ok(sortie)
}

fn ouvrir_scelle(cle: &[u8; 32], aad: &str, scelle: &[u8]) -> Res<Vec<u8>> {
    if scelle.len() < 24 + 16 {
        return Err(Erreur::Stockage("donnée locale tronquée".into()));
    }
    let (nonce, corps) = scelle.split_at(24);
    XChaCha20Poly1305::new(Key::from_slice(cle))
        .decrypt(XNonce::from_slice(nonce), Payload { msg: corps, aad: aad.as_bytes() })
        .map_err(|_| Erreur::Stockage("donnée locale illisible (clé différente ou fichier modifié)".into()))
}

// ───────────────────────────── Données ─────────────────────────────

/// Ce qu'on sait d'un appareil d'un autre utilisateur : ses clés publiques, vues pour la première fois à `vu_le`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ContactAppareil {
    pub utilisateur_id: String,
    pub appareil_id: String,
    pub cle_identite: String,
    pub cle_signature: String,
    pub signature: String,
    pub vu_le: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MessagePrive {
    /// Identifiant choisi par l'expéditeur (unique par conversation).
    pub id: String,
    /// L'autre personne de la conversation.
    pub conversation: String,
    pub de_moi: bool,
    /// Appareil expéditeur.
    pub appareil: String,
    pub cree_le: i64,
    pub texte: String,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (nom TEXT PRIMARY KEY, valeur BLOB NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS sessions (
    utilisateur_id TEXT NOT NULL, appareil_id TEXT NOT NULL, session_id TEXT NOT NULL,
    pickle BLOB NOT NULL, mis_a_jour INTEGER NOT NULL,
    PRIMARY KEY (utilisateur_id, appareil_id, session_id)
) STRICT;
CREATE TABLE IF NOT EXISTS contacts (
    utilisateur_id TEXT NOT NULL, appareil_id TEXT NOT NULL, donnees BLOB NOT NULL,
    PRIMARY KEY (utilisateur_id, appareil_id)
) STRICT;
CREATE TABLE IF NOT EXISTS verifications (utilisateur_id TEXT PRIMARY KEY, code BLOB NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS mp_messages (
    conversation TEXT NOT NULL, id TEXT NOT NULL, de_moi INTEGER NOT NULL, appareil TEXT NOT NULL,
    cree_le INTEGER NOT NULL, corps BLOB NOT NULL,
    PRIMARY KEY (conversation, id)
) STRICT;
CREATE INDEX IF NOT EXISTS mp_ordre ON mp_messages (conversation, cree_le, id);
CREATE TABLE IF NOT EXISTS mp_vus (id TEXT PRIMARY KEY, vu_le INTEGER NOT NULL) STRICT;
";

pub struct Stockage {
    conn: Mutex<Connection>,
    cle: [u8; 32],
}

/// Les opérations, utilisables dans ou hors d'une transaction.
pub struct Ops<'a> {
    c: &'a Connection,
    cle: &'a [u8; 32],
}

impl Stockage {
    /// `chemin = None` : base en mémoire (tests).
    pub fn ouvrir(chemin: Option<&Path>, cle: [u8; 32]) -> Res<Stockage> {
        let conn = match chemin {
            Some(p) => {
                if let Some(d) = p.parent() {
                    std::fs::create_dir_all(d).map_err(|e| Erreur::Stockage(e.to_string()))?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700));
                    }
                }
                let c = Connection::open(p)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600));
                }
                c
            }
            None => Connection::open_in_memory()?,
        };
        conn.execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA secure_delete = ON; PRAGMA trusted_schema = OFF; PRAGMA busy_timeout = 5000;",
        )?;
        if chemin.is_some() {
            conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        }
        conn.execute_batch(SCHEMA)?;
        Ok(Stockage { conn: Mutex::new(conn), cle })
    }

    fn verrou(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn avec<R>(&self, f: impl FnOnce(&Ops<'_>) -> Res<R>) -> Res<R> {
        let g = self.verrou();
        f(&Ops { c: &g, cle: &self.cle })
    }

    /// Tout ou rien : si `f` échoue, rien n'est écrit.
    pub fn transaction<R>(&self, f: impl FnOnce(&Ops<'_>) -> Res<R>) -> Res<R> {
        let g = self.verrou();
        let tx = g.unchecked_transaction()?;
        let r = f(&Ops { c: &tx, cle: &self.cle })?;
        tx.commit()?;
        Ok(r)
    }
}

impl Ops<'_> {
    // — valeurs nommées (compte Olm, identifiant d'appareil…) —
    pub fn meta_lire(&self, nom: &str) -> Res<Option<Vec<u8>>> {
        let v: Option<Vec<u8>> =
            self.c.query_row("SELECT valeur FROM meta WHERE nom = ?1", [nom], |r| r.get(0)).optional()?;
        v.map(|b| ouvrir_scelle(self.cle, &format!("meta|{nom}"), &b)).transpose()
    }

    pub fn meta_ecrire(&self, nom: &str, valeur: &[u8]) -> Res<()> {
        let s = sceller(self.cle, &format!("meta|{nom}"), valeur)?;
        self.c.execute(
            "INSERT INTO meta (nom, valeur) VALUES (?1, ?2) ON CONFLICT(nom) DO UPDATE SET valeur = excluded.valeur",
            params![nom, s],
        )?;
        Ok(())
    }

    // — sessions Olm —
    /// Sessions avec cet appareil, la plus récemment utilisée d'abord : (session_id, contenu).
    pub fn sessions_de(&self, uid: &str, did: &str) -> Res<Vec<(String, Vec<u8>)>> {
        let mut st = self.c.prepare_cached(
            "SELECT session_id, pickle FROM sessions WHERE utilisateur_id = ?1 AND appareil_id = ?2 ORDER BY mis_a_jour DESC, session_id",
        )?;
        let lignes = st
            .query_map(params![uid, did], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        lignes
            .into_iter()
            .map(|(sid, p)| Ok((sid.clone(), ouvrir_scelle(self.cle, &format!("session|{uid}|{did}|{sid}"), &p)?)))
            .collect()
    }

    pub fn sauver_session(&self, uid: &str, did: &str, sid: &str, contenu: &[u8], maintenant: i64) -> Res<()> {
        let s = sceller(self.cle, &format!("session|{uid}|{did}|{sid}"), contenu)?;
        self.c.execute(
            "INSERT INTO sessions (utilisateur_id, appareil_id, session_id, pickle, mis_a_jour) VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(utilisateur_id, appareil_id, session_id) DO UPDATE SET pickle = excluded.pickle, mis_a_jour = excluded.mis_a_jour",
            params![uid, did, sid, s, maintenant],
        )?;
        // On garde au plus 6 sessions par appareil (les plus récentes).
        self.c.execute(
            "DELETE FROM sessions WHERE utilisateur_id = ?1 AND appareil_id = ?2 AND session_id NOT IN
             (SELECT session_id FROM sessions WHERE utilisateur_id = ?1 AND appareil_id = ?2 ORDER BY mis_a_jour DESC, session_id LIMIT 6)",
            params![uid, did],
        )?;
        Ok(())
    }

    // — contacts —
    pub fn contact(&self, uid: &str, did: &str) -> Res<Option<ContactAppareil>> {
        let v: Option<Vec<u8>> = self
            .c
            .query_row("SELECT donnees FROM contacts WHERE utilisateur_id = ?1 AND appareil_id = ?2", params![uid, did], |r| r.get(0))
            .optional()?;
        match v {
            None => Ok(None),
            Some(b) => {
                let clair = ouvrir_scelle(self.cle, &format!("contact|{uid}|{did}"), &b)?;
                Ok(Some(serde_json::from_slice(&clair)?))
            }
        }
    }

    pub fn contacts_de(&self, uid: &str) -> Res<Vec<ContactAppareil>> {
        let mut st = self.c.prepare_cached("SELECT appareil_id, donnees FROM contacts WHERE utilisateur_id = ?1 ORDER BY appareil_id")?;
        let lignes = st
            .query_map([uid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        lignes
            .into_iter()
            .map(|(did, b)| Ok(serde_json::from_slice(&ouvrir_scelle(self.cle, &format!("contact|{uid}|{did}"), &b)?)?))
            .collect()
    }

    pub fn enregistrer_contact(&self, c: &ContactAppareil) -> Res<()> {
        let s = sceller(self.cle, &format!("contact|{}|{}", c.utilisateur_id, c.appareil_id), &serde_json::to_vec(c)?)?;
        self.c.execute(
            "INSERT OR REPLACE INTO contacts (utilisateur_id, appareil_id, donnees) VALUES (?1,?2,?3)",
            params![c.utilisateur_id, c.appareil_id, s],
        )?;
        Ok(())
    }

    // — vérification manuelle du code de sécurité —
    pub fn verification(&self, uid: &str) -> Res<Option<String>> {
        let v: Option<Vec<u8>> =
            self.c.query_row("SELECT code FROM verifications WHERE utilisateur_id = ?1", [uid], |r| r.get(0)).optional()?;
        v.map(|b| Ok(String::from_utf8_lossy(&ouvrir_scelle(self.cle, &format!("verif|{uid}"), &b)?).into_owned())).transpose()
    }

    pub fn definir_verification(&self, uid: &str, code: Option<&str>) -> Res<()> {
        match code {
            Some(c) => {
                let s = sceller(self.cle, &format!("verif|{uid}"), c.as_bytes())?;
                self.c.execute(
                    "INSERT OR REPLACE INTO verifications (utilisateur_id, code) VALUES (?1, ?2)",
                    params![uid, s],
                )?;
            }
            None => {
                self.c.execute("DELETE FROM verifications WHERE utilisateur_id = ?1", [uid])?;
            }
        }
        Ok(())
    }

    // — messages privés —
    /// Renvoie `true` si le message est nouveau.
    pub fn ajouter_message(&self, m: &MessagePrive) -> Res<bool> {
        let aad = format!("mp|{}|{}", m.conversation, m.id);
        let s = sceller(self.cle, &aad, m.texte.as_bytes())?;
        let n = self.c.execute(
            "INSERT OR IGNORE INTO mp_messages (conversation, id, de_moi, appareil, cree_le, corps) VALUES (?1,?2,?3,?4,?5,?6)",
            params![m.conversation, m.id, m.de_moi as i64, m.appareil, m.cree_le, s],
        )?;
        Ok(n == 1)
    }

    /// Messages d'une conversation, du plus ancien au plus récent (les `limite` derniers).
    pub fn conversation(&self, peer: &str, limite: u32) -> Res<Vec<MessagePrive>> {
        self.lire_conversation(peer, i64::from(limite.clamp(1, 500)))
    }

    /// La conversation entière (export des données).
    pub fn conversation_complete(&self, peer: &str) -> Res<Vec<MessagePrive>> {
        self.lire_conversation(peer, i64::MAX)
    }

    fn lire_conversation(&self, peer: &str, limite: i64) -> Res<Vec<MessagePrive>> {
        let mut st = self.c.prepare_cached(
            "SELECT id, de_moi, appareil, cree_le, corps FROM
               (SELECT * FROM mp_messages WHERE conversation = ?1 ORDER BY cree_le DESC, id DESC LIMIT ?2)
             ORDER BY cree_le, id",
        )?;
        let lignes = st
            .query_map(params![peer, limite], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, Vec<u8>>(4)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        lignes
            .into_iter()
            .map(|(id, moi, appareil, cree_le, corps)| {
                let texte = String::from_utf8(ouvrir_scelle(self.cle, &format!("mp|{peer}|{id}"), &corps)?)
                    .map_err(|_| Erreur::Stockage("message illisible".into()))?;
                Ok(MessagePrive { id, conversation: peer.to_string(), de_moi: moi != 0, appareil, cree_le, texte })
            })
            .collect()
    }

    pub fn conversations(&self) -> Res<Vec<String>> {
        let mut st = self.c.prepare_cached("SELECT conversation FROM mp_messages GROUP BY conversation ORDER BY MAX(cree_le) DESC")?;
        let v = st.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    }

    // — messages du serveur déjà traités —
    pub fn deja_vu(&self, id_serveur: &str) -> Res<bool> {
        Ok(self.c.query_row("SELECT EXISTS (SELECT 1 FROM mp_vus WHERE id = ?1)", [id_serveur], |r| r.get::<_, i64>(0))? != 0)
    }

    pub fn marquer_vu(&self, id_serveur: &str, maintenant: i64) -> Res<()> {
        self.c.execute("INSERT OR IGNORE INTO mp_vus (id, vu_le) VALUES (?1, ?2)", params![id_serveur, maintenant])?;
        // Le serveur oublie ses messages après 90 jours : inutile de garder plus longtemps.
        self.c.execute("DELETE FROM mp_vus WHERE vu_le < ?1", [maintenant - 100 * 86_400_000])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s() -> Stockage {
        Stockage::ouvrir(None, [7u8; 32]).unwrap()
    }

    #[test]
    fn meta_aller_retour() {
        let st = s();
        st.avec(|o| {
            assert!(o.meta_lire("x")?.is_none());
            o.meta_ecrire("x", b"secret")?;
            assert_eq!(o.meta_lire("x")?.unwrap(), b"secret");
            o.meta_ecrire("x", b"autre")?;
            assert_eq!(o.meta_lire("x")?.unwrap(), b"autre");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn la_base_ne_contient_pas_le_clair() {
        let st = s();
        st.avec(|o| {
            o.meta_ecrire("compte", b"CLE-SECRETE-EN-CLAIR")?;
            o.ajouter_message(&MessagePrive { id: "m1".into(), conversation: "c".into(), de_moi: true, appareil: "a".into(), cree_le: 1, texte: "bonjour secret".into() })?;
            o.sauver_session("u", "d", "s", b"PICKLE-EN-CLAIR", 1)?;
            Ok(())
        })
        .unwrap();
        let g = st.verrou();
        for table in ["meta", "mp_messages", "sessions"] {
            let col = match table {
                "meta" => "valeur",
                "mp_messages" => "corps",
                _ => "pickle",
            };
            let blob: Vec<u8> = g.query_row(&format!("SELECT {col} FROM {table}"), [], |r| r.get(0)).unwrap();
            let txt = String::from_utf8_lossy(&blob);
            assert!(!txt.contains("EN-CLAIR") && !txt.contains("bonjour") && !txt.contains("SECRETE"), "{table}");
        }
    }

    #[test]
    fn valeur_recopiee_ailleurs_est_refusee() {
        let st = s();
        st.avec(|o| {
            o.meta_ecrire("a", b"valeur de a")?;
            Ok(())
        })
        .unwrap();
        {
            let g = st.verrou();
            let blob: Vec<u8> = g.query_row("SELECT valeur FROM meta WHERE nom='a'", [], |r| r.get(0)).unwrap();
            g.execute("INSERT INTO meta (nom, valeur) VALUES ('b', ?1)", [blob]).unwrap();
        }
        assert!(st.avec(|o| o.meta_lire("b")).is_err(), "une valeur déplacée doit être illisible");
        assert!(st.avec(|o| o.meta_lire("a")).is_ok());
    }

    #[test]
    fn octet_modifie_est_detecte() {
        let st = s();
        st.avec(|o| o.meta_ecrire("a", b"x")).unwrap();
        {
            let g = st.verrou();
            let mut blob: Vec<u8> = g.query_row("SELECT valeur FROM meta WHERE nom='a'", [], |r| r.get(0)).unwrap();
            *blob.last_mut().unwrap() ^= 1;
            g.execute("UPDATE meta SET valeur = ?1 WHERE nom='a'", [blob]).unwrap();
        }
        assert!(st.avec(|o| o.meta_lire("a")).is_err());
    }

    #[test]
    fn mauvaise_cle_refusee() {
        let dir = std::env::temp_dir().join(format!("concord-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let f = dir.join("c.db");
        {
            let st = Stockage::ouvrir(Some(&f), [1u8; 32]).unwrap();
            st.avec(|o| o.meta_ecrire("a", b"x")).unwrap();
        }
        let st2 = Stockage::ouvrir(Some(&f), [2u8; 32]).unwrap();
        assert!(st2.avec(|o| o.meta_lire("a")).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn transaction_tout_ou_rien() {
        let st = s();
        let r: Res<()> = st.transaction(|o| {
            o.meta_ecrire("a", b"1")?;
            Err(Erreur::Invalide("raté".into()))
        });
        assert!(r.is_err());
        assert!(st.avec(|o| o.meta_lire("a")).unwrap().is_none());
    }

    #[test]
    fn messages_dedoublonnes_et_ordonnes() {
        let st = s();
        st.avec(|o| {
            let m = |id: &str, t: i64| MessagePrive { id: id.into(), conversation: "bob".into(), de_moi: false, appareil: "a".into(), cree_le: t, texte: format!("t{t}") };
            assert!(o.ajouter_message(&m("b", 20))?);
            assert!(o.ajouter_message(&m("a", 10))?);
            assert!(!o.ajouter_message(&m("a", 99))?, "même id : ignoré");
            let v = o.conversation("bob", 10)?;
            assert_eq!(v.iter().map(|x| x.texte.as_str()).collect::<Vec<_>>(), ["t10", "t20"]);
            assert_eq!(o.conversation("bob", 1)?[0].texte, "t20");
            assert_eq!(o.conversations()?, ["bob"]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn sessions_limitees_et_ordonnees() {
        let st = s();
        st.avec(|o| {
            for i in 0..9 {
                o.sauver_session("u", "d", &format!("s{i}"), format!("p{i}").as_bytes(), i as i64)?;
            }
            let v = o.sessions_de("u", "d")?;
            assert_eq!(v.len(), 6);
            assert_eq!(v[0].0, "s8");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn coffre_fichier_stable_et_prive() {
        let dir = std::env::temp_dir().join(format!("concord-coffre-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let c = CoffreFichier::nouveau(&dir);
        let k1 = c.cle("serveur|alice").unwrap();
        assert_eq!(k1, c.cle("serveur|alice").unwrap());
        assert_ne!(k1, c.cle("serveur|bob").unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for e in std::fs::read_dir(&dir).unwrap() {
                assert_eq!(e.unwrap().metadata().unwrap().permissions().mode() & 0o777, 0o600);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
