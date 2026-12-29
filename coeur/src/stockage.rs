//! Stockage local de l'application : clés de chiffrement des messages privés, sessions,
//! contacts et historique des messages privés déjà déchiffrés.
//!
//! * Tout ce qui est sensible (clés secrètes, sessions, texte des messages) est chiffré
//!   avec XChaCha20-Poly1305 avant d'être écrit dans le fichier SQLite.
//! * La clé qui chiffre ce fichier n'est PAS dans le fichier : elle vient d'un `Coffre`
//!   (le trousseau du système sur Mac et Windows).
//! * Chaque valeur est liée à son emplacement (données associées « AAD ») : copier une valeur
//!   chiffrée d'une ligne à une autre la rend illisible.

use crate::e2e::PieceMp;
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

/// Ce que la page voit d'un fichier joint : jamais la clé qui le déchiffre (elle reste dans le cœur).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PieceVue {
    pub id: String,
    pub nom: String,
    pub genre: String,
    pub taille: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duree_ms: Option<u32>,
}

impl From<&PieceMp> for PieceVue {
    fn from(p: &PieceMp) -> PieceVue {
        PieceVue { id: p.id.clone(), nom: p.nom.clone(), genre: p.genre.clone(), taille: p.taille, duree_ms: p.duree_ms }
    }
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
    /// Fichier ou message vocal joint, tel que la page le voit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece: Option<PieceVue>,
    /// Le fichier joint avec sa clé : sert au cœur, ne part JAMAIS vers la page.
    #[serde(skip)]
    pub secret: Option<PieceMp>,
    /// Message éphémère : l'heure (en ms) à laquelle il s'efface, chez moi comme chez l'autre personne.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expire_le: Option<i64>,
}

impl MessagePrive {
    pub fn texte_seul(id: &str, conversation: &str, de_moi: bool, appareil: &str, cree_le: i64, texte: &str) -> MessagePrive {
        MessagePrive { id: id.into(), conversation: conversation.into(), de_moi, appareil: appareil.into(), cree_le, texte: texte.into(), piece: None, secret: None, expire_le: None }
    }
}

/// Ce qui est arrivé quand on a appliqué une demande de suppression.
#[derive(Debug, PartialEq)]
pub enum Suppression {
    /// Le message était là et a été effacé (avec le fichier chez le serveur, s'il y en avait un).
    Faite(Option<PieceMp>),
    /// Le message n'est pas (encore) là : on s'en souvient pour l'écarter s'il arrive.
    EnAttente,
    /// Quelqu'un demande d'effacer un message qui n'est pas le sien : refusé.
    Refusee,
}

/// Texte sans accents ni majuscules, pour chercher « elephant » dans « Éléphant ».
pub fn simplifier(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            autre => autre,
        })
        .collect()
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
-- Le fichier joint à un message (avec sa clé), chiffré comme le reste.
CREATE TABLE IF NOT EXISTS mp_pieces (
    conversation TEXT NOT NULL, id TEXT NOT NULL, piece BLOB NOT NULL,
    PRIMARY KEY (conversation, id)
) STRICT;
-- Le contenu déjà déchiffré d'un fichier, gardé sur cet appareil : il s'ouvre même quand le serveur l'a oublié.
CREATE TABLE IF NOT EXISTS mp_fichiers_locaux (
    conversation TEXT NOT NULL, id TEXT NOT NULL, donnees BLOB NOT NULL,
    PRIMARY KEY (conversation, id)
) STRICT;
-- Messages éphémères : l'heure à laquelle chacun s'efface.
CREATE TABLE IF NOT EXISTS mp_ephemeres (
    conversation TEXT NOT NULL, id TEXT NOT NULL, expire_le INTEGER NOT NULL,
    PRIMARY KEY (conversation, id)
) STRICT;
CREATE INDEX IF NOT EXISTS mp_ephemeres_echeance ON mp_ephemeres (expire_le);
-- Messages effacés dont on se souvient quelque temps, pour qu'un doublon tardif ne les ressuscite pas.
CREATE TABLE IF NOT EXISTS mp_supprimes (
    conversation TEXT NOT NULL, id TEXT NOT NULL, de_moi INTEGER NOT NULL, le INTEGER NOT NULL,
    PRIMARY KEY (conversation, id)
) STRICT;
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

/// Une ligne de `mp_messages` (avec sa pièce jointe et son échéance) : conversation, id, de moi ?, appareil, date, corps scellé, pièce scellée, échéance.
type LigneMessage = (String, String, i64, String, i64, Vec<u8>, Option<Vec<u8>>, Option<i64>);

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
    /// Renvoie `true` si le message est nouveau (et `false` s'il était déjà là, ou s'il a été effacé entre-temps).
    pub fn ajouter_message(&self, m: &MessagePrive) -> Res<bool> {
        // Une demande de suppression arrivée AVANT le message : on l'écarte, mais seulement si c'est bien
        // son auteur qui l'avait demandée.
        let demande: Option<i64> = self
            .c
            .query_row("SELECT de_moi FROM mp_supprimes WHERE conversation = ?1 AND id = ?2", params![m.conversation, m.id], |r| r.get(0))
            .optional()?;
        if demande.is_some_and(|d| (d != 0) == m.de_moi) {
            return Ok(false);
        }
        let aad = format!("mp|{}|{}", m.conversation, m.id);
        let s = sceller(self.cle, &aad, m.texte.as_bytes())?;
        let n = self.c.execute(
            "INSERT OR IGNORE INTO mp_messages (conversation, id, de_moi, appareil, cree_le, corps) VALUES (?1,?2,?3,?4,?5,?6)",
            params![m.conversation, m.id, m.de_moi as i64, m.appareil, m.cree_le, s],
        )?;
        if n == 1 {
            if let Some(p) = &m.secret {
                let json = serde_json::to_vec(p)?;
                let sp = sceller(self.cle, &format!("mp-piece|{}|{}", m.conversation, m.id), &json)?;
                self.c.execute("INSERT OR REPLACE INTO mp_pieces (conversation, id, piece) VALUES (?1,?2,?3)", params![m.conversation, m.id, sp])?;
            }
            if let Some(e) = m.expire_le {
                self.c.execute("INSERT OR REPLACE INTO mp_ephemeres (conversation, id, expire_le) VALUES (?1,?2,?3)", params![m.conversation, m.id, e])?;
            }
        }
        Ok(n == 1)
    }

    /// Efface un message à la demande de `de_moi` (moi, ou l'autre personne). Seul l'auteur d'un message peut l'effacer.
    pub fn supprimer_message(&self, conversation: &str, id: &str, de_moi: bool, maintenant: i64) -> Res<Suppression> {
        let ligne: Option<i64> = self
            .c
            .query_row("SELECT de_moi FROM mp_messages WHERE conversation = ?1 AND id = ?2", params![conversation, id], |r| r.get(0))
            .optional()?;
        match ligne {
            Some(auteur) if (auteur != 0) != de_moi => Ok(Suppression::Refusee),
            Some(_) => {
                let piece = self.piece_de(conversation, id)?;
                for t in ["mp_messages", "mp_pieces", "mp_fichiers_locaux", "mp_ephemeres"] {
                    self.c.execute(&format!("DELETE FROM {t} WHERE conversation = ?1 AND id = ?2"), params![conversation, id])?;
                }
                self.c.execute(
                    "INSERT OR REPLACE INTO mp_supprimes (conversation, id, de_moi, le) VALUES (?1,?2,?3,?4)",
                    params![conversation, id, de_moi as i64, maintenant],
                )?;
                self.c.execute("DELETE FROM mp_supprimes WHERE le < ?1", [maintenant - 100 * 86_400_000])?;
                Ok(Suppression::Faite(piece))
            }
            None => {
                self.c.execute(
                    "INSERT OR REPLACE INTO mp_supprimes (conversation, id, de_moi, le) VALUES (?1,?2,?3,?4)",
                    params![conversation, id, de_moi as i64, maintenant],
                )?;
                Ok(Suppression::EnAttente)
            }
        }
    }

    /// Le message est-il de moi ? (`None` : il n'existe pas.)
    pub fn message_de_moi(&self, conversation: &str, id: &str) -> Res<Option<bool>> {
        Ok(self
            .c
            .query_row("SELECT de_moi FROM mp_messages WHERE conversation = ?1 AND id = ?2", params![conversation, id], |r| r.get::<_, i64>(0))
            .optional()?
            .map(|v| v != 0))
    }

    /// Le fichier joint à un message, avec sa clé.
    pub fn piece_de(&self, conversation: &str, id: &str) -> Res<Option<PieceMp>> {
        let b: Option<Vec<u8>> = self
            .c
            .query_row("SELECT piece FROM mp_pieces WHERE conversation = ?1 AND id = ?2", params![conversation, id], |r| r.get(0))
            .optional()?;
        b.map(|b| {
            let clair = ouvrir_scelle(self.cle, &format!("mp-piece|{conversation}|{id}"), &b)?;
            Ok(serde_json::from_slice(&clair)?)
        })
        .transpose()
    }

    pub fn fichier_local(&self, conversation: &str, id: &str) -> Res<Option<Vec<u8>>> {
        let b: Option<Vec<u8>> = self
            .c
            .query_row("SELECT donnees FROM mp_fichiers_locaux WHERE conversation = ?1 AND id = ?2", params![conversation, id], |r| r.get(0))
            .optional()?;
        b.map(|b| ouvrir_scelle(self.cle, &format!("mp-fichier|{conversation}|{id}"), &b)).transpose()
    }

    pub fn garder_fichier_local(&self, conversation: &str, id: &str, octets: &[u8]) -> Res<()> {
        // Seulement pour un message qui existe encore (un message effacé entre-temps ne laisse rien derrière lui).
        if self.message_de_moi(conversation, id)?.is_none() {
            return Ok(());
        }
        let s = sceller(self.cle, &format!("mp-fichier|{conversation}|{id}"), octets)?;
        self.c.execute("INSERT OR REPLACE INTO mp_fichiers_locaux (conversation, id, donnees) VALUES (?1,?2,?3)", params![conversation, id, s])?;
        Ok(())
    }

    /// Messages d'une conversation, du plus ancien au plus récent (les `limite` derniers).
    pub fn conversation(&self, peer: &str, limite: u32) -> Res<Vec<MessagePrive>> {
        self.lire_conversation(peer, i64::from(limite.clamp(1, 5000)))
    }

    /// La conversation entière (export des données).
    pub fn conversation_complete(&self, peer: &str) -> Res<Vec<MessagePrive>> {
        self.lire_conversation(peer, i64::MAX)
    }

    fn lire_conversation(&self, peer: &str, limite: i64) -> Res<Vec<MessagePrive>> {
        let mut st = self.c.prepare_cached(
            "SELECT m.id, m.de_moi, m.appareil, m.cree_le, m.corps, p.piece, e.expire_le FROM
               (SELECT * FROM mp_messages WHERE conversation = ?1 ORDER BY cree_le DESC, id DESC LIMIT ?2) m
             LEFT JOIN mp_pieces p ON p.conversation = m.conversation AND p.id = m.id
             LEFT JOIN mp_ephemeres e ON e.conversation = m.conversation AND e.id = m.id
             ORDER BY m.cree_le, m.id",
        )?;
        let lignes = st
            .query_map(params![peer, limite], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, Vec<u8>>(4)?,
                    r.get::<_, Option<Vec<u8>>>(5)?,
                    r.get::<_, Option<i64>>(6)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        lignes
            .into_iter()
            .map(|(id, moi, appareil, cree_le, corps, piece, expire)| self.message_depuis(peer, id, moi != 0, appareil, cree_le, &corps, piece.as_deref(), expire))
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn message_depuis(&self, peer: &str, id: String, de_moi: bool, appareil: String, cree_le: i64, corps: &[u8], piece: Option<&[u8]>, expire_le: Option<i64>) -> Res<MessagePrive> {
        let texte = String::from_utf8(ouvrir_scelle(self.cle, &format!("mp|{peer}|{id}"), corps)?)
            .map_err(|_| Erreur::Stockage("message illisible".into()))?;
        let secret: Option<PieceMp> = piece
            .map(|b| -> Res<PieceMp> { Ok(serde_json::from_slice(&ouvrir_scelle(self.cle, &format!("mp-piece|{peer}|{id}"), b)?)?) })
            .transpose()?;
        Ok(MessagePrive { id, conversation: peer.to_string(), de_moi, appareil, cree_le, texte, piece: secret.as_ref().map(PieceVue::from), secret, expire_le })
    }

    /// Cherche dans tous les messages privés (ou dans ceux d'une seule conversation), du plus récent au plus ancien.
    /// Tous les mots demandés doivent y figurer, sans tenir compte des majuscules ni des accents ; le nom d'un
    /// fichier joint compte aussi. Les messages sont déchiffrés un par un : rien n'est jamais écrit en clair.
    pub fn chercher(&self, mots: &[String], avec: Option<&str>, depuis: i64, limite: usize) -> Res<Vec<MessagePrive>> {
        let mut st = self.c.prepare_cached(
            "SELECT m.conversation, m.id, m.de_moi, m.appareil, m.cree_le, m.corps, p.piece, e.expire_le
             FROM mp_messages m LEFT JOIN mp_pieces p ON p.conversation = m.conversation AND p.id = m.id
             LEFT JOIN mp_ephemeres e ON e.conversation = m.conversation AND e.id = m.id
             WHERE (?1 IS NULL OR m.conversation = ?1) AND m.cree_le >= ?2
             ORDER BY m.cree_le DESC, m.id DESC",
        )?;
        let mut lignes = st.query(params![avec, depuis])?;
        let mut trouves = vec![];
        while let Some(r) = lignes.next()? {
            let ligne: LigneMessage = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?);
            let (conv, id, moi, appareil, cree_le, corps, piece, expire) = ligne;
            let m = self.message_depuis(&conv, id, moi != 0, appareil, cree_le, &corps, piece.as_deref(), expire)?;
            let meule = simplifier(&format!("{} {}", m.texte, m.piece.as_ref().map(|p| p.nom.as_str()).unwrap_or("")));
            if mots.iter().all(|mot| meule.contains(mot.as_str())) {
                trouves.push(m);
                if trouves.len() >= limite {
                    break;
                }
            }
        }
        Ok(trouves)
    }

    /// Efface les messages éphémères arrivés à échéance. Renvoie ce qui a été effacé (avec le fichier joint, à retirer du serveur).
    pub fn purger_expires(&self, maintenant: i64) -> Res<Vec<(String, String, Option<PieceMp>)>> {
        let mut st = self.c.prepare_cached("SELECT conversation, id FROM mp_ephemeres WHERE expire_le <= ?1 ORDER BY expire_le LIMIT 500")?;
        let dus = st.query_map([maintenant], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        drop(st);
        let mut faits = vec![];
        for (conv, id) in dus {
            match self.message_de_moi(&conv, &id)? {
                Some(de_moi) => {
                    if let Suppression::Faite(piece) = self.supprimer_message(&conv, &id, de_moi, maintenant)? {
                        faits.push((conv, id, piece));
                    }
                }
                // Plus de message : il ne reste que sa ligne d'échéance.
                None => {
                    self.c.execute("DELETE FROM mp_ephemeres WHERE conversation = ?1 AND id = ?2", params![conv, id])?;
                }
            }
        }
        Ok(faits)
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
            o.ajouter_message(&MessagePrive::texte_seul("m1", "c", true, "a", 1, "bonjour secret"))?;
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
            let m = |id: &str, t: i64| MessagePrive::texte_seul(id, "bob", false, "a", t, &format!("t{t}"));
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
