//! Base de données SQLite.
//!
//! Règle d'or : AUCUNE donnée venant d'un utilisateur n'est jamais collée dans le texte
//! d'une requête SQL. Elles passent toutes par des paramètres (`?1`, `?2`…), que SQLite
//! traite comme de simples valeurs, jamais comme du code. Un test (tests/securite_sql.rs)
//! relit le code source pour vérifier que personne n'a dérogé à cette règle.

use rusqlite::Connection;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use crate::erreur::{Erreur, Res};

pub struct Db {
    conn: Mutex<Connection>,
}

const SCHEMA_V1: &str = r#"
CREATE TABLE utilisateurs (
    id                    TEXT PRIMARY KEY,
    pseudo                TEXT NOT NULL,
    pseudo_min            TEXT NOT NULL UNIQUE,
    mdp_hash              TEXT NOT NULL,
    cree_le               INTEGER NOT NULL,
    proprietaire_instance INTEGER NOT NULL DEFAULT 0,
    desactive             INTEGER NOT NULL DEFAULT 0,
    statut                TEXT NOT NULL DEFAULT 'en-ligne',
    statut_texte          TEXT NOT NULL DEFAULT '',
    statut_expire         INTEGER,
    apropos               TEXT NOT NULL DEFAULT ''
);

CREATE TABLE sessions (
    jeton_hash         TEXT PRIMARY KEY,
    utilisateur_id     TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    cree_le            INTEGER NOT NULL,
    derniere_activite  INTEGER NOT NULL,
    expire_le          INTEGER NOT NULL,
    appareil           TEXT NOT NULL DEFAULT ''
);
CREATE INDEX sessions_utilisateur ON sessions(utilisateur_id);

CREATE TABLE invitations_instance (
    code_hash              TEXT PRIMARY KEY,
    cree_par               TEXT,
    cree_le                INTEGER NOT NULL,
    expire_le              INTEGER,
    utilisations_restantes INTEGER NOT NULL
);

CREATE TABLE communautes (
    id              TEXT PRIMARY KEY,
    nom             TEXT NOT NULL,
    proprietaire_id TEXT NOT NULL REFERENCES utilisateurs(id),
    cree_le         INTEGER NOT NULL
);
CREATE INDEX communautes_proprietaire ON communautes(proprietaire_id);

CREATE TABLE roles (
    id             TEXT PRIMARY KEY,
    communaute_id  TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    nom            TEXT NOT NULL,
    couleur        TEXT NOT NULL DEFAULT '',
    position       INTEGER NOT NULL,
    permissions    INTEGER NOT NULL,
    defaut         INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX roles_communaute ON roles(communaute_id);

CREATE TABLE membres (
    communaute_id    TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    utilisateur_id   TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    surnom           TEXT,
    rejoint_le       INTEGER NOT NULL,
    sourdine_jusqua  INTEGER,
    PRIMARY KEY (communaute_id, utilisateur_id)
);
CREATE INDEX membres_utilisateur ON membres(utilisateur_id);

CREATE TABLE membre_roles (
    communaute_id   TEXT NOT NULL,
    utilisateur_id  TEXT NOT NULL,
    role_id         TEXT NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    PRIMARY KEY (communaute_id, utilisateur_id, role_id),
    FOREIGN KEY (communaute_id, utilisateur_id) REFERENCES membres(communaute_id, utilisateur_id) ON DELETE CASCADE
);

CREATE TABLE salons (
    id             TEXT PRIMARY KEY,
    communaute_id  TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    nom            TEXT NOT NULL,
    genre          TEXT NOT NULL CHECK (genre IN ('texte','vocal')),
    sujet          TEXT NOT NULL DEFAULT '',
    position       INTEGER NOT NULL DEFAULT 0,
    mode_lent_s    INTEGER NOT NULL DEFAULT 0,
    cree_le        INTEGER NOT NULL
);
CREATE INDEX salons_communaute ON salons(communaute_id);

CREATE TABLE salon_droits (
    salon_id    TEXT NOT NULL REFERENCES salons(id) ON DELETE CASCADE,
    cible_type  TEXT NOT NULL CHECK (cible_type IN ('role','membre')),
    cible_id    TEXT NOT NULL,
    autoriser   INTEGER NOT NULL,
    refuser     INTEGER NOT NULL,
    PRIMARY KEY (salon_id, cible_type, cible_id)
);

CREATE TABLE messages (
    id                TEXT PRIMARY KEY,
    salon_id          TEXT NOT NULL REFERENCES salons(id) ON DELETE CASCADE,
    auteur_id         TEXT REFERENCES utilisateurs(id) ON DELETE SET NULL,
    nonce             BLOB NOT NULL,
    chiffre           BLOB NOT NULL,
    cree_le           INTEGER NOT NULL,
    modifie_le        INTEGER,
    reponse_a         TEXT,
    fil_de            TEXT,
    aussi_dans_salon  INTEGER NOT NULL DEFAULT 0,
    nonce_client      TEXT
);
CREATE INDEX messages_salon ON messages(salon_id, id);
CREATE INDEX messages_fil   ON messages(fil_de, id);
CREATE INDEX messages_auteur ON messages(auteur_id);
CREATE UNIQUE INDEX messages_doublon ON messages(auteur_id, nonce_client) WHERE nonce_client IS NOT NULL;

CREATE TABLE reactions (
    message_id      TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    utilisateur_id  TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    emoji           TEXT NOT NULL,
    cree_le         INTEGER NOT NULL,
    PRIMARY KEY (message_id, utilisateur_id, emoji)
);

-- Le code d'invitation n'est JAMAIS stocké en clair : on garde son empreinte (pour retrouver
-- l'invitation) et le code chiffré avec la clé du serveur (pour que les gestionnaires puissent
-- le revoir). Quelqu'un qui copierait seulement la base ne pourrait rejoindre aucune communauté.
CREATE TABLE invitations (
    code_hash         TEXT PRIMARY KEY,
    code_nonce        BLOB NOT NULL,
    code_chiffre      BLOB NOT NULL,
    communaute_id     TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    cree_par          TEXT REFERENCES utilisateurs(id) ON DELETE SET NULL,
    cree_le           INTEGER NOT NULL,
    expire_le         INTEGER,
    utilisations_max  INTEGER,
    utilisations      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX invitations_communaute ON invitations(communaute_id);

CREATE TABLE bannis (
    communaute_id   TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    utilisateur_id  TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    raison          TEXT NOT NULL DEFAULT '',
    par             TEXT,
    cree_le         INTEGER NOT NULL,
    PRIMARY KEY (communaute_id, utilisateur_id)
);

CREATE TABLE journal (
    id             TEXT PRIMARY KEY,
    communaute_id  TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    acteur_id      TEXT REFERENCES utilisateurs(id) ON DELETE SET NULL,
    action         TEXT NOT NULL,
    cible_id       TEXT,
    details        TEXT NOT NULL DEFAULT '',
    cree_le        INTEGER NOT NULL
);
CREATE INDEX journal_communaute ON journal(communaute_id, id);

CREATE TABLE bloques (
    utilisateur_id  TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    bloque_id       TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    PRIMARY KEY (utilisateur_id, bloque_id)
);

CREATE TABLE appareils (
    utilisateur_id          TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    appareil_id             TEXT NOT NULL,
    cle_identite            TEXT NOT NULL,
    cle_signature           TEXT NOT NULL,
    signature               TEXT NOT NULL,
    cle_secours             TEXT,
    cle_secours_id          TEXT,
    cle_secours_signature   TEXT,
    cree_le                 INTEGER NOT NULL,
    PRIMARY KEY (utilisateur_id, appareil_id)
);

CREATE TABLE cles_uniques (
    utilisateur_id  TEXT NOT NULL,
    appareil_id     TEXT NOT NULL,
    cle_id          TEXT NOT NULL,
    cle             TEXT NOT NULL,
    signature       TEXT NOT NULL,
    PRIMARY KEY (utilisateur_id, appareil_id, cle_id),
    FOREIGN KEY (utilisateur_id, appareil_id) REFERENCES appareils(utilisateur_id, appareil_id) ON DELETE CASCADE
);

CREATE TABLE mp_boite (
    id              TEXT PRIMARY KEY,
    de_utilisateur  TEXT NOT NULL,
    de_appareil     TEXT NOT NULL,
    a_utilisateur   TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    a_appareil      TEXT NOT NULL,
    genre           INTEGER NOT NULL,
    corps           TEXT NOT NULL,
    cree_le         INTEGER NOT NULL
);
CREATE INDEX mp_boite_dest ON mp_boite(a_utilisateur, a_appareil, id);
"#;

/// Version 2 : RGPD (politique acceptée, âge, code de secours), règles de communauté,
/// signalements et fichiers.
const SCHEMA_V2: &str = r#"
ALTER TABLE utilisateurs ADD COLUMN politique_version     INTEGER NOT NULL DEFAULT 0;
ALTER TABLE utilisateurs ADD COLUMN politique_acceptee_le INTEGER;
ALTER TABLE utilisateurs ADD COLUMN age_confirme_le       INTEGER;
ALTER TABLE utilisateurs ADD COLUMN code_secours_hash     TEXT;
ALTER TABLE utilisateurs ADD COLUMN code_secours_le       INTEGER;

ALTER TABLE communautes ADD COLUMN regles         TEXT    NOT NULL DEFAULT '';
ALTER TABLE communautes ADD COLUMN regles_version INTEGER NOT NULL DEFAULT 0;
ALTER TABLE membres     ADD COLUMN regles_acceptees INTEGER NOT NULL DEFAULT 0;

-- Un signalement renvoie vers le message : si le message disparaît, le signalement aussi
-- (on ne garde pas de copie du texte, c'est la règle de minimisation).
CREATE TABLE signalements (
    id             TEXT PRIMARY KEY,
    communaute_id  TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    salon_id       TEXT NOT NULL REFERENCES salons(id) ON DELETE CASCADE,
    message_id     TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    signale_par    TEXT REFERENCES utilisateurs(id) ON DELETE SET NULL,
    motif          TEXT NOT NULL,
    details        TEXT NOT NULL DEFAULT '',
    cree_le        INTEGER NOT NULL,
    traite_par     TEXT REFERENCES utilisateurs(id) ON DELETE SET NULL,
    traite_le      INTEGER,
    decision       TEXT
);
CREATE INDEX signalements_communaute ON signalements(communaute_id, traite_le, cree_le);
CREATE UNIQUE INDEX signalements_unique ON signalements(message_id, signale_par) WHERE signale_par IS NOT NULL;

-- Fichiers : chiffrés avec la clé du serveur, comme les messages. `message_id` reste vide tant que le
-- fichier n'est pas attaché à un message (il est alors effacé au bout d'une heure).
CREATE TABLE fichiers (
    id          TEXT PRIMARY KEY,
    salon_id    TEXT NOT NULL REFERENCES salons(id) ON DELETE CASCADE,
    auteur_id   TEXT REFERENCES utilisateurs(id) ON DELETE SET NULL,
    message_id  TEXT REFERENCES messages(id) ON DELETE CASCADE,
    nom         TEXT NOT NULL,
    genre       TEXT NOT NULL,
    taille      INTEGER NOT NULL,
    nonce       BLOB NOT NULL,
    chiffre     BLOB NOT NULL,
    cree_le     INTEGER NOT NULL
);
CREATE INDEX fichiers_message ON fichiers(message_id);
CREATE INDEX fichiers_auteur ON fichiers(auteur_id);
"#;

/// Version 3 : photos de profil et bannières, contacts, invitations à une personne précise, bots,
/// communauté officielle, description et rôle d'arrivée.
const SCHEMA_V3: &str = r#"
ALTER TABLE utilisateurs ADD COLUMN est_bot          INTEGER NOT NULL DEFAULT 0;
-- Versions des images : positive = l'image existe, négative = retirée (on garde le compteur pour que
-- deux images successives n'aient jamais la même version, donc jamais la même entrée de cache).
ALTER TABLE utilisateurs ADD COLUMN avatar_version   INTEGER NOT NULL DEFAULT 0;
ALTER TABLE utilisateurs ADD COLUMN banniere_version INTEGER NOT NULL DEFAULT 0;
ALTER TABLE utilisateurs ADD COLUMN couleur          TEXT    NOT NULL DEFAULT '';

ALTER TABLE communautes ADD COLUMN officielle      INTEGER NOT NULL DEFAULT 0;
ALTER TABLE communautes ADD COLUMN description     TEXT    NOT NULL DEFAULT '';
ALTER TABLE communautes ADD COLUMN icone_version   INTEGER NOT NULL DEFAULT 0;
ALTER TABLE communautes ADD COLUMN role_arrivee_id TEXT REFERENCES roles(id) ON DELETE SET NULL;
CREATE UNIQUE INDEX communaute_officielle_unique ON communautes(officielle) WHERE officielle = 1;

-- Les images de profil et d'icône : chiffrées avec la clé du serveur, comme les fichiers.
CREATE TABLE images (
    id              TEXT PRIMARY KEY,
    utilisateur_id  TEXT REFERENCES utilisateurs(id) ON DELETE CASCADE,
    communaute_id   TEXT REFERENCES communautes(id) ON DELETE CASCADE,
    genre           TEXT NOT NULL CHECK (genre IN ('avatar','banniere','icone')),
    mime            TEXT NOT NULL,
    taille          INTEGER NOT NULL,
    nonce           BLOB NOT NULL,
    chiffre         BLOB NOT NULL,
    version         INTEGER NOT NULL,
    cree_le         INTEGER NOT NULL,
    CHECK ((utilisateur_id IS NULL) <> (communaute_id IS NULL))
);
CREATE UNIQUE INDEX images_utilisateur ON images(utilisateur_id, genre) WHERE utilisateur_id IS NOT NULL;
CREATE UNIQUE INDEX images_communaute  ON images(communaute_id, genre)  WHERE communaute_id  IS NOT NULL;

-- Les bots sont des comptes automatiques rattachés à UNE communauté. Un bot est une ligne de
-- `utilisateurs` (est_bot = 1, sans mot de passe utilisable) : toutes les règles de droits s'y appliquent.
CREATE TABLE bots (
    utilisateur_id  TEXT PRIMARY KEY REFERENCES utilisateurs(id) ON DELETE CASCADE,
    communaute_id   TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    cree_par        TEXT REFERENCES utilisateurs(id) ON DELETE SET NULL,
    description     TEXT NOT NULL DEFAULT '',
    cree_le         INTEGER NOT NULL
);
CREATE INDEX bots_communaute ON bots(communaute_id);

-- Contacts : une ligne par paire (a_id < b_id). Il faut qu'une demande soit acceptée pour devenir contacts.
CREATE TABLE contacts (
    a_id     TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    b_id     TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    cree_le  INTEGER NOT NULL,
    PRIMARY KEY (a_id, b_id),
    CHECK (a_id < b_id)
);
CREATE INDEX contacts_b ON contacts(b_id);

CREATE TABLE demandes_contact (
    de_id    TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    a_id     TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    cree_le  INTEGER NOT NULL,
    PRIMARY KEY (de_id, a_id),
    CHECK (de_id <> a_id)
);
CREATE INDEX demandes_contact_a ON demandes_contact(a_id);

-- Invitations à une communauté adressées à une personne précise.
CREATE TABLE invitations_directes (
    id             TEXT PRIMARY KEY,
    communaute_id  TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    de_id          TEXT REFERENCES utilisateurs(id) ON DELETE SET NULL,
    a_id           TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    cree_le        INTEGER NOT NULL,
    UNIQUE (communaute_id, a_id)
);
CREATE INDEX invitations_directes_a ON invitations_directes(a_id);

-- Les deux nouveaux droits (joindre des fichiers, changer son surnom) sont donnés aux rôles « tout le monde » existants.
UPDATE roles SET permissions = permissions | (1 << 19) | (1 << 20) WHERE defaut = 1;
"#;

/// Version actuelle du schéma.
/// Version 4 : fichiers des messages privés. Le serveur ne garde que des octets chiffrés PAR L'APPLICATION de
/// l'expéditeur (la clé voyage dans le message privé chiffré de bout en bout) : il ne peut pas les lire.
const SCHEMA_V4: &str = r#"
CREATE TABLE mp_fichiers (
    id        TEXT PRIMARY KEY,
    de_id     TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    a_id      TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    taille    INTEGER NOT NULL,
    contenu   BLOB NOT NULL,
    cree_le   INTEGER NOT NULL
);
CREATE INDEX mp_fichiers_de ON mp_fichiers(de_id);
CREATE INDEX mp_fichiers_a ON mp_fichiers(a_id);
CREATE INDEX mp_fichiers_age ON mp_fichiers(cree_le);
"#;


/// Version 5 (Concord 0.5.0) : bots importables et vérifiés, bots intégrés, sondages, messages programmés,
/// événements, rôles automatiques, accueil guidé, émojis de communauté.
const SCHEMA_V5: &str = r#"
ALTER TABLE bots ADD COLUMN origine       TEXT NOT NULL DEFAULT 'manuel';
ALTER TABLE bots ADD COLUMN verifie       INTEGER NOT NULL DEFAULT 0;
ALTER TABLE bots ADD COLUMN suspendu      INTEGER NOT NULL DEFAULT 0;
ALTER TABLE bots ADD COLUMN droits_max    INTEGER;
ALTER TABLE bots ADD COLUMN hotes         TEXT NOT NULL DEFAULT '[]';
ALTER TABLE bots ADD COLUMN type_integre  TEXT;
ALTER TABLE bots ADD COLUMN config        TEXT NOT NULL DEFAULT '{}';
ALTER TABLE bots ADD COLUMN empreinte     TEXT;
ALTER TABLE bots ADD COLUMN version       TEXT;
ALTER TABLE bots ADD COLUMN auteur        TEXT;

-- Une demande d'import : le manifeste, l'analyse faite par le serveur, et la décision d'une personne.
CREATE TABLE bots_imports (
    id             TEXT PRIMARY KEY,
    communaute_id  TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    demande_par    TEXT REFERENCES utilisateurs(id) ON DELETE SET NULL,
    manifeste      TEXT NOT NULL,
    empreinte      TEXT NOT NULL,
    analyse        TEXT NOT NULL,
    risque         TEXT NOT NULL,
    statut         TEXT NOT NULL DEFAULT 'en_attente' CHECK (statut IN ('en_attente','approuve','refuse')),
    cree_le        INTEGER NOT NULL,
    decide_par     TEXT REFERENCES utilisateurs(id) ON DELETE SET NULL,
    decide_le      INTEGER
);
CREATE INDEX bots_imports_communaute ON bots_imports(communaute_id, statut);

-- Listes tenues par la personne qui gère le serveur : manifestes vérifiés, manifestes interdits.
CREATE TABLE bots_verifies (
    empreinte  TEXT PRIMARY KEY,
    nom        TEXT NOT NULL DEFAULT '',
    note       TEXT NOT NULL DEFAULT '',
    ajoute_le  INTEGER NOT NULL
);
CREATE TABLE bots_bloques (
    empreinte  TEXT PRIMARY KEY,
    nom        TEXT NOT NULL DEFAULT '',
    note       TEXT NOT NULL DEFAULT '',
    ajoute_le  INTEGER NOT NULL
);

CREATE TABLE sondages (
    id          TEXT PRIMARY KEY,
    message_id  TEXT NOT NULL UNIQUE REFERENCES messages(id) ON DELETE CASCADE,
    question    TEXT NOT NULL,
    multiple    INTEGER NOT NULL DEFAULT 0,
    ferme_le    INTEGER,
    clos        INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE sondage_options (
    id          TEXT PRIMARY KEY,
    sondage_id  TEXT NOT NULL REFERENCES sondages(id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    texte       TEXT NOT NULL
);
CREATE INDEX sondage_options_sondage ON sondage_options(sondage_id, position);
CREATE TABLE sondage_votes (
    option_id       TEXT NOT NULL REFERENCES sondage_options(id) ON DELETE CASCADE,
    sondage_id      TEXT NOT NULL REFERENCES sondages(id) ON DELETE CASCADE,
    utilisateur_id  TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    cree_le         INTEGER NOT NULL,
    PRIMARY KEY (option_id, utilisateur_id)
);
CREATE INDEX sondage_votes_sondage ON sondage_votes(sondage_id);

CREATE TABLE messages_programmes (
    id         TEXT PRIMARY KEY,
    auteur_id  TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    salon_id   TEXT NOT NULL REFERENCES salons(id) ON DELETE CASCADE,
    texte      TEXT NOT NULL,
    envoi_le   INTEGER NOT NULL,
    cree_le    INTEGER NOT NULL
);
CREATE INDEX messages_programmes_envoi ON messages_programmes(envoi_le);
CREATE INDEX messages_programmes_auteur ON messages_programmes(auteur_id);

CREATE TABLE evenements (
    id             TEXT PRIMARY KEY,
    communaute_id  TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    salon_id       TEXT REFERENCES salons(id) ON DELETE SET NULL,
    titre          TEXT NOT NULL,
    description    TEXT NOT NULL DEFAULT '',
    debut          INTEGER NOT NULL,
    fin            INTEGER,
    cree_par       TEXT REFERENCES utilisateurs(id) ON DELETE SET NULL,
    cree_le        INTEGER NOT NULL,
    rappel_envoye  INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX evenements_communaute ON evenements(communaute_id, debut);
CREATE TABLE evenement_reponses (
    evenement_id    TEXT NOT NULL REFERENCES evenements(id) ON DELETE CASCADE,
    utilisateur_id  TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    reponse         TEXT NOT NULL CHECK (reponse IN ('oui','peut-etre','non')),
    PRIMARY KEY (evenement_id, utilisateur_id)
);

CREATE TABLE regles_roles (
    id             TEXT PRIMARY KEY,
    communaute_id  TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    role_id        TEXT NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    genre          TEXT NOT NULL CHECK (genre IN ('anciennete_jours','messages','nouveau_jours')),
    seuil          INTEGER NOT NULL,
    cree_le        INTEGER NOT NULL
);
CREATE INDEX regles_roles_communaute ON regles_roles(communaute_id);

ALTER TABLE communautes ADD COLUMN accueil_question TEXT NOT NULL DEFAULT '';
ALTER TABLE membres ADD COLUMN accueil_fait INTEGER NOT NULL DEFAULT 0;
UPDATE membres SET accueil_fait = 1;
CREATE TABLE accueil_choix (
    id             TEXT PRIMARY KEY,
    communaute_id  TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    position       INTEGER NOT NULL,
    libelle        TEXT NOT NULL,
    role_id        TEXT REFERENCES roles(id) ON DELETE SET NULL
);
CREATE INDEX accueil_choix_communaute ON accueil_choix(communaute_id, position);

CREATE TABLE emojis_perso (
    id             TEXT PRIMARY KEY,
    communaute_id  TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    nom            TEXT NOT NULL,
    genre          TEXT NOT NULL,
    contenu        BLOB NOT NULL,
    cree_par       TEXT REFERENCES utilisateurs(id) ON DELETE SET NULL,
    cree_le        INTEGER NOT NULL,
    UNIQUE (communaute_id, nom)
);

-- Rappels demandés au bot intégré « Rappels » (/rappel 10m texte).
CREATE TABLE rappels (
    id             TEXT PRIMARY KEY,
    communaute_id  TEXT NOT NULL REFERENCES communautes(id) ON DELETE CASCADE,
    salon_id       TEXT NOT NULL REFERENCES salons(id) ON DELETE CASCADE,
    utilisateur_id TEXT NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    texte          TEXT NOT NULL,
    echeance       INTEGER NOT NULL,
    cree_le        INTEGER NOT NULL
);
CREATE INDEX rappels_echeance ON rappels(echeance);
CREATE INDEX rappels_utilisateur ON rappels(utilisateur_id);
"#;

const VERSION_SCHEMA: i64 = 5;

impl Db {
    /// Ouvre (ou crée) la base. `chemin` = `None` pour une base en mémoire (tests).
    pub fn ouvrir(chemin: Option<&Path>) -> Result<Db, String> {
        let conn = match chemin {
            Some(p) => {
                // Crée le fichier avec des droits privés AVANT que SQLite ne l'ouvre.
                #[cfg(unix)]
                if !p.exists() {
                    use std::os::unix::fs::OpenOptionsExt;
                    std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .mode(0o600)
                        .open(p)
                        .map_err(|e| format!("création de la base : {e}"))?;
                }
                Connection::open(p).map_err(|e| format!("ouverture de la base : {e}"))?
            }
            None => Connection::open_in_memory().map_err(|e| format!("base en mémoire : {e}"))?,
        };
        // WAL : lectures et écritures ne se bloquent pas. foreign_keys : SQLite ne vérifie
        // les liens entre tables que si on le demande. secure_delete : efface vraiment
        // les contenus supprimés. trusted_schema OFF : un schéma piégé ne peut pas exécuter de code.
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;
             PRAGMA synchronous = NORMAL;
             PRAGMA secure_delete = ON;
             PRAGMA trusted_schema = OFF;
             PRAGMA cell_size_check = ON;",
        )
        .map_err(|e| format!("réglages de la base : {e}"))?;
        let db = Db { conn: Mutex::new(conn) };
        db.migrer()?;
        Ok(db)
    }

    fn migrer(&self) -> Result<(), String> {
        let c = self.verrou();
        let version: i64 = c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|e| format!("version de la base : {e}"))?;
        if version > VERSION_SCHEMA {
            return Err(format!("Cette base (v{version}) est plus récente que ce serveur (v{VERSION_SCHEMA})."));
        }
        if version < 1 {
            c.execute_batch(&format!("BEGIN; {SCHEMA_V1} PRAGMA user_version = 1; COMMIT;"))
                .map_err(|e| format!("création des tables : {e}"))?;
        }
        if version < 2 {
            c.execute_batch(&format!("BEGIN; {SCHEMA_V2} PRAGMA user_version = 2; COMMIT;"))
                .map_err(|e| format!("mise à jour de la base (v2) : {e}"))?;
        }
        if version < 3 {
            c.execute_batch(&format!("BEGIN; {SCHEMA_V3} PRAGMA user_version = 3; COMMIT;"))
                .map_err(|e| format!("mise à jour de la base (v3) : {e}"))?;
        }
        if version < 4 {
            c.execute_batch(&format!("BEGIN; {SCHEMA_V4} PRAGMA user_version = 4; COMMIT;"))
                .map_err(|e| format!("mise à jour de la base (v4) : {e}"))?;
        }
        if version < 5 {
            c.execute_batch(&format!("BEGIN; {SCHEMA_V5} PRAGMA user_version = 5; COMMIT;"))
                .map_err(|e| format!("mise à jour de la base (v5) : {e}"))?;
        }
        Ok(())
    }

    fn verrou(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Exécute `f` avec la connexion. À ne JAMAIS appeler en gardant la connexion
    /// pendant un `.await` : `f` est une fonction ordinaire, donc le compilateur l'interdit.
    pub fn avec<T>(&self, f: impl FnOnce(&mut Connection) -> Res<T>) -> Res<T> {
        let mut c = self.verrou();
        f(&mut c)
    }

    /// Pareil, dans une transaction : tout réussit ou rien n'est enregistré.
    pub fn transaction<T>(&self, f: impl FnOnce(&rusqlite::Transaction<'_>) -> Res<T>) -> Res<T> {
        let mut c = self.verrou();
        let tx = c.transaction().map_err(Erreur::from)?;
        let r = f(&tx)?;
        tx.commit().map_err(Erreur::from)?;
        Ok(r)
    }

    /// Copie complète et cohérente de la base dans `destination` (droits 0600).
    pub fn sauvegarder(&self, destination: &Path) -> Result<(), String> {
        if destination.exists() {
            return Err("Le fichier de destination existe déjà.".into());
        }
        let c = self.verrou();
        let d = destination.to_str().ok_or("chemin invalide")?;
        c.execute("VACUUM INTO ?1", [d]).map_err(|e| format!("sauvegarde : {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(destination, std::fs::Permissions::from_mode(0o600))
                .map_err(|e| format!("droits de la sauvegarde : {e}"))?;
        }
        Ok(())
    }
}

/// `?,?,?` pour une liste de `n` valeurs. Ne contient aucune donnée utilisateur.
pub fn marques(n: usize) -> String {
    vec!["?"; n].join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_schema_se_cree_et_les_liens_sont_verifies() {
        let db = Db::ouvrir(None).unwrap();
        db.avec(|c| {
            let fk: i64 = c.query_row("PRAGMA foreign_keys", [], |r| r.get(0)).unwrap();
            assert_eq!(fk, 1);
            let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
            assert_eq!(v, VERSION_SCHEMA);
            // un salon sans communauté doit être refusé
            let r = c.execute(
                "INSERT INTO salons (id, communaute_id, nom, genre, cree_le) VALUES ('s','inexistante','x','texte',0)",
                [],
            );
            assert!(r.is_err());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn reouvrir_ne_refait_pas_la_migration() {
        let d = std::env::temp_dir().join(format!("concord-test-db-{}", crate::util::nouvel_id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("t.db");
        Db::ouvrir(Some(&f)).unwrap();
        Db::ouvrir(Some(&f)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn une_base_de_version_1_passe_en_version_2_sans_rien_perdre() {
        let d = std::env::temp_dir().join(format!("concord-test-mig-{}", crate::util::nouvel_id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("v1.db");
        {
            // Une base telle que l'ancienne version du serveur la créait.
            let c = Connection::open(&f).unwrap();
            c.execute_batch(&format!("BEGIN; {SCHEMA_V1} PRAGMA user_version = 1; COMMIT;")).unwrap();
            c.execute(
                "INSERT INTO utilisateurs (id, pseudo, pseudo_min, mdp_hash, cree_le) VALUES ('u1','Alice','alice','h',1)",
                [],
            )
            .unwrap();
            c.execute("INSERT INTO communautes (id, nom, proprietaire_id, cree_le) VALUES ('c1','Maison','u1',1)", []).unwrap();
        }
        let db = Db::ouvrir(Some(&f)).unwrap();
        db.avec(|c| {
            let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
            assert_eq!(v, VERSION_SCHEMA);
            // Le compte existe toujours ; il n'a PAS accepté la politique (version 0) : l'application la lui montrera.
            let (pseudo, pol, code): (String, i64, Option<String>) = c
                .query_row("SELECT pseudo, politique_version, code_secours_hash FROM utilisateurs", [], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .unwrap();
            assert_eq!((pseudo.as_str(), pol, code), ("Alice", 0, None));
            let (regles, version): (String, i64) =
                c.query_row("SELECT regles, regles_version FROM communautes", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
            assert_eq!((regles.as_str(), version), ("", 0));
            let n: i64 = c.query_row("SELECT COUNT(*) FROM signalements", [], |r| r.get(0)).unwrap();
            assert_eq!(n, 0);
            let n: i64 = c.query_row("SELECT COUNT(*) FROM fichiers", [], |r| r.get(0)).unwrap();
            assert_eq!(n, 0);
            Ok(())
        })
        .unwrap();
        drop(db);
        // Une base d'une version PLUS récente est refusée (on ne la abîme pas avec un vieux programme).
        {
            let c = Connection::open(&f).unwrap();
            c.execute_batch("PRAGMA user_version = 99;").unwrap();
        }
        assert!(Db::ouvrir(Some(&f)).is_err());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn une_base_de_version_2_passe_en_version_3_et_donne_les_nouveaux_droits() {
        let d = std::env::temp_dir().join(format!("concord-test-mig3-{}", crate::util::nouvel_id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("v2.db");
        {
            let c = Connection::open(&f).unwrap();
            c.execute_batch(&format!("BEGIN; {SCHEMA_V1} PRAGMA user_version = 1; COMMIT; BEGIN; {SCHEMA_V2} PRAGMA user_version = 2; COMMIT;")).unwrap();
            c.execute("INSERT INTO utilisateurs (id, pseudo, pseudo_min, mdp_hash, cree_le) VALUES ('u1','Alice','alice','h',1)", []).unwrap();
            c.execute("INSERT INTO communautes (id, nom, proprietaire_id, cree_le) VALUES ('c1','Maison','u1',1)", []).unwrap();
            // Un rôle « tout le monde » avec les anciens droits, et un rôle ordinaire qu'il ne faut pas toucher.
            c.execute("INSERT INTO roles (id, communaute_id, nom, couleur, position, permissions, defaut) VALUES ('r0','c1','tout le monde','',0,7,1)", []).unwrap();
            c.execute("INSERT INTO roles (id, communaute_id, nom, couleur, position, permissions, defaut) VALUES ('r1','c1','Modo','',1,7,0)", []).unwrap();
        }
        let db = Db::ouvrir(Some(&f)).unwrap();
        db.avec(|c| {
            let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
            assert_eq!(v, VERSION_SCHEMA);
            let nouveaux = (1i64 << 19) | (1i64 << 20);
            let defaut: i64 = c.query_row("SELECT permissions FROM roles WHERE id = 'r0'", [], |r| r.get(0)).unwrap();
            let autre: i64 = c.query_row("SELECT permissions FROM roles WHERE id = 'r1'", [], |r| r.get(0)).unwrap();
            assert_eq!(defaut, 7 | nouveaux);
            assert_eq!(autre, 7);
            let (bot, av, off): (i64, i64, i64) = c
                .query_row(
                    "SELECT u.est_bot, u.avatar_version, (SELECT officielle FROM communautes) FROM utilisateurs u",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert_eq!((bot, av, off), (0, 0, 0));
            // Une seule communauté officielle possible.
            c.execute("INSERT INTO communautes (id, nom, proprietaire_id, cree_le, officielle) VALUES ('c2','A','u1',1,1)", []).unwrap();
            assert!(c.execute("INSERT INTO communautes (id, nom, proprietaire_id, cree_le, officielle) VALUES ('c3','B','u1',1,1)", []).is_err());
            Ok(())
        })
        .unwrap();
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn marques_ok() {
        assert_eq!(marques(3), "?,?,?");
        assert_eq!(marques(1), "?");
    }
}
