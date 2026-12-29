//! Rôles automatiques et accueil guidé.
//!
//! - Une **règle** donne (ou retire) un rôle toute seule : « Ancien » après 30 jours, « Actif » après 50 messages,
//!   « Nouveau » pendant la première semaine. Le rôle devient géré par la règle : retiré à la main, il revient.
//! - L'**accueil guidé** pose une question à chaque nouvelle personne (« Que viens-tu faire ici ? ») ; son choix
//!   lui donne un rôle, et les salons réservés à ce rôle s'ouvrent.
//!
//! Garde-fou : un rôle automatique ne peut JAMAIS porter de droit de modération ou d'administration. Sinon, écrire
//! 50 messages suffirait à devenir modérateur, et un accueil à choix ouvrirait un chemin vers l'administration.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::{params, Connection, OptionalExtension};

use crate::auth::limite;
use crate::communautes::{journaliser, notifier_droits};
use crate::erreur::{Erreur, Res};
use crate::etat::E;
use crate::extracteurs::{Auth, Corps};
use crate::permissions;
use crate::util::{maintenant_ms, nb_caracteres, nouvel_id, texte_propre};
use crate::valid;

/// Droits qu'un rôle automatique ne peut pas porter.
const SENSIBLES: u64 = ADMINISTRATEUR
    | GERER_ROLES
    | GERER_COMMUNAUTE
    | GERER_BOTS
    | GERER_SALONS
    | GERER_MESSAGES
    | EXCLURE
    | BANNIR
    | METTRE_EN_SOURDINE
    | COUPER_AUTRES
    | VOIR_JOURNAL
    | CREER_INVITATION;

/// Le rôle existe dans cette communauté, n'est pas « tout le monde », n'est pas plus haut que `m`, et n'a aucun droit sensible.
fn role_sans_danger(c: &Connection, comm: &str, rid: &str) -> Res<(i32, u64)> {
    let l: Option<(i64, i32, i64)> = c
        .query_row("SELECT permissions, position, defaut FROM roles WHERE id = ?1 AND communaute_id = ?2", params![rid, comm], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let (perms, position, defaut) = l.ok_or_else(|| Erreur::invalide("Ce rôle n'existe pas dans cette communauté."))?;
    if defaut != 0 {
        return Err(Erreur::invalide("« Tout le monde » ne peut pas être un rôle automatique."));
    }
    if perms as u64 & SENSIBLES != 0 {
        return Err(Erreur::invalide("Un rôle automatique ne peut pas avoir de droit de modération ou d'administration. Crée un rôle sans ces droits."));
    }
    Ok((position, perms as u64))
}

pub async fn lister(State(e): State<E>, auth: Auth, Path(comm): Path<String>) -> Res<Json<Vec<RegleRole>>> {
    let comm = valid::id(&comm)?.to_string();
    Ok(Json(e.db.avec(|c| {
        let m = permissions::exiger_membre(c, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_ROLES)?;
        let mut st = c.prepare("SELECT id, role_id, genre, seuil FROM regles_roles WHERE communaute_id = ?1 ORDER BY cree_le")?;
        let v = st
            .query_map([&comm], |r| Ok(RegleRole { id: r.get(0)?, role_id: r.get(1)?, genre: r.get(2)?, seuil: r.get::<_, i64>(3)? as u32 }))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    })?))
}

pub async fn creer(
    State(e): State<E>,
    auth: Auth,
    Path(comm): Path<String>,
    Corps(req): Corps<CreerRegleRole>,
) -> Res<(StatusCode, Json<RegleRole>)> {
    auth.humain()?;
    let comm = valid::id(&comm)?.to_string();
    let rid = valid::id(&req.role_id)?.to_string();
    limite(&e, &format!("creer:{}", auth.id), e.cfg.limites.creations)?;
    let (min, max) = match req.genre.as_str() {
        "anciennete_jours" | "nouveau_jours" => (1, 3650),
        "messages" => (1, 100_000),
        _ => return Err(Erreur::invalide("Genre de règle inconnu.")),
    };
    if req.seuil < min || req.seuil > max {
        return Err(Erreur::invalide(format!("Le seuil doit être entre {min} et {max}.")));
    }
    let r = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_ROLES)?;
        let (position, _) = role_sans_danger(tx, &comm, &rid)?;
        permissions::peut_gerer_role(&m, position)?;
        let nb: u32 = tx.query_row("SELECT COUNT(*) FROM regles_roles WHERE communaute_id = ?1", [&comm], |r| r.get(0))?;
        if nb >= REGLES_ROLES_MAX {
            return Err(Erreur::conflit(format!("{REGLES_ROLES_MAX} règles au plus.")));
        }
        let id = nouvel_id();
        tx.execute(
            "INSERT INTO regles_roles (id, communaute_id, role_id, genre, seuil, cree_le) VALUES (?1,?2,?3,?4,?5,?6)",
            params![id, comm, rid, req.genre, req.seuil, maintenant_ms()],
        )?;
        journaliser(tx, &comm, Some(&auth.id), "regle_role_creee", None, &format!("{} {}", req.genre, req.seuil))?;
        Ok(RegleRole { id, role_id: rid.clone(), genre: req.genre.clone(), seuil: req.seuil })
    })?;
    Ok((StatusCode::CREATED, Json(r)))
}

pub async fn supprimer(State(e): State<E>, auth: Auth, Path((comm, id)): Path<(String, String)>) -> Res<StatusCode> {
    auth.humain()?;
    let (comm, id) = (valid::id(&comm)?.to_string(), valid::id(&id)?.to_string());
    e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_ROLES)?;
        let n = tx.execute("DELETE FROM regles_roles WHERE id = ?1 AND communaute_id = ?2", params![id, comm])?;
        if n == 0 {
            return Err(Erreur::introuvable());
        }
        journaliser(tx, &comm, Some(&auth.id), "regle_role_supprimee", None, "")?;
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

/// Applique les règles d'une communauté. Renvoie le nombre de personnes dont les rôles ont changé.
pub fn appliquer(e: &E, comm: &str) -> Res<u32> {
    let maintenant = maintenant_ms();
    let touches: Vec<String> = e.db.transaction(|tx| {
        let mut st = tx.prepare("SELECT role_id, genre, seuil FROM regles_roles WHERE communaute_id = ?1")?;
        let regles = st.query_map([comm], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))?.collect::<Result<Vec<_>, _>>()?;
        drop(st);
        let mut touches: Vec<String> = vec![];
        for (rid, genre, seuil) in regles {
            // Le rôle a pu être modifié depuis : s'il est devenu sensible, la règle ne fait plus rien.
            if role_sans_danger(tx, comm, &rid).is_err() {
                continue;
            }
            let jours_ms = seuil * 86_400_000;
            // Qui DOIT avoir le rôle ?
            let doivent: Vec<String> = match genre.as_str() {
                "anciennete_jours" => {
                    let mut st = tx.prepare(
                        "SELECT m.utilisateur_id FROM membres m JOIN utilisateurs u ON u.id = m.utilisateur_id
                         WHERE m.communaute_id = ?1 AND u.est_bot = 0 AND m.rejoint_le <= ?2",
                    )?;
                    let v = st.query_map(params![comm, maintenant - jours_ms], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
                    v
                }
                "nouveau_jours" => {
                    let mut st = tx.prepare(
                        "SELECT m.utilisateur_id FROM membres m JOIN utilisateurs u ON u.id = m.utilisateur_id
                         WHERE m.communaute_id = ?1 AND u.est_bot = 0 AND m.rejoint_le > ?2",
                    )?;
                    let v = st.query_map(params![comm, maintenant - jours_ms], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
                    v
                }
                _ => {
                    let mut st = tx.prepare(
                        "SELECT m.utilisateur_id FROM membres m JOIN utilisateurs u ON u.id = m.utilisateur_id
                         WHERE m.communaute_id = ?1 AND u.est_bot = 0 AND
                           (SELECT COUNT(*) FROM messages x JOIN salons s ON s.id = x.salon_id
                            WHERE s.communaute_id = ?1 AND x.auteur_id = m.utilisateur_id) >= ?2",
                    )?;
                    let v = st.query_map(params![comm, seuil], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
                    v
                }
            };
            for uid in &doivent {
                let n = tx.execute(
                    "INSERT OR IGNORE INTO membre_roles (communaute_id, utilisateur_id, role_id) VALUES (?1,?2,?3)",
                    params![comm, uid, rid],
                )?;
                if n > 0 {
                    touches.push(uid.clone());
                }
            }
            // Le rôle « nouveau » se retire tout seul quand la période est passée.
            if genre == "nouveau_jours" {
                let mut st = tx.prepare(
                    "SELECT mr.utilisateur_id FROM membre_roles mr JOIN membres m ON m.communaute_id = mr.communaute_id AND m.utilisateur_id = mr.utilisateur_id
                     WHERE mr.communaute_id = ?1 AND mr.role_id = ?2 AND m.rejoint_le <= ?3",
                )?;
                let anciens = st.query_map(params![comm, rid, maintenant - jours_ms], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
                drop(st);
                for uid in anciens {
                    tx.execute("DELETE FROM membre_roles WHERE communaute_id = ?1 AND utilisateur_id = ?2 AND role_id = ?3", params![comm, uid, rid])?;
                    touches.push(uid);
                }
            }
        }
        touches.sort();
        touches.dedup();
        Ok(touches)
    })?;
    if !touches.is_empty() {
        notifier_droits(e, comm);
    }
    Ok(touches.len() as u32)
}

/// Applique les règles de toutes les communautés qui en ont. Appelé régulièrement.
pub fn appliquer_tout(e: &E) {
    let comms: Vec<String> = e
        .db
        .avec(|c| {
            let mut st = c.prepare("SELECT DISTINCT communaute_id FROM regles_roles")?;
            let v = st.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            Ok(v)
        })
        .unwrap_or_default();
    for c in comms {
        let _ = appliquer(e, &c);
    }
}

/// À la demande d'un administrateur : applique tout de suite, sans attendre le prochain passage.
pub async fn appliquer_maintenant(State(e): State<E>, auth: Auth, Path(comm): Path<String>) -> Res<Json<u32>> {
    auth.humain()?;
    let comm = valid::id(&comm)?.to_string();
    limite(&e, &format!("creer:{}", auth.id), e.cfg.limites.creations)?;
    e.db.avec(|c| {
        let m = permissions::exiger_membre(c, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_ROLES)
    })?;
    Ok(Json(appliquer(&e, &comm)?))
}

// ───────────────────────────── Accueil guidé ─────────────────────────────

fn lire_accueil(c: &Connection, comm: &str, uid: &str) -> Res<Accueil> {
    let question: String = c.query_row("SELECT accueil_question FROM communautes WHERE id = ?1", [comm], |r| r.get(0))?;
    let fait: i64 = c.query_row("SELECT accueil_fait FROM membres WHERE communaute_id = ?1 AND utilisateur_id = ?2", params![comm, uid], |r| r.get(0))?;
    let mut st = c.prepare_cached("SELECT id, libelle, role_id FROM accueil_choix WHERE communaute_id = ?1 ORDER BY position")?;
    let choix = st
        .query_map([comm], |r| Ok(ChoixAccueil { id: r.get(0)?, libelle: r.get(1)?, role_id: r.get(2)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Accueil { fait: fait != 0 || question.is_empty() || choix.is_empty(), question, choix })
}

pub async fn lire(State(e): State<E>, auth: Auth, Path(comm): Path<String>) -> Res<Json<Accueil>> {
    let comm = valid::id(&comm)?.to_string();
    Ok(Json(e.db.avec(|c| {
        permissions::exiger_membre(c, &comm, &auth.id)?;
        lire_accueil(c, &comm, &auth.id)
    })?))
}

pub async fn definir(State(e): State<E>, auth: Auth, Path(comm): Path<String>, Corps(req): Corps<DefinirAccueil>) -> Res<Json<Accueil>> {
    auth.humain()?;
    let comm = valid::id(&comm)?.to_string();
    limite(&e, &format!("creer:{}", auth.id), e.cfg.limites.creations)?;
    let question = req.question.trim().to_string();
    if nb_caracteres(&question) > 200 || !texte_propre(&question, false) {
        return Err(Erreur::invalide("La question fait 200 caractères au plus."));
    }
    if req.choix.len() > ACCUEIL_CHOIX_MAX || (question.is_empty() != req.choix.is_empty()) {
        return Err(Erreur::invalide(format!("Une question et de 1 à {ACCUEIL_CHOIX_MAX} choix (ou rien du tout pour désactiver).")));
    }
    let a = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_COMMUNAUTE)?;
        // Quand on active l'accueil, les personnes déjà là ne sont pas interrogées : seules les prochaines arrivées le seront.
        let avant: String = tx.query_row("SELECT accueil_question FROM communautes WHERE id = ?1", [&comm], |r| r.get(0))?;
        if avant.is_empty() && !question.is_empty() {
            tx.execute("UPDATE membres SET accueil_fait = 1 WHERE communaute_id = ?1", [&comm])?;
        }
        tx.execute("UPDATE communautes SET accueil_question = ?1 WHERE id = ?2", params![question, comm])?;
        tx.execute("DELETE FROM accueil_choix WHERE communaute_id = ?1", [&comm])?;
        for (i, ch) in req.choix.iter().enumerate() {
            let libelle = ch.libelle.trim();
            if libelle.is_empty() || nb_caracteres(libelle) > 60 || !texte_propre(libelle, false) {
                return Err(Erreur::invalide("Chaque choix fait 1 à 60 caractères."));
            }
            let rid = ch.role_id.as_deref().map(|r| valid::id(r).map(str::to_string)).transpose()?;
            if let Some(r) = &rid {
                let (position, _) = role_sans_danger(tx, &comm, r)?;
                permissions::peut_gerer_role(&m, position)?;
            }
            tx.execute(
                "INSERT INTO accueil_choix (id, communaute_id, position, libelle, role_id) VALUES (?1,?2,?3,?4,?5)",
                params![nouvel_id(), comm, i as i64, libelle, rid],
            )?;
        }
        // Celui qui règle l'accueil n'a pas besoin d'y répondre.
        tx.execute("UPDATE membres SET accueil_fait = 1 WHERE communaute_id = ?1 AND utilisateur_id = ?2", params![comm, auth.id])?;
        journaliser(tx, &comm, Some(&auth.id), "accueil_modifie", None, "")?;
        lire_accueil(tx, &comm, &auth.id)
    })?;
    Ok(Json(a))
}

pub async fn repondre(State(e): State<E>, auth: Auth, Path(comm): Path<String>, Corps(req): Corps<RepondreAccueil>) -> Res<StatusCode> {
    auth.humain()?;
    let comm = valid::id(&comm)?.to_string();
    let choix = req.choix_id.as_deref().map(|c| valid::id(c).map(str::to_string)).transpose()?;
    let donne = e.db.transaction(|tx| {
        permissions::exiger_membre(tx, &comm, &auth.id)?;
        let mut donne = false;
        if let Some(cid) = &choix {
            let role: Option<Option<String>> = tx
                .query_row("SELECT role_id FROM accueil_choix WHERE id = ?1 AND communaute_id = ?2", params![cid, comm], |r| r.get(0))
                .optional()?;
            let role = role.ok_or_else(|| Erreur::invalide("Ce choix n'existe plus."))?;
            if let Some(rid) = role {
                // Revérifié ici : le rôle a pu devenir sensible depuis que le choix a été créé.
                if role_sans_danger(tx, &comm, &rid).is_ok() {
                    let n = tx.execute(
                        "INSERT OR IGNORE INTO membre_roles (communaute_id, utilisateur_id, role_id) VALUES (?1,?2,?3)",
                        params![comm, auth.id, rid],
                    )?;
                    donne = n > 0;
                }
            }
            journaliser(tx, &comm, Some(&auth.id), "accueil_repondu", None, "")?;
        }
        tx.execute("UPDATE membres SET accueil_fait = 1 WHERE communaute_id = ?1 AND utilisateur_id = ?2", params![comm, auth.id])?;
        Ok(donne)
    })?;
    if donne {
        notifier_droits(&e, &comm);
    }
    Ok(StatusCode::NO_CONTENT)
}
