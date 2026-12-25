//! Signalements : n'importe quel membre peut signaler un message, les modérateurs (droit
//! « gérer les messages ») les traitent. On ne garde AUCUNE copie du message : le signalement
//! renvoie vers lui, et disparaît avec lui. Un signalement traité est effacé après 90 jours.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use concord_protocole::limites::*;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;

use crate::auth::limite;
use crate::communautes::journaliser;
use crate::erreur::{est_doublon, Erreur, Res};
use crate::etat::E;
use crate::extracteurs::{Auth, Corps};
use crate::lecteurs::{self, UTILISATEUR_SUPPRIME};
use crate::messages::acces_message;
use crate::permissions;
use crate::util::{maintenant_ms, nouvel_id};
use crate::valid;

fn compter_ouverts(c: &Connection, comm: &str) -> Res<u32> {
    Ok(c.query_row(
        "SELECT COUNT(*) FROM signalements WHERE communaute_id = ?1 AND traite_le IS NULL",
        [comm],
        |r| r.get::<_, u32>(0),
    )?)
}

/// Prévient, parmi les gens connectés, ceux qui peuvent traiter les signalements.
fn prevenir_moderateurs(e: &E, comm: &str) {
    let Ok(en_ligne) = e.en_ligne_dans(comm) else { return };
    let Ok(ouverts) = e.db.avec(|c| compter_ouverts(c, comm)) else { return };
    let dest: Vec<String> = en_ligne
        .into_iter()
        .filter(|u| {
            e.db.avec(|c| Ok(permissions::info_membre(c, comm, u)?.is_some_and(|m| m.a(GERER_MESSAGES)))).unwrap_or(false)
        })
        .collect();
    e.diffuser(&dest, &Evenement::SignalementsMaj { communaute_id: comm.to_string(), ouverts });
}

pub async fn signaler(State(e): State<E>, auth: Auth, Path(mid): Path<String>, Corps(req): Corps<Signaler>) -> Res<StatusCode> {
    let mid = valid::id(&mid)?.to_string();
    limite(&e, &format!("signal:{}", auth.id), e.cfg.limites.signalements)?;
    if !MOTIFS_SIGNALEMENT.contains(&req.motif.as_str()) {
        return Err(Erreur::invalide("Motif de signalement inconnu."));
    }
    let details = req
        .details
        .as_deref()
        .map(|d| valid::texte_court(d, SIGNALEMENT_DETAILS_MAX, "Détails"))
        .transpose()?
        .unwrap_or_default();
    let comm = e.db.transaction(|tx| {
        let (a, salon, auteur, _) = acces_message(tx, &mid, &auth.id)?;
        permissions::exiger_droit_salon(&a, LIRE_HISTORIQUE)?;
        if auteur.as_deref() == Some(auth.id.as_str()) {
            return Err(Erreur::invalide("Tu ne peux pas signaler ton propre message."));
        }
        let r = tx.execute(
            "INSERT INTO signalements (id, communaute_id, salon_id, message_id, signale_par, motif, details, cree_le)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![nouvel_id(), a.communaute_id, salon, mid, auth.id, req.motif, details, maintenant_ms()],
        );
        match r {
            Ok(_) => Ok(a.communaute_id),
            Err(err) if est_doublon(&err) => Err(Erreur::conflit("Tu as déjà signalé ce message.")),
            Err(err) => Err(err.into()),
        }
    })?;
    prevenir_moderateurs(&e, &comm);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Filtre {
    #[serde(default)]
    pub traites: bool,
}

/// Les signalements d'une communauté : à traiter (par défaut) ou déjà traités.
pub async fn lister(
    State(e): State<E>,
    auth: Auth,
    Path(comm): Path<String>,
    Query(f): Query<Filtre>,
) -> Res<Json<Vec<Signalement>>> {
    let comm = valid::id(&comm)?.to_string();
    let v = e.db.avec(|c| {
        let m = permissions::exiger_membre(c, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_MESSAGES)?;
        let mut st = c.prepare(
            "SELECT s.id, s.salon_id, sa.nom, s.message_id, s.signale_par, ur.pseudo, s.motif, s.details,
                    s.cree_le, s.traite_le, ut.pseudo, s.decision
             FROM signalements s
             JOIN salons sa ON sa.id = s.salon_id
             LEFT JOIN utilisateurs ur ON ur.id = s.signale_par
             LEFT JOIN utilisateurs ut ON ut.id = s.traite_par
             WHERE s.communaute_id = ?1 AND (s.traite_le IS NOT NULL) = (?2 = 1)
             ORDER BY COALESCE(s.traite_le, s.cree_le) DESC LIMIT 100",
        )?;
        let lignes = st
            .query_map(params![comm, f.traites as i64], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, i64>(8)?,
                    r.get::<_, Option<i64>>(9)?,
                    r.get::<_, Option<String>>(10)?,
                    r.get::<_, Option<String>>(11)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut res = Vec::with_capacity(lignes.len());
        for (id, salon_id, salon_nom, message_id, signale_par, signale_pseudo, motif, details, cree_le, traite_le, traite_pseudo, decision) in lignes {
            let Some(m) = lecteurs::message(c, &e.cle, &message_id)? else { continue };
            res.push(Signalement {
                id,
                communaute_id: comm.clone(),
                salon_id,
                salon_nom,
                message_id,
                message_texte: m.texte,
                auteur_id: m.auteur_id,
                auteur_pseudo: m.auteur_pseudo,
                signale_par,
                signale_par_pseudo: signale_pseudo.unwrap_or_else(|| UTILISATEUR_SUPPRIME.into()),
                motif,
                details,
                cree_le,
                traite_le,
                traite_par_pseudo: traite_pseudo,
                decision,
            });
        }
        Ok(res)
    })?;
    Ok(Json(v))
}

pub async fn traiter(
    State(e): State<E>,
    auth: Auth,
    Path(id): Path<String>,
    Corps(req): Corps<TraiterSignalement>,
) -> Res<StatusCode> {
    let id = valid::id(&id)?.to_string();
    if req.decision != "traite" && req.decision != "classe" {
        return Err(Erreur::invalide("Décision inconnue (traite ou classe)."));
    }
    let comm = e.db.transaction(|tx| {
        let comm: Option<String> = tx
            .query_row("SELECT communaute_id FROM signalements WHERE id = ?1", [&id], |r| r.get(0))
            .optional()?;
        let comm = comm.ok_or_else(Erreur::introuvable)?;
        let m = permissions::exiger_membre(tx, &comm, &auth.id).map_err(|_| Erreur::introuvable())?;
        permissions::exiger(&m, GERER_MESSAGES)?;
        let n = tx.execute(
            "UPDATE signalements SET traite_par = ?1, traite_le = ?2, decision = ?3 WHERE id = ?4 AND traite_le IS NULL",
            params![auth.id, maintenant_ms(), req.decision, id],
        )?;
        if n == 0 {
            return Err(Erreur::conflit("Ce signalement a déjà été traité."));
        }
        journaliser(tx, &comm, Some(&auth.id), "signalement_traite", None, &req.decision)?;
        Ok(comm)
    })?;
    prevenir_moderateurs(&e, &comm);
    Ok(StatusCode::NO_CONTENT)
}
