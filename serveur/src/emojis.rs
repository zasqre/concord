//! Émojis et stickers de communauté : de petites images que les membres écrivent entre deux « : » (`:chat_content:`).
//! Réservé aux membres de la communauté : l'image n'est servie qu'à elles et eux.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::{params, OptionalExtension};

use crate::auth::limite;
use crate::communautes::journaliser;
use crate::erreur::{est_doublon, Erreur, Res};
use crate::etat::E;
use crate::extracteurs::Auth;
use crate::images::{reponse_image, verifier_image};
use crate::permissions;
use crate::util::{maintenant_ms, nouvel_id};
use crate::valid;

/// Un nom d'émoji : minuscules, chiffres et tiret bas, 2 à 24 caractères.
pub fn nom_valide(n: &str) -> bool {
    (2..=24).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub async fn lister(State(e): State<E>, auth: Auth, Path(comm): Path<String>) -> Res<Json<Vec<EmojiPerso>>> {
    let comm = valid::id(&comm)?.to_string();
    Ok(Json(e.db.avec(|c| {
        permissions::exiger_membre(c, &comm, &auth.id)?;
        let mut st = c.prepare("SELECT id, communaute_id, nom, cree_le FROM emojis_perso WHERE communaute_id = ?1 ORDER BY nom")?;
        let v = st
            .query_map([&comm], |r| Ok(EmojiPerso { id: r.get(0)?, communaute_id: r.get(1)?, nom: r.get(2)?, cree_le: r.get(3)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    })?))
}

/// `PUT /communautes/{comm}/emojis/{nom}` avec l'image en corps. Remplace l'émoji du même nom.
pub async fn ajouter(State(e): State<E>, auth: Auth, Path((comm, nom)): Path<(String, String)>, corps: Bytes) -> Res<Json<EmojiPerso>> {
    auth.humain()?;
    let comm = valid::id(&comm)?.to_string();
    limite(&e, &format!("creer:{}", auth.id), e.cfg.limites.creations)?;
    if !nom_valide(&nom) {
        return Err(Erreur::invalide("Le nom d'un émoji : 2 à 24 caractères, minuscules, chiffres et _ ."));
    }
    let mime = verifier_image(&corps, EMOJI_PERSO_MAX_OCTETS)?;
    let em = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_COMMUNAUTE)?;
        let existant: Option<String> = tx
            .query_row("SELECT id FROM emojis_perso WHERE communaute_id = ?1 AND nom = ?2", params![comm, nom], |r| r.get(0))
            .optional()?;
        let id = match existant {
            Some(id) => {
                tx.execute("UPDATE emojis_perso SET genre = ?1, contenu = ?2, cree_par = ?3, cree_le = ?4 WHERE id = ?5", params![mime, corps.to_vec(), auth.id, maintenant_ms(), id])?;
                id
            }
            None => {
                let nb: u32 = tx.query_row("SELECT COUNT(*) FROM emojis_perso WHERE communaute_id = ?1", [&comm], |r| r.get(0))?;
                if nb >= EMOJIS_PAR_COMMUNAUTE {
                    return Err(Erreur::conflit(format!("{EMOJIS_PAR_COMMUNAUTE} émojis au plus par communauté.")));
                }
                let id = nouvel_id();
                let r = tx.execute(
                    "INSERT INTO emojis_perso (id, communaute_id, nom, genre, contenu, cree_par, cree_le) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                    params![id, comm, nom, mime, corps.to_vec(), auth.id, maintenant_ms()],
                );
                match r {
                    Ok(_) => {}
                    Err(err) if est_doublon(&err) => return Err(Erreur::conflit("Ce nom est déjà pris.")),
                    Err(err) => return Err(err.into()),
                }
                id
            }
        };
        journaliser(tx, &comm, Some(&auth.id), "emoji_ajoute", None, &nom)?;
        Ok(EmojiPerso { id, communaute_id: comm.clone(), nom: nom.clone(), cree_le: maintenant_ms() })
    })?;
    Ok(Json(em))
}

pub async fn lire(State(e): State<E>, auth: Auth, Path((comm, id)): Path<(String, String)>) -> Res<Response> {
    let (comm, id) = (valid::id(&comm)?.to_string(), valid::id(&id)?.to_string());
    let (mime, octets): (String, Vec<u8>) = e.db.avec(|c| {
        permissions::exiger_membre(c, &comm, &auth.id)?;
        c.query_row("SELECT genre, contenu FROM emojis_perso WHERE id = ?1 AND communaute_id = ?2", params![id, comm], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or_else(Erreur::introuvable)
    })?;
    reponse_image(&mime, octets)
}

pub async fn supprimer(State(e): State<E>, auth: Auth, Path((comm, id)): Path<(String, String)>) -> Res<StatusCode> {
    auth.humain()?;
    let (comm, id) = (valid::id(&comm)?.to_string(), valid::id(&id)?.to_string());
    e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_COMMUNAUTE)?;
        let nom: String = tx
            .query_row("SELECT nom FROM emojis_perso WHERE id = ?1 AND communaute_id = ?2", params![id, comm], |r| r.get(0))
            .optional()?
            .ok_or_else(Erreur::introuvable)?;
        tx.execute("DELETE FROM emojis_perso WHERE id = ?1", [&id])?;
        journaliser(tx, &comm, Some(&auth.id), "emoji_supprime", None, &nom)?;
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}
