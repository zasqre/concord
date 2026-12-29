//! Photos de profil, bannières et icônes de communauté.
//!
//! Règles de prudence (les mêmes que pour les fichiers des salons, en plus strict) :
//! - le contenu est chiffré dans la base avec la clé du serveur ;
//! - le type n'est JAMAIS cru sur parole : seuls PNG, JPEG, GIF et WebP reconnus d'après leurs premiers octets ;
//! - la taille en pixels est lue dans l'en-tête et plafonnée (une image géante ferait ramer les écrans des autres) ;
//! - on voit la photo de quelqu'un seulement si on peut voir son profil.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use concord_protocole::limites::*;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::{params, Connection, OptionalExtension};

use crate::auth::limite;
use crate::erreur::{Erreur, Res};
use crate::etat::E;
use crate::extracteurs::Auth;
use crate::fichiers::detecter_genre;
use crate::lecteurs;
use crate::permissions;
use crate::util::{maintenant_ms, nouvel_id};
use crate::valid;

/// Côté maximal, en pixels (l'application réduit bien avant : 256 pour une photo, 1200 pour une bannière).
pub const COTE_MAX: u32 = 4096;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Genre {
    Avatar,
    Banniere,
    Icone,
}

impl Genre {
    fn nom(self) -> &'static str {
        match self {
            Genre::Avatar => "avatar",
            Genre::Banniere => "banniere",
            Genre::Icone => "icone",
        }
    }
    fn max_octets(self) -> usize {
        match self {
            Genre::Banniere => BANNIERE_MAX_OCTETS,
            _ => AVATAR_MAX_OCTETS,
        }
    }
}

// ───────────────────────────── Lecture de l'en-tête d'une image ─────────────────────────────

fn u16_be(o: &[u8], i: usize) -> Option<u32> {
    Some(u16::from_be_bytes([*o.get(i)?, *o.get(i + 1)?]) as u32)
}
fn u16_le(o: &[u8], i: usize) -> Option<u32> {
    Some(u16::from_le_bytes([*o.get(i)?, *o.get(i + 1)?]) as u32)
}
fn u24_le(o: &[u8], i: usize) -> Option<u32> {
    Some(*o.get(i)? as u32 | (*o.get(i + 1)? as u32) << 8 | (*o.get(i + 2)? as u32) << 16)
}

/// Largeur et hauteur annoncées par l'en-tête d'une image (`None` si l'en-tête est absurde ou tronqué).
pub fn dimensions(o: &[u8]) -> Option<(u32, u32)> {
    match detecter_genre(o) {
        "image/png" => {
            // Après la signature (8 octets) : longueur (4), « IHDR » (4), puis largeur et hauteur sur 4 octets chacune.
            if o.get(12..16)? != b"IHDR" {
                return None;
            }
            let l = u32::from_be_bytes(o.get(16..20)?.try_into().ok()?);
            let h = u32::from_be_bytes(o.get(20..24)?.try_into().ok()?);
            Some((l, h))
        }
        "image/gif" => Some((u16_le(o, 6)?, u16_le(o, 8)?)),
        "image/webp" => match o.get(12..16)? {
            b"VP8 " => Some((u16_le(o, 26)? & 0x3fff, u16_le(o, 28)? & 0x3fff)),
            b"VP8L" => {
                if *o.get(20)? != 0x2f {
                    return None;
                }
                let (b0, b1, b2, b3) = (*o.get(21)? as u32, *o.get(22)? as u32, *o.get(23)? as u32, *o.get(24)? as u32);
                Some((1 + (b0 | (b1 & 0x3f) << 8), 1 + ((b1 >> 6) | b2 << 2 | (b3 & 0x0f) << 10)))
            }
            b"VP8X" => Some((1 + u24_le(o, 24)?, 1 + u24_le(o, 27)?)),
            _ => None,
        },
        "image/jpeg" => {
            let mut i = 2;
            while i + 4 < o.len() {
                if o[i] != 0xFF {
                    i += 1;
                    continue;
                }
                let marqueur = o[i + 1];
                match marqueur {
                    0xFF => i += 1,
                    0x00 | 0x01 | 0xD0..=0xD8 => i += 2,
                    0xC0..=0xCF if !matches!(marqueur, 0xC4 | 0xC8 | 0xCC) => {
                        return Some((u16_be(o, i + 7)?, u16_be(o, i + 5)?));
                    }
                    _ => i += 2 + u16_be(o, i + 2)? as usize,
                }
            }
            None
        }
        _ => None,
    }
}

/// Vérifie une image reçue : non vide, pas trop lourde, d'un format reconnu, de taille raisonnable.
pub fn verifier_image(corps: &[u8], max_octets: usize) -> Res<&'static str> {
    if corps.is_empty() {
        return Err(Erreur::invalide("L'image est vide."));
    }
    if corps.len() > max_octets {
        return Err(Erreur::trop_gros());
    }
    let genre = detecter_genre(corps);
    if genre == "application/octet-stream" {
        return Err(Erreur::invalide("Format d'image non reconnu (PNG, JPEG, GIF ou WebP)."));
    }
    match dimensions(corps) {
        Some((l, h)) if (1..=COTE_MAX).contains(&l) && (1..=COTE_MAX).contains(&h) => Ok(genre),
        Some(_) => Err(Erreur::invalide(format!("Image trop grande (maximum {COTE_MAX} pixels de côté)."))),
        None => Err(Erreur::invalide("Image illisible.")),
    }
}

fn lien_image(id: &str, genre: Genre, cible: &str) -> Vec<u8> {
    format!("image|{id}|{}|{cible}", genre.nom()).into_bytes()
}

// ───────────────────────────── Écriture ─────────────────────────────

enum Cible<'a> {
    Utilisateur(&'a str),
    Communaute(&'a str),
}

impl Cible<'_> {
    fn id(&self) -> &str {
        match self {
            Cible::Utilisateur(i) | Cible::Communaute(i) => i,
        }
    }
    /// Les requêtes sont des textes fixes (règle du projet) : une par combinaison permise.
    fn sql_version(&self, genre: Genre) -> Res<&'static str> {
        match (self, genre) {
            (Cible::Utilisateur(_), Genre::Avatar) => Ok("SELECT avatar_version FROM utilisateurs WHERE id = ?1"),
            (Cible::Utilisateur(_), Genre::Banniere) => Ok("SELECT banniere_version FROM utilisateurs WHERE id = ?1"),
            (Cible::Communaute(_), Genre::Icone) => Ok("SELECT icone_version FROM communautes WHERE id = ?1"),
            _ => Err(Erreur::interne()),
        }
    }
    fn sql_changer_version(&self, genre: Genre) -> Res<&'static str> {
        match (self, genre) {
            (Cible::Utilisateur(_), Genre::Avatar) => Ok("UPDATE utilisateurs SET avatar_version = ?1 WHERE id = ?2"),
            (Cible::Utilisateur(_), Genre::Banniere) => Ok("UPDATE utilisateurs SET banniere_version = ?1 WHERE id = ?2"),
            (Cible::Communaute(_), Genre::Icone) => Ok("UPDATE communautes SET icone_version = ?1 WHERE id = ?2"),
            _ => Err(Erreur::interne()),
        }
    }
    fn sql_supprimer(&self) -> &'static str {
        match self {
            Cible::Utilisateur(_) => "DELETE FROM images WHERE utilisateur_id = ?1 AND genre = ?2",
            Cible::Communaute(_) => "DELETE FROM images WHERE communaute_id = ?1 AND genre = ?2",
        }
    }
    fn sql_inserer(&self) -> &'static str {
        match self {
            Cible::Utilisateur(_) => {
                "INSERT INTO images (id, utilisateur_id, genre, mime, taille, nonce, chiffre, version, cree_le)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
            }
            Cible::Communaute(_) => {
                "INSERT INTO images (id, communaute_id, genre, mime, taille, nonce, chiffre, version, cree_le)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
            }
        }
    }
    fn sql_lire(&self) -> &'static str {
        match self {
            Cible::Utilisateur(_) => "SELECT id, mime, nonce, chiffre FROM images WHERE utilisateur_id = ?1 AND genre = ?2",
            Cible::Communaute(_) => "SELECT id, mime, nonce, chiffre FROM images WHERE communaute_id = ?1 AND genre = ?2",
        }
    }
}

/// Remplace l'image (ou la retire si `contenu` est `None`) et renvoie la nouvelle version (0 = aucune).
fn remplacer(e: &E, tx: &Connection, cible: &Cible<'_>, genre: Genre, contenu: Option<(&str, &[u8])>) -> Res<u32> {
    let actuel: i64 = tx.query_row(cible.sql_version(genre)?, [cible.id()], |r| r.get(0))?;
    tx.execute(cible.sql_supprimer(), params![cible.id(), genre.nom()])?;
    let suivant = actuel.abs() + 1;
    let nouvelle = match contenu {
        Some((mime, octets)) => {
            let id = nouvel_id();
            let (nonce, chiffre) = e.cle.sceller(&lien_image(&id, genre, cible.id()), octets).map_err(|err| {
                tracing::error!("chiffrement d'une image : {err}");
                Erreur::interne()
            })?;
            tx.execute(
                cible.sql_inserer(),
                params![id, cible.id(), genre.nom(), mime, octets.len() as i64, nonce.to_vec(), chiffre, suivant, maintenant_ms()],
            )?;
            suivant
        }
        // Retirée : le compteur devient négatif (on garde son numéro, sans l'afficher).
        None => -suivant,
    };
    tx.execute(cible.sql_changer_version(genre)?, params![nouvelle, cible.id()])?;
    Ok(lecteurs::version_visible(nouvelle))
}

async fn envoyer_pour_moi(e: E, auth: Auth, genre: Genre, corps: Bytes) -> Res<Json<VersionImage>> {
    auth.humain()?;
    limite(&e, &format!("images:{}", auth.id), e.cfg.limites.images_profil)?;
    let mime = verifier_image(&corps, genre.max_octets())?;
    let version = e.db.transaction(|tx| remplacer(&e, tx, &Cible::Utilisateur(&auth.id), genre, Some((mime, &corps))))?;
    e.annoncer_profil(&auth.id);
    Ok(Json(VersionImage { version }))
}

async fn retirer_pour_moi(e: E, auth: Auth, genre: Genre) -> Res<StatusCode> {
    auth.humain()?;
    limite(&e, &format!("images:{}", auth.id), e.cfg.limites.images_profil)?;
    e.db.transaction(|tx| remplacer(&e, tx, &Cible::Utilisateur(&auth.id), genre, None))?;
    e.annoncer_profil(&auth.id);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn avatar_envoyer(State(e): State<E>, auth: Auth, corps: Bytes) -> Res<Json<VersionImage>> {
    envoyer_pour_moi(e, auth, Genre::Avatar, corps).await
}
pub async fn avatar_retirer(State(e): State<E>, auth: Auth) -> Res<StatusCode> {
    retirer_pour_moi(e, auth, Genre::Avatar).await
}
pub async fn banniere_envoyer(State(e): State<E>, auth: Auth, corps: Bytes) -> Res<Json<VersionImage>> {
    envoyer_pour_moi(e, auth, Genre::Banniere, corps).await
}
pub async fn banniere_retirer(State(e): State<E>, auth: Auth) -> Res<StatusCode> {
    retirer_pour_moi(e, auth, Genre::Banniere).await
}

pub async fn icone_envoyer(State(e): State<E>, auth: Auth, Path(comm): Path<String>, corps: Bytes) -> Res<Json<VersionImage>> {
    let comm = valid::id(&comm)?.to_string();
    limite(&e, &format!("images:{}", auth.id), e.cfg.limites.images_profil)?;
    let mime = verifier_image(&corps, Genre::Icone.max_octets())?;
    let version = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_COMMUNAUTE)?;
        let v = remplacer(&e, tx, &Cible::Communaute(&comm), Genre::Icone, Some((mime, &corps)))?;
        crate::communautes::journaliser(tx, &comm, Some(&auth.id), "icone_changee", Some(&comm), "")?;
        Ok(v)
    })?;
    crate::communautes::notifier_communaute(&e, &comm);
    Ok(Json(VersionImage { version }))
}

pub async fn icone_retirer(State(e): State<E>, auth: Auth, Path(comm): Path<String>) -> Res<StatusCode> {
    let comm = valid::id(&comm)?.to_string();
    e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_COMMUNAUTE)?;
        remplacer(&e, tx, &Cible::Communaute(&comm), Genre::Icone, None)?;
        crate::communautes::journaliser(tx, &comm, Some(&auth.id), "icone_retiree", Some(&comm), "")?;
        Ok(())
    })?;
    crate::communautes::notifier_communaute(&e, &comm);
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────────── Lecture ─────────────────────────────

pub(crate) fn reponse_image(mime: &str, octets: Vec<u8>) -> Res<Response> {
    let mut rep = (StatusCode::OK, octets).into_response();
    let h = rep.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_str(mime).map_err(|_| Erreur::interne())?);
    h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_static("inline"));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox; default-src 'none'"));
    Ok(rep)
}

fn lire(e: &E, c: &Connection, cible: &Cible<'_>, genre: Genre) -> Res<(String, Vec<u8>)> {
    let ligne: Option<(String, String, Vec<u8>, Vec<u8>)> = c
        .query_row(
            cible.sql_lire(),
            params![cible.id(), genre.nom()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let (id, mime, nonce, chiffre) = ligne.ok_or_else(Erreur::introuvable)?;
    let clair = e.cle.ouvrir(&lien_image(&id, genre, cible.id()), &nonce, &chiffre).ok_or_else(|| {
        tracing::error!("image {id} impossible à déchiffrer");
        Erreur::interne()
    })?;
    Ok((mime, clair))
}

async fn lire_pour_utilisateur(e: E, auth: Auth, uid: String, genre: Genre) -> Res<Response> {
    let uid = valid::id(&uid)?.to_string();
    limite(&e, &format!("fichier-lu:{}", auth.id), e.cfg.limites.fichiers_lecture)?;
    let (mime, octets) = e.db.avec(|c| {
        if !permissions::peut_voir_profil(c, &auth.id, &uid)? || permissions::bloque_entre(c, &auth.id, &uid)? && uid != auth.id {
            return Err(Erreur::introuvable());
        }
        lire(&e, c, &Cible::Utilisateur(&uid), genre)
    })?;
    reponse_image(&mime, octets)
}

pub async fn avatar_lire(State(e): State<E>, auth: Auth, Path(uid): Path<String>) -> Res<Response> {
    lire_pour_utilisateur(e, auth, uid, Genre::Avatar).await
}
pub async fn banniere_lire(State(e): State<E>, auth: Auth, Path(uid): Path<String>) -> Res<Response> {
    lire_pour_utilisateur(e, auth, uid, Genre::Banniere).await
}

pub async fn icone_lire(State(e): State<E>, auth: Auth, Path(comm): Path<String>) -> Res<Response> {
    let comm = valid::id(&comm)?.to_string();
    limite(&e, &format!("fichier-lu:{}", auth.id), e.cfg.limites.fichiers_lecture)?;
    let (mime, octets) = e.db.avec(|c| {
        let membre = permissions::info_membre(c, &comm, &auth.id)?.is_some();
        let invite: bool = c
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM invitations_directes WHERE communaute_id = ?1 AND a_id = ?2)",
                [&comm, &auth.id],
                |r| r.get::<_, i64>(0),
            )?
            != 0;
        if !membre && !invite {
            return Err(Erreur::introuvable());
        }
        lire(&e, c, &Cible::Communaute(&comm), Genre::Icone)
    })?;
    reponse_image(&mime, octets)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(l: u32, h: u32) -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
        v.extend_from_slice(&13u32.to_be_bytes());
        v.extend_from_slice(b"IHDR");
        v.extend_from_slice(&l.to_be_bytes());
        v.extend_from_slice(&h.to_be_bytes());
        v.extend_from_slice(&[8, 6, 0, 0, 0]);
        v
    }

    #[test]
    fn lit_les_dimensions() {
        assert_eq!(dimensions(&png(256, 128)), Some((256, 128)));
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&[0x40, 0x01, 0xC8, 0x00]);
        assert_eq!(dimensions(&gif), Some((320, 200)));
        // JPEG : SOI, un segment APP0 de 16 octets, puis SOF0 (hauteur 100, largeur 200).
        let mut jpg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        jpg.extend_from_slice(&[0u8; 14]);
        jpg.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 100, 0x00, 200, 0x03]);
        assert_eq!(dimensions(&jpg), Some((200, 100)));
        // WebP « étendu » (VP8X) : 1 + 639 de large, 1 + 479 de haut.
        let mut w = b"RIFF\0\0\0\0WEBPVP8X".to_vec();
        w.extend_from_slice(&[10, 0, 0, 0, 0, 0, 0, 0]);
        w.extend_from_slice(&[0x7F, 0x02, 0x00, 0xDF, 0x01, 0x00]);
        assert_eq!(dimensions(&w), Some((640, 480)));
    }

    #[test]
    fn refuse_ce_qui_n_est_pas_une_image_sage() {
        assert!(verifier_image(b"", 100).is_err());
        assert!(verifier_image(b"<svg onload=alert(1)>", 100).is_err());
        assert!(verifier_image(&png(10, 10), 5).is_err());
        assert!(verifier_image(&png(5000, 10), 1000).is_err());
        assert!(verifier_image(&png(0, 10), 1000).is_err());
        assert!(verifier_image(&png(64, 64), 1000).is_ok());
        // En-tête tronqué : illisible.
        assert!(verifier_image(&png(64, 64)[..14], 1000).is_err());
    }
}
