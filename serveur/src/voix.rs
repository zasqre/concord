//! Salons vocaux et appels directs : le serveur ne fait QUE de la mise en relation.
//!
//! Il tient la liste de qui est dans quel salon vocal / quel appel, vérifie les droits,
//! et fait passer les messages de coordination WebRTC (offre, réponse, candidats ICE).
//! La voix et la vidéo, elles, circulent directement d'une application à l'autre
//! (chiffrées par WebRTC) : le serveur ne les voit jamais.
//!
//! Règle de verrouillage : on ne tient JAMAIS le verrou de `voix` pendant qu'on parle à la
//! base de données, ni pendant qu'on envoie des événements.

use concord_protocole::limites::SIGNAL_MAX_OCTETS;
use concord_protocole::perms::*;
use concord_protocole::*;
use serde_json::Value;
use axum::extract::State;
use axum::Json;
use base64::Engine;
use hmac::{Hmac, Mac};
use std::sync::Arc;

use crate::auth::limite;
use crate::extracteurs::Auth;
use crate::erreur::{Erreur, Res};
use crate::etat::{Appel, EnVoix, SalonVoix, E};
use crate::permissions;
use crate::util::{maintenant_ms, nouvel_id};

/// Combien de temps ça sonne chez la personne appelée (l'appel reste ensuite ouvert, sans sonnerie, jusqu'à 5 minutes).
pub const DELAI_SONNERIE_MS: i64 = 45_000;


// ───────────────────────────── Diffusion de l'état d'un salon ─────────────────────────────

fn evenement_etat(e: &E, salon_id: &str, communaute_id: &str) -> Evenement {
    let v = e.voix.verrou();
    let participants = v
        .salons
        .get(salon_id)
        .map(|s| s.participants.iter().map(|p| p.participant.clone()).collect())
        .unwrap_or_default();
    Evenement::VoixEtat { communaute_id: communaute_id.to_string(), salon_id: salon_id.to_string(), participants }
}

fn diffuser_salon(e: &E, salon_id: &str, communaute_id: &str) {
    let ev = evenement_etat(e, salon_id, communaute_id);
    if let Ok(dest) = e.en_ligne_voyant_salon(salon_id) {
        e.diffuser(&dest, &ev);
    }
}

/// Retire `uid` de sa place vocale (sous verrou) et renvoie (salon, communauté) à rediffuser.
fn sortir_du_salon(v: &mut crate::etat::VoixInterne, uid: &str) -> Option<(String, String)> {
    let (salon, _) = v.place.remove(uid)?;
    let comm = v.salons.get(&salon).map(|s| s.communaute_id.clone()).unwrap_or_default();
    if let Some(s) = v.salons.get_mut(&salon) {
        s.participants.retain(|p| p.participant.utilisateur_id != uid);
        if s.participants.is_empty() {
            v.salons.remove(&salon);
        }
    }
    Some((salon, comm))
}

// ───────────────────────────── Salons vocaux ─────────────────────────────

pub fn rejoindre(e: &E, uid: &str, pseudo: &str, conn: u64, salon_id: &str) -> Res<()> {
    let (comm, force) = e.db.avec(|c| {
        let a = permissions::acces_salon(c, salon_id, uid)?;
        if a.genre != "vocal" {
            return Err(Erreur::invalide("Ce salon n'est pas un salon vocal."));
        }
        permissions::exiger_droit_salon(&a, CONNEXION_VOCALE)?;
        permissions::exiger_regles_acceptees(c, &a.communaute_id, uid)?;
        let en_sourdine = a.membre.sourdine_jusqua.is_some_and(|s| s > maintenant_ms());
        Ok((a.communaute_id.clone(), a.droits & PARLER == 0 || en_sourdine))
    })?;
    let ancien = {
        let mut v = e.voix.verrou();
        if v.appel_de.contains_key(uid) {
            return Err(Erreur::conflit("Termine d'abord ton appel en cours."));
        }
        let deja_ici = v.place.get(uid).is_some_and(|(s, _)| s == salon_id);
        let plein = v.salons.get(salon_id).is_some_and(|s| {
            s.participants.len() >= e.cfg.max_voix && !s.participants.iter().any(|p| p.participant.utilisateur_id == uid)
        });
        if plein {
            return Err(Erreur::conflit("Ce salon vocal est plein."));
        }
        let ancien = if deja_ici { None } else { sortir_du_salon(&mut v, uid) };
        let s = v
            .salons
            .entry(salon_id.to_string())
            .or_insert_with(|| SalonVoix { communaute_id: comm.clone(), participants: vec![] });
        s.participants.retain(|p| p.participant.utilisateur_id != uid);
        s.participants.push(EnVoix {
            connexion: conn,
            participant: ParticipantVoix {
                utilisateur_id: uid.to_string(),
                pseudo: pseudo.to_string(),
                muet: false,
                sourd: false,
                camera: false,
                ecran: false,
                muet_force: force,
                main_levee: false,
            },
        });
        v.place.insert(uid.to_string(), (salon_id.to_string(), conn));
        ancien
    };
    if let Some((s, c)) = ancien {
        diffuser_salon(e, &s, &c);
    }
    diffuser_salon(e, salon_id, &comm);
    Ok(())
}

pub fn quitter(e: &E, uid: &str, conn: u64) {
    let sortie = {
        let mut v = e.voix.verrou();
        if v.place.get(uid).is_some_and(|(_, c)| *c == conn) {
            sortir_du_salon(&mut v, uid)
        } else {
            None
        }
    };
    if let Some((s, c)) = sortie {
        diffuser_salon(e, &s, &c);
    }
}

/// Ce que la personne annonce d'elle-même dans le salon vocal.
#[derive(Clone, Copy)]
pub struct EtatDemande {
    pub muet: bool,
    pub sourd: bool,
    pub camera: bool,
    pub ecran: bool,
    pub main: bool,
}

pub fn maj_etat(e: &E, uid: &str, conn: u64, etat: EtatDemande) -> Res<()> {
    let EtatDemande { muet, sourd, camera, ecran, main } = etat;
    let salon = {
        let v = e.voix.verrou();
        match v.place.get(uid) {
            Some((s, c)) if *c == conn => s.clone(),
            _ => return Err(Erreur::invalide("Tu n'es dans aucun salon vocal.")),
        }
    };
    let comm = e.db.avec(|c| {
        let a = permissions::acces_salon(c, &salon, uid)?;
        if camera {
            permissions::exiger_droit_salon(&a, VIDEO)?;
        }
        if ecran {
            permissions::exiger_droit_salon(&a, PARTAGE_ECRAN)?;
        }
        Ok(a.communaute_id)
    })?;
    {
        let mut v = e.voix.verrou();
        if let Some(s) = v.salons.get_mut(&salon) {
            if let Some(p) = s.participants.iter_mut().find(|p| p.participant.utilisateur_id == uid) {
                p.participant.muet = muet;
                p.participant.sourd = sourd;
                p.participant.camera = camera;
                p.participant.ecran = ecran;
                p.participant.main_levee = main;
            }
        }
    }
    diffuser_salon(e, &salon, &comm);
    Ok(())
}

/// Un modérateur coupe (ou rend) le micro de quelqu'un dans un salon vocal.
pub fn couper(e: &E, acteur: &str, salon_id: &str, cible: &str, muet: bool) -> Res<()> {
    let comm = e.db.avec(|c| {
        let a = permissions::acces_salon(c, salon_id, acteur)?;
        permissions::exiger_droit_salon(&a, COUPER_AUTRES)?;
        let cible_m = permissions::info_membre(c, &a.communaute_id, cible)?.ok_or_else(Erreur::introuvable)?;
        permissions::peut_moderer(&a.membre, &cible_m)?;
        Ok(a.communaute_id)
    })?;
    {
        let mut v = e.voix.verrou();
        let s = v.salons.get_mut(salon_id).ok_or_else(Erreur::introuvable)?;
        let p = s
            .participants
            .iter_mut()
            .find(|p| p.participant.utilisateur_id == cible)
            .ok_or_else(Erreur::introuvable)?;
        p.participant.muet_force = muet;
    }
    diffuser_salon(e, salon_id, &comm);
    Ok(())
}

pub fn forcer_muet_communaute(e: &E, comm: &str, uid: &str, muet: bool) {
    let salon = {
        let mut v = e.voix.verrou();
        let mut trouve = None;
        for (id, s) in v.salons.iter_mut() {
            if s.communaute_id == comm {
                if let Some(p) = s.participants.iter_mut().find(|p| p.participant.utilisateur_id == uid) {
                    p.participant.muet_force = muet;
                    trouve = Some(id.clone());
                }
            }
        }
        trouve
    };
    if let Some(s) = salon {
        diffuser_salon(e, &s, comm);
    }
}

pub fn retirer_de_communaute(e: &E, comm: &str, uid: &str) {
    let sortie = {
        let mut v = e.voix.verrou();
        let ici = v
            .place
            .get(uid)
            .and_then(|(s, _)| v.salons.get(s))
            .is_some_and(|s| s.communaute_id == comm);
        if ici {
            sortir_du_salon(&mut v, uid)
        } else {
            None
        }
    };
    if let Some((s, c)) = sortie {
        diffuser_salon(e, &s, &c);
    }
}

/// Après un changement de rôles ou de droits : refait la vérification pour chaque personne
/// qui est dans un salon vocal de cette communauté. Qui n'a plus le droit de voir le salon ou
/// de s'y connecter en est retiré aussitôt ; qui perd ou retrouve le droit de parler voit son
/// micro forcé (ou libéré) sans avoir à se reconnecter.
pub fn revalider_communaute(e: &E, comm: &str) {
    // 1. Qui est où (sous verrou, sans toucher à la base de données).
    let presents: Vec<(String, String)> = {
        let v = e.voix.verrou();
        v.salons
            .iter()
            .filter(|(_, s)| s.communaute_id == comm)
            .flat_map(|(id, s)| s.participants.iter().map(move |p| (id.clone(), p.participant.utilisateur_id.clone())))
            .collect()
    };
    if presents.is_empty() {
        return;
    }
    // 2. Ce que chacun a le droit de faire maintenant (base de données, hors verrou).
    let verdicts: Vec<(String, String, Option<bool>)> = presents
        .into_iter()
        .map(|(salon, uid)| {
            let v = e.db.avec(|c| {
                let a = permissions::acces_salon(c, &salon, &uid)?;
                permissions::exiger_droit_salon(&a, CONNEXION_VOCALE)?;
                let en_sourdine = a.membre.sourdine_jusqua.is_some_and(|s| s > maintenant_ms());
                Ok(a.droits & PARLER == 0 || en_sourdine)
            });
            (salon, uid, v.ok())
        })
        .collect();
    // 3. On applique (sous verrou), puis on prévient tout le monde.
    let mut a_diffuser: Vec<(String, String)> = vec![];
    {
        let mut v = e.voix.verrou();
        for (salon, uid, verdict) in verdicts {
            let toujours_la = v.place.get(&uid).is_some_and(|(s, _)| *s == salon);
            if !toujours_la {
                continue;
            }
            match verdict {
                None => {
                    if let Some(x) = sortir_du_salon(&mut v, &uid) {
                        a_diffuser.push(x);
                    }
                }
                Some(force) => {
                    if let Some(p) = v
                        .salons
                        .get_mut(&salon)
                        .and_then(|s| s.participants.iter_mut().find(|p| p.participant.utilisateur_id == uid))
                    {
                        if p.participant.muet_force != force {
                            p.participant.muet_force = force;
                            a_diffuser.push((salon.clone(), comm.to_string()));
                        }
                    }
                }
            }
        }
    }
    a_diffuser.sort();
    a_diffuser.dedup();
    for (s, c) in a_diffuser {
        diffuser_salon(e, &s, &c);
    }
}

pub fn fermer_salon(e: &E, salon_id: &str) {
    let mut v = e.voix.verrou();
    if let Some(s) = v.salons.remove(salon_id) {
        for p in s.participants {
            v.place.remove(&p.participant.utilisateur_id);
        }
    }
}

pub fn fermer_communaute(e: &E, comm: &str) {
    let mut v = e.voix.verrou();
    let ids: Vec<String> = v.salons.iter().filter(|(_, s)| s.communaute_id == comm).map(|(id, _)| id.clone()).collect();
    for id in ids {
        if let Some(s) = v.salons.remove(&id) {
            for p in s.participants {
                v.place.remove(&p.participant.utilisateur_id);
            }
        }
    }
}

// ───────────────────────────── Appels directs ─────────────────────────────

fn envoyer_a(e: &E, uid: &str, ev: &Evenement) {
    e.diffuser(&[uid.to_string()], ev);
}

fn etat_pour(a: &Appel, uid: &str, etat: EtatAppel) -> Evenement {
    Evenement::AppelEtat {
        appel_id: a.id.clone(),
        etat,
        avec: a.autre(uid).to_string(),
        presents: a.presents(),
        expire_le: a.expire_le(),
        restant_ms: a.expire_le().map(|t| (t - maintenant_ms()).max(0)),
    }
}

/// Dit aux deux personnes où en est l'appel (qui y est, quand il se fermera tout seul).
fn notifier_etat(e: &E, a: &Appel, etat: EtatAppel) {
    envoyer_a(e, &a.appelant, &etat_pour(a, &a.appelant, etat));
    envoyer_a(e, &a.appele, &etat_pour(a, &a.appele, etat));
}

fn resume_pour(a: &Appel, uid: &str, conn: Option<u64>) -> ResumeAppel {
    let entrant = a.appele == uid && a.conn_appele.is_none();
    ResumeAppel {
        appel_id: a.id.clone(),
        avec: a.autre(uid).to_string(),
        avec_pseudo: (a.appele == uid).then(|| a.pseudo_appelant.clone()),
        etat: a.etat,
        presents: a.presents(),
        expire_le: a.expire_le(),
        restant_ms: a.expire_le().map(|t| (t - maintenant_ms()).max(0)),
        age_ms: (maintenant_ms() - a.cree_le).max(0),
        entrant,
        ici: conn.is_some() && a.conn_de(uid) == conn,
    }
}

/// Les appels ouverts qui concernent `uid`.
fn appels_de(e: &E, uid: &str, conn: Option<u64>) -> Vec<ResumeAppel> {
    let v = e.voix.verrou();
    v.appels.values().filter(|a| a.participant(uid)).map(|a| resume_pour(a, uid, conn)).collect()
}

/// À la (re)connexion d'une fenêtre : lui donne la liste exacte de ses appels ouverts, et les appels manqués
/// pendant qu'elle n'était pas là. Le client en déduit ce qui n'existe plus (appels « fantômes »).
pub fn synchroniser(e: &E, uid: &str, conn: u64) {
    let appels = appels_de(e, uid, Some(conn));
    let manques = e.voix.verrou().manques.remove(uid).unwrap_or_default();
    let envoyer = |ev: &Evenement| {
        if let Ok(t) = serde_json::to_string(ev) {
            e.hub.envoyer_connexion(uid, conn, &Arc::new(t));
        }
    };
    envoyer(&Evenement::AppelsActifs { appels });
    for (de, de_pseudo, a_le) in manques {
        envoyer(&Evenement::AppelManque { de, de_pseudo, a_le });
    }
}

/// `GET /appels` : la même liste, à la demande (au retour d'une application restée en arrière-plan, par exemple).
pub async fn lister_appels(State(e): State<E>, auth: Auth) -> Res<Json<ReponseAppels>> {
    limite(&e, &format!("appels-liste:{}", auth.id), (60, 60))?;
    Ok(Json(ReponseAppels { appels: appels_de(&e, &auth.id, None) }))
}

fn supprimer_appel(v: &mut crate::etat::VoixInterne, id: &str) -> Option<Appel> {
    let a = v.appels.remove(id)?;
    for u in [&a.appelant, &a.appele] {
        if v.appel_de.get(u).is_some_and(|x| x == id) {
            v.appel_de.remove(u);
        }
    }
    Some(a)
}

/// L'appel est fini pour tout le monde. `etat` : `Termine`, `Refuse` ou `Manque`.
/// Si la personne appelée n'a rien vu (hors ligne), on garde de quoi lui dire qu'elle a manqué un appel.
fn clore(e: &E, a: Appel, etat: EtatAppel) {
    if etat == EtatAppel::Manque && a.conn_appele.is_none() && !e.hub.en_ligne(&a.appele) {
        let mut v = e.voix.verrou();
        let liste = v.manques.entry(a.appele.clone()).or_default();
        liste.push((a.appelant.clone(), a.pseudo_appelant.clone(), a.cree_le));
        if liste.len() > 10 {
            liste.remove(0);
        }
    }
    let mut fini = a;
    fini.conn_appelant = None;
    fini.conn_appele = None;
    fini.seul_depuis = None;
    notifier_etat(e, &fini, etat);
}

/// Met `uid` dans l'appel `id` (première arrivée, retour après être parti, ou réponse de la personne appelée).
fn entrer(v: &mut crate::etat::VoixInterne, id: &str, uid: &str, conn: u64) -> Res<Appel> {
    if v.place.contains_key(uid) {
        return Err(Erreur::conflit("Quitte d'abord ton salon vocal."));
    }
    if v.appel_de.get(uid).is_some_and(|autre| autre != id) {
        return Err(Erreur::conflit("Tu es déjà dans un autre appel."));
    }
    let a = v.appels.get_mut(id).ok_or_else(Erreur::introuvable)?;
    if !a.participant(uid) {
        return Err(Erreur::introuvable());
    }
    if a.conn_de(uid).is_some_and(|c| c != conn) {
        return Err(Erreur::conflit("Tu es déjà dans cet appel, sur une autre fenêtre."));
    }
    a.mettre_conn(uid, Some(conn));
    if uid == a.appele {
        a.etat = EtatAppel::EnCours;
    }
    a.seul_depuis = if a.nb_presents() >= 2 { None } else { Some(a.seul_depuis.unwrap_or_else(maintenant_ms)) };
    let a = a.clone();
    v.appel_de.insert(uid.to_string(), id.to_string());
    Ok(a)
}

pub fn appel_inviter(e: &E, uid: &str, pseudo: &str, conn: u64, a_uid: &str) -> Res<()> {
    limite(e, &format!("appel:{uid}"), (10, 60))?;
    if a_uid == uid {
        return Err(Erreur::invalide("Tu ne peux pas t'appeler toi-même."));
    }
    e.db.avec(|c| {
        // Mêmes règles que les messages privés : on ne sonne que chez quelqu'un qu'on connaît,
        // qui ne nous a pas bloqué. Sinon la réponse est « introuvable » (on ne révèle rien).
        if !permissions::se_connaissent(c, uid, a_uid)? || permissions::bloque_entre(c, uid, a_uid)? {
            return Err(Erreur::introuvable());
        }
        Ok(())
    })?;
    // Une personne hors ligne peut être appelée : l'appel reste ouvert (5 minutes au plus) et sonnera chez elle
    // dès qu'elle ouvrira Concord.
    let (appel, nouveau) = {
        let mut v = e.voix.verrou();
        if v.appel_de.contains_key(uid) || v.place.contains_key(uid) {
            return Err(Erreur::conflit("Tu es déjà en appel ou dans un salon vocal."));
        }
        // Un appel est déjà ouvert entre vous (l'un de vous l'a quitté, ou l'autre vous appelait) : on y retourne.
        let existant = v.appels.values().find(|a| a.participant(uid) && a.participant(a_uid)).map(|a| a.id.clone());
        if let Some(id) = existant {
            (entrer(&mut v, &id, uid, conn)?, false)
        } else {
            let maintenant = maintenant_ms();
            // Occupée : déjà dans un appel, ou en train de sonner chez elle pour quelqu'un d'autre.
            let sonne_deja = v
                .appels
                .values()
                .any(|x| x.appele == a_uid && x.conn_appele.is_none() && x.etat == EtatAppel::Sonne && maintenant - x.cree_le < DELAI_SONNERIE_MS);
            if v.appel_de.contains_key(a_uid) || v.place.contains_key(a_uid) || sonne_deja {
                return Err(Erreur::conflit("Cette personne est déjà en appel."));
            }
            let a = Appel {
                id: nouvel_id(),
                appelant: uid.to_string(),
                pseudo_appelant: pseudo.to_string(),
                appele: a_uid.to_string(),
                etat: EtatAppel::Sonne,
                conn_appelant: Some(conn),
                conn_appele: None,
                cree_le: maintenant,
                seul_depuis: Some(maintenant),
            };
            v.appel_de.insert(uid.to_string(), a.id.clone());
            v.appels.insert(a.id.clone(), a.clone());
            (a, true)
        }
    };
    if nouveau {
        envoyer_a(e, a_uid, &Evenement::AppelEntrant { appel_id: appel.id.clone(), de: uid.to_string(), de_pseudo: pseudo.to_string() });
        envoyer_a(e, uid, &etat_pour(&appel, uid, EtatAppel::Sonne));
    } else {
        notifier_etat(e, &appel, appel.etat);
    }
    Ok(())
}

pub fn appel_repondre(e: &E, uid: &str, conn: u64, appel_id: &str, accepter: bool) -> Res<()> {
    let (appel, etat) = {
        let mut v = e.voix.verrou();
        let a = v.appels.get(appel_id).cloned().ok_or_else(Erreur::introuvable)?;
        // Seule la personne appelée peut répondre.
        if a.appele != uid {
            return Err(Erreur::introuvable());
        }
        if accepter {
            let a2 = entrer(&mut v, appel_id, uid, conn)?;
            (a2, EtatAppel::EnCours)
        } else {
            // Refuser n'a de sens que tant qu'on n'est jamais venu dans l'appel.
            if a.etat != EtatAppel::Sonne {
                return Err(Erreur::introuvable());
            }
            supprimer_appel(&mut v, appel_id);
            (a, EtatAppel::Refuse)
        }
    };
    if etat == EtatAppel::Refuse {
        clore(e, appel, etat);
    } else {
        notifier_etat(e, &appel, etat);
    }
    Ok(())
}

/// Revenir dans un appel ouvert qu'on avait quitté.
pub fn appel_rejoindre(e: &E, uid: &str, conn: u64, appel_id: &str) -> Res<()> {
    limite(e, &format!("appel-retour:{uid}"), (30, 60))?;
    let appel = {
        let mut v = e.voix.verrou();
        entrer(&mut v, appel_id, uid, conn)?
    };
    notifier_etat(e, &appel, appel.etat);
    Ok(())
}

/// Quitter l'appel. Il continue pour l'autre personne ; il se ferme quand plus personne n'y est
/// (ou, plus tard, quand une seule personne y reste trop longtemps).
pub fn appel_terminer(e: &E, uid: &str, appel_id: &str) -> Res<()> {
    enum Suite {
        Reste(Appel),
        Fini(Appel, EtatAppel),
    }
    let suite = {
        let mut v = e.voix.verrou();
        let a = v.appels.get_mut(appel_id).ok_or_else(Erreur::introuvable)?;
        if !a.participant(uid) {
            return Err(Erreur::introuvable());
        }
        if a.conn_de(uid).is_none() {
            // Déjà parti : rien à faire.
            return Ok(());
        }
        a.mettre_conn(uid, None);
        let jamais_venu = a.etat == EtatAppel::Sonne;
        if a.nb_presents() == 0 {
            // Plus personne : fini. Raccrocher avant que l'autre ait décroché = appel manqué pour lui.
            let etat = if jamais_venu { EtatAppel::Manque } else { EtatAppel::Termine };
            let a = supprimer_appel(&mut v, appel_id).ok_or_else(Erreur::introuvable)?;
            Suite::Fini(a, etat)
        } else {
            a.seul_depuis = Some(a.seul_depuis.unwrap_or_else(maintenant_ms));
            let a = a.clone();
            if v.appel_de.get(uid).is_some_and(|x| x == appel_id) {
                v.appel_de.remove(uid);
            }
            Suite::Reste(a)
        }
    };
    match suite {
        Suite::Reste(a) => notifier_etat(e, &a, a.etat),
        Suite::Fini(a, etat) => {
            // Le départ de la dernière personne est aussi à annoncer à celle qui vient de partir.
            clore(e, a, etat);
        }
    }
    Ok(())
}

/// Ferme l'appel pour tout le monde, quoi qu'il arrive (blocage, compte supprimé…).
fn fermer_pour_tous(e: &E, id: &str, etat: EtatAppel) {
    let a = {
        let mut v = e.voix.verrou();
        supprimer_appel(&mut v, id)
    };
    if let Some(a) = a {
        clore(e, a, etat);
    }
}

pub fn terminer_appels_entre(e: &E, a: &str, b: &str) {
    let ids: Vec<String> = {
        let v = e.voix.verrou();
        v.appels.values().filter(|x| x.participant(a) && x.participant(b)).map(|x| x.id.clone()).collect()
    };
    for id in ids {
        fermer_pour_tous(e, &id, EtatAppel::Termine);
    }
}

/// À appeler régulièrement : un appel où une seule personne reste depuis plus de 5 minutes se ferme
/// (« manqué » si l'autre n'est jamais venue).
pub fn nettoyer_appels_expires(e: &E) {
    let expires: Vec<(String, EtatAppel)> = {
        let v = e.voix.verrou();
        let now = maintenant_ms();
        v.appels
            .values()
            .filter(|a| a.expire_le().is_some_and(|t| now >= t))
            .map(|a| (a.id.clone(), if a.etat == EtatAppel::Sonne { EtatAppel::Manque } else { EtatAppel::Termine }))
            .collect()
    };
    for (id, etat) in expires {
        fermer_pour_tous(e, &id, etat);
    }
}

// ───────────────────────────── Signalisation ─────────────────────────────

pub fn signal(e: &E, uid: &str, conn: u64, a_uid: &str, donnees: Value) -> Res<()> {
    limite(e, &format!("sig:{uid}"), e.cfg.limites.signal)?;
    let texte = serde_json::to_string(&donnees).map_err(|_| Erreur::invalide("Signal invalide."))?;
    if texte.len() > SIGNAL_MAX_OCTETS {
        return Err(Erreur::trop_gros());
    }
    let cible_conn = {
        let v = e.voix.verrou();
        // 1. Même salon vocal ?
        let en_salon = match (v.place.get(uid), v.place.get(a_uid)) {
            (Some((s1, c1)), Some((s2, c2))) if s1 == s2 && *c1 == conn => Some(*c2),
            _ => None,
        };
        // 2. Ou appel direct entre nous deux, où nous sommes tous les deux présents ?
        let en_appel = v.appel_de.get(uid).and_then(|id| v.appels.get(id)).and_then(|a| {
            if a.autre(uid) != a_uid || a.conn_de(uid) != Some(conn) {
                return None;
            }
            a.conn_de(a_uid)
        });
        en_salon.or(en_appel)
    };
    // Aucune relation d'appel avec cette personne : on ne relaie RIEN (sinon n'importe qui
    // pourrait envoyer des messages à n'importe qui via le serveur).
    let Some(cible_conn) = cible_conn else {
        return Err(Erreur::interdit("Aucun appel ni salon vocal en commun avec cette personne."));
    };
    let msg = Arc::new(
        serde_json::to_string(&Evenement::Signal { de: uid.to_string(), donnees }).map_err(|_| Erreur::interne())?,
    );
    e.hub.envoyer_connexion(a_uid, cible_conn, &msg);
    Ok(())
}

// ───────────────────────────── Nettoyage ─────────────────────────────

/// Une connexion se ferme : elle quitte sa place vocale et sort de ses appels (qui continuent pour l'autre personne).
pub fn connexion_fermee(e: &E, uid: &str, conn: u64) {
    quitter(e, uid, conn);
    let a_quitter: Option<String> = {
        let v = e.voix.verrou();
        v.appel_de.get(uid).and_then(|id| v.appels.get(id)).and_then(|a| (a.conn_de(uid) == Some(conn)).then(|| a.id.clone()))
    };
    if let Some(id) = a_quitter {
        let _ = appel_terminer(e, uid, &id);
    }
}

/// Compte supprimé : on retire la personne de partout.
pub fn retirer_utilisateur(e: &E, uid: &str) {
    let (sortie, appels) = {
        let mut v = e.voix.verrou();
        let sortie = sortir_du_salon(&mut v, uid);
        v.manques.remove(uid);
        for liste in v.manques.values_mut() {
            liste.retain(|(de, _, _)| de != uid);
        }
        (sortie, v.appels.values().filter(|a| a.participant(uid)).map(|a| a.id.clone()).collect::<Vec<_>>())
    };
    if let Some((s, c)) = sortie {
        diffuser_salon(e, &s, &c);
    }
    for id in appels {
        fermer_pour_tous(e, &id, EtatAppel::Termine);
    }
}

// ───────────────────────────── Serveurs STUN / TURN ─────────────────────────────

pub const DUREE_IDENTIFIANTS_TURN_S: u32 = 3600;

/// Identifiants TURN « temporaires » (méthode de coturn : `use-auth-secret`) : le nom contient la date
/// d'expiration, le mot de passe est une signature HMAC-SHA1 de ce nom. Rien n'est stocké côté serveur,
/// et un identifiant volé cesse de marcher au bout d'une heure.
fn identifiants_turn(secret: &str, uid: &str, maintenant_s: u64) -> (String, String) {
    let username = format!("{}:{}", maintenant_s + u64::from(DUREE_IDENTIFIANTS_TURN_S), uid);
    let mut mac = <Hmac<sha1::Sha1> as Mac>::new_from_slice(secret.as_bytes()).expect("HMAC accepte toute taille de clé");
    mac.update(username.as_bytes());
    let credential = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
    (username, credential)
}

/// `GET /appel/ice` : les serveurs que l'application donne à WebRTC. Réservé aux comptes connectés.
pub async fn serveurs_ice(State(e): State<E>, auth: Auth) -> Res<Json<ReponseIce>> {
    limite(&e, &format!("ice:{}", auth.id), (30, 60))?;
    let mut serveurs = vec![];
    if !e.cfg.stun.is_empty() {
        serveurs.push(ServeurIce { urls: e.cfg.stun.clone(), username: None, credential: None });
    }
    if let (false, Some(secret)) = (e.cfg.turn.is_empty(), e.cfg.turn_secret.as_deref()) {
        let (username, credential) = identifiants_turn(secret, &auth.id, maintenant_ms().max(0) as u64 / 1000);
        serveurs.push(ServeurIce { urls: e.cfg.turn.clone(), username: Some(username), credential: Some(credential) });
    }
    Ok(Json(ReponseIce { serveurs, duree_s: DUREE_IDENTIFIANTS_TURN_S }))
}

#[cfg(test)]
mod tests_ice {
    use super::*;

    #[test]
    fn identifiants_turn_selon_la_methode_de_coturn() {
        // Valeur de contrôle calculée à part, avec OpenSSL :
        //   echo -n "1700003600:u1" | openssl dgst -sha1 -hmac "secret-de-test-123" -binary | base64
        let (nom, mdp) = identifiants_turn("secret-de-test-123", "u1", 1_700_000_000);
        assert_eq!(nom, "1700003600:u1");
        assert_eq!(mdp, "8xNZQK2CqiAU2tuquqGOXGyWwo4=");
        // Même entrée, même sortie ; autre secret ou autre nom, autre sortie.
        assert_eq!(identifiants_turn("secret-de-test-123", "u1", 1_700_000_000), (nom.clone(), mdp.clone()));
        assert_ne!(identifiants_turn("autre-secret-123456", "u1", 1_700_000_000).1, mdp);
        assert_ne!(identifiants_turn("secret-de-test-123", "u2", 1_700_000_000).1, mdp);
    }
}
