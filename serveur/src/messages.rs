//! Messages des salons : envoi, historique, fils, modification, suppression, réactions, recherche.
//! Le texte est chiffré dans la base (XChaCha20-Poly1305) ; il n'est en clair qu'en mémoire.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use concord_protocole::limites::*;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;

use crate::auth::limite;
use crate::communautes::{journaliser, Page};
use crate::erreur::{Erreur, Res};
use crate::etat::E;
use crate::extracteurs::{Auth, Corps};
use crate::lecteurs::{self, ligne_message, lien_message, select_message};
use crate::permissions::{self, AccesSalon};
use crate::util::{maintenant_ms, nb_caracteres, nouvel_id, texte_propre};
use crate::valid;

pub(crate) fn hors_sourdine(a: &AccesSalon) -> Res<()> {
    if a.membre.sourdine_jusqua.is_some_and(|s| s > maintenant_ms()) {
        return Err(Erreur::interdit("Tu es en sourdine dans cette communauté."));
    }
    Ok(())
}

pub(crate) fn salon_texte(a: &AccesSalon) -> Res<()> {
    if a.genre != "texte" {
        return Err(Erreur::invalide("Ce salon est un salon vocal : il n'a pas de messages."));
    }
    Ok(())
}

// ───────────────────────────── Historique ─────────────────────────────

pub async fn historique(
    State(e): State<E>,
    auth: Auth,
    Path(salon): Path<String>,
    Query(page): Query<Page>,
) -> Res<Json<Vec<Message>>> {
    let salon = valid::id(&salon)?.to_string();
    let n = valid::page(page.limite) as i64;
    Ok(Json(e.db.avec(|c| {
        let a = permissions::acces_salon(c, &salon, &auth.id)?;
        salon_texte(&a)?;
        permissions::exiger_droit_salon(&a, LIRE_HISTORIQUE)?;
        let lignes = if let Some(apres) = page.apres.as_deref() {
            // Rattrapage après une coupure : les messages plus récents que `apres`, du plus ancien au plus récent.
            let mut st = c.prepare_cached(concat!(
                select_message!(),
                " WHERE m.salon_id = ?1 AND (m.fil_de IS NULL OR m.aussi_dans_salon = 1) AND m.id > ?2
                  ORDER BY m.id ASC LIMIT ?3"
            ))?;
            let v = st.query_map(params![salon, apres, n], ligne_message)?.collect::<Result<Vec<_>, _>>()?;
            v
        } else {
            let avant = page.avant.clone().unwrap_or_else(|| "g".repeat(32));
            let mut st = c.prepare_cached(concat!(
                select_message!(),
                " WHERE m.salon_id = ?1 AND (m.fil_de IS NULL OR m.aussi_dans_salon = 1) AND m.id < ?2
                  ORDER BY m.id DESC LIMIT ?3"
            ))?;
            let mut v = st.query_map(params![salon, avant, n], ligne_message)?.collect::<Result<Vec<_>, _>>()?;
            v.reverse();
            v
        };
        lecteurs::completer(c, &e.cle, lignes)
    })?))
}

pub async fn fil(
    State(e): State<E>,
    auth: Auth,
    Path(mid): Path<String>,
    Query(page): Query<Page>,
) -> Res<Json<Vec<Message>>> {
    let mid = valid::id(&mid)?.to_string();
    let n = valid::page(page.limite) as i64;
    let apres = page.apres.unwrap_or_default();
    Ok(Json(e.db.avec(|c| {
        let (a, _, _, _) = acces_message(c, &mid, &auth.id)?;
        permissions::exiger_droit_salon(&a, LIRE_HISTORIQUE)?;
        let mut st = c.prepare_cached(concat!(
            select_message!(),
            " WHERE m.fil_de = ?1 AND m.id > ?2 ORDER BY m.id ASC LIMIT ?3"
        ))?;
        let lignes = st.query_map(params![mid, apres, n], ligne_message)?.collect::<Result<Vec<_>, _>>()?;
        lecteurs::completer(c, &e.cle, lignes)
    })?))
}

/// Retrouve un message ET vérifie qu'on a le droit de voir son salon.
/// Renvoie (accès au salon, id du salon, id de l'auteur, fil d'origine).
pub(crate) fn acces_message(c: &Connection, mid: &str, uid: &str) -> Res<(AccesSalon, String, Option<String>, Option<String>)> {
    let ligne: Option<(String, Option<String>, Option<String>)> = c
        .query_row("SELECT salon_id, auteur_id, fil_de FROM messages WHERE id = ?1", [mid], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let (salon, auteur, fil) = ligne.ok_or_else(Erreur::introuvable)?;
    let a = permissions::acces_salon(c, &salon, uid)?;
    Ok((a, salon, auteur, fil))
}

// ───────────────────────────── Envoi ─────────────────────────────

fn sceller(e: &E, id: &str, salon: &str, texte: &str) -> Res<([u8; 24], Vec<u8>)> {
    e.cle.sceller(&lien_message(id, salon), texte.as_bytes()).map_err(|err| {
        tracing::error!("chiffrement d'un message : {err}");
        Erreur::interne()
    })
}

/// Publie un message au nom de `auteur` SANS contrôle de droits : c'est le serveur lui-même qui parle
/// (bots intégrés, messages programmés dont les droits ont été revérifiés, sondages).
pub(crate) fn publier(e: &E, auteur: &str, salon: &str, texte: &str) -> Res<Message> {
    let msg = e.db.transaction(|tx| publier_dans(e, tx, auteur, salon, texte))?;
    let dest = e.en_ligne_voyant_salon(salon)?;
    e.diffuser(&dest, &Evenement::MessageCree(msg.clone()));
    Ok(msg)
}

/// Comme `publier`, dans une transaction déjà ouverte (sans diffusion : à faire après).
pub(crate) fn publier_dans(e: &E, tx: &Connection, auteur: &str, salon: &str, texte: &str) -> Res<Message> {
    let id = nouvel_id();
    let (nonce, chiffre) = sceller(e, &id, salon, texte)?;
    tx.execute(
        "INSERT INTO messages (id, salon_id, auteur_id, nonce, chiffre, cree_le) VALUES (?1,?2,?3,?4,?5,?6)",
        params![id, salon, auteur, nonce.to_vec(), chiffre, maintenant_ms()],
    )?;
    lecteurs::message(tx, &e.cle, &id)?.ok_or_else(Erreur::interne)
}

pub async fn envoyer(
    State(e): State<E>,
    auth: Auth,
    Path(salon): Path<String>,
    Corps(req): Corps<EnvoyerMessage>,
) -> Res<(StatusCode, Json<Message>)> {
    let salon = valid::id(&salon)?.to_string();
    limite(&e, &format!("msg:{}", auth.id), e.cfg.limites.messages)?;
    if auth.bot {
        // Un programme ne peut pas inonder une communauté, quelle que soit la limite des personnes.
        limite(&e, &format!("botmsg:{}", auth.id), (30, 60))?;
    }
    if req.fichiers.len() > FICHIERS_PAR_MESSAGE_MAX {
        return Err(Erreur::invalide(format!("{FICHIERS_PAR_MESSAGE_MAX} fichiers au maximum par message.")));
    }
    let mut fichiers: Vec<String> = vec![];
    for f in &req.fichiers {
        let f = valid::id(f)?.to_string();
        if fichiers.contains(&f) {
            return Err(Erreur::invalide("Le même fichier est joint deux fois."));
        }
        fichiers.push(f);
    }
    // Un message qui porte des fichiers peut n'avoir aucun texte.
    let texte = valid::texte_message_ou_vide(&req.texte, !fichiers.is_empty())?;
    if let Some(n) = &req.nonce {
        if n.is_empty() || nb_caracteres(n) > 64 || !texte_propre(n, false) {
            return Err(Erreur::invalide("Nonce invalide."));
        }
    }
    let reponse_a = req.reponse_a.as_deref().map(|r| valid::id(r).map(str::to_string)).transpose()?;
    let fil_de = req.fil_de.as_deref().map(|r| valid::id(r).map(str::to_string)).transpose()?;
    if req.aussi_dans_salon && fil_de.is_none() {
        return Err(Erreur::invalide("« Aussi dans le salon » n'a de sens que pour une réponse dans un fil."));
    }

    let (msg, deja) = e.db.transaction(|tx| {
        let a = permissions::acces_salon(tx, &salon, &auth.id)?;
        salon_texte(&a)?;
        permissions::exiger_droit_salon(&a, ENVOYER_MESSAGES)?;
        hors_sourdine(&a)?;
        permissions::exiger_regles_acceptees(tx, &a.communaute_id, &auth.id)?;
        if auth.bot {
            crate::bots_import::controle_envoi_bot(tx, &auth.id, &texte)?;
        }

        // Envoi répété (réseau instable) : on renvoie le message déjà enregistré.
        if let Some(n) = &req.nonce {
            let existant: Option<String> = tx
                .query_row(
                    "SELECT id FROM messages WHERE auteur_id = ?1 AND nonce_client = ?2",
                    params![auth.id, n],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(id) = existant {
                let m = lecteurs::message(tx, &e.cle, &id)?.ok_or_else(Erreur::interne)?;
                return Ok((m, true));
            }
        }
        if let Some(cible) = &reponse_a {
            let s: Option<String> = tx
                .query_row("SELECT salon_id FROM messages WHERE id = ?1", [cible], |r| r.get(0))
                .optional()?;
            if s.as_deref() != Some(salon.as_str()) {
                return Err(Erreur::invalide("Le message auquel tu réponds n'existe plus."));
            }
        }
        if let Some(racine) = &fil_de {
            let l: Option<(String, Option<String>)> = tx
                .query_row("SELECT salon_id, fil_de FROM messages WHERE id = ?1", [racine], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            match l {
                Some((s, None)) if s == salon => {}
                _ => return Err(Erreur::invalide("Ce fil n'existe plus.")),
            }
        }
        // Mode lent (les modérateurs en sont dispensés).
        let dispense = a.droits & GERER_MESSAGES != 0 || a.membre.a(GERER_SALONS);
        if !dispense {
            if let Some(s) = e.mode_lent_restant(&salon, &auth.id, a.mode_lent_s) {
                return Err(Erreur::trop_de_requetes(s));
            }
        }

        let id = nouvel_id();
        let (nonce, chiffre) = sceller(&e, &id, &salon, &texte)?;
        tx.execute(
            "INSERT INTO messages (id, salon_id, auteur_id, nonce, chiffre, cree_le, reponse_a, fil_de, aussi_dans_salon, nonce_client)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![id, salon, auth.id, nonce.to_vec(), chiffre, maintenant_ms(), reponse_a, fil_de, req.aussi_dans_salon as i64, req.nonce],
        )?;
        // Les fichiers doivent être les siens, déjà envoyés dans CE salon, et pas encore attachés ailleurs.
        for f in &fichiers {
            let attache = tx.execute(
                "UPDATE fichiers SET message_id = ?1 WHERE id = ?2 AND auteur_id = ?3 AND salon_id = ?4 AND message_id IS NULL",
                params![id, f, auth.id, salon],
            )?;
            if attache != 1 {
                return Err(Erreur::invalide("Un des fichiers n'existe plus ou n'est pas à toi : renvoie-le."));
            }
        }
        Ok((lecteurs::message(tx, &e.cle, &id)?.ok_or_else(Erreur::interne)?, false))
    })?;
    if !deja {
        let dest = e.en_ligne_voyant_salon(&salon)?;
        e.diffuser(&dest, &Evenement::MessageCree(msg.clone()));
        if !auth.bot && msg.texte.starts_with("/rappel") {
            crate::bots_integres::commande_rappel(&e, &salon, &auth.id, &msg.texte);
        }
    }
    Ok((if deja { StatusCode::OK } else { StatusCode::CREATED }, Json(msg)))
}

pub async fn modifier(
    State(e): State<E>,
    auth: Auth,
    Path(mid): Path<String>,
    Corps(req): Corps<ModifierMessage>,
) -> Res<Json<Message>> {
    let mid = valid::id(&mid)?.to_string();
    limite(&e, &format!("msg:{}", auth.id), e.cfg.limites.messages)?;
    let texte = valid::texte_message(&req.texte)?;
    let msg = e.db.transaction(|tx| {
        let (a, salon, auteur, _) = acces_message(tx, &mid, &auth.id)?;
        // Seul l'auteur modifie son message (même un modérateur ne peut pas réécrire ce que tu as dit).
        if auteur.as_deref() != Some(auth.id.as_str()) {
            return Err(Erreur::interdit("Tu ne peux modifier que tes propres messages."));
        }
        hors_sourdine(&a)?;
        permissions::exiger_droit_salon(&a, ENVOYER_MESSAGES)?;
        let est_sondage: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM sondages WHERE message_id = ?1)", [&mid], |r| r.get::<_, i64>(0))? != 0;
        if est_sondage {
            return Err(Erreur::invalide("Un sondage ne se modifie pas : supprime-le et recommence."));
        }
        let (nonce, chiffre) = sceller(&e, &mid, &salon, &texte)?;
        tx.execute(
            "UPDATE messages SET nonce = ?1, chiffre = ?2, modifie_le = ?3 WHERE id = ?4",
            params![nonce.to_vec(), chiffre, maintenant_ms(), mid],
        )?;
        lecteurs::message(tx, &e.cle, &mid)?.ok_or_else(Erreur::interne)
    })?;
    let dest = e.en_ligne_voyant_salon(&msg.salon_id)?;
    e.diffuser(&dest, &Evenement::MessageModifie(msg.clone()));
    Ok(Json(msg))
}

pub async fn supprimer(State(e): State<E>, auth: Auth, Path(mid): Path<String>) -> Res<StatusCode> {
    let mid = valid::id(&mid)?.to_string();
    let (salon, fil_de) = e.db.transaction(|tx| {
        let (a, salon, auteur, fil_de) = acces_message(tx, &mid, &auth.id)?;
        let sien = auteur.as_deref() == Some(auth.id.as_str());
        if !sien {
            permissions::exiger_droit_salon(&a, GERER_MESSAGES)?;
            journaliser(tx, &a.communaute_id, Some(&auth.id), "message_supprime", auteur.as_deref(), "")?;
        }
        crate::auth::supprimer_message_et_fil(tx, &mid)?;
        Ok((salon, fil_de))
    })?;
    let dest = e.en_ligne_voyant_salon(&salon)?;
    e.diffuser(&dest, &Evenement::MessageSupprime { salon_id: salon, id: mid, fil_de });
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────────── Réactions ─────────────────────────────

pub async fn reagir(
    State(e): State<E>,
    auth: Auth,
    Path((mid, emoji)): Path<(String, String)>,
) -> Res<Json<Vec<Reaction>>> {
    let mid = valid::id(&mid)?.to_string();
    let emoji = valid::emoji(&emoji)?;
    limite(&e, &format!("reac:{}", auth.id), e.cfg.limites.reactions)?;
    let (salon, reactions) = e.db.transaction(|tx| {
        let (a, salon, _, _) = acces_message(tx, &mid, &auth.id)?;
        permissions::exiger_droit_salon(&a, REAGIR)?;
        hors_sourdine(&a)?;
        permissions::exiger_regles_acceptees(tx, &a.communaute_id, &auth.id)?;
        let deja: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM reactions WHERE message_id = ?1 AND emoji = ?2)",
            params![mid, emoji],
            |r| r.get::<_, i64>(0),
        )? != 0;
        if !deja {
            let distincts: u32 = tx.query_row(
                "SELECT COUNT(DISTINCT emoji) FROM reactions WHERE message_id = ?1",
                [&mid],
                |r| r.get(0),
            )?;
            if distincts as usize >= REACTIONS_DIFFERENTES_MAX {
                return Err(Erreur::conflit("Ce message a déjà trop de réactions différentes."));
            }
        }
        tx.execute(
            "INSERT OR IGNORE INTO reactions (message_id, utilisateur_id, emoji, cree_le) VALUES (?1,?2,?3,?4)",
            params![mid, auth.id, emoji, maintenant_ms()],
        )?;
        Ok((salon, lecteurs::reactions_de(tx, &mid)?))
    })?;
    diffuser_reactions(&e, &salon, &mid, &reactions)?;
    Ok(Json(reactions))
}

pub async fn retirer_reaction(
    State(e): State<E>,
    auth: Auth,
    Path((mid, emoji)): Path<(String, String)>,
) -> Res<Json<Vec<Reaction>>> {
    let mid = valid::id(&mid)?.to_string();
    let emoji = valid::emoji(&emoji)?;
    limite(&e, &format!("reac:{}", auth.id), e.cfg.limites.reactions)?;
    let (salon, reactions) = e.db.transaction(|tx| {
        let (_, salon, _, _) = acces_message(tx, &mid, &auth.id)?;
        tx.execute(
            "DELETE FROM reactions WHERE message_id = ?1 AND utilisateur_id = ?2 AND emoji = ?3",
            params![mid, auth.id, emoji],
        )?;
        Ok((salon, lecteurs::reactions_de(tx, &mid)?))
    })?;
    diffuser_reactions(&e, &salon, &mid, &reactions)?;
    Ok(Json(reactions))
}

fn diffuser_reactions(e: &E, salon: &str, mid: &str, reactions: &[Reaction]) -> Res<()> {
    let dest = e.en_ligne_voyant_salon(salon)?;
    e.diffuser(
        &dest,
        &Evenement::ReactionMaj { salon_id: salon.to_string(), message_id: mid.to_string(), reactions: reactions.to_vec() },
    );
    Ok(())
}

// ───────────────────────────── Recherche ─────────────────────────────

#[derive(Deserialize)]
pub struct ParamsRecherche {
    pub q: String,
    pub salon: Option<String>,
    pub auteur: Option<String>,
    pub depuis: Option<i64>,
    pub limite: Option<u32>,
}

/// Minuscules et sans accents : « Éléphant » retrouve « elephant ».
pub fn normaliser(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .flat_map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => vec!['a'],
            'é' | 'è' | 'ê' | 'ë' => vec!['e'],
            'î' | 'ï' | 'í' => vec!['i'],
            'ô' | 'ö' | 'ó' | 'õ' => vec!['o'],
            'ù' | 'û' | 'ü' | 'ú' => vec!['u'],
            'ç' => vec!['c'],
            'ñ' => vec!['n'],
            'œ' => vec!['o', 'e'],
            'æ' => vec!['a', 'e'],
            autre => vec![autre],
        })
        .collect()
}

/// Recherche dans les salons de la communauté que tu peux lire. Les messages étant chiffrés
/// dans la base, on les déchiffre en mémoire : on ne parcourt donc que les plus récents.
pub async fn recherche(
    State(e): State<E>,
    auth: Auth,
    Path(comm): Path<String>,
    Query(p): Query<ParamsRecherche>,
) -> Res<Json<Vec<Message>>> {
    let comm = valid::id(&comm)?.to_string();
    limite(&e, &format!("rech:{}", auth.id), (30, 60))?;
    let mots: Vec<String> = normaliser(p.q.trim()).split_whitespace().map(str::to_string).collect();
    if mots.is_empty() || nb_caracteres(&p.q) > 100 {
        return Err(Erreur::invalide("Recherche vide ou trop longue."));
    }
    let n = valid::page(p.limite) as usize;
    let filtre_salon = p.salon.as_deref().map(|s| valid::id(s).map(str::to_string)).transpose()?;
    let filtre_auteur = p.auteur.as_deref().map(|s| valid::id(s).map(str::to_string)).transpose()?;
    const PARCOURS_PAR_SALON: i64 = 1500;
    const PARCOURS_TOTAL: usize = 8000;

    Ok(Json(e.db.avec(|c| {
        let m = permissions::exiger_membre(c, &comm, &auth.id)?;
        let salons = lecteurs::salons_visibles(c, &m)?;
        let mut trouves: Vec<Message> = vec![];
        let mut parcourus = 0usize;
        for s in salons.iter().filter(|s| s.genre == GenreSalon::Texte) {
            if filtre_salon.as_deref().is_some_and(|f| f != s.id) || s.mes_permissions & LIRE_HISTORIQUE == 0 {
                continue;
            }
            let mut st = c.prepare_cached(concat!(
                select_message!(),
                " WHERE m.salon_id = ?1 ORDER BY m.id DESC LIMIT ?2"
            ))?;
            let lignes = st.query_map(params![s.id, PARCOURS_PAR_SALON], ligne_message)?.collect::<Result<Vec<_>, _>>()?;
            parcourus += lignes.len();
            for msg in lecteurs::completer(c, &e.cle, lignes)? {
                if filtre_auteur.as_deref().is_some_and(|a| msg.auteur_id.as_deref() != Some(a)) {
                    continue;
                }
                if p.depuis.is_some_and(|d| msg.cree_le < d) {
                    continue;
                }
                let t = normaliser(&msg.texte);
                if mots.iter().all(|w| t.contains(w.as_str())) {
                    trouves.push(msg);
                }
            }
            if parcourus >= PARCOURS_TOTAL {
                break;
            }
        }
        trouves.sort_by(|a, b| b.id.cmp(&a.id));
        trouves.truncate(n);
        Ok(trouves)
    })?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalisation_de_recherche() {
        assert_eq!(normaliser("Éléphant"), "elephant");
        assert_eq!(normaliser("ÇA VA"), "ca va");
        assert_eq!(normaliser("cœur"), "coeur");
    }
}
