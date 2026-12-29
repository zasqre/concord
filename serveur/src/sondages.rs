//! Sondages dans un salon : une question, 2 à 10 choix, un vote (ou plusieurs), clôture à la main ou à l'heure dite.
//! Un sondage n'est pas anonyme (comme les réactions) : on voit qui a voté pour quoi.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::{params, Connection, OptionalExtension};

use crate::auth::limite;
use crate::erreur::{Erreur, Res};
use crate::etat::E;
use crate::extracteurs::{Auth, Corps};
use crate::lecteurs;
use crate::messages::{hors_sourdine, publier_dans, salon_texte};
use crate::permissions;
use crate::util::{maintenant_ms, nb_caracteres, nouvel_id, texte_propre};
use crate::valid;

pub async fn creer(
    State(e): State<E>,
    auth: Auth,
    Path(salon): Path<String>,
    Corps(req): Corps<CreerSondage>,
) -> Res<(StatusCode, Json<Message>)> {
    auth.humain()?;
    let salon = valid::id(&salon)?.to_string();
    limite(&e, &format!("msg:{}", auth.id), e.cfg.limites.messages)?;
    let question = req.question.trim().to_string();
    if question.is_empty() || nb_caracteres(&question) > SONDAGE_QUESTION_MAX || !texte_propre(&question, false) {
        return Err(Erreur::invalide(format!("La question doit faire 1 à {SONDAGE_QUESTION_MAX} caractères.")));
    }
    let options: Vec<String> = req.options.iter().map(|o| o.trim().to_string()).collect();
    if options.len() < SONDAGE_OPTIONS_MIN || options.len() > SONDAGE_OPTIONS_MAX {
        return Err(Erreur::invalide(format!("Un sondage a entre {SONDAGE_OPTIONS_MIN} et {SONDAGE_OPTIONS_MAX} choix.")));
    }
    for (i, o) in options.iter().enumerate() {
        if o.is_empty() || nb_caracteres(o) > SONDAGE_OPTION_MAX || !texte_propre(o, false) {
            return Err(Erreur::invalide(format!("Chaque choix doit faire 1 à {SONDAGE_OPTION_MAX} caractères.")));
        }
        if options[..i].iter().any(|x| x.to_lowercase() == o.to_lowercase()) {
            return Err(Erreur::invalide("Deux choix sont identiques."));
        }
    }
    let ferme_le = match req.duree_min {
        None => None,
        Some(d) if (1..=10_080).contains(&d) => Some(maintenant_ms() + d as i64 * 60_000),
        Some(_) => return Err(Erreur::invalide("La durée va de 1 minute à une semaine.")),
    };
    let msg = e.db.transaction(|tx| {
        let a = permissions::acces_salon(tx, &salon, &auth.id)?;
        salon_texte(&a)?;
        permissions::exiger_droit_salon(&a, ENVOYER_MESSAGES)?;
        hors_sourdine(&a)?;
        permissions::exiger_regles_acceptees(tx, &a.communaute_id, &auth.id)?;
        let m = publier_dans(&e, tx, &auth.id, &salon, &format!("📊 {question}"))?;
        let sid = nouvel_id();
        tx.execute(
            "INSERT INTO sondages (id, message_id, question, multiple, ferme_le) VALUES (?1,?2,?3,?4,?5)",
            params![sid, m.id, question, req.multiple as i64, ferme_le],
        )?;
        for (i, o) in options.iter().enumerate() {
            tx.execute("INSERT INTO sondage_options (id, sondage_id, position, texte) VALUES (?1,?2,?3,?4)", params![nouvel_id(), sid, i as i64, o])?;
        }
        lecteurs::message(tx, &e.cle, &m.id)?.ok_or_else(Erreur::interne)
    })?;
    let dest = e.en_ligne_voyant_salon(&salon)?;
    e.diffuser(&dest, &Evenement::MessageCree(msg.clone()));
    Ok((StatusCode::CREATED, Json(msg)))
}

/// Retrouve le sondage, son message et le salon, en vérifiant que `uid` peut voir ce salon.
fn acces(c: &Connection, sid: &str, uid: &str) -> Res<(permissions::AccesSalon, String, String, String)> {
    let l: Option<(String, String, Option<String>)> = c
        .query_row(
            "SELECT s.message_id, m.salon_id, m.auteur_id FROM sondages s JOIN messages m ON m.id = s.message_id WHERE s.id = ?1",
            [sid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (mid, salon, auteur) = l.ok_or_else(Erreur::introuvable)?;
    let a = permissions::acces_salon(c, &salon, uid)?;
    Ok((a, mid, salon, auteur.unwrap_or_default()))
}

fn diffuser(e: &E, salon: &str, mid: &str, s: Sondage) {
    if let Ok(dest) = e.en_ligne_voyant_salon(salon) {
        e.diffuser(&dest, &Evenement::SondageMaj { salon_id: salon.to_string(), message_id: mid.to_string(), sondage: s });
    }
}

pub async fn voter(State(e): State<E>, auth: Auth, Path(sid): Path<String>, Corps(req): Corps<VoterSondage>) -> Res<Json<Sondage>> {
    auth.humain()?;
    let sid = valid::id(&sid)?.to_string();
    limite(&e, &format!("react:{}", auth.id), e.cfg.limites.messages)?;
    let choix: Vec<String> = req.options.iter().map(|o| valid::id(o).map(str::to_string)).collect::<Res<_>>()?;
    let (s, mid, salon) = e.db.transaction(|tx| {
        let (a, mid, salon, _) = acces(tx, &sid, &auth.id)?;
        permissions::exiger_droit_salon(&a, REAGIR)?;
        hors_sourdine(&a)?;
        let (multiple, ferme_le, clos): (i64, Option<i64>, i64) =
            tx.query_row("SELECT multiple, ferme_le, clos FROM sondages WHERE id = ?1", [&sid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        if clos != 0 || ferme_le.is_some_and(|f| f <= maintenant_ms()) {
            return Err(Erreur::conflit("Ce sondage est clos."));
        }
        if multiple == 0 && choix.len() > 1 {
            return Err(Erreur::invalide("Un seul choix possible dans ce sondage."));
        }
        for (i, o) in choix.iter().enumerate() {
            if choix[..i].contains(o) {
                return Err(Erreur::invalide("Le même choix est donné deux fois."));
            }
            let ok: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM sondage_options WHERE id = ?1 AND sondage_id = ?2)", params![o, sid], |r| r.get::<_, i64>(0))? != 0;
            if !ok {
                return Err(Erreur::invalide("Ce choix n'existe pas dans ce sondage."));
            }
        }
        tx.execute("DELETE FROM sondage_votes WHERE sondage_id = ?1 AND utilisateur_id = ?2", params![sid, auth.id])?;
        for o in &choix {
            tx.execute(
                "INSERT INTO sondage_votes (option_id, sondage_id, utilisateur_id, cree_le) VALUES (?1,?2,?3,?4)",
                params![o, sid, auth.id, maintenant_ms()],
            )?;
        }
        Ok((lecteurs::sondage(tx, &sid)?, mid, salon))
    })?;
    diffuser(&e, &salon, &mid, s.clone());
    Ok(Json(s))
}

/// Clôture : la personne qui l'a posé, ou quelqu'un qui modère les messages du salon.
pub async fn clore(State(e): State<E>, auth: Auth, Path(sid): Path<String>) -> Res<Json<Sondage>> {
    auth.humain()?;
    let sid = valid::id(&sid)?.to_string();
    let (s, mid, salon) = e.db.transaction(|tx| {
        let (a, mid, salon, auteur) = acces(tx, &sid, &auth.id)?;
        if auteur != auth.id && a.droits & GERER_MESSAGES == 0 {
            return Err(Erreur::interdit("Seule la personne qui a posé le sondage (ou un modérateur) peut le clore."));
        }
        tx.execute("UPDATE sondages SET clos = 1 WHERE id = ?1", [&sid])?;
        Ok((lecteurs::sondage(tx, &sid)?, mid, salon))
    })?;
    diffuser(&e, &salon, &mid, s.clone());
    Ok(Json(s))
}

/// Clôture les sondages dont l'heure est passée. Appelé régulièrement.
pub fn clore_expires(e: &E) {
    let dus: Vec<(String, String, String)> = e
        .db
        .avec(|c| {
            let mut st = c.prepare(
                "SELECT s.id, s.message_id, m.salon_id FROM sondages s JOIN messages m ON m.id = s.message_id
                 WHERE s.clos = 0 AND s.ferme_le IS NOT NULL AND s.ferme_le <= ?1 LIMIT 50",
            )?;
            let v = st.query_map([maintenant_ms()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<Vec<_>, _>>()?;
            Ok(v)
        })
        .unwrap_or_default();
    for (sid, mid, salon) in dus {
        let s = e.db.avec(|c| {
            c.execute("UPDATE sondages SET clos = 1 WHERE id = ?1", [&sid])?;
            lecteurs::sondage(c, &sid)
        });
        if let Ok(s) = s {
            diffuser(e, &salon, &mid, s);
        }
    }
}
