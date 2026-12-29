//! Bots : des comptes automatiques rattachés à UNE communauté.
//!
//! Un bot est une ligne de `utilisateurs` (`est_bot = 1`) sans mot de passe utilisable. Il se connecte avec un
//! jeton montré une seule fois à la création (ou à la réinitialisation), et passe par exactement les mêmes
//! routes que tout le monde : ce qu'il peut faire dépend de ses rôles, salon par salon. Il ne peut ni créer
//! de communauté, ni rejoindre autre chose que la sienne, ni écrire en privé, ni appeler.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use concord_protocole::limites::*;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::{params, Connection};

use crate::auth::{creer_session, limite};
use crate::communautes::{journaliser, notifier_membre};
use crate::erreur::{est_doublon, Erreur, Res};
use crate::etat::E;
use crate::extracteurs::{Auth, Corps};
use crate::lecteurs;
use crate::permissions;
use crate::securite;
use crate::util::{maintenant_ms, nouvel_id};
use crate::valid;

pub(crate) fn lire_bot(c: &Connection, e: &E, uid: &str) -> Res<Bot> {
    let utilisateur = lecteurs::utilisateur_public(c, &e.hub, uid)?.ok_or_else(Erreur::introuvable)?;
    c
        .query_row(
            "SELECT description, cree_par, cree_le, origine, verifie, suspendu, droits_max, hotes, type_integre, version, auteur
             FROM bots WHERE utilisateur_id = ?1",
            [uid],
            |r| {
                Ok(Bot {
                    utilisateur: utilisateur.clone(),
                    description: r.get(0)?,
                    cree_par: r.get(1)?,
                    cree_le: r.get(2)?,
                    origine: r.get(3)?,
                    verifie: r.get::<_, i64>(4)? != 0,
                    suspendu: r.get::<_, i64>(5)? != 0,
                    droits_max: r.get::<_, Option<i64>>(6)?.map(|d| d as u64),
                    hotes: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_default(),
                    type_integre: r.get(8)?,
                    version: r.get(9)?,
                    auteur: r.get(10)?,
                })
            },
        )
        .map_err(|_| Erreur::introuvable())
}

/// Le bot doit appartenir à cette communauté (sinon « introuvable » : on ne révèle pas les bots des autres).
pub(crate) fn bot_de(c: &Connection, comm: &str, bot: &str) -> Res<()> {
    let ok: bool = c.query_row(
        "SELECT EXISTS (SELECT 1 FROM bots WHERE utilisateur_id = ?1 AND communaute_id = ?2)",
        [bot, comm],
        |r| r.get::<_, i64>(0),
    )? != 0;
    if ok {
        Ok(())
    } else {
        Err(Erreur::introuvable())
    }
}

pub async fn lister(State(e): State<E>, auth: Auth, Path(comm): Path<String>) -> Res<Json<Vec<Bot>>> {
    let comm = valid::id(&comm)?.to_string();
    Ok(Json(e.db.avec(|c| {
        let m = permissions::exiger_membre(c, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_BOTS)?;
        let mut st = c.prepare_cached("SELECT utilisateur_id FROM bots WHERE communaute_id = ?1 ORDER BY cree_le")?;
        let ids = st.query_map([&comm], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        ids.iter().map(|id| lire_bot(c, &e, id)).collect()
    })?))
}

pub async fn creer(
    State(e): State<E>,
    auth: Auth,
    Path(comm): Path<String>,
    Corps(req): Corps<CreerBot>,
) -> Res<(StatusCode, Json<BotAvecJeton>)> {
    auth.humain()?;
    let comm = valid::id(&comm)?.to_string();
    limite(&e, &format!("creer:{}", auth.id), e.cfg.limites.creations)?;
    let nom = req.nom.trim().to_string();
    securite::pseudo_valide(&nom).map_err(Erreur::invalide)?;
    let description = valid::texte_court(req.description.as_deref().unwrap_or(""), DESCRIPTION_MAX, "Description")?;
    let (bot_id, jeton) = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_BOTS)?;
        let nb: u32 = tx.query_row("SELECT COUNT(*) FROM bots WHERE communaute_id = ?1", [&comm], |r| r.get(0))?;
        if nb >= BOTS_PAR_COMMUNAUTE {
            return Err(Erreur::conflit("Nombre maximum de bots atteint dans cette communauté."));
        }
        if lecteurs::nb_membres(tx, &comm)? >= e.cfg.limites.membres_par_communaute {
            return Err(Erreur::conflit("Cette communauté est pleine."));
        }
        let (id, now) = (nouvel_id(), maintenant_ms());
        // « ! » n'est pas une empreinte de mot de passe valable : aucune saisie ne pourra jamais correspondre.
        let r = tx.execute(
            "INSERT INTO utilisateurs (id, pseudo, pseudo_min, mdp_hash, cree_le, est_bot, politique_version)
             VALUES (?1, ?2, ?3, '!', ?4, 1, ?5)",
            params![id, nom, nom.to_ascii_lowercase(), now, VERSION_POLITIQUE],
        );
        match r {
            Ok(_) => {}
            Err(err) if est_doublon(&err) => return Err(Erreur::conflit("Ce nom est déjà pris.")),
            Err(err) => return Err(err.into()),
        }
        tx.execute(
            "INSERT INTO bots (utilisateur_id, communaute_id, cree_par, description, cree_le) VALUES (?1,?2,?3,?4,?5)",
            params![id, comm, auth.id, description, now],
        )?;
        tx.execute("INSERT INTO membres (communaute_id, utilisateur_id, rejoint_le) VALUES (?1,?2,?3)", params![comm, id, now])?;
        // Les règles de la communauté ne s'appliquent pas à un programme : il est considéré comme les ayant acceptées.
        tx.execute(
            "UPDATE membres SET regles_acceptees = (SELECT regles_version FROM communautes WHERE id = ?1)
             WHERE communaute_id = ?1 AND utilisateur_id = ?2",
            params![comm, id],
        )?;
        let (jeton, _) = creer_session(tx, &id, "bot", &e.cfg)?;
        journaliser(tx, &comm, Some(&auth.id), "bot_cree", Some(&id), &nom)?;
        Ok((id, jeton))
    })?;
    let bot = e.db.avec(|c| lire_bot(c, &e, &bot_id))?;
    notifier_membre(&e, &comm, &bot_id);
    Ok((StatusCode::CREATED, Json(BotAvecJeton { bot, jeton })))
}

/// Donne un nouveau jeton au bot : l'ancien cesse de fonctionner tout de suite.
pub async fn reinitialiser(State(e): State<E>, auth: Auth, Path((comm, bid)): Path<(String, String)>) -> Res<Json<BotAvecJeton>> {
    auth.humain()?;
    let (comm, bid) = (valid::id(&comm)?.to_string(), valid::id(&bid)?.to_string());
    limite(&e, &format!("creer:{}", auth.id), e.cfg.limites.creations)?;
    let jeton = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_BOTS)?;
        bot_de(tx, &comm, &bid)?;
        let suspendu: i64 = tx.query_row("SELECT suspendu FROM bots WHERE utilisateur_id = ?1", [&bid], |r| r.get(0))?;
        if suspendu != 0 {
            return Err(Erreur::conflit("Ce bot est suspendu : réactive-le d'abord."));
        }
        tx.execute("DELETE FROM sessions WHERE utilisateur_id = ?1", [&bid])?;
        let (jeton, _) = creer_session(tx, &bid, "bot", &e.cfg)?;
        journaliser(tx, &comm, Some(&auth.id), "bot_jeton_renouvele", Some(&bid), "")?;
        Ok(jeton)
    })?;
    e.fermer_utilisateur(&bid, None, "jeton réinitialisé");
    let bot = e.db.avec(|c| lire_bot(c, &e, &bid))?;
    Ok(Json(BotAvecJeton { bot, jeton }))
}

pub async fn supprimer(State(e): State<E>, auth: Auth, Path((comm, bid)): Path<(String, String)>) -> Res<StatusCode> {
    auth.humain()?;
    let (comm, bid) = (valid::id(&comm)?.to_string(), valid::id(&bid)?.to_string());
    let (communautes, effaces) = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_BOTS)?;
        bot_de(tx, &comm, &bid)?;
        let nom: String = tx.query_row("SELECT pseudo FROM utilisateurs WHERE id = ?1", [&bid], |r| r.get(0))?;
        journaliser(tx, &comm, Some(&auth.id), "bot_supprime", None, &nom)?;
        // Ses messages restent (sans son nom) : c'est l'historique de la communauté.
        crate::auth::effacer_utilisateur(tx, &bid, false)
    })?;
    let _ = effaces;
    crate::voix::retirer_utilisateur(&e, &bid);
    e.fermer_utilisateur(&bid, None, "bot supprimé");
    for c in communautes {
        if let Ok(dest) = e.en_ligne_dans(&c) {
            e.diffuser(&dest, &Evenement::MembreParti { communaute_id: c, utilisateur_id: bid.clone(), raison: "bot supprimé".into() });
        }
    }
    Ok(StatusCode::NO_CONTENT)
}
