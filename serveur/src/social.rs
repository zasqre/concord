//! Trouver des personnes, contacts (demandes à accepter) et invitations à une communauté adressées à quelqu'un.
//!
//! Règles de prudence :
//! - on ne trouve quelqu'un qu'on ne connaît pas que par son pseudo EXACT, et on ne voit alors que son pseudo ;
//! - écrire ou appeler quelqu'un demande de se « connaître » : contacts, ou une communauté (non officielle) en commun ;
//! - une personne qui en a bloqué une autre ne peut plus être trouvée, invitée ni contactée par elle (réponse « introuvable ») ;
//! - tout est limité en nombre et en fréquence, et les bots n'y participent pas.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use concord_protocole::limites::*;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;

use crate::auth::limite;
use crate::communautes::{admettre, journaliser};
use crate::erreur::{Erreur, Res};
use crate::etat::E;
use crate::extracteurs::Auth;
use crate::lecteurs;
use crate::permissions;
use crate::util::{maintenant_ms, nouvel_id};
use crate::valid;

const JOUR_MS: i64 = 24 * 3600 * 1000;
/// Une demande ou une invitation sans réponse disparaît au bout de ce délai (jours).
pub const ATTENTE_MAX_JOURS: i64 = 30;
const RESULTATS_MAX: usize = 30;

fn paire(a: &str, b: &str) -> (String, String) {
    if a < b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

/// Quelqu'un qu'on peut contacter ou inviter : un compte actif, pas un bot, pas lié par un blocage.
fn personne_joignable(c: &Connection, moi: &str, lui: &str) -> Res<()> {
    let ok: bool = c
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM utilisateurs WHERE id = ?1 AND desactive = 0 AND est_bot = 0)",
            [lui],
            |r| r.get::<_, i64>(0),
        )?
        != 0;
    if !ok || permissions::bloque_entre(c, moi, lui)? {
        return Err(Erreur::introuvable());
    }
    Ok(())
}

/// Où en est la relation de `moi` avec `lui`.
pub fn relation(c: &Connection, moi: &str, lui: &str) -> Res<Relation> {
    if moi == lui {
        return Ok(Relation::Moi);
    }
    if permissions::sont_contacts(c, moi, lui)? {
        return Ok(Relation::Contact);
    }
    let envoyee: bool = c
        .query_row("SELECT EXISTS (SELECT 1 FROM demandes_contact WHERE de_id = ?1 AND a_id = ?2)", [moi, lui], |r| r.get::<_, i64>(0))?
        != 0;
    if envoyee {
        return Ok(Relation::DemandeEnvoyee);
    }
    let recue: bool = c
        .query_row("SELECT EXISTS (SELECT 1 FROM demandes_contact WHERE de_id = ?1 AND a_id = ?2)", [lui, moi], |r| r.get::<_, i64>(0))?
        != 0;
    if recue {
        return Ok(Relation::DemandeRecue);
    }
    if permissions::partagent_communaute_privee(c, moi, lui)? {
        return Ok(Relation::Communaute);
    }
    // Même communauté officielle seulement, ou aucun lien : on n'en sait pas plus, on ne le dit pas.
    Ok(Relation::Inconnu)
}

fn echapper_like(t: &str) -> String {
    t.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}

// ───────────────────────────── Recherche ─────────────────────────────

#[derive(Deserialize, Default)]
pub struct RecherchePersonnes {
    pub q: Option<String>,
    /// Pour inviter : ne propose pas ceux qui sont déjà dans cette communauté (ou bannis, ou déjà invités).
    pub pas_dans: Option<String>,
}

/// Cherche des personnes : d'abord celles qu'on connaît (contacts, communautés privées en commun),
/// puis, si le texte est un pseudo EXACT, la personne correspondante.
pub async fn personnes(State(e): State<E>, auth: Auth, Query(q): Query<RecherchePersonnes>) -> Res<Json<Vec<Personne>>> {
    auth.humain()?;
    limite(&e, &format!("personnes:{}", auth.id), e.cfg.limites.recherche)?;
    let terme = q.q.unwrap_or_default().trim().to_string();
    if terme.chars().count() > PSEUDO_MAX || terme.chars().any(|c| c.is_control()) {
        return Ok(Json(vec![]));
    }
    let pas_dans = q.pas_dans.as_deref().map(|id| valid::id(id).map(str::to_string)).transpose()?;
    let bas = terme.to_ascii_lowercase();
    let like = format!("%{}%", echapper_like(&bas));

    let res = e.db.avec(|c| {
        if let Some(comm) = &pas_dans {
            let m = permissions::exiger_membre(c, comm, &auth.id)?;
            permissions::exiger(&m, CREER_INVITATION)?;
        }
        // Exclut, pour l'invitation, ceux qui sont déjà dedans, bannis ou déjà invités.
        let deja_dedans = |uid: &str| -> Res<bool> {
            let Some(comm) = &pas_dans else { return Ok(false) };
            Ok(c.query_row(
                "SELECT EXISTS (SELECT 1 FROM membres WHERE communaute_id = ?1 AND utilisateur_id = ?2)
                     OR EXISTS (SELECT 1 FROM bannis WHERE communaute_id = ?1 AND utilisateur_id = ?2)
                     OR EXISTS (SELECT 1 FROM invitations_directes WHERE communaute_id = ?1 AND a_id = ?2)",
                [comm.as_str(), uid],
                |r| r.get::<_, i64>(0),
            )? != 0)
        };

        let mut connus: Vec<String> = {
            let mut st = c.prepare_cached(
                "SELECT u.id FROM utilisateurs u
                 WHERE u.desactive = 0 AND u.est_bot = 0 AND u.id <> ?1
                   AND ( u.id IN (SELECT CASE WHEN a_id = ?1 THEN b_id ELSE a_id END FROM contacts WHERE a_id = ?1 OR b_id = ?1)
                      OR u.id IN (SELECT m2.utilisateur_id FROM membres m1
                                  JOIN membres m2 ON m2.communaute_id = m1.communaute_id
                                  JOIN communautes co ON co.id = m1.communaute_id
                                  WHERE m1.utilisateur_id = ?1 AND co.officielle = 0) )
                   AND NOT EXISTS (SELECT 1 FROM bloques b WHERE (b.utilisateur_id = ?1 AND b.bloque_id = u.id)
                                                              OR (b.utilisateur_id = u.id AND b.bloque_id = ?1))
                   AND u.pseudo_min LIKE ?2 ESCAPE '\\'
                 ORDER BY u.pseudo_min LIMIT 200",
            )?;
            let lignes = st.query_map(params![auth.id, like], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            lignes
        };
        // L'exact (même s'il n'est pas « connu ») : seulement avec au moins 3 caractères.
        if bas.chars().count() >= PSEUDO_MIN {
            let exact: Option<String> = c
                .query_row("SELECT id FROM utilisateurs WHERE pseudo_min = ?1", [&bas], |r| r.get(0))
                .optional()?;
            if let Some(id) = exact {
                if id != auth.id && !connus.contains(&id) && personne_joignable(c, &auth.id, &id).is_ok() {
                    connus.push(id);
                }
            }
        }
        let mut v: Vec<Personne> = vec![];
        for id in connus {
            if deja_dedans(&id)? {
                continue;
            }
            let Some(u) = lecteurs::utilisateur_public(c, &e.hub, &id)? else { continue };
            let rel = relation(c, &auth.id, &id)?;
            let utilisateur = if matches!(rel, Relation::Inconnu | Relation::DemandeEnvoyee | Relation::DemandeRecue)
                && !permissions::partagent_communaute(c, &auth.id, &id)?
            {
                lecteurs::utilisateur_minimal(u)
            } else {
                u
            };
            v.push(Personne { utilisateur, relation: rel });
        }
        // Les contacts d'abord, puis par ordre alphabétique.
        v.sort_by(|a, b| {
            let rang = |p: &Personne| if p.relation == Relation::Contact { 0 } else { 1 };
            rang(a).cmp(&rang(b)).then_with(|| a.utilisateur.pseudo.to_lowercase().cmp(&b.utilisateur.pseudo.to_lowercase()))
        });
        v.truncate(RESULTATS_MAX);
        Ok(v)
    })?;
    Ok(Json(res))
}

// ───────────────────────────── Contacts ─────────────────────────────

fn lister_contacts(e: &E, moi: &str) -> Res<Contacts> {
    e.db.avec(|c| {
        let limite_attente = maintenant_ms() - ATTENTE_MAX_JOURS * JOUR_MS;
        let ids = |sql: &str, p: &[&dyn rusqlite::ToSql]| -> Res<Vec<String>> {
            let mut st = c.prepare_cached(sql)?;
            let lignes = st.query_map(p, |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            Ok(lignes)
        };
        let contacts = ids(
            "SELECT CASE WHEN a_id = ?1 THEN b_id ELSE a_id END FROM contacts WHERE a_id = ?1 OR b_id = ?1",
            &[&moi],
        )?;
        let recues = ids("SELECT de_id FROM demandes_contact WHERE a_id = ?1 AND cree_le > ?2 ORDER BY cree_le DESC", &[&moi, &limite_attente])?;
        let envoyees = ids("SELECT a_id FROM demandes_contact WHERE de_id = ?1 AND cree_le > ?2 ORDER BY cree_le DESC", &[&moi, &limite_attente])?;
        let publics = |ids: Vec<String>| -> Res<Vec<UtilisateurPublic>> {
            let mut v = vec![];
            for id in ids {
                if let Some(u) = lecteurs::utilisateur_public(c, &e.hub, &id)? {
                    if !u.bot {
                        v.push(u);
                    }
                }
            }
            v.sort_by_key(|a| a.pseudo.to_lowercase());
            Ok(v)
        };
        Ok(Contacts { contacts: publics(contacts)?, recues: publics(recues)?, envoyees: publics(envoyees)? })
    })
}

pub async fn contacts(State(e): State<E>, auth: Auth) -> Res<Json<Contacts>> {
    auth.humain()?;
    Ok(Json(lister_contacts(&e, &auth.id)?))
}

fn prevenir_contacts(e: &E, a: &str, b: &str) {
    e.diffuser(&[a.to_string(), b.to_string()], &Evenement::ContactsMaj);
}

/// Envoie une demande de contact ; si l'autre personne t'en avait déjà envoyé une, c'est une acceptation.
pub async fn demander_contact(State(e): State<E>, auth: Auth, Path(uid): Path<String>) -> Res<Json<Relation>> {
    auth.humain()?;
    let uid = valid::id(&uid)?.to_string();
    if uid == auth.id {
        return Err(Erreur::invalide("C'est toi !"));
    }
    limite(&e, &format!("contact:{}", auth.id), e.cfg.limites.demandes_contact)?;
    let rel = e.db.transaction(|tx| {
        personne_joignable(tx, &auth.id, &uid)?;
        match relation(tx, &auth.id, &uid)? {
            Relation::Contact => return Ok(Relation::Contact),
            Relation::DemandeEnvoyee => return Ok(Relation::DemandeEnvoyee),
            _ => {}
        }
        let recue: bool = tx
            .query_row("SELECT EXISTS (SELECT 1 FROM demandes_contact WHERE de_id = ?1 AND a_id = ?2)", [&uid, &auth.id], |r| r.get::<_, i64>(0))?
            != 0;
        let nb_contacts = |id: &str| -> Res<u32> {
            Ok(tx.query_row("SELECT COUNT(*) FROM contacts WHERE a_id = ?1 OR b_id = ?1", [id], |r| r.get(0))?)
        };
        if recue {
            if nb_contacts(&auth.id)? >= CONTACTS_MAX || nb_contacts(&uid)? >= CONTACTS_MAX {
                return Err(Erreur::conflit("La liste de contacts est pleine."));
            }
            let (a, b) = paire(&auth.id, &uid);
            tx.execute("DELETE FROM demandes_contact WHERE (de_id = ?1 AND a_id = ?2) OR (de_id = ?2 AND a_id = ?1)", [&auth.id, &uid])?;
            tx.execute("INSERT OR IGNORE INTO contacts (a_id, b_id, cree_le) VALUES (?1, ?2, ?3)", params![a, b, maintenant_ms()])?;
            return Ok(Relation::Contact);
        }
        let en_attente: u32 = tx.query_row("SELECT COUNT(*) FROM demandes_contact WHERE de_id = ?1", [&auth.id], |r| r.get(0))?;
        if en_attente >= DEMANDES_ENVOYEES_MAX {
            return Err(Erreur::conflit("Tu as déjà beaucoup de demandes en attente : attends des réponses avant d'en envoyer."));
        }
        if nb_contacts(&auth.id)? >= CONTACTS_MAX {
            return Err(Erreur::conflit("La liste de contacts est pleine."));
        }
        tx.execute(
            "INSERT OR IGNORE INTO demandes_contact (de_id, a_id, cree_le) VALUES (?1, ?2, ?3)",
            params![auth.id, uid, maintenant_ms()],
        )?;
        Ok(Relation::DemandeEnvoyee)
    })?;
    prevenir_contacts(&e, &auth.id, &uid);
    Ok(Json(rel))
}

/// Retire un contact, annule une demande envoyée ou refuse une demande reçue (c'est la même chose pour le serveur).
pub async fn retirer_contact(State(e): State<E>, auth: Auth, Path(uid): Path<String>) -> Res<StatusCode> {
    auth.humain()?;
    let uid = valid::id(&uid)?.to_string();
    e.db.transaction(|tx| {
        let (a, b) = paire(&auth.id, &uid);
        tx.execute("DELETE FROM contacts WHERE a_id = ?1 AND b_id = ?2", [&a, &b])?;
        tx.execute("DELETE FROM demandes_contact WHERE (de_id = ?1 AND a_id = ?2) OR (de_id = ?2 AND a_id = ?1)", [&auth.id, &uid])?;
        Ok(())
    })?;
    prevenir_contacts(&e, &auth.id, &uid);
    Ok(StatusCode::NO_CONTENT)
}

/// À appeler quand quelqu'un en bloque un autre : plus de contact, plus de demande, plus d'invitation entre eux.
pub fn couper_liens(tx: &Connection, a: &str, b: &str) -> Res<()> {
    let (x, y) = paire(a, b);
    tx.execute("DELETE FROM contacts WHERE a_id = ?1 AND b_id = ?2", [&x, &y])?;
    tx.execute("DELETE FROM demandes_contact WHERE (de_id = ?1 AND a_id = ?2) OR (de_id = ?2 AND a_id = ?1)", [a, b])?;
    tx.execute("DELETE FROM invitations_directes WHERE (de_id = ?1 AND a_id = ?2) OR (de_id = ?2 AND a_id = ?1)", [a, b])?;
    Ok(())
}

// ───────────────────────────── Invitations à une personne ─────────────────────────────

fn lire_invitation_recue(c: &Connection, e: &E, id: &str, moi: &str) -> Res<Option<InvitationRecue>> {
    let ligne: Option<(String, Option<String>, i64)> = c
        .query_row(
            "SELECT communaute_id, de_id, cree_le FROM invitations_directes WHERE id = ?1 AND a_id = ?2",
            [id, moi],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((comm, de, cree_le)) = ligne else { return Ok(None) };
    let (nom, description, icone): (String, String, i64) = c.query_row(
        "SELECT nom, description, icone_version FROM communautes WHERE id = ?1",
        [&comm],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let de = match de {
        Some(d) => lecteurs::utilisateur_public(c, &e.hub, &d)?,
        None => None,
    };
    Ok(Some(InvitationRecue {
        id: id.to_string(),
        communaute_id: comm.clone(),
        communaute_nom: nom,
        communaute_description: description,
        icone: lecteurs::version_visible(icone),
        nb_membres: lecteurs::nb_membres(c, &comm)?,
        de,
        cree_le,
    }))
}

pub async fn inviter(
    State(e): State<E>,
    auth: Auth,
    Path(comm): Path<String>,
    crate::extracteurs::Corps(req): crate::extracteurs::Corps<InviterPersonne>,
) -> Res<(StatusCode, Json<InvitationEnvoyee>)> {
    auth.humain()?;
    let comm = valid::id(&comm)?.to_string();
    let cible = valid::id(&req.utilisateur_id)?.to_string();
    limite(&e, &format!("inviter:{}", auth.id), e.cfg.limites.invitations_envoyees)?;
    let inv = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, CREER_INVITATION)?;
        if cible == auth.id {
            return Err(Erreur::invalide("Tu fais déjà partie de cette communauté."));
        }
        personne_joignable(tx, &auth.id, &cible)?;
        let membre: bool = tx
            .query_row("SELECT EXISTS (SELECT 1 FROM membres WHERE communaute_id = ?1 AND utilisateur_id = ?2)", [&comm, &cible], |r| r.get::<_, i64>(0))?
            != 0;
        if membre {
            return Err(Erreur::conflit("Cette personne est déjà dans la communauté."));
        }
        let banni: bool = tx
            .query_row("SELECT EXISTS (SELECT 1 FROM bannis WHERE communaute_id = ?1 AND utilisateur_id = ?2)", [&comm, &cible], |r| r.get::<_, i64>(0))?
            != 0;
        if banni {
            return Err(Erreur::conflit("Cette personne a été bannie de la communauté."));
        }
        let nb: u32 = tx.query_row("SELECT COUNT(*) FROM invitations_directes WHERE communaute_id = ?1", [&comm], |r| r.get(0))?;
        let existante: Option<(String, i64)> = tx
            .query_row("SELECT id, cree_le FROM invitations_directes WHERE communaute_id = ?1 AND a_id = ?2", [&comm, &cible], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let (id, cree_le) = match existante {
            Some(x) => x,
            None => {
                if nb >= INVITATIONS_DIRECTES_MAX {
                    return Err(Erreur::conflit("Trop d'invitations en attente : attends des réponses ou annules-en."));
                }
                let (id, now) = (nouvel_id(), maintenant_ms());
                tx.execute(
                    "INSERT INTO invitations_directes (id, communaute_id, de_id, a_id, cree_le) VALUES (?1,?2,?3,?4,?5)",
                    params![id, comm, auth.id, cible, now],
                )?;
                journaliser(tx, &comm, Some(&auth.id), "invitation_envoyee", Some(&cible), "")?;
                (id, now)
            }
        };
        let a = lecteurs::utilisateur_public(tx, &e.hub, &cible)?.ok_or_else(Erreur::introuvable)?;
        Ok(InvitationEnvoyee { id, a: lecteurs::utilisateur_minimal(a), de_id: Some(auth.id.clone()), cree_le })
    })?;
    e.diffuser(std::slice::from_ref(&cible), &Evenement::InvitationsMaj);
    Ok((StatusCode::CREATED, Json(inv)))
}

pub async fn invitations_recues(State(e): State<E>, auth: Auth) -> Res<Json<Vec<InvitationRecue>>> {
    auth.humain()?;
    let v = e.db.avec(|c| {
        let mut st = c.prepare_cached("SELECT id FROM invitations_directes WHERE a_id = ?1 AND cree_le > ?2 ORDER BY cree_le DESC LIMIT 100")?;
        let ids = st
            .query_map(params![auth.id, maintenant_ms() - ATTENTE_MAX_JOURS * JOUR_MS], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut v = vec![];
        for id in ids {
            if let Some(i) = lire_invitation_recue(c, &e, &id, &auth.id)? {
                v.push(i);
            }
        }
        Ok(v)
    })?;
    Ok(Json(v))
}

pub async fn accepter_invitation_recue(State(e): State<E>, auth: Auth, Path(id): Path<String>) -> Res<Json<DetailCommunaute>> {
    auth.humain()?;
    let id = valid::id(&id)?.to_string();
    limite(&e, &format!("inv:{}", auth.id), e.cfg.limites.invitations_rejoindre)?;
    let l = e.cfg.limites.clone();
    let (detail, comm, nouveau) = e.db.transaction(|tx| {
        let comm: String = tx
            .query_row(
                "SELECT communaute_id FROM invitations_directes WHERE id = ?1 AND a_id = ?2 AND cree_le > ?3",
                params![id, auth.id, maintenant_ms() - ATTENTE_MAX_JOURS * JOUR_MS],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(Erreur::introuvable)?;
        let (detail, nouveau) = admettre(tx, &comm, &auth.id, &l)?;
        tx.execute("DELETE FROM invitations_directes WHERE id = ?1", [&id])?;
        Ok((detail, comm, nouveau))
    })?;
    if nouveau {
        crate::communautes::notifier_membre(&e, &comm, &auth.id);
        crate::bots_integres::bienvenue(&e, &comm, &auth.id);
    }
    e.diffuser(std::slice::from_ref(&auth.id), &Evenement::InvitationsMaj);
    Ok(Json(detail))
}

pub async fn refuser_invitation_recue(State(e): State<E>, auth: Auth, Path(id): Path<String>) -> Res<StatusCode> {
    auth.humain()?;
    let id = valid::id(&id)?.to_string();
    // Le refus ne prévient pas la personne qui avait invité : on ne lui dit pas qui a dit non.
    e.db.avec(|c| {
        c.execute("DELETE FROM invitations_directes WHERE id = ?1 AND a_id = ?2", [&id, &auth.id])?;
        Ok(())
    })?;
    e.diffuser(std::slice::from_ref(&auth.id), &Evenement::InvitationsMaj);
    Ok(StatusCode::NO_CONTENT)
}

/// Les invitations en attente d'une communauté (pour ceux qui la gèrent).
pub async fn invitations_envoyees(State(e): State<E>, auth: Auth, Path(comm): Path<String>) -> Res<Json<Vec<InvitationEnvoyee>>> {
    let comm = valid::id(&comm)?.to_string();
    let v = e.db.avec(|c| {
        let m = permissions::exiger_membre(c, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_COMMUNAUTE)?;
        let mut st = c.prepare_cached(
            "SELECT id, a_id, de_id, cree_le FROM invitations_directes WHERE communaute_id = ?1 ORDER BY cree_le DESC LIMIT 200",
        )?;
        let lignes = st
            .query_map([&comm], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, i64>(3)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut v = vec![];
        for (id, a, de_id, cree_le) in lignes {
            if let Some(u) = lecteurs::utilisateur_public(c, &e.hub, &a)? {
                v.push(InvitationEnvoyee { id, a: lecteurs::utilisateur_minimal(u), de_id, cree_le });
            }
        }
        Ok(v)
    })?;
    Ok(Json(v))
}

pub async fn annuler_invitation_envoyee(State(e): State<E>, auth: Auth, Path((comm, id)): Path<(String, String)>) -> Res<StatusCode> {
    let (comm, id) = (valid::id(&comm)?.to_string(), valid::id(&id)?.to_string());
    let a = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        let ligne: Option<(String, Option<String>)> = tx
            .query_row("SELECT a_id, de_id FROM invitations_directes WHERE id = ?1 AND communaute_id = ?2", [&id, &comm], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let (a, de) = ligne.ok_or_else(Erreur::introuvable)?;
        if de.as_deref() != Some(auth.id.as_str()) {
            permissions::exiger(&m, GERER_COMMUNAUTE)?;
        }
        tx.execute("DELETE FROM invitations_directes WHERE id = ?1", [&id])?;
        journaliser(tx, &comm, Some(&auth.id), "invitation_annulee", Some(&a), "")?;
        Ok(a)
    })?;
    e.diffuser(&[a], &Evenement::InvitationsMaj);
    Ok(StatusCode::NO_CONTENT)
}
