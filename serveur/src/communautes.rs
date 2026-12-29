//! Communautés : création, membres, salons, rôles, invitations, modération, journal.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use concord_protocole::limites::*;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;

use crate::auth::limite;
use crate::erreur::{est_doublon, Erreur, Res};
use crate::etat::E;
use crate::extracteurs::{Auth, Corps, Ip};
use crate::lecteurs;
use crate::permissions::{self, InfoMembre};
use crate::securite::{empreinte_jeton, nouveau_code_invitation, normaliser_code};
use crate::util::{maintenant_ms, nouvel_id};
use crate::valid;

const JOUR_MS: i64 = 24 * 3600 * 1000;

#[derive(Deserialize, Default)]
pub struct Page {
    pub avant: Option<String>,
    pub apres: Option<String>,
    pub limite: Option<u32>,
}

// ───────────────────────────── Outils ─────────────────────────────

pub fn journaliser(
    c: &Connection,
    communaute: &str,
    acteur: Option<&str>,
    action: &str,
    cible: Option<&str>,
    details: &str,
) -> Res<()> {
    let details: String = details.chars().take(300).collect();
    c.execute(
        "INSERT INTO journal (id, communaute_id, acteur_id, action, cible_id, details, cree_le)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![nouvel_id(), communaute, acteur, action, cible, details, maintenant_ms()],
    )?;
    Ok(())
}

/// Envoie à chaque membre connecté la communauté telle que LUI la voit (ses droits).
pub(crate) fn notifier_communaute(e: &E, comm: &str) {
    let Ok(dest) = e.en_ligne_dans(comm) else { return };
    e.diffuser_par(&dest, |uid| {
        e.db.avec(|c| lecteurs::communaute_pour(c, comm, uid)).ok().map(Evenement::CommunauteMaj)
    });
}

/// À appeler quand les droits de quelqu'un ont pu changer (rôle donné ou retiré, droits d'un rôle
/// ou d'un salon, propriétaire). En plus de la communauté, chaque membre connecté reçoit :
/// - ses droits à jour sur chaque salon qu'il voit (sinon son écran garde les anciens : un
///   modérateur nouvellement nommé ne verrait pas le bouton « Supprimer ») ;
/// - les salons qui viennent de lui devenir visibles ;
/// - une suppression pour ceux qu'il ne voit plus (ils disparaissent de sa liste).
pub(crate) fn notifier_droits(e: &E, comm: &str) {
    notifier_communaute(e, comm);
    crate::voix::revalider_communaute(e, comm);
    let Ok(dest) = e.en_ligne_dans(comm) else { return };
    for uid in dest {
        let evenements = e.db.avec(|c| {
            let Some(m) = permissions::info_membre(c, comm, &uid)? else { return Ok(vec![]) };
            let visibles = lecteurs::salons_visibles(c, &m)?;
            let mut tous = c.prepare_cached("SELECT id FROM salons WHERE communaute_id = ?1")?;
            let ids = tous.query_map([comm], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            let mut res: Vec<Evenement> = vec![];
            for id in ids {
                if !visibles.iter().any(|s| s.id == id) {
                    res.push(Evenement::SalonSupprime { communaute_id: comm.to_string(), id });
                }
            }
            res.extend(visibles.into_iter().map(Evenement::SalonMaj));
            Ok(res)
        });
        if let Ok(evs) = evenements {
            for ev in evs {
                e.diffuser(std::slice::from_ref(&uid), &ev);
            }
        }
    }
}

pub(crate) fn notifier_membre(e: &E, comm: &str, uid: &str) {
    let Ok(dest) = e.en_ligne_dans(comm) else { return };
    if let Ok(Some(m)) = e.db.avec(|c| lecteurs::membre(c, &e.hub, comm, uid)) {
        e.diffuser(&dest, &Evenement::MembreMaj { communaute_id: comm.to_string(), membre: m });
    }
}

fn notifier_salon(e: &E, salon_id: &str) {
    let Ok(dest) = e.en_ligne_voyant_salon(salon_id) else { return };
    e.diffuser_par(&dest, |uid| {
        e.db.avec(|c| lecteurs::salon_pour(c, salon_id, uid)).ok().map(Evenement::SalonMaj)
    });
}

fn communaute_existe_id(brut: &str) -> Res<String> {
    Ok(valid::id(brut)?.to_string())
}

// ───────────────────────────── Communautés ─────────────────────────────

pub async fn creer(
    State(e): State<E>,
    auth: Auth,
    Corps(req): Corps<CreerCommunaute>,
) -> Res<(StatusCode, Json<DetailCommunaute>)> {
    auth.humain()?;
    limite(&e, &format!("creer:{}", auth.id), e.cfg.limites.creations)?;
    let nom = valid::nom(&req.nom, NOM_MAX, "Communauté")?;
    let l = e.cfg.limites.clone();
    let detail = e.db.transaction(|tx| {
        let possedees: u32 = tx.query_row(
            "SELECT COUNT(*) FROM communautes WHERE proprietaire_id = ?1",
            [&auth.id],
            |r| r.get(0),
        )?;
        if possedees >= l.communautes_par_proprietaire {
            return Err(Erreur::conflit(format!(
                "Tu possèdes déjà {} communautés (maximum).",
                l.communautes_par_proprietaire
            )));
        }
        let rejointes: u32 =
            tx.query_row("SELECT COUNT(*) FROM membres WHERE utilisateur_id = ?1", [&auth.id], |r| r.get(0))?;
        if rejointes >= l.communautes_par_membre {
            return Err(Erreur::conflit("Tu as rejoint trop de communautés."));
        }
        let (id, now) = (nouvel_id(), maintenant_ms());
        tx.execute(
            "INSERT INTO communautes (id, nom, proprietaire_id, cree_le) VALUES (?1, ?2, ?3, ?4)",
            params![id, nom, auth.id, now],
        )?;
        tx.execute(
            "INSERT INTO roles (id, communaute_id, nom, couleur, position, permissions, defaut)
             VALUES (?1, ?2, 'tout le monde', '', 0, ?3, 1)",
            params![nouvel_id(), id, DEFAUT as i64],
        )?;
        tx.execute(
            "INSERT INTO membres (communaute_id, utilisateur_id, rejoint_le) VALUES (?1, ?2, ?3)",
            params![id, auth.id, now],
        )?;
        for (nom, genre) in [("général", "texte"), ("Vocal", "vocal")] {
            tx.execute(
                "INSERT INTO salons (id, communaute_id, nom, genre, position, cree_le) VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                params![nouvel_id(), id, nom, genre, now],
            )?;
        }
        journaliser(tx, &id, Some(&auth.id), "communaute_creee", Some(&id), &nom)?;
        let m = permissions::exiger_membre(tx, &id, &auth.id)?;
        lecteurs::detail_communaute(tx, &m)
    })?;
    Ok((StatusCode::CREATED, Json(detail)))
}

pub async fn lister(State(e): State<E>, auth: Auth) -> Res<Json<Vec<Communaute>>> {
    Ok(Json(e.db.avec(|c| lecteurs::communautes_de(c, &auth.id))?))
}

pub async fn detail(State(e): State<E>, auth: Auth, Path(id): Path<String>) -> Res<Json<DetailCommunaute>> {
    let id = communaute_existe_id(&id)?;
    Ok(Json(e.db.avec(|c| {
        let m = permissions::exiger_membre(c, &id, &auth.id)?;
        lecteurs::detail_communaute(c, &m)
    })?))
}

pub async fn modifier(
    State(e): State<E>,
    auth: Auth,
    Path(id): Path<String>,
    Corps(req): Corps<ModifierCommunaute>,
) -> Res<Json<Communaute>> {
    let id = communaute_existe_id(&id)?;
    let nom = req.nom.as_deref().map(|n| valid::nom(n, NOM_MAX, "Communauté")).transpose()?;
    let regles = req.regles.as_deref().map(valid::regles).transpose()?;
    let description = req.description.as_deref().map(|d| valid::texte_court(d, DESCRIPTION_MAX, "Description")).transpose()?;
    let role_arrivee = req.role_arrivee.as_deref().map(|r| if r.is_empty() { Ok(None) } else { valid::id(r).map(|x| Some(x.to_string())) }).transpose()?;
    let rep = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &id, &auth.id)?;
        permissions::exiger(&m, GERER_COMMUNAUTE)?;
        if let Some(d) = &description {
            tx.execute("UPDATE communautes SET description = ?1 WHERE id = ?2", params![d, id])?;
            journaliser(tx, &id, Some(&auth.id), "communaute_decrite", Some(&id), "")?;
        }
        if let Some(r) = &role_arrivee {
            if let Some(rid) = r {
                // Le rôle d'arrivée doit exister ici, ne pas être « tout le monde », et ne pas dépasser tes propres droits.
                permissions::exiger(&m, GERER_ROLES)?;
                let role = lecteurs::role(tx, rid).map_err(|_| Erreur::invalide("Ce rôle n'existe pas."))?;
                if role.communaute_id != id || role.defaut {
                    return Err(Erreur::invalide("Ce rôle ne peut pas servir de rôle d'arrivée."));
                }
                permissions::peut_accorder(&m, role.permissions)?;
            }
            tx.execute("UPDATE communautes SET role_arrivee_id = ?1 WHERE id = ?2", params![r, id])?;
            journaliser(tx, &id, Some(&auth.id), "role_arrivee_change", r.as_deref(), "")?;
        }
        if let Some(n) = &nom {
            tx.execute("UPDATE communautes SET nom = ?1 WHERE id = ?2", params![n, id])?;
            journaliser(tx, &id, Some(&auth.id), "communaute_renommee", Some(&id), n)?;
        }
        if let Some(r) = &regles {
            let actuelles: String = tx.query_row("SELECT regles FROM communautes WHERE id = ?1", [&id], |x| x.get(0))?;
            if *r != actuelles {
                // Chaque changement fait monter le numéro de version : tout le monde doit les accepter de nouveau.
                tx.execute(
                    "UPDATE communautes SET regles = ?1, regles_version = regles_version + 1 WHERE id = ?2",
                    params![r, id],
                )?;
                // Celui qui les écrit les a forcément lues.
                tx.execute(
                    "UPDATE membres SET regles_acceptees = (SELECT regles_version FROM communautes WHERE id = ?1)
                     WHERE communaute_id = ?1 AND utilisateur_id = ?2",
                    params![id, auth.id],
                )?;
                journaliser(tx, &id, Some(&auth.id), "regles_modifiees", Some(&id), "")?;
            }
        }
        lecteurs::communaute_vu_par(tx, &id, &m)
    })?;
    notifier_communaute(&e, &id);
    Ok(Json(rep))
}

/// « J'ai lu et j'accepte les règles » (dans leur version actuelle).
pub async fn accepter_regles(State(e): State<E>, auth: Auth, Path(id): Path<String>) -> Res<Json<Communaute>> {
    let id = communaute_existe_id(&id)?;
    let rep = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &id, &auth.id)?;
        tx.execute(
            "UPDATE membres SET regles_acceptees = (SELECT regles_version FROM communautes WHERE id = ?1)
             WHERE communaute_id = ?1 AND utilisateur_id = ?2",
            params![id, auth.id],
        )?;
        lecteurs::communaute_vu_par(tx, &id, &m)
    })?;
    Ok(Json(rep))
}

pub async fn supprimer(
    State(e): State<E>,
    auth: Auth,
    Path(id): Path<String>,
    Corps(req): Corps<SupprimerCommunaute>,
) -> Res<StatusCode> {
    let id = communaute_existe_id(&id)?;
    let dest = e.en_ligne_dans(&id)?;
    e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &id, &auth.id)?;
        if !m.proprietaire {
            return Err(Erreur::interdit("Seul le propriétaire peut supprimer la communauté."));
        }
        let (nom, officielle): (String, i64) =
            tx.query_row("SELECT nom, officielle FROM communautes WHERE id = ?1", [&id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if officielle != 0 {
            return Err(Erreur::conflit(
                "La communauté officielle ne peut pas être supprimée. Pour la retirer, règle CONCORD_COMMUNAUTE_OFFICIELLE=non sur le serveur.",
            ));
        }
        if req.confirmation.trim() != nom {
            return Err(Erreur::invalide("Retape le nom exact de la communauté pour confirmer."));
        }
        // Les messages (et leurs fils, réactions) partent avec les salons grâce aux liens en cascade.
        tx.execute("DELETE FROM communautes WHERE id = ?1", [&id])?;
        Ok(())
    })?;
    crate::voix::fermer_communaute(&e, &id);
    e.diffuser(&dest, &Evenement::CommunauteSupprimee { id });
    Ok(StatusCode::NO_CONTENT)
}

pub async fn transferer(
    State(e): State<E>,
    auth: Auth,
    Path(id): Path<String>,
    Corps(req): Corps<TransfererCommunaute>,
) -> Res<StatusCode> {
    let id = communaute_existe_id(&id)?;
    let nouveau = valid::id(&req.utilisateur_id)?.to_string();
    e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &id, &auth.id)?;
        if !m.proprietaire {
            return Err(Erreur::interdit("Seul le propriétaire peut transférer la communauté."));
        }
        if nouveau == auth.id {
            return Err(Erreur::invalide("Tu es déjà le propriétaire."));
        }
        permissions::info_membre(tx, &id, &nouveau)?
            .ok_or_else(|| Erreur::invalide("Cette personne n'est pas membre de la communauté."))?;
        let est_bot: i64 = tx.query_row("SELECT est_bot FROM utilisateurs WHERE id = ?1", [&nouveau], |r| r.get(0))?;
        if est_bot != 0 {
            return Err(Erreur::invalide("Un bot ne peut pas être propriétaire d'une communauté."));
        }
        let possedees: u32 = tx.query_row(
            "SELECT COUNT(*) FROM communautes WHERE proprietaire_id = ?1",
            [&nouveau],
            |r| r.get(0),
        )?;
        if possedees >= e.cfg.limites.communautes_par_proprietaire {
            return Err(Erreur::conflit("Cette personne possède déjà le maximum de communautés."));
        }
        tx.execute("UPDATE communautes SET proprietaire_id = ?1 WHERE id = ?2", params![nouveau, id])?;
        journaliser(tx, &id, Some(&auth.id), "communaute_transferee", Some(&nouveau), "")?;
        Ok(())
    })?;
    notifier_droits(&e, &id);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn quitter(State(e): State<E>, auth: Auth, Path(id): Path<String>) -> Res<StatusCode> {
    let id = communaute_existe_id(&id)?;
    e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &id, &auth.id)?;
        if m.proprietaire {
            return Err(Erreur::conflit("Le propriétaire ne peut pas quitter : transfère ou supprime la communauté."));
        }
        tx.execute(
            "DELETE FROM membres WHERE communaute_id = ?1 AND utilisateur_id = ?2",
            params![id, auth.id],
        )?;
        journaliser(tx, &id, Some(&auth.id), "membre_parti", Some(&auth.id), "")?;
        Ok(())
    })?;
    crate::voix::retirer_de_communaute(&e, &id, &auth.id);
    retirer_membre_notifs(&e, &id, &auth.id, "parti");
    Ok(StatusCode::NO_CONTENT)
}

/// Prévient les membres restants ET la personne partie (pour que son application mette à jour).
fn retirer_membre_notifs(e: &E, comm: &str, uid: &str, raison: &str) {
    let mut dest = e.en_ligne_dans(comm).unwrap_or_default();
    dest.push(uid.to_string());
    e.diffuser(
        &dest,
        &Evenement::MembreParti { communaute_id: comm.to_string(), utilisateur_id: uid.to_string(), raison: raison.to_string() },
    );
}

// ───────────────────────────── Membres ─────────────────────────────

pub async fn membres(
    State(e): State<E>,
    auth: Auth,
    Path(id): Path<String>,
    Query(page): Query<Page>,
) -> Res<Json<Vec<Membre>>> {
    let id = communaute_existe_id(&id)?;
    let limite = valid::page(page.limite) as i64;
    let apres = page.apres.unwrap_or_default();
    Ok(Json(e.db.avec(|c| {
        permissions::exiger_membre(c, &id, &auth.id)?;
        let mut st = c.prepare_cached(
            "SELECT utilisateur_id FROM membres WHERE communaute_id = ?1 AND utilisateur_id > ?2
             ORDER BY utilisateur_id LIMIT ?3",
        )?;
        let ids = st
            .query_map(params![id, apres, limite], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut res = vec![];
        for u in ids {
            if let Some(m) = lecteurs::membre(c, &e.hub, &id, &u)? {
                res.push(m);
            }
        }
        Ok(res)
    })?))
}

pub async fn modifier_membre(
    State(e): State<E>,
    auth: Auth,
    Path((comm, uid)): Path<(String, String)>,
    Corps(req): Corps<ModifierMembre>,
) -> Res<Json<Membre>> {
    let (comm, uid) = (communaute_existe_id(&comm)?, valid::id(&uid)?.to_string());
    let surnom = req
        .surnom
        .as_deref()
        .map(|s| valid::texte_court(s, SURNOM_MAX, "Surnom"))
        .transpose()?
        .map(|s| if s.is_empty() { None } else { Some(s) });
    let rep = e.db.transaction(|tx| {
        let acteur = permissions::exiger_membre(tx, &comm, &auth.id)?;
        let cible = permissions::info_membre(tx, &comm, &uid)?.ok_or_else(Erreur::introuvable)?;
        if uid != auth.id {
            permissions::exiger(&acteur, GERER_ROLES)?;
            permissions::peut_moderer(&acteur, &cible)?;
        } else if surnom.is_some() {
            // Changer son propre surnom est un droit que la communauté peut retirer (sauf aux gestionnaires de rôles).
            if acteur.base & (CHANGER_SURNOM | GERER_ROLES | ADMINISTRATEUR) == 0 && !acteur.proprietaire {
                return Err(Erreur::interdit("Tu n'as pas le droit de changer ton surnom ici."));
            }
        }
        if let Some(s) = &surnom {
            tx.execute(
                "UPDATE membres SET surnom = ?1 WHERE communaute_id = ?2 AND utilisateur_id = ?3",
                params![s, comm, uid],
            )?;
        }
        lecteurs::membre(tx, &e.hub, &comm, &uid)?.ok_or_else(Erreur::introuvable)
    })?;
    notifier_membre(&e, &comm, &uid);
    Ok(Json(rep))
}

// ───────────────────────────── Salons ─────────────────────────────

pub async fn creer_salon(
    State(e): State<E>,
    auth: Auth,
    Path(comm): Path<String>,
    Corps(req): Corps<CreerSalon>,
) -> Res<(StatusCode, Json<Salon>)> {
    let comm = communaute_existe_id(&comm)?;
    let nom = valid::nom(&req.nom, NOM_MAX, "Salon")?;
    let sujet = valid::texte_court(req.sujet.as_deref().unwrap_or(""), SUJET_MAX, "Sujet")?;
    let (salon, id) = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_SALONS)?;
        let nb: u32 = tx.query_row("SELECT COUNT(*) FROM salons WHERE communaute_id = ?1", [&comm], |r| r.get(0))?;
        if nb >= e.cfg.limites.salons_par_communaute {
            return Err(Erreur::conflit("Cette communauté a atteint le nombre maximum de salons."));
        }
        let id = nouvel_id();
        let pos: i32 = tx.query_row(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM salons WHERE communaute_id = ?1 AND genre = ?2",
            params![comm, req.genre.en_texte()],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO salons (id, communaute_id, nom, genre, sujet, position, cree_le)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, comm, nom, req.genre.en_texte(), sujet, pos, maintenant_ms()],
        )?;
        journaliser(tx, &comm, Some(&auth.id), "salon_cree", Some(&id), &nom)?;
        let p = permissions::perms_salon(tx, &m, &id)?;
        Ok((lecteurs::salon(tx, &id, p)?, id))
    })?;
    notifier_salon(&e, &id);
    Ok((StatusCode::CREATED, Json(salon)))
}

pub async fn modifier_salon(
    State(e): State<E>,
    auth: Auth,
    Path(id): Path<String>,
    Corps(req): Corps<ModifierSalon>,
) -> Res<Json<Salon>> {
    let id = valid::id(&id)?.to_string();
    let nom = req.nom.as_deref().map(|n| valid::nom(n, NOM_MAX, "Salon")).transpose()?;
    let sujet = req.sujet.as_deref().map(|s| valid::texte_court(s, SUJET_MAX, "Sujet")).transpose()?;
    if req.mode_lent_s.is_some_and(|m| m > 6 * 3600) {
        return Err(Erreur::invalide("Mode lent : 6 heures maximum."));
    }
    let (salon, comm) = e.db.transaction(|tx| {
        let acces = permissions::acces_salon(tx, &id, &auth.id)?;
        permissions::exiger(&acces.membre, GERER_SALONS)?;
        if let Some(n) = &nom {
            tx.execute("UPDATE salons SET nom = ?1 WHERE id = ?2", params![n, id])?;
        }
        if let Some(s) = &sujet {
            tx.execute("UPDATE salons SET sujet = ?1 WHERE id = ?2", params![s, id])?;
        }
        if let Some(m) = req.mode_lent_s {
            tx.execute("UPDATE salons SET mode_lent_s = ?1 WHERE id = ?2", params![m, id])?;
        }
        if let Some(p) = req.position {
            tx.execute("UPDATE salons SET position = ?1 WHERE id = ?2", params![p.clamp(0, 1000), id])?;
        }
        journaliser(tx, &acces.communaute_id, Some(&auth.id), "salon_modifie", Some(&id), nom.as_deref().unwrap_or(""))?;
        Ok((lecteurs::salon(tx, &id, acces.droits)?, acces.communaute_id))
    })?;
    let _ = comm;
    notifier_salon(&e, &id);
    Ok(Json(salon))
}

pub async fn supprimer_salon(State(e): State<E>, auth: Auth, Path(id): Path<String>) -> Res<StatusCode> {
    let id = valid::id(&id)?.to_string();
    let dest = e.en_ligne_voyant_salon(&id)?;
    let comm = e.db.transaction(|tx| {
        let acces = permissions::acces_salon(tx, &id, &auth.id)?;
        permissions::exiger(&acces.membre, GERER_SALONS)?;
        let nb: u32 = tx.query_row(
            "SELECT COUNT(*) FROM salons WHERE communaute_id = ?1 AND genre = 'texte'",
            [&acces.communaute_id],
            |r| r.get(0),
        )?;
        if acces.genre == "texte" && nb <= 1 {
            return Err(Erreur::conflit("Une communauté doit garder au moins un salon texte."));
        }
        let nom: String = tx.query_row("SELECT nom FROM salons WHERE id = ?1", [&id], |r| r.get(0))?;
        tx.execute("DELETE FROM salons WHERE id = ?1", [&id])?;
        journaliser(tx, &acces.communaute_id, Some(&auth.id), "salon_supprime", Some(&id), &nom)?;
        Ok(acces.communaute_id)
    })?;
    crate::voix::fermer_salon(&e, &id);
    e.diffuser(&dest, &Evenement::SalonSupprime { communaute_id: comm, id });
    Ok(StatusCode::NO_CONTENT)
}

pub async fn droits_salon(
    State(e): State<E>,
    auth: Auth,
    Path(id): Path<String>,
) -> Res<Json<Vec<DroitsSalonCible>>> {
    let id = valid::id(&id)?.to_string();
    Ok(Json(e.db.avec(|c| {
        let acces = permissions::acces_salon(c, &id, &auth.id)?;
        permissions::exiger(&acces.membre, GERER_SALONS)?;
        let mut st = c.prepare_cached(
            "SELECT cible_type, cible_id, autoriser, refuser FROM salon_droits WHERE salon_id = ?1 ORDER BY cible_type, cible_id",
        )?;
        let v = st
            .query_map([&id], |r| {
                let t: String = r.get(0)?;
                Ok(DroitsSalonCible {
                    cible: if t == "role" { CibleDroits::Role } else { CibleDroits::Membre },
                    cible_id: r.get(1)?,
                    autoriser: r.get::<_, i64>(2)? as u64,
                    refuser: r.get::<_, i64>(3)? as u64,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    })?))
}

fn cible_texte(t: &str) -> Res<&'static str> {
    match t {
        "role" => Ok("role"),
        "membre" => Ok("membre"),
        _ => Err(Erreur::invalide("Cible inconnue (role ou membre).")),
    }
}

pub async fn definir_droits_salon(
    State(e): State<E>,
    auth: Auth,
    Path((id, cible, cible_id)): Path<(String, String, String)>,
    Corps(req): Corps<DroitsSalon>,
) -> Res<StatusCode> {
    let id = valid::id(&id)?.to_string();
    let cible = cible_texte(&cible)?;
    let cible_id = valid::id(&cible_id)?.to_string();
    e.db.transaction(|tx| {
        // D'abord : as-tu le droit de toucher à ce salon ? Ensuite seulement, on regarde ce que tu demandes.
        let acces = permissions::acces_salon(tx, &id, &auth.id)?;
        permissions::exiger(&acces.membre, GERER_SALONS)?;
        // Seuls les droits qui ont un sens dans un salon peuvent être réglés, et un même droit
        // ne peut pas être à la fois autorisé et refusé.
        if (req.autoriser | req.refuser) & !DE_SALON != 0 {
            return Err(Erreur::invalide("Ces permissions ne se règlent pas au niveau d'un salon."));
        }
        if req.autoriser & req.refuser != 0 {
            return Err(Erreur::invalide("Un droit ne peut pas être autorisé et refusé en même temps."));
        }
        // On ne peut pas autoriser ce qu'on n'a pas soi-même dans ce salon.
        if !acces.membre.est_admin() && req.autoriser & !acces.droits != 0 {
            return Err(Erreur::interdit("Tu ne peux pas autoriser un droit que tu n'as pas ici."));
        }
        // La cible doit appartenir à la même communauté.
        let existe: bool = if cible == "role" {
            tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM roles WHERE id = ?1 AND communaute_id = ?2)",
                [&cible_id, &acces.communaute_id],
                |r| r.get::<_, i64>(0),
            )? != 0
        } else {
            permissions::info_membre(tx, &acces.communaute_id, &cible_id)?.is_some()
        };
        if !existe {
            return Err(Erreur::introuvable());
        }
        if req.autoriser == 0 && req.refuser == 0 {
            tx.execute(
                "DELETE FROM salon_droits WHERE salon_id = ?1 AND cible_type = ?2 AND cible_id = ?3",
                params![id, cible, cible_id],
            )?;
        } else {
            tx.execute(
                "INSERT INTO salon_droits (salon_id, cible_type, cible_id, autoriser, refuser) VALUES (?1,?2,?3,?4,?5)
                 ON CONFLICT (salon_id, cible_type, cible_id) DO UPDATE SET autoriser = ?4, refuser = ?5",
                params![id, cible, cible_id, req.autoriser as i64, req.refuser as i64],
            )?;
        }
        journaliser(tx, &acces.communaute_id, Some(&auth.id), "salon_droits", Some(&id), cible)?;
        Ok(acces.communaute_id)
    })
    .map(|comm| notifier_droits(&e, &comm))?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn retirer_droits_salon(
    State(e): State<E>,
    auth: Auth,
    Path((id, cible, cible_id)): Path<(String, String, String)>,
) -> Res<StatusCode> {
    definir_droits_salon(State(e), auth, Path((id, cible, cible_id)), Corps(DroitsSalon { autoriser: 0, refuser: 0 })).await
}

// ───────────────────────────── Rôles ─────────────────────────────

fn renumeroter(tx: &Connection, comm: &str, ordre: &[String]) -> Res<()> {
    for (i, id) in ordre.iter().enumerate() {
        tx.execute("UPDATE roles SET position = ?1 WHERE id = ?2 AND communaute_id = ?3", params![i as i64 + 1, id, comm])?;
    }
    Ok(())
}

fn roles_ordonnes(tx: &Connection, comm: &str) -> Res<Vec<String>> {
    let mut st = tx.prepare_cached("SELECT id FROM roles WHERE communaute_id = ?1 AND defaut = 0 ORDER BY position, id")?;
    let v = st.query_map([comm], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

pub async fn creer_role(
    State(e): State<E>,
    auth: Auth,
    Path(comm): Path<String>,
    Corps(req): Corps<CreerRole>,
) -> Res<(StatusCode, Json<Role>)> {
    let comm = communaute_existe_id(&comm)?;
    let nom = valid::nom(&req.nom, NOM_MAX, "Rôle")?;
    let couleur = valid::couleur(req.couleur.as_deref().unwrap_or(""))?;
    let perms = req.permissions.unwrap_or(0);
    let role = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_ROLES)?;
        permissions::peut_accorder(&m, perms)?;
        let nb: u32 = tx.query_row("SELECT COUNT(*) FROM roles WHERE communaute_id = ?1", [&comm], |r| r.get(0))?;
        if nb >= e.cfg.limites.roles_par_communaute {
            return Err(Erreur::conflit("Nombre maximum de rôles atteint."));
        }
        // Le nouveau rôle se place juste au-dessus de « tout le monde » ; les autres montent d'un cran.
        tx.execute("UPDATE roles SET position = position + 1 WHERE communaute_id = ?1 AND position >= 1", [&comm])?;
        let id = nouvel_id();
        tx.execute(
            "INSERT INTO roles (id, communaute_id, nom, couleur, position, permissions, defaut) VALUES (?1,?2,?3,?4,1,?5,0)",
            params![id, comm, nom, couleur, perms as i64],
        )?;
        journaliser(tx, &comm, Some(&auth.id), "role_cree", Some(&id), &nom)?;
        lecteurs::role(tx, &id)
    })?;
    if let Ok(dest) = e.en_ligne_dans(&comm) {
        e.diffuser(&dest, &Evenement::RoleMaj(role.clone()));
    }
    Ok((StatusCode::CREATED, Json(role)))
}

pub async fn modifier_role(
    State(e): State<E>,
    auth: Auth,
    Path((comm, rid)): Path<(String, String)>,
    Corps(req): Corps<ModifierRole>,
) -> Res<Json<Role>> {
    let (comm, rid) = (communaute_existe_id(&comm)?, valid::id(&rid)?.to_string());
    let nom = req.nom.as_deref().map(|n| valid::nom(n, NOM_MAX, "Rôle")).transpose()?;
    let couleur = req.couleur.as_deref().map(valid::couleur).transpose()?;
    let role = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_ROLES)?;
        let r = lecteurs::role(tx, &rid)?;
        if r.communaute_id != comm {
            return Err(Erreur::introuvable());
        }
        if r.defaut {
            // « tout le monde » : seuls ses droits peuvent changer.
            if nom.is_some() || couleur.is_some() || req.position.is_some() {
                return Err(Erreur::invalide("Le rôle « tout le monde » ne peut changer que de permissions."));
            }
        } else {
            permissions::peut_gerer_role(&m, r.position)?;
        }
        if let Some(p) = req.permissions {
            permissions::peut_accorder(&m, p)?;
            // On ne peut pas retirer à un rôle des droits qu'on n'a pas soi-même : sinon on
            // pourrait désarmer un modérateur plus puissant (ce n'est pas la hiérarchie qui protège ici).
            if !m.proprietaire && (r.permissions & !p) & !m.base != 0 {
                return Err(Erreur::interdit("Tu ne peux pas retirer des droits que tu n'as pas toi-même."));
            }
            tx.execute("UPDATE roles SET permissions = ?1 WHERE id = ?2", params![p as i64, rid])?;
        }
        if let Some(n) = &nom {
            tx.execute("UPDATE roles SET nom = ?1 WHERE id = ?2", params![n, rid])?;
        }
        if let Some(cl) = &couleur {
            tx.execute("UPDATE roles SET couleur = ?1 WHERE id = ?2", params![cl, rid])?;
        }
        if let Some(pos) = req.position {
            let mut ordre = roles_ordonnes(tx, &comm)?;
            ordre.retain(|x| *x != rid);
            let voulu = (pos.max(1) as usize - 1).min(ordre.len());
            // Un rôle ne peut pas être placé au niveau ou au-dessus de son propre rôle.
            if !m.proprietaire && (voulu as i32 + 1) >= m.position {
                return Err(Erreur::interdit("Tu ne peux pas placer un rôle au niveau ou au-dessus du tien."));
            }
            ordre.insert(voulu, rid.clone());
            renumeroter(tx, &comm, &ordre)?;
        }
        journaliser(tx, &comm, Some(&auth.id), "role_modifie", Some(&rid), "")?;
        lecteurs::role(tx, &rid)
    })?;
    if let Ok(dest) = e.en_ligne_dans(&comm) {
        e.diffuser(&dest, &Evenement::RoleMaj(role.clone()));
    }
    notifier_droits(&e, &comm);
    Ok(Json(role))
}

pub async fn supprimer_role(
    State(e): State<E>,
    auth: Auth,
    Path((comm, rid)): Path<(String, String)>,
) -> Res<StatusCode> {
    let (comm, rid) = (communaute_existe_id(&comm)?, valid::id(&rid)?.to_string());
    e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_ROLES)?;
        let r = lecteurs::role(tx, &rid)?;
        if r.communaute_id != comm {
            return Err(Erreur::introuvable());
        }
        if r.defaut {
            return Err(Erreur::invalide("Le rôle « tout le monde » ne peut pas être supprimé."));
        }
        permissions::peut_gerer_role(&m, r.position)?;
        tx.execute("DELETE FROM salon_droits WHERE cible_type = 'role' AND cible_id = ?1", [&rid])?;
        tx.execute("DELETE FROM roles WHERE id = ?1", [&rid])?;
        let ordre = roles_ordonnes(tx, &comm)?;
        renumeroter(tx, &comm, &ordre)?;
        journaliser(tx, &comm, Some(&auth.id), "role_supprime", Some(&rid), &r.nom)?;
        Ok(())
    })?;
    if let Ok(dest) = e.en_ligne_dans(&comm) {
        e.diffuser(&dest, &Evenement::RoleSupprime { communaute_id: comm.clone(), id: rid });
    }
    notifier_droits(&e, &comm);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn donner_role(
    State(e): State<E>,
    auth: Auth,
    Path((comm, uid, rid)): Path<(String, String, String)>,
) -> Res<StatusCode> {
    changer_role_membre(e, auth, comm, uid, rid, true).await
}

pub async fn retirer_role(
    State(e): State<E>,
    auth: Auth,
    Path((comm, uid, rid)): Path<(String, String, String)>,
) -> Res<StatusCode> {
    changer_role_membre(e, auth, comm, uid, rid, false).await
}

async fn changer_role_membre(e: E, auth: Auth, comm: String, uid: String, rid: String, donner: bool) -> Res<StatusCode> {
    let (comm, uid, rid) = (communaute_existe_id(&comm)?, valid::id(&uid)?.to_string(), valid::id(&rid)?.to_string());
    e.db.transaction(|tx| {
        let acteur = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&acteur, GERER_ROLES)?;
        let cible = permissions::info_membre(tx, &comm, &uid)?.ok_or_else(Erreur::introuvable)?;
        let r = lecteurs::role(tx, &rid)?;
        if r.communaute_id != comm || r.defaut {
            return Err(Erreur::introuvable());
        }
        permissions::peut_gerer_role(&acteur, r.position)?;
        // Donner un rôle = donner ses droits : on ne peut donner que ce qu'on a soi-même.
        if donner {
            permissions::peut_accorder(&acteur, r.permissions)?;
        }
        // Sur un autre membre, il faut le dominer ; sur soi-même, seulement retirer un rôle.
        if uid != auth.id {
            permissions::peut_moderer(&acteur, &cible)?;
        } else if donner && !acteur.proprietaire {
            return Err(Erreur::interdit("Tu ne peux pas t'attribuer un rôle toi-même."));
        }
        if donner {
            tx.execute(
                "INSERT OR IGNORE INTO membre_roles (communaute_id, utilisateur_id, role_id) VALUES (?1,?2,?3)",
                params![comm, uid, rid],
            )?;
        } else {
            tx.execute(
                "DELETE FROM membre_roles WHERE communaute_id = ?1 AND utilisateur_id = ?2 AND role_id = ?3",
                params![comm, uid, rid],
            )?;
        }
        journaliser(tx, &comm, Some(&auth.id), if donner { "role_donne" } else { "role_retire" }, Some(&uid), &r.nom)?;
        Ok(())
    })?;
    notifier_membre(&e, &comm, &uid);
    notifier_droits(&e, &comm);
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────────── Modération ─────────────────────────────

pub async fn exclure(
    State(e): State<E>,
    auth: Auth,
    Path((comm, uid)): Path<(String, String)>,
    Corps(req): Corps<Sanction>,
) -> Res<StatusCode> {
    let (comm, uid) = (communaute_existe_id(&comm)?, valid::id(&uid)?.to_string());
    let raison = valid::texte_court(req.raison.as_deref().unwrap_or(""), RAISON_MAX, "Raison")?;
    e.db.transaction(|tx| {
        let acteur = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&acteur, EXCLURE)?;
        let cible = permissions::info_membre(tx, &comm, &uid)?.ok_or_else(Erreur::introuvable)?;
        permissions::peut_moderer(&acteur, &cible)?;
        tx.execute("DELETE FROM membres WHERE communaute_id = ?1 AND utilisateur_id = ?2", params![comm, uid])?;
        journaliser(tx, &comm, Some(&auth.id), "membre_exclu", Some(&uid), &raison)?;
        Ok(())
    })?;
    crate::voix::retirer_de_communaute(&e, &comm, &uid);
    retirer_membre_notifs(&e, &comm, &uid, "exclu");
    Ok(StatusCode::NO_CONTENT)
}

pub async fn bannir(
    State(e): State<E>,
    auth: Auth,
    Path((comm, uid)): Path<(String, String)>,
    Corps(req): Corps<Sanction>,
) -> Res<StatusCode> {
    let (comm, uid) = (communaute_existe_id(&comm)?, valid::id(&uid)?.to_string());
    let raison = valid::texte_court(req.raison.as_deref().unwrap_or(""), RAISON_MAX, "Raison")?;
    let jours = req.effacer_messages_jours.unwrap_or(0);
    if jours > 7 {
        return Err(Erreur::invalide("On ne peut effacer que les 7 derniers jours de messages."));
    }
    let etait_membre = e.db.transaction(|tx| {
        let acteur = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&acteur, BANNIR)?;
        let existe: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM utilisateurs WHERE id = ?1)", [&uid], |r| r.get::<_, i64>(0))? != 0;
        if !existe {
            return Err(Erreur::introuvable());
        }
        let cible = permissions::info_membre(tx, &comm, &uid)?;
        match &cible {
            Some(c) => permissions::peut_moderer(&acteur, c)?,
            None if uid == auth.id => return Err(Erreur::interdit("Tu ne peux pas faire ça sur toi-même.")),
            None => {}
        }
        let proprio: String = tx.query_row("SELECT proprietaire_id FROM communautes WHERE id = ?1", [&comm], |r| r.get(0))?;
        if proprio == uid {
            return Err(Erreur::interdit("On ne peut pas agir sur le propriétaire."));
        }
        tx.execute(
            "INSERT INTO bannis (communaute_id, utilisateur_id, raison, par, cree_le) VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT (communaute_id, utilisateur_id) DO UPDATE SET raison = ?3, par = ?4, cree_le = ?5",
            params![comm, uid, raison, auth.id, maintenant_ms()],
        )?;
        tx.execute("DELETE FROM membres WHERE communaute_id = ?1 AND utilisateur_id = ?2", params![comm, uid])?;
        if jours > 0 {
            let depuis = maintenant_ms() - jours as i64 * JOUR_MS;
            let mut st = tx.prepare(
                "SELECT m.id FROM messages m JOIN salons s ON s.id = m.salon_id
                 WHERE s.communaute_id = ?1 AND m.auteur_id = ?2 AND m.cree_le >= ?3",
            )?;
            let ids = st.query_map(params![comm, uid, depuis], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            drop(st);
            for id in ids {
                crate::auth::supprimer_message_et_fil(tx, &id)?;
            }
        }
        journaliser(tx, &comm, Some(&auth.id), "membre_banni", Some(&uid), &raison)?;
        Ok(cible.is_some())
    })?;
    if etait_membre {
        crate::voix::retirer_de_communaute(&e, &comm, &uid);
        retirer_membre_notifs(&e, &comm, &uid, "banni");
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn debannir(
    State(e): State<E>,
    auth: Auth,
    Path((comm, uid)): Path<(String, String)>,
) -> Res<StatusCode> {
    let (comm, uid) = (communaute_existe_id(&comm)?, valid::id(&uid)?.to_string());
    e.db.transaction(|tx| {
        let acteur = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&acteur, BANNIR)?;
        let n = tx.execute("DELETE FROM bannis WHERE communaute_id = ?1 AND utilisateur_id = ?2", params![comm, uid])?;
        if n == 0 {
            return Err(Erreur::introuvable());
        }
        journaliser(tx, &comm, Some(&auth.id), "membre_debanni", Some(&uid), "")?;
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn bannis(State(e): State<E>, auth: Auth, Path(comm): Path<String>) -> Res<Json<Vec<Banni>>> {
    let comm = communaute_existe_id(&comm)?;
    Ok(Json(e.db.avec(|c| {
        let m = permissions::exiger_membre(c, &comm, &auth.id)?;
        permissions::exiger(&m, BANNIR)?;
        let mut st = c.prepare_cached(
            "SELECT b.utilisateur_id, u.pseudo, b.raison, b.par, b.cree_le FROM bannis b
             JOIN utilisateurs u ON u.id = b.utilisateur_id WHERE b.communaute_id = ?1 ORDER BY b.cree_le DESC LIMIT 500",
        )?;
        let v = st
            .query_map([&comm], |r| {
                Ok(Banni { utilisateur_id: r.get(0)?, pseudo: r.get(1)?, raison: r.get(2)?, par: r.get(3)?, cree_le: r.get(4)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    })?))
}

pub async fn sourdine(
    State(e): State<E>,
    auth: Auth,
    Path((comm, uid)): Path<(String, String)>,
    Corps(req): Corps<Sanction>,
) -> Res<StatusCode> {
    let (comm, uid) = (communaute_existe_id(&comm)?, valid::id(&uid)?.to_string());
    let raison = valid::texte_court(req.raison.as_deref().unwrap_or(""), RAISON_MAX, "Raison")?;
    let duree = req.duree_s.ok_or_else(|| Erreur::invalide("Précise une durée."))?;
    if !(10..=28 * 24 * 3600).contains(&duree) {
        return Err(Erreur::invalide("Durée : de 10 secondes à 28 jours."));
    }
    e.db.transaction(|tx| {
        let acteur = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&acteur, METTRE_EN_SOURDINE)?;
        let cible = permissions::info_membre(tx, &comm, &uid)?.ok_or_else(Erreur::introuvable)?;
        permissions::peut_moderer(&acteur, &cible)?;
        // Comme sur les autres plateformes : on ne met pas un administrateur en sourdine
        // (sauf si l'on est le propriétaire).
        if cible.est_admin() && !acteur.proprietaire {
            return Err(Erreur::interdit("On ne peut pas mettre un administrateur en sourdine."));
        }
        let jusqua = maintenant_ms() + duree as i64 * 1000;
        tx.execute(
            "UPDATE membres SET sourdine_jusqua = ?1 WHERE communaute_id = ?2 AND utilisateur_id = ?3",
            params![jusqua, comm, uid],
        )?;
        journaliser(tx, &comm, Some(&auth.id), "membre_sourdine", Some(&uid), &raison)?;
        Ok(())
    })?;
    crate::voix::forcer_muet_communaute(&e, &comm, &uid, true);
    notifier_membre(&e, &comm, &uid);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn fin_sourdine(
    State(e): State<E>,
    auth: Auth,
    Path((comm, uid)): Path<(String, String)>,
) -> Res<StatusCode> {
    let (comm, uid) = (communaute_existe_id(&comm)?, valid::id(&uid)?.to_string());
    e.db.transaction(|tx| {
        let acteur = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&acteur, METTRE_EN_SOURDINE)?;
        permissions::info_membre(tx, &comm, &uid)?.ok_or_else(Erreur::introuvable)?;
        tx.execute(
            "UPDATE membres SET sourdine_jusqua = NULL WHERE communaute_id = ?1 AND utilisateur_id = ?2",
            params![comm, uid],
        )?;
        journaliser(tx, &comm, Some(&auth.id), "sourdine_levee", Some(&uid), "")?;
        Ok(())
    })?;
    crate::voix::forcer_muet_communaute(&e, &comm, &uid, false);
    notifier_membre(&e, &comm, &uid);
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────────── Invitations ─────────────────────────────

/// Texte lié au code chiffré : un code chiffré recopié sur une autre ligne ne se déchiffre pas.
fn lien_invitation(hash: &str) -> Vec<u8> {
    format!("inv|{hash}").into_bytes()
}

pub async fn creer_invitation(
    State(e): State<E>,
    auth: Auth,
    Path(comm): Path<String>,
    Corps(req): Corps<CreerInvitation>,
) -> Res<(StatusCode, Json<Invitation>)> {
    let comm = communaute_existe_id(&comm)?;
    limite(&e, &format!("creer:{}", auth.id), e.cfg.limites.creations)?;
    if req.utilisations_max.is_some_and(|n| !(1..=1000).contains(&n)) {
        return Err(Erreur::invalide("Nombre d'utilisations : de 1 à 1000."));
    }
    let duree = req.duree_s.unwrap_or(7 * 24 * 3600);
    if !(60..=30 * 24 * 3600).contains(&duree) {
        return Err(Erreur::invalide("Durée : de 1 minute à 30 jours."));
    }
    let inv = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, CREER_INVITATION)?;
        let actives: u32 = tx.query_row(
            "SELECT COUNT(*) FROM invitations WHERE communaute_id = ?1 AND (expire_le IS NULL OR expire_le > ?2)",
            params![comm, maintenant_ms()],
            |r| r.get(0),
        )?;
        if actives >= e.cfg.limites.invitations_actives {
            return Err(Erreur::conflit("Trop d'invitations actives : supprime-en avant d'en créer."));
        }
        let code = nouveau_code_invitation();
        let hash = empreinte_jeton(&code);
        let (nonce, chiffre) = e.cle.sceller(&lien_invitation(&hash), code.as_bytes()).map_err(|err| {
            tracing::error!("chiffrement d'une invitation : {err}");
            Erreur::interne()
        })?;
        let (cree, expire) = (maintenant_ms(), maintenant_ms() + duree as i64 * 1000);
        tx.execute(
            "INSERT INTO invitations (code_hash, code_nonce, code_chiffre, communaute_id, cree_par, cree_le, expire_le, utilisations_max)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![hash, nonce.to_vec(), chiffre, comm, auth.id, cree, expire, req.utilisations_max],
        )?;
        journaliser(tx, &comm, Some(&auth.id), "invitation_creee", None, "")?;
        Ok(Invitation {
            code,
            communaute_id: comm.clone(),
            cree_par: Some(auth.id.clone()),
            cree_le: cree,
            expire_le: Some(expire),
            utilisations_max: req.utilisations_max,
            utilisations: 0,
        })
    })?;
    Ok((StatusCode::CREATED, Json(inv)))
}

pub async fn lister_invitations(State(e): State<E>, auth: Auth, Path(comm): Path<String>) -> Res<Json<Vec<Invitation>>> {
    let comm = communaute_existe_id(&comm)?;
    Ok(Json(e.db.avec(|c| {
        let m = permissions::exiger_membre(c, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_COMMUNAUTE)?;
        let mut st = c.prepare_cached(
            "SELECT code_hash, code_nonce, code_chiffre, communaute_id, cree_par, cree_le, expire_le, utilisations_max, utilisations
             FROM invitations WHERE communaute_id = ?1 ORDER BY cree_le DESC LIMIT 200",
        )?;
        let lignes = st
            .query_map([&comm], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Vec<u8>>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                    Invitation {
                        code: String::new(),
                        communaute_id: r.get(3)?,
                        cree_par: r.get(4)?,
                        cree_le: r.get(5)?,
                        expire_le: r.get(6)?,
                        utilisations_max: r.get(7)?,
                        utilisations: r.get(8)?,
                    },
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut v = vec![];
        for (hash, nonce, chiffre, mut inv) in lignes {
            match e.cle.ouvrir(&lien_invitation(&hash), &nonce, &chiffre).and_then(|b| String::from_utf8(b).ok()) {
                Some(code) => {
                    inv.code = code;
                    v.push(inv);
                }
                None => tracing::error!("invitation illisible (clé changée ou base altérée)"),
            }
        }
        Ok(v)
    })?))
}

pub async fn supprimer_invitation(State(e): State<E>, auth: Auth, Path(code): Path<String>) -> Res<StatusCode> {
    let hash = empreinte_jeton(&normaliser_code(&code));
    e.db.transaction(|tx| {
        let ligne: Option<(String, Option<String>)> = tx
            .query_row("SELECT communaute_id, cree_par FROM invitations WHERE code_hash = ?1", [&hash], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((comm, createur)) = ligne else { return Err(Erreur::introuvable()) };
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        if createur.as_deref() != Some(auth.id.as_str()) {
            permissions::exiger(&m, GERER_COMMUNAUTE)?;
        }
        tx.execute("DELETE FROM invitations WHERE code_hash = ?1", [&hash])?;
        journaliser(tx, &comm, Some(&auth.id), "invitation_supprimee", None, "")?;
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

/// Une invitation est valable si elle n'a pas expiré et n'est pas épuisée.
fn invitation_valable(c: &Connection, code: &str) -> Res<Option<(String, Option<u32>, u32)>> {
    let ligne: Option<(String, Option<i64>, Option<u32>, u32)> = c
        .query_row(
            "SELECT communaute_id, expire_le, utilisations_max, utilisations FROM invitations WHERE code_hash = ?1",
            [empreinte_jeton(code)],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    Ok(ligne.and_then(|(comm, expire, max, n)| {
        let ok = expire.is_none_or(|x| x > maintenant_ms()) && max.is_none_or(|m| n < m);
        ok.then_some((comm, max, n))
    }))
}

pub async fn apercu_invitation(
    State(e): State<E>,
    auth: Auth,
    Ip(ip): Ip,
    Path(code): Path<String>,
) -> Res<Json<ApercuInvitation>> {
    limite(&e, &format!("inv:{ip}"), e.cfg.limites.invitations_rejoindre)?;
    limite(&e, &format!("inv:{}", auth.id), e.cfg.limites.invitations_rejoindre)?;
    let code = normaliser_code(&code);
    Ok(Json(e.db.avec(|c| {
        let (comm, _, _) = invitation_valable(c, &code)?.ok_or_else(Erreur::introuvable)?;
        let nom: String = c.query_row("SELECT nom FROM communautes WHERE id = ?1", [&comm], |r| r.get(0))?;
        Ok(ApercuInvitation { communaute_nom: nom, nb_membres: lecteurs::nb_membres(c, &comm)? })
    })?))
}

/// Ajoute quelqu'un à une communauté (à appeler dans une transaction). Renvoie la communauté telle qu'il la voit,
/// et `true` s'il vient bien d'arriver (`false` s'il en faisait déjà partie).
/// Refuse les bannis, les communautés pleines et ceux qui en ont déjà rejoint trop ; donne le rôle d'arrivée.
pub fn admettre(tx: &Connection, comm: &str, uid: &str, l: &crate::config::Limites) -> Res<(DetailCommunaute, bool)> {
    let banni: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM bannis WHERE communaute_id = ?1 AND utilisateur_id = ?2)",
        [comm, uid],
        |r| r.get::<_, i64>(0),
    )? != 0;
    if banni {
        return Err(Erreur::interdit("Tu ne peux pas rejoindre cette communauté."));
    }
    if let Some(m) = permissions::info_membre(tx, comm, uid)? {
        // Déjà membre : rien à faire.
        return Ok((lecteurs::detail_communaute(tx, &m)?, false));
    }
    let rejointes: u32 = tx.query_row("SELECT COUNT(*) FROM membres WHERE utilisateur_id = ?1", [uid], |r| r.get(0))?;
    if rejointes >= l.communautes_par_membre {
        return Err(Erreur::conflit("Tu as rejoint trop de communautés."));
    }
    if lecteurs::nb_membres(tx, comm)? >= l.membres_par_communaute {
        return Err(Erreur::conflit("Cette communauté est pleine."));
    }
    inserer_membre(tx, comm, uid)?;
    journaliser(tx, comm, Some(uid), "membre_rejoint", Some(uid), "")?;
    let m = permissions::exiger_membre(tx, comm, uid)?;
    Ok((lecteurs::detail_communaute(tx, &m)?, true))
}

/// Écrit l'appartenance et donne le rôle d'arrivée s'il y en a un (sans aucune des vérifications d'`admettre`).
pub(crate) fn inserer_membre(tx: &Connection, comm: &str, uid: &str) -> Res<()> {
    tx.execute(
        "INSERT INTO membres (communaute_id, utilisateur_id, rejoint_le) VALUES (?1,?2,?3)",
        params![comm, uid, maintenant_ms()],
    )
    .map_err(|err| if est_doublon(&err) { Erreur::conflit("Déjà membre.") } else { err.into() })?;
    tx.execute(
        "INSERT OR IGNORE INTO membre_roles (communaute_id, utilisateur_id, role_id)
         SELECT ?1, ?2, role_arrivee_id FROM communautes WHERE id = ?1 AND role_arrivee_id IS NOT NULL",
        params![comm, uid],
    )?;
    Ok(())
}

pub async fn rejoindre(
    State(e): State<E>,
    auth: Auth,
    Ip(ip): Ip,
    Path(code): Path<String>,
) -> Res<Json<DetailCommunaute>> {
    auth.humain()?;
    limite(&e, &format!("inv:{ip}"), e.cfg.limites.invitations_rejoindre)?;
    limite(&e, &format!("inv:{}", auth.id), e.cfg.limites.invitations_rejoindre)?;
    let code = normaliser_code(&code);
    let l = e.cfg.limites.clone();
    let (detail, comm, nouveau) = e.db.transaction(|tx| {
        let (comm, _, _) = invitation_valable(tx, &code)?
            .ok_or_else(|| Erreur::invalide("Invitation invalide ou expirée."))?;
        let (detail, nouveau) = admettre(tx, &comm, &auth.id, &l)?;
        if nouveau {
            tx.execute("UPDATE invitations SET utilisations = utilisations + 1 WHERE code_hash = ?1", [empreinte_jeton(&code)])?;
        }
        Ok((detail, comm, nouveau))
    })?;
    if nouveau {
        notifier_membre(&e, &comm, &auth.id);
        crate::bots_integres::bienvenue(&e, &comm, &auth.id);
    }
    Ok(Json(detail))
}

// ───────────────────────────── Journal ─────────────────────────────

pub async fn journal(
    State(e): State<E>,
    auth: Auth,
    Path(comm): Path<String>,
    Query(page): Query<Page>,
) -> Res<Json<Vec<EntreeJournal>>> {
    let comm = communaute_existe_id(&comm)?;
    let limite = valid::page(page.limite) as i64;
    let avant = page.avant.unwrap_or_else(|| "g".repeat(32)); // « g » > tout identifiant hexadécimal
    Ok(Json(e.db.avec(|c| {
        let m: InfoMembre = permissions::exiger_membre(c, &comm, &auth.id)?;
        permissions::exiger(&m, VOIR_JOURNAL)?;
        let mut st = c.prepare_cached(
            "SELECT j.id, j.acteur_id, u.pseudo, j.action, j.cible_id, j.details, j.cree_le FROM journal j
             LEFT JOIN utilisateurs u ON u.id = j.acteur_id
             WHERE j.communaute_id = ?1 AND j.id < ?2 ORDER BY j.id DESC LIMIT ?3",
        )?;
        let v = st
            .query_map(params![comm, avant, limite], |r| {
                Ok(EntreeJournal {
                    id: r.get(0)?,
                    acteur_id: r.get(1)?,
                    acteur_pseudo: r.get(2)?,
                    action: r.get(3)?,
                    cible_id: r.get(4)?,
                    details: r.get(5)?,
                    cree_le: r.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    })?))
}
