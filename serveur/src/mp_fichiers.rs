//! Fichiers et messages vocaux des messages privés.
//!
//! Le serveur ne reçoit que des octets DÉJÀ CHIFFRÉS par l'application de l'expéditeur : la clé
//! voyage dans le message privé chiffré de bout en bout, jamais ici. Il ne sait donc ni ce que
//! contient un fichier, ni son nom, ni son type. Il sait seulement qui l'a envoyé, à qui, quand,
//! et combien d'octets il fait.
//!
//! Qui peut le lire : l'expéditeur et le destinataire, personne d'autre.
//! Combien de temps : le même délai que les messages privés en attente (conservation du serveur).

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use concord_protocole::limites::FICHIERS_QUOTA_OCTETS;
use concord_protocole::ReponseFichierMp;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;

use crate::auth::limite;
use crate::erreur::{Erreur, Res};
use crate::etat::E;
use crate::extracteurs::Auth;
use crate::mp::peut_ecrire;
use crate::util::{maintenant_ms, nouvel_id};
use crate::valid;

/// Le chiffrement ajoute 16 octets d'authentification : on les laisse passer en plus de la limite du serveur.
const SURCOUT_CHIFFREMENT: u64 = 64;

#[derive(Deserialize)]
pub struct Destinataire {
    pub a: String,
}

/// `POST /mp/fichiers?a=<personne>` : le corps de la requête est le fichier, déjà chiffré.
pub async fn envoyer(
    State(e): State<E>,
    auth: Auth,
    Query(q): Query<Destinataire>,
    corps: Bytes,
) -> Res<(StatusCode, Json<ReponseFichierMp>)> {
    auth.humain()?;
    limite(&e, &format!("fichier:{}", auth.id), e.cfg.limites.fichiers_envoi)?;
    let dest = valid::id(&q.a)?.to_string();
    if dest == auth.id {
        return Err(Erreur::invalide("Écris à quelqu'un d'autre."));
    }
    if corps.is_empty() {
        return Err(Erreur::invalide("Le fichier est vide."));
    }
    if corps.len() as u64 > e.cfg.fichier_max_octets + SURCOUT_CHIFFREMENT {
        return Err(Erreur::trop_gros());
    }
    let taille = corps.len() as i64;
    let id = nouvel_id();
    e.db.transaction(|tx| {
        peut_ecrire(tx, &auth.id, &dest)?;
        let utilise: i64 =
            tx.query_row("SELECT COALESCE(SUM(taille), 0) FROM mp_fichiers WHERE de_id = ?1", [&auth.id], |r| r.get(0))?;
        if utilise as u64 + taille as u64 > FICHIERS_QUOTA_OCTETS {
            return Err(Erreur::conflit(
                "Tu as atteint ton espace de fichiers privés (100 Mio). Supprime d'anciens messages qui en contiennent.",
            ));
        }
        tx.execute(
            "INSERT INTO mp_fichiers (id, de_id, a_id, taille, contenu, cree_le) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, auth.id, dest, taille, corps.to_vec(), maintenant_ms()],
        )?;
        Ok(())
    })?;
    Ok((StatusCode::CREATED, Json(ReponseFichierMp { id })))
}

/// `GET /mp/fichiers/{id}` : seulement l'expéditeur et le destinataire. Toute autre personne : « introuvable ».
pub async fn telecharger(State(e): State<E>, auth: Auth, Path(id): Path<String>) -> Res<Response> {
    auth.humain()?;
    let id = valid::id(&id)?.to_string();
    limite(&e, &format!("fichier-lu:{}", auth.id), e.cfg.limites.fichiers_lecture)?;
    let contenu: Vec<u8> = e.db.avec(|c| {
        let l: Option<Vec<u8>> = c
            .query_row(
                "SELECT contenu FROM mp_fichiers WHERE id = ?1 AND (de_id = ?2 OR a_id = ?2)",
                params![id, auth.id],
                |r| r.get(0),
            )
            .optional()?;
        l.ok_or_else(Erreur::introuvable)
    })?;
    let mut rep = (StatusCode::OK, contenu).into_response();
    let h = rep.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_static("attachment; filename=\"fichier\""));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox; default-src 'none'"));
    Ok(rep)
}

/// `DELETE /mp/fichiers/{id}` : l'expéditeur ou le destinataire peut l'effacer du serveur (quand on supprime le message).
pub async fn supprimer(State(e): State<E>, auth: Auth, Path(id): Path<String>) -> Res<StatusCode> {
    auth.humain()?;
    let id = valid::id(&id)?.to_string();
    let n = e.db.avec(|c| {
        Ok(c.execute("DELETE FROM mp_fichiers WHERE id = ?1 AND (de_id = ?2 OR a_id = ?2)", params![id, auth.id])?)
    })?;
    if n == 0 {
        return Err(Erreur::introuvable());
    }
    Ok(StatusCode::NO_CONTENT)
}
