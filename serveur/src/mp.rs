//! Messages privés chiffrés de bout en bout.
//!
//! Le serveur ne fait que TROIS choses : (1) garder les CLÉS PUBLIQUES des appareils,
//! (2) distribuer des clés à usage unique, (3) relayer des messages DÉJÀ CHIFFRÉS par
//! l'application de l'expéditeur. Il ne possède aucune clé secrète : même en lisant toute
//! sa base, on ne peut pas déchiffrer un message privé.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use base64::Engine;
use concord_protocole::limites::*;
use concord_protocole::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use std::collections::HashSet;

use crate::auth::limite;
use crate::erreur::{Erreur, Res};
use crate::etat::E;
use crate::extracteurs::{Auth, Corps};
use crate::lecteurs;
use crate::permissions;
use crate::util::{maintenant_ms, nouvel_id};
use crate::valid;

const BOITE_MAX: u32 = 5000;
const CLES_STOCKEES_MAX: u32 = 200;

fn cle_b64(s: &str, octets: usize) -> bool {
    STANDARD_NO_PAD.decode(s).map(|v| v.len() == octets).unwrap_or(false)
}

fn id_cle_valide(s: &str) -> bool {
    (1..=16).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'-' || b == b'_')
}

fn corps_valide(s: &str) -> bool {
    !s.is_empty() && s.len() <= MP_CORPS_MAX && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_'))
}

fn verifier_appareil_public(a: &AppareilPublic) -> Res<()> {
    valid::id_appareil(&a.appareil_id)?;
    if !cle_b64(&a.cle_identite, 32) || !cle_b64(&a.cle_signature, 32) || !cle_b64(&a.signature, 64) {
        return Err(Erreur::invalide("Clés d'appareil invalides."));
    }
    Ok(())
}

fn verifier_cle_unique(k: &CleUnique) -> Res<()> {
    if !id_cle_valide(&k.cle_id) || !cle_b64(&k.cle, 32) || !cle_b64(&k.signature, 64) {
        return Err(Erreur::invalide("Clé à usage unique invalide."));
    }
    Ok(())
}

fn appareil_depuis_ligne(r: &rusqlite::Row<'_>) -> rusqlite::Result<AppareilPublic> {
    Ok(AppareilPublic { appareil_id: r.get(0)?, cle_identite: r.get(1)?, cle_signature: r.get(2)?, signature: r.get(3)? })
}

/// On ne peut écrire en privé qu'à quelqu'un qu'on « connaît » (même communauté, ou contact),
/// qui ne nous a pas bloqué (et qu'on n'a pas bloqué). Sinon : introuvable.
pub(crate) fn peut_ecrire(c: &Connection, moi: &str, lui: &str) -> Res<()> {
    if moi == lui {
        return Ok(());
    }
    if permissions::se_connaissent(c, moi, lui)? && !permissions::bloque_entre(c, moi, lui)? {
        Ok(())
    } else {
        Err(Erreur::introuvable())
    }
}

// ───────────────────────────── Clés ─────────────────────────────

pub async fn enregistrer_appareil(
    State(e): State<E>,
    auth: Auth,
    Corps(req): Corps<EnregistrerAppareil>,
) -> Res<Json<ReponseCles>> {
    auth.humain()?;
    limite(&e, &format!("cles-up:{}", auth.id), (60, 3600))?;
    verifier_appareil_public(&req.appareil)?;
    if req.cles_uniques.len() > CLES_UNIQUES_MAX {
        return Err(Erreur::invalide("Trop de clés envoyées d'un coup."));
    }
    let mut vus = HashSet::new();
    for k in &req.cles_uniques {
        verifier_cle_unique(k)?;
        if !vus.insert(k.cle_id.as_str()) {
            return Err(Erreur::invalide("Identifiants de clés en double."));
        }
    }
    if let Some(k) = &req.cle_secours {
        verifier_cle_unique(k)?;
    }
    let restantes = e.db.transaction(|tx| {
        let a = &req.appareil;
        let existant: Option<(String, String)> = tx
            .query_row(
                "SELECT cle_identite, cle_signature FROM appareils WHERE utilisateur_id = ?1 AND appareil_id = ?2",
                params![auth.id, a.appareil_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match existant {
            Some((ci, cs)) => {
                // Les clés d'identité d'un appareil ne changent JAMAIS : un changement silencieux
                // permettrait de se faire passer pour lui.
                if ci != a.cle_identite || cs != a.cle_signature {
                    return Err(Erreur::conflit("Cet appareil existe déjà avec d'autres clés."));
                }
            }
            None => {
                let nb: u32 = tx.query_row("SELECT COUNT(*) FROM appareils WHERE utilisateur_id = ?1", [&auth.id], |r| r.get(0))?;
                if nb as usize >= APPAREILS_MAX {
                    return Err(Erreur::conflit("Trop d'appareils enregistrés."));
                }
                tx.execute(
                    "INSERT INTO appareils (utilisateur_id, appareil_id, cle_identite, cle_signature, signature, cree_le)
                     VALUES (?1,?2,?3,?4,?5,?6)",
                    params![auth.id, a.appareil_id, a.cle_identite, a.cle_signature, a.signature, maintenant_ms()],
                )?;
            }
        }
        let deja: u32 = tx.query_row(
            "SELECT COUNT(*) FROM cles_uniques WHERE utilisateur_id = ?1 AND appareil_id = ?2",
            params![auth.id, a.appareil_id],
            |r| r.get(0),
        )?;
        if deja as usize + req.cles_uniques.len() > CLES_STOCKEES_MAX as usize {
            return Err(Erreur::conflit("Assez de clés sont déjà stockées pour cet appareil."));
        }
        for k in &req.cles_uniques {
            tx.execute(
                "INSERT OR IGNORE INTO cles_uniques (utilisateur_id, appareil_id, cle_id, cle, signature) VALUES (?1,?2,?3,?4,?5)",
                params![auth.id, a.appareil_id, k.cle_id, k.cle, k.signature],
            )?;
        }
        if let Some(k) = &req.cle_secours {
            tx.execute(
                "UPDATE appareils SET cle_secours = ?1, cle_secours_id = ?2, cle_secours_signature = ?3
                 WHERE utilisateur_id = ?4 AND appareil_id = ?5",
                params![k.cle, k.cle_id, k.signature, auth.id, a.appareil_id],
            )?;
        }
        Ok(tx.query_row(
            "SELECT COUNT(*) FROM cles_uniques WHERE utilisateur_id = ?1 AND appareil_id = ?2",
            params![auth.id, a.appareil_id],
            |r| r.get::<_, u32>(0),
        )?)
    })?;
    Ok(Json(ReponseCles { cles_uniques_restantes: restantes }))
}

/// Retire un de TES appareils (perdu, vendu, réinstallé…) : plus personne ne lui écrira, et ses clés
/// et messages en attente sont effacés. Il pourra se réinscrire avec les mêmes clés s'il revient.
pub async fn supprimer_appareil(State(e): State<E>, auth: Auth, Path(aid): Path<String>) -> Res<StatusCode> {
    valid::id_appareil(&aid)?;
    let existait = e.db.transaction(|tx| {
        let n = tx.execute("DELETE FROM appareils WHERE utilisateur_id = ?1 AND appareil_id = ?2", params![auth.id, aid])?;
        tx.execute("DELETE FROM cles_uniques WHERE utilisateur_id = ?1 AND appareil_id = ?2", params![auth.id, aid])?;
        tx.execute("DELETE FROM mp_boite WHERE a_utilisateur = ?1 AND a_appareil = ?2", params![auth.id, aid])?;
        Ok(n > 0)
    })?;
    if existait {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Erreur::introuvable())
    }
}

pub async fn appareils_de(State(e): State<E>, auth: Auth, Path(uid): Path<String>) -> Res<Json<Vec<AppareilPublic>>> {
    let uid = valid::id(&uid)?.to_string();
    Ok(Json(e.db.avec(|c| {
        peut_ecrire(c, &auth.id, &uid)?;
        let mut st = c.prepare_cached(
            "SELECT appareil_id, cle_identite, cle_signature, signature FROM appareils WHERE utilisateur_id = ?1 ORDER BY cree_le",
        )?;
        let v = st.query_map([&uid], appareil_depuis_ligne)?.collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    })?))
}

pub async fn reclamer_cle(State(e): State<E>, auth: Auth, Corps(req): Corps<ReclamerCle>) -> Res<Json<CleReclamee>> {
    auth.humain()?;
    let cible = valid::id(&req.utilisateur_id)?.to_string();
    valid::id_appareil(&req.appareil_id)?;
    // Frein contre l'épuisement des clés d'un appareil par un malveillant.
    limite(&e, &format!("cles:{}:{cible}", auth.id), e.cfg.limites.cles_reclamer)?;
    limite(&e, &format!("cles-total:{}", auth.id), (200, 3600))?;
    Ok(Json(e.db.transaction(|tx| {
        peut_ecrire(tx, &auth.id, &cible)?;
        type AppareilEtSecours = (AppareilPublic, Option<String>, Option<String>, Option<String>);
        let appareil: Option<AppareilEtSecours> = tx
            .query_row(
                "SELECT appareil_id, cle_identite, cle_signature, signature, cle_secours, cle_secours_id, cle_secours_signature
                 FROM appareils WHERE utilisateur_id = ?1 AND appareil_id = ?2",
                params![cible, req.appareil_id],
                |r| Ok((appareil_depuis_ligne(r)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()?;
        let Some((app, secours, secours_id, secours_sig)) = appareil else { return Err(Erreur::introuvable()) };
        let une: Option<CleUnique> = tx
            .query_row(
                "SELECT cle_id, cle, signature FROM cles_uniques WHERE utilisateur_id = ?1 AND appareil_id = ?2 ORDER BY rowid LIMIT 1",
                params![cible, req.appareil_id],
                |r| Ok(CleUnique { cle_id: r.get(0)?, cle: r.get(1)?, signature: r.get(2)? }),
            )
            .optional()?;
        if let Some(k) = une {
            // Une clé à usage unique ne sert qu'UNE fois : on la supprime dans la même transaction.
            tx.execute(
                "DELETE FROM cles_uniques WHERE utilisateur_id = ?1 AND appareil_id = ?2 AND cle_id = ?3",
                params![cible, req.appareil_id, k.cle_id],
            )?;
            return Ok(CleReclamee { appareil: app, cle: k, secours: false });
        }
        match (secours, secours_id, secours_sig) {
            (Some(cle), Some(cle_id), Some(signature)) => {
                Ok(CleReclamee { appareil: app, cle: CleUnique { cle_id, cle, signature }, secours: true })
            }
            _ => Err(Erreur::conflit("Aucune clé disponible pour cet appareil.")),
        }
    })?))
}

// ───────────────────────────── Messages ─────────────────────────────

pub async fn envoyer(
    State(e): State<E>,
    auth: Auth,
    Corps(req): Corps<EnvoyerMp>,
) -> Res<(StatusCode, Json<Vec<String>>)> {
    auth.humain()?;
    limite(&e, &format!("mp:{}", auth.id), e.cfg.limites.mp)?;
    let dest = valid::id(&req.a_utilisateur)?.to_string();
    valid::id_appareil(&req.de_appareil)?;
    if req.messages.is_empty() || req.messages.len() > APPAREILS_MAX {
        return Err(Erreur::invalide("Nombre de messages invalide."));
    }
    let mut vus = HashSet::new();
    for m in &req.messages {
        valid::id_appareil(&m.appareil_id)?;
        if m.genre > 1 || !corps_valide(&m.corps) || !vus.insert(m.appareil_id.as_str()) {
            return Err(Erreur::invalide("Message chiffré invalide."));
        }
    }
    let ids = e.db.transaction(|tx| {
        let ok: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM appareils WHERE utilisateur_id = ?1 AND appareil_id = ?2)",
            params![auth.id, req.de_appareil],
            |r| r.get::<_, i64>(0),
        )? != 0;
        if !ok {
            return Err(Erreur::invalide("Appareil expéditeur inconnu."));
        }
        peut_ecrire(tx, &auth.id, &dest)?;
        let mut ids = vec![];
        for m in &req.messages {
            if dest == auth.id && m.appareil_id == req.de_appareil {
                return Err(Erreur::invalide("Inutile de s'envoyer un message à soi-même sur le même appareil."));
            }
            let existe: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM appareils WHERE utilisateur_id = ?1 AND appareil_id = ?2)",
                params![dest, m.appareil_id],
                |r| r.get::<_, i64>(0),
            )? != 0;
            if !existe {
                return Err(Erreur::invalide("Appareil du destinataire inconnu : actualise sa liste d'appareils."));
            }
            let en_attente: u32 = tx.query_row(
                "SELECT COUNT(*) FROM mp_boite WHERE a_utilisateur = ?1 AND a_appareil = ?2",
                params![dest, m.appareil_id],
                |r| r.get(0),
            )?;
            if en_attente >= BOITE_MAX {
                return Err(Erreur::conflit("La boîte de ce destinataire est pleine."));
            }
            let id = nouvel_id();
            tx.execute(
                "INSERT INTO mp_boite (id, de_utilisateur, de_appareil, a_utilisateur, a_appareil, genre, corps, cree_le)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![id, auth.id, req.de_appareil, dest, m.appareil_id, m.genre, m.corps, maintenant_ms()],
            )?;
            ids.push(id);
        }
        Ok(ids)
    })?;
    for id in &ids {
        e.diffuser(std::slice::from_ref(&dest), &Evenement::MpNouveau { id: id.clone(), de_utilisateur: auth.id.clone() });
    }
    Ok((StatusCode::CREATED, Json(ids)))
}

#[derive(Deserialize)]
pub struct ParamsBoite {
    pub appareil: String,
    pub limite: Option<u32>,
}

pub async fn boite(State(e): State<E>, auth: Auth, Query(p): Query<ParamsBoite>) -> Res<Json<Vec<MpRecu>>> {
    auth.humain()?;
    valid::id_appareil(&p.appareil)?;
    let n = valid::page(p.limite) as i64;
    Ok(Json(e.db.avec(|c| {
        let mut st = c.prepare_cached(
            "SELECT id, de_utilisateur, de_appareil, a_appareil, genre, corps, cree_le FROM mp_boite
             WHERE a_utilisateur = ?1 AND a_appareil = ?2 ORDER BY id LIMIT ?3",
        )?;
        let v = st
            .query_map(params![auth.id, p.appareil, n], |r| {
                Ok(MpRecu {
                    id: r.get(0)?,
                    de_utilisateur: r.get(1)?,
                    de_appareil: r.get(2)?,
                    a_appareil: r.get(3)?,
                    genre: r.get(4)?,
                    corps: r.get(5)?,
                    cree_le: r.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    })?))
}

pub async fn accuser(State(e): State<E>, auth: Auth, Corps(req): Corps<AccuserMp>) -> Res<StatusCode> {
    if req.ids.is_empty() || req.ids.len() > 100 {
        return Err(Erreur::invalide("Entre 1 et 100 identifiants."));
    }
    e.db.avec(|c| {
        let sql = format!("DELETE FROM mp_boite WHERE a_utilisateur = ? AND id IN ({})", crate::db::marques(req.ids.len()));
        let mut valeurs: Vec<&str> = vec![auth.id.as_str()];
        valeurs.extend(req.ids.iter().map(String::as_str));
        c.execute(&sql, rusqlite::params_from_iter(valeurs))?;
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────────── Blocages ─────────────────────────────

pub async fn bloquer(State(e): State<E>, auth: Auth, Path(uid): Path<String>) -> Res<StatusCode> {
    let uid = valid::id(&uid)?.to_string();
    if uid == auth.id {
        return Err(Erreur::invalide("Tu ne peux pas te bloquer toi-même."));
    }
    e.db.transaction(|tx| {
        let existe: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM utilisateurs WHERE id = ?1)", [&uid], |r| r.get::<_, i64>(0))? != 0;
        if !existe {
            return Err(Erreur::introuvable());
        }
        let nb: u32 = tx.query_row("SELECT COUNT(*) FROM bloques WHERE utilisateur_id = ?1", [&auth.id], |r| r.get(0))?;
        if nb >= 500 {
            return Err(Erreur::conflit("Liste de blocage pleine."));
        }
        tx.execute("INSERT OR IGNORE INTO bloques (utilisateur_id, bloque_id) VALUES (?1, ?2)", params![auth.id, uid])?;
        // Bloquer coupe aussi les contacts, les demandes et les invitations en cours entre vous deux.
        crate::social::couper_liens(tx, &auth.id, &uid)?;
        Ok(())
    })?;
    crate::voix::terminer_appels_entre(&e, &auth.id, &uid);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn debloquer(State(e): State<E>, auth: Auth, Path(uid): Path<String>) -> Res<StatusCode> {
    let uid = valid::id(&uid)?.to_string();
    e.db.avec(|c| {
        c.execute("DELETE FROM bloques WHERE utilisateur_id = ?1 AND bloque_id = ?2", params![auth.id, uid])?;
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn bloques(State(e): State<E>, auth: Auth) -> Res<Json<Vec<UtilisateurPublic>>> {
    Ok(Json(e.db.avec(|c| {
        let mut st = c.prepare_cached("SELECT bloque_id FROM bloques WHERE utilisateur_id = ?1")?;
        let ids = st.query_map([&auth.id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        let mut v = vec![];
        for id in ids {
            if let Some(u) = lecteurs::utilisateur_public(c, &e.hub, &id)? {
                v.push(u);
            }
        }
        Ok(v)
    })?))
}
