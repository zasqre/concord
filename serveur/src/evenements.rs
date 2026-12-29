//! Événements d'une communauté : un titre, une date, des réponses (« j'y vais », « peut-être », « non »)
//! et un rappel envoyé aux personnes qui ont répondu oui ou peut-être juste avant le début.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::{params, Connection};

use crate::auth::limite;
use crate::communautes::journaliser;
use crate::erreur::{Erreur, Res};
use crate::etat::E;
use crate::extracteurs::{Auth, Corps};
use crate::permissions;
use crate::util::{maintenant_ms, nb_caracteres, nouvel_id, texte_propre};
use crate::valid;

/// Combien de temps avant le début on prévient (15 minutes ; réglable pour les tests).
pub fn delai_rappel_ms() -> i64 {
    std::env::var("CONCORD_RAPPEL_EVENEMENT_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(15 * 60 * 1000)
}

fn lire(c: &Connection, id: &str) -> Res<EvenementCommunaute> {
    let mut ev = c
        .query_row(
            "SELECT id, communaute_id, salon_id, titre, description, debut, fin, cree_par FROM evenements WHERE id = ?1",
            [id],
            |r| {
                Ok(EvenementCommunaute {
                    id: r.get(0)?,
                    communaute_id: r.get(1)?,
                    salon_id: r.get(2)?,
                    titre: r.get(3)?,
                    description: r.get(4)?,
                    debut: r.get(5)?,
                    fin: r.get(6)?,
                    cree_par: r.get(7)?,
                    reponses: vec![],
                })
            },
        )
        .map_err(|_| Erreur::introuvable())?;
    let mut st = c.prepare_cached(
        "SELECT r.utilisateur_id, u.pseudo, r.reponse FROM evenement_reponses r JOIN utilisateurs u ON u.id = r.utilisateur_id
         WHERE r.evenement_id = ?1 ORDER BY u.pseudo_min",
    )?;
    ev.reponses = st
        .query_map([id], |r| Ok(ReponseEvenement { utilisateur_id: r.get(0)?, pseudo: r.get(1)?, reponse: r.get(2)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ev)
}

fn prevenir(e: &E, comm: &str) {
    if let Ok(dest) = e.en_ligne_dans(comm) {
        e.diffuser(&dest, &Evenement::EvenementsMaj { communaute_id: comm.to_string() });
    }
}

pub async fn lister(State(e): State<E>, auth: Auth, Path(comm): Path<String>) -> Res<Json<Vec<EvenementCommunaute>>> {
    let comm = valid::id(&comm)?.to_string();
    Ok(Json(e.db.avec(|c| {
        permissions::exiger_membre(c, &comm, &auth.id)?;
        // Les événements à venir, et ceux qui viennent de commencer (ou sont en cours).
        let mut st = c.prepare(
            "SELECT id FROM evenements WHERE communaute_id = ?1 AND COALESCE(fin, debut + 7200000) >= ?2 ORDER BY debut LIMIT 100",
        )?;
        let ids = st.query_map(params![comm, maintenant_ms()], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        ids.iter().map(|id| lire(c, id)).collect()
    })?))
}

pub async fn creer(
    State(e): State<E>,
    auth: Auth,
    Path(comm): Path<String>,
    Corps(req): Corps<CreerEvenement>,
) -> Res<(StatusCode, Json<EvenementCommunaute>)> {
    auth.humain()?;
    let comm = valid::id(&comm)?.to_string();
    limite(&e, &format!("creer:{}", auth.id), e.cfg.limites.creations)?;
    let titre = req.titre.trim().to_string();
    if titre.is_empty() || nb_caracteres(&titre) > EVENEMENT_TITRE_MAX || !texte_propre(&titre, false) {
        return Err(Erreur::invalide(format!("Le titre doit faire 1 à {EVENEMENT_TITRE_MAX} caractères.")));
    }
    let description = req.description.trim().to_string();
    if nb_caracteres(&description) > EVENEMENT_DESCRIPTION_MAX || !texte_propre(&description, true) {
        return Err(Erreur::invalide(format!("La description fait {EVENEMENT_DESCRIPTION_MAX} caractères au plus.")));
    }
    let maintenant = maintenant_ms();
    if req.debut < maintenant - 60_000 || req.debut > maintenant + 365 * 86_400_000 {
        return Err(Erreur::invalide("Le début doit être dans le futur (un an au plus)."));
    }
    if req.fin.is_some_and(|f| f <= req.debut || f > req.debut + 30 * 86_400_000) {
        return Err(Erreur::invalide("La fin doit venir après le début (30 jours au plus)."));
    }
    let salon = req.salon_id.as_deref().map(|s| valid::id(s).map(str::to_string)).transpose()?;
    let ev = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_SALONS)?;
        if let Some(s) = &salon {
            if permissions::communaute_du_salon(tx, s)?.as_deref() != Some(comm.as_str()) {
                return Err(Erreur::invalide("Ce salon n'existe pas dans cette communauté."));
            }
        }
        let nb: u32 = tx.query_row("SELECT COUNT(*) FROM evenements WHERE communaute_id = ?1 AND COALESCE(fin, debut + 7200000) >= ?2", params![comm, maintenant], |r| r.get(0))?;
        if nb >= EVENEMENTS_A_VENIR_MAX {
            return Err(Erreur::conflit("Trop d'événements à venir : supprime-en d'abord."));
        }
        let id = nouvel_id();
        tx.execute(
            "INSERT INTO evenements (id, communaute_id, salon_id, titre, description, debut, fin, cree_par, cree_le) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![id, comm, salon, titre, description, req.debut, req.fin, auth.id, maintenant],
        )?;
        // Qui crée un événement y va, sauf avis contraire.
        tx.execute("INSERT INTO evenement_reponses (evenement_id, utilisateur_id, reponse) VALUES (?1,?2,'oui')", params![id, auth.id])?;
        journaliser(tx, &comm, Some(&auth.id), "evenement_cree", None, &titre)?;
        lire(tx, &id)
    })?;
    prevenir(&e, &comm);
    Ok((StatusCode::CREATED, Json(ev)))
}

pub async fn repondre(State(e): State<E>, auth: Auth, Path(id): Path<String>, Corps(req): Corps<RepondreEvenement>) -> Res<Json<EvenementCommunaute>> {
    auth.humain()?;
    let id = valid::id(&id)?.to_string();
    if !["oui", "peut-etre", "non"].contains(&req.reponse.as_str()) {
        return Err(Erreur::invalide("Réponse inconnue (oui, peut-etre, non)."));
    }
    let (ev, comm) = e.db.transaction(|tx| {
        let comm: String = tx.query_row("SELECT communaute_id FROM evenements WHERE id = ?1", [&id], |r| r.get(0)).map_err(|_| Erreur::introuvable())?;
        permissions::exiger_membre(tx, &comm, &auth.id)?;
        tx.execute(
            "INSERT INTO evenement_reponses (evenement_id, utilisateur_id, reponse) VALUES (?1,?2,?3)
             ON CONFLICT(evenement_id, utilisateur_id) DO UPDATE SET reponse = ?3",
            params![id, auth.id, req.reponse],
        )?;
        Ok((lire(tx, &id)?, comm))
    })?;
    prevenir(&e, &comm);
    Ok(Json(ev))
}

pub async fn supprimer(State(e): State<E>, auth: Auth, Path(id): Path<String>) -> Res<StatusCode> {
    auth.humain()?;
    let id = valid::id(&id)?.to_string();
    let comm = e.db.transaction(|tx| {
        let (comm, cree_par, titre): (String, Option<String>, String) = tx
            .query_row("SELECT communaute_id, cree_par, titre FROM evenements WHERE id = ?1", [&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(|_| Erreur::introuvable())?;
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        if cree_par.as_deref() != Some(auth.id.as_str()) {
            permissions::exiger(&m, GERER_SALONS)?;
        }
        tx.execute("DELETE FROM evenements WHERE id = ?1", [&id])?;
        journaliser(tx, &comm, Some(&auth.id), "evenement_supprime", None, &titre)?;
        Ok(comm)
    })?;
    prevenir(&e, &comm);
    Ok(StatusCode::NO_CONTENT)
}

/// Prévient celles et ceux qui viennent, un peu avant le début. Appelé régulièrement.
pub fn rappels(e: &E) {
    let maintenant = maintenant_ms();
    let dus: Vec<(String, String, String, i64)> = e
        .db
        .avec(|c| {
            let mut st = c.prepare(
                "SELECT id, communaute_id, titre, debut FROM evenements WHERE rappel_envoye = 0 AND debut - ?1 <= ?2 AND debut >= ?2 - 3600000 LIMIT 50",
            )?;
            let v = st.query_map(params![delai_rappel_ms(), maintenant], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<Vec<_>, _>>()?;
            Ok(v)
        })
        .unwrap_or_default();
    for (id, comm, titre, debut) in dus {
        let a_prevenir: Vec<String> = e
            .db
            .avec(|c| {
                c.execute("UPDATE evenements SET rappel_envoye = 1 WHERE id = ?1", [&id])?;
                let mut st = c.prepare("SELECT utilisateur_id FROM evenement_reponses WHERE evenement_id = ?1 AND reponse IN ('oui','peut-etre')")?;
                let v = st.query_map([&id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
                Ok(v)
            })
            .unwrap_or_default();
        e.diffuser(&a_prevenir, &Evenement::EvenementRappel { communaute_id: comm, id, titre, debut });
    }
}
