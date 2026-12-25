//! Code de secours : le moyen de retrouver son compte quand on a oublié son mot de passe.
//!
//! Le code a 100 bits d'aléa et n'est montré qu'une fois ; le serveur n'en garde qu'une empreinte.
//! Les essais sont comptés par compte ET par adresse : même avec des milliers d'adresses, un attaquant
//! n'a pas assez d'essais pour approcher les 2^100 possibilités.

use axum::extract::State;
use axum::Json;
use concord_protocole::limites::*;
use concord_protocole::*;
use rusqlite::{params, OptionalExtension};

use crate::auth::{confirmer_mdp, hacher, limite, reponse_auth, req_appareil};
use crate::erreur::Erreur;
use crate::erreur::Res;
use crate::etat::E;
use crate::extracteurs::{Auth, Corps, Ip};
use crate::securite::{self, empreinte_jeton};
use crate::util::maintenant_ms;

fn refus() -> Erreur {
    // Le même message pour « pseudo inconnu », « mauvais code » et « compte sans code ».
    Erreur { message: "Pseudo ou code de secours incorrect.".into(), ..Erreur::non_authentifie() }
}

pub async fn recuperer(State(e): State<E>, Ip(ip): Ip, Corps(req): Corps<RecupererCompte>) -> Res<Json<ReponseAuth>> {
    limite(&e, &format!("auth:{ip}"), e.cfg.limites.auth_ip)?;
    limite(&e, &format!("recup:{ip}"), e.cfg.limites.recuperation_ip)?;
    let pseudo = req.pseudo.trim().to_string();
    let pseudo_min = pseudo.to_ascii_lowercase();
    securite::verifier_politique_mdp(&req.nouveau_mot_de_passe, &pseudo).map_err(Erreur::invalide)?;

    let cle_cpt = format!("recup-echec:{pseudo_min}");
    let (m, f) = e.cfg.limites.recuperation_compte;
    e.lim.verifier(&cle_cpt, m, f).map_err(Erreur::trop_de_requetes)?;

    let ligne = if pseudo_min.len() <= PSEUDO_MAX * 4 {
        e.db.avec(|c| {
            Ok(c.query_row(
                "SELECT id, code_secours_hash, desactive FROM utilisateurs WHERE pseudo_min = ?1",
                [&pseudo_min],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, i64>(2)?)),
            )
            .optional()?)
        })?
    } else {
        None
    };
    // Dans tous les cas on fait la même comparaison, avec un faux code si besoin : même durée.
    let propose = securite::normaliser_code_secours(&req.code_secours);
    let propose_hash = securite::empreinte_code_secours(propose.as_deref().unwrap_or("00000000000000000000"));
    let (uid, attendu, desactive) = match ligne {
        Some((id, Some(h), d)) => (Some(id), h, d != 0),
        Some((id, None, d)) => (Some(id), "-".repeat(64), d != 0),
        None => (None, "-".repeat(64), false),
    };
    let bon = securite::egal_temps_constant(&propose_hash, &attendu) && propose.is_some();
    let Some(uid) = uid.filter(|_| bon && !desactive) else {
        e.lim.noter(&cle_cpt, f);
        tracing::debug!("échec de récupération");
        return Err(refus());
    };
    e.lim.effacer(&cle_cpt);

    let empreinte = hacher(&e, req.nouveau_mot_de_passe).await?;
    let appareil = req_appareil(req.appareil.as_deref());
    // Un code de secours ne sert qu'une fois : on en fabrique un nouveau, montré dans la réponse.
    let nouveau_code = securite::nouveau_code_secours();
    let nouveau_hash = securite::empreinte_code_secours(
        &securite::normaliser_code_secours(&nouveau_code).ok_or_else(Erreur::interne)?,
    );
    let reponse = e.db.transaction(|tx| {
        // Le code a pu être utilisé entre-temps par une autre requête : on re-vérifie dans la transaction.
        let encore: Option<String> = tx
            .query_row("SELECT code_secours_hash FROM utilisateurs WHERE id = ?1", [&uid], |r| r.get(0))
            .optional()?
            .flatten();
        if !encore.is_some_and(|h| securite::egal_temps_constant(&h, &propose_hash)) {
            return Err(refus());
        }
        tx.execute(
            "UPDATE utilisateurs SET mdp_hash = ?1, code_secours_hash = ?2, code_secours_le = ?3 WHERE id = ?4",
            params![empreinte, nouveau_hash, maintenant_ms(), uid],
        )?;
        // Quelqu'un qui avait ouvert une session (voleur de jeton, ancien appareil perdu) est déconnecté.
        tx.execute("DELETE FROM sessions WHERE utilisateur_id = ?1", [&uid])?;
        reponse_auth(tx, &uid, &appareil, &e.cfg, Some(nouveau_code))
    })?;
    e.hub.fermer_utilisateur(&uid, Some(&empreinte_jeton(&reponse.jeton)), "mot de passe récupéré");
    tracing::info!("compte récupéré avec le code de secours");
    Ok(Json(reponse))
}

/// Fabrique un nouveau code de secours (l'ancien cesse de marcher). Demande le mot de passe.
pub async fn regenerer(State(e): State<E>, auth: Auth, Corps(req): Corps<DemanderCodeSecours>) -> Res<Json<CodeSecours>> {
    confirmer_mdp(&e, &auth.id, req.mot_de_passe).await?;
    let code = securite::nouveau_code_secours();
    let hash = securite::empreinte_code_secours(&securite::normaliser_code_secours(&code).ok_or_else(Erreur::interne)?);
    e.db.avec(|c| {
        c.execute(
            "UPDATE utilisateurs SET code_secours_hash = ?1, code_secours_le = ?2 WHERE id = ?3",
            params![hash, maintenant_ms(), auth.id],
        )?;
        Ok(())
    })?;
    Ok(Json(CodeSecours { code }))
}
