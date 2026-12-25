//! Fichiers et images dans les salons.
//!
//! Règles de prudence :
//! - le contenu est chiffré dans la base avec la clé du serveur, comme les messages ;
//! - le type n'est JAMAIS cru sur parole : le serveur regarde les premiers octets. Seuls PNG, JPEG, GIF
//!   et WebP sont reconnus comme images (et seulement ceux-là peuvent être affichés dans l'application) ;
//!   tout le reste (dont SVG et HTML, qui peuvent contenir du code) est servi comme un téléchargement opaque ;
//! - un fichier envoyé mais jamais attaché à un message disparaît au bout d'une heure ;
//! - chaque personne a un espace limité (100 Mio), et le même droit de lecture que le message qui le porte.

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use concord_protocole::limites::*;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;

use crate::auth::limite;
use crate::erreur::{Erreur, Res};
use crate::etat::E;
use crate::extracteurs::Auth;
use crate::messages::{hors_sourdine, salon_texte};
use crate::permissions;
use crate::util::{maintenant_ms, nouvel_id};
use crate::valid;

/// Au plus ce nombre de fichiers en attente d'être attachés à un message, par personne.
const EN_ATTENTE_MAX: i64 = 20;

/// Une ligne de la table `fichiers` : salon, auteur, message, nom, genre, nonce, contenu chiffré.
struct LigneFichier {
    salon: String,
    auteur: Option<String>,
    message: Option<String>,
    nom: String,
    genre: String,
    nonce: Vec<u8>,
    chiffre: Vec<u8>,
}

/// Ce que le serveur reconnaît d'après les premiers octets (et rien d'autre).
pub fn detecter_genre(o: &[u8]) -> &'static str {
    if o.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if o.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if o.starts_with(b"GIF87a") || o.starts_with(b"GIF89a") {
        "image/gif"
    } else if o.len() >= 12 && &o[0..4] == b"RIFF" && &o[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "application/octet-stream"
    }
}

/// Un nom de fichier sans chemin, sans caractère de contrôle ni de direction du texte, de 100 caractères au plus.
pub fn nom_propre(brut: &str) -> String {
    let dernier = brut.rsplit(['/', '\\']).next().unwrap_or("");
    let mut n: String = dernier
        .chars()
        .map(|c| if c.is_alphanumeric() || " ._-()[]'+,&@#!".contains(c) { c } else { '_' })
        .collect();
    n = n.trim().trim_start_matches('.').to_string();
    if n.chars().count() > NOM_FICHIER_MAX {
        // On garde la fin, là où se trouve l'extension.
        let v: Vec<char> = n.chars().collect();
        n = v[v.len() - NOM_FICHIER_MAX..].iter().collect();
    }
    if n.is_empty() {
        "fichier".to_string()
    } else {
        n
    }
}

fn lien_fichier(id: &str, salon: &str) -> Vec<u8> {
    format!("fichier|{id}|{salon}").into_bytes()
}

#[derive(Deserialize)]
pub struct NomFichier {
    pub nom: String,
}

/// Envoie un fichier dans un salon (le corps de la requête EST le fichier). Renvoie son descriptif,
/// à mettre dans `fichiers` du message.
pub async fn envoyer(
    State(e): State<E>,
    auth: Auth,
    Path(salon): Path<String>,
    Query(q): Query<NomFichier>,
    corps: Bytes,
) -> Res<(StatusCode, Json<PieceJointe>)> {
    let salon = valid::id(&salon)?.to_string();
    limite(&e, &format!("fichier:{}", auth.id), e.cfg.limites.fichiers_envoi)?;
    if corps.is_empty() {
        return Err(Erreur::invalide("Le fichier est vide."));
    }
    if corps.len() as u64 > e.cfg.fichier_max_octets {
        return Err(Erreur::trop_gros());
    }
    let nom = nom_propre(&q.nom);
    let genre = detecter_genre(&corps);

    // 1. On vérifie les droits AVANT de chiffrer (chiffrer 8 Mio n'est pas gratuit).
    let verifier = |tx: &rusqlite::Connection| -> Res<()> {
        let a = permissions::acces_salon(tx, &salon, &auth.id)?;
        salon_texte(&a)?;
        permissions::exiger_droit_salon(&a, ENVOYER_MESSAGES)?;
        permissions::exiger_droit_salon(&a, JOINDRE_FICHIERS)?;
        hors_sourdine(&a)?;
        permissions::exiger_regles_acceptees(tx, &a.communaute_id, &auth.id)?;
        Ok(())
    };
    e.db.avec(|c| verifier(c))?;

    let id = nouvel_id();
    let (nonce, chiffre) = e.cle.sceller(&lien_fichier(&id, &salon), &corps).map_err(|err| {
        tracing::error!("chiffrement d'un fichier : {err}");
        Erreur::interne()
    })?;
    let taille = corps.len() as i64;

    // 2. On revérifie dans la transaction qui écrit (les droits ont pu changer entre-temps), puis le quota.
    e.db.transaction(|tx| {
        verifier(tx)?;
        let (utilise, en_attente): (i64, i64) = tx.query_row(
            "SELECT COALESCE(SUM(taille), 0), COALESCE(SUM(message_id IS NULL), 0) FROM fichiers WHERE auteur_id = ?1",
            [&auth.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if utilise as u64 + taille as u64 > FICHIERS_QUOTA_OCTETS {
            return Err(Erreur::conflit(
                "Tu as atteint ton espace de fichiers (100 Mio). Supprime d'anciens messages qui en contiennent.",
            ));
        }
        if en_attente >= EN_ATTENTE_MAX {
            return Err(Erreur::conflit("Trop de fichiers en attente : envoie d'abord tes messages."));
        }
        tx.execute(
            "INSERT INTO fichiers (id, salon_id, auteur_id, nom, genre, taille, nonce, chiffre, cree_le)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![id, salon, auth.id, nom, genre, taille, nonce.to_vec(), chiffre, maintenant_ms()],
        )?;
        Ok(())
    })?;
    Ok((StatusCode::CREATED, Json(PieceJointe { id, nom, genre: genre.to_string(), taille: taille as u64 })))
}

/// Encode en %XX tout ce qui n'est pas une lettre ou un chiffre ASCII (RFC 5987).
fn pct(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_' {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// Télécharge un fichier : même droit de lecture que le message qui le porte.
pub async fn telecharger(State(e): State<E>, auth: Auth, Path(id): Path<String>) -> Res<Response> {
    let id = valid::id(&id)?.to_string();
    limite(&e, &format!("fichier-lu:{}", auth.id), e.cfg.limites.fichiers_lecture)?;
    let (nom, genre, clair) = e.db.avec(|c| {
        let l: Option<LigneFichier> = c
            .query_row(
                "SELECT salon_id, auteur_id, message_id, nom, genre, nonce, chiffre FROM fichiers WHERE id = ?1",
                [&id],
                |r| {
                    Ok(LigneFichier {
                        salon: r.get(0)?,
                        auteur: r.get(1)?,
                        message: r.get(2)?,
                        nom: r.get(3)?,
                        genre: r.get(4)?,
                        nonce: r.get(5)?,
                        chiffre: r.get(6)?,
                    })
                },
            )
            .optional()?;
        let LigneFichier { salon, auteur, message, nom, genre, nonce, chiffre } = l.ok_or_else(Erreur::introuvable)?;
        let a = permissions::acces_salon(c, &salon, &auth.id)?;
        permissions::exiger_droit_salon(&a, LIRE_HISTORIQUE)?;
        // Tant qu'il n'est pas attaché à un message, seul son auteur le voit.
        if message.is_none() && auteur.as_deref() != Some(auth.id.as_str()) {
            return Err(Erreur::introuvable());
        }
        let clair = e.cle.ouvrir(&lien_fichier(&id, &salon), &nonce, &chiffre).ok_or_else(|| {
            tracing::error!("fichier {id} impossible à déchiffrer");
            Erreur::interne()
        })?;
        Ok((nom, genre, clair))
    })?;
    let image = genre.starts_with("image/");
    let ascii: String = nom.chars().map(|c| if c.is_ascii_graphic() || c == ' ' { c } else { '_' }).collect();
    let dispo = format!(
        "{}; filename=\"{}\"; filename*=UTF-8''{}",
        if image { "inline" } else { "attachment" },
        ascii.replace('"', "_"),
        pct(&nom)
    );
    let mut rep = (StatusCode::OK, clair).into_response();
    let h = rep.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_str(&genre).map_err(|_| Erreur::interne())?);
    h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_str(&dispo).map_err(|_| Erreur::interne())?);
    // Même si un navigateur ouvrait ce fichier tout seul : aucun script, aucun cadre.
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox; default-src 'none'"));
    Ok(rep)
}
