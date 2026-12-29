//! Messages programmés (« envoyer plus tard ») pour les salons. Le serveur garde le texte en clair dans sa base,
//! comme n'importe quel message de salon avant son envoi ; les droits sont revérifiés AU MOMENT de l'envoi.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::params;

use crate::auth::limite;
use crate::erreur::{Erreur, Res};
use crate::etat::E;
use crate::extracteurs::{Auth, Corps};
use crate::messages::{hors_sourdine, publier, salon_texte};
use crate::permissions;
use crate::util::{maintenant_ms, nouvel_id};
use crate::valid;

pub async fn programmer(
    State(e): State<E>,
    auth: Auth,
    Path(salon): Path<String>,
    Corps(req): Corps<ProgrammerMessage>,
) -> Res<(StatusCode, Json<MessageProgramme>)> {
    auth.humain()?;
    let salon = valid::id(&salon)?.to_string();
    limite(&e, &format!("msg:{}", auth.id), e.cfg.limites.messages)?;
    let texte = valid::texte_message(&req.texte)?;
    let maintenant = maintenant_ms();
    if req.envoi_le < maintenant + 60_000 {
        return Err(Erreur::invalide("Choisis une heure au moins une minute dans le futur."));
    }
    if req.envoi_le > maintenant + PROGRAMME_HORIZON_JOURS * 86_400_000 {
        return Err(Erreur::invalide(format!("Pas plus de {PROGRAMME_HORIZON_JOURS} jours à l'avance.")));
    }
    let p = e.db.transaction(|tx| {
        let a = permissions::acces_salon(tx, &salon, &auth.id)?;
        salon_texte(&a)?;
        permissions::exiger_droit_salon(&a, ENVOYER_MESSAGES)?;
        hors_sourdine(&a)?;
        permissions::exiger_regles_acceptees(tx, &a.communaute_id, &auth.id)?;
        let nb: u32 = tx.query_row("SELECT COUNT(*) FROM messages_programmes WHERE auteur_id = ?1", [&auth.id], |r| r.get(0))?;
        if nb >= PROGRAMMES_MAX {
            return Err(Erreur::conflit(format!("{PROGRAMMES_MAX} messages programmés au plus : annule-en un d'abord.")));
        }
        let id = nouvel_id();
        tx.execute(
            "INSERT INTO messages_programmes (id, auteur_id, salon_id, texte, envoi_le, cree_le) VALUES (?1,?2,?3,?4,?5,?6)",
            params![id, auth.id, salon, texte, req.envoi_le, maintenant],
        )?;
        let (salon_nom, communaute_nom): (String, String) = tx.query_row(
            "SELECT s.nom, c.nom FROM salons s JOIN communautes c ON c.id = s.communaute_id WHERE s.id = ?1",
            [&salon],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(MessageProgramme { id, salon_id: salon.clone(), salon_nom, communaute_nom, texte, envoi_le: req.envoi_le })
    })?;
    Ok((StatusCode::CREATED, Json(p)))
}

pub async fn lister(State(e): State<E>, auth: Auth) -> Res<Json<Vec<MessageProgramme>>> {
    Ok(Json(e.db.avec(|c| {
        let mut st = c.prepare(
            "SELECT p.id, p.salon_id, s.nom, c.nom, p.texte, p.envoi_le FROM messages_programmes p
             JOIN salons s ON s.id = p.salon_id JOIN communautes c ON c.id = s.communaute_id
             WHERE p.auteur_id = ?1 ORDER BY p.envoi_le",
        )?;
        let v = st
            .query_map([&auth.id], |r| {
                Ok(MessageProgramme { id: r.get(0)?, salon_id: r.get(1)?, salon_nom: r.get(2)?, communaute_nom: r.get(3)?, texte: r.get(4)?, envoi_le: r.get(5)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    })?))
}

pub async fn annuler(State(e): State<E>, auth: Auth, Path(id): Path<String>) -> Res<StatusCode> {
    let id = valid::id(&id)?.to_string();
    let n = e.db.avec(|c| Ok(c.execute("DELETE FROM messages_programmes WHERE id = ?1 AND auteur_id = ?2", params![id, auth.id])?))?;
    if n == 0 {
        return Err(Erreur::introuvable());
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Envoie ceux dont l'heure est venue (si la personne a encore le droit d'écrire dans le salon). Appelé régulièrement.
pub fn envoyer_dus(e: &E) {
    let dus: Vec<(String, String, String, String)> = e
        .db
        .avec(|c| {
            let mut st = c.prepare("SELECT id, auteur_id, salon_id, texte FROM messages_programmes WHERE envoi_le <= ?1 ORDER BY envoi_le LIMIT 50")?;
            let v = st.query_map([maintenant_ms()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<Vec<_>, _>>()?;
            Ok(v)
        })
        .unwrap_or_default();
    for (id, auteur, salon, texte) in dus {
        // On retire d'abord : si l'envoi échoue, on ne réessaie pas toutes les 5 secondes.
        let retire = e.db.avec(|c| Ok(c.execute("DELETE FROM messages_programmes WHERE id = ?1", [&id])?)).unwrap_or(0);
        if retire == 0 {
            continue;
        }
        let permis = e.db.avec(|c| {
            let a = permissions::acces_salon(c, &salon, &auteur)?;
            salon_texte(&a)?;
            permissions::exiger_droit_salon(&a, ENVOYER_MESSAGES)?;
            hors_sourdine(&a)?;
            permissions::exiger_regles_acceptees(c, &a.communaute_id, &auteur)?;
            Ok(())
        });
        if permis.is_ok() {
            let _ = publier(e, &auteur, &salon, &texte);
        }
    }
}
