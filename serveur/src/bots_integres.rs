//! Bots intégrés : « Bienvenue » et « Rappels ». Ils sont écrits dans le serveur lui-même (rien à importer,
//! rien qui tourne ailleurs) : ils n'ont pas de jeton, et ne peuvent faire que ce que ce fichier fait.
//!
//! - **Bienvenue** : écrit un petit message dans un salon quand quelqu'un rejoint la communauté.
//! - **Rappels** : `/rappel 10m boire de l'eau` dans un salon → le bot confirme, puis rappelle au bon moment.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use concord_protocole::limites::*;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::{params, OptionalExtension};

use crate::auth::limite;
use crate::communautes::{journaliser, notifier_membre};
use crate::erreur::{est_doublon, Erreur, Res};
use crate::etat::E;
use crate::extracteurs::{Auth, Corps};
use crate::lecteurs;
use crate::messages::publier;
use crate::permissions;
use crate::util::{maintenant_ms, nb_caracteres, nouvel_id, texte_propre};
use crate::valid;

const MESSAGE_BIENVENUE_DEFAUT: &str = "Bienvenue {pseudo} ! 👋 Passe te présenter, et lis les règles si tu as un doute.";
const RAPPELS_PAR_PERSONNE_MAX: u32 = 20;
const RAPPEL_MIN_MS: i64 = 60_000;
const RAPPEL_MAX_MS: i64 = 30 * 24 * 3600 * 1000;

pub async fn creer(
    State(e): State<E>,
    auth: Auth,
    Path(comm): Path<String>,
    Corps(req): Corps<CreerBotIntegre>,
) -> Res<(StatusCode, Json<Bot>)> {
    auth.humain()?;
    let comm = valid::id(&comm)?.to_string();
    limite(&e, &format!("creer:{}", auth.id), e.cfg.limites.creations)?;
    let genre = req.genre.as_str();
    if genre != "bienvenue" && genre != "rappels" {
        return Err(Erreur::invalide("Bot intégré inconnu (« bienvenue » ou « rappels »)."));
    }
    let message = match (genre, req.message.as_deref()) {
        ("bienvenue", Some(m)) if !m.trim().is_empty() => valid::texte_court(m, 300, "Message de bienvenue")?,
        _ => MESSAGE_BIENVENUE_DEFAUT.to_string(),
    };
    let salon = req.salon_id.as_deref().map(|s| valid::id(s).map(str::to_string)).transpose()?;
    let nom_demande = req.nom.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    if let Some(n) = &nom_demande {
        crate::securite::pseudo_valide(n).map_err(Erreur::invalide)?;
    }
    let base = if genre == "bienvenue" { "Bienvenue" } else { "Rappels" };

    let bot_id = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_BOTS)?;
        let deja: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM bots WHERE communaute_id = ?1 AND type_integre = ?2)",
            params![comm, genre],
            |r| r.get::<_, i64>(0),
        )? != 0;
        if deja {
            return Err(Erreur::conflit("Ce bot existe déjà dans cette communauté."));
        }
        let nb: u32 = tx.query_row("SELECT COUNT(*) FROM bots WHERE communaute_id = ?1", [&comm], |r| r.get(0))?;
        if nb >= BOTS_PAR_COMMUNAUTE {
            return Err(Erreur::conflit("Nombre maximum de bots atteint dans cette communauté."));
        }
        if lecteurs::nb_membres(tx, &comm)? >= e.cfg.limites.membres_par_communaute {
            return Err(Erreur::conflit("Cette communauté est pleine."));
        }
        let config = if genre == "bienvenue" {
            let s = salon.clone().ok_or_else(|| Erreur::invalide("Choisis le salon où le bot de bienvenue écrira."))?;
            let a = permissions::acces_salon(tx, &s, &auth.id)?;
            if a.communaute_id != comm || a.genre != "texte" {
                return Err(Erreur::invalide("Ce salon n'existe pas dans cette communauté (ou n'est pas un salon de texte)."));
            }
            serde_json::json!({ "salon_id": s, "message": message }).to_string()
        } else {
            "{}".to_string()
        };
        let (id, now) = (nouvel_id(), maintenant_ms());
        // Nom pris ? Seul le nom par défaut est décliné (Bienvenue2, Bienvenue3…) ; un nom choisi à la main reste exact.
        let mut essai = 0;
        loop {
            let nom = match (&nom_demande, essai) {
                (Some(n), _) => n.clone(),
                (None, 0) => base.to_string(),
                (None, k) => format!("{base}{}", k + 1),
            };
            let r = tx.execute(
                "INSERT INTO utilisateurs (id, pseudo, pseudo_min, mdp_hash, cree_le, est_bot, politique_version)
                 VALUES (?1, ?2, ?3, '!', ?4, 1, ?5)",
                params![id, nom, nom.to_ascii_lowercase(), now, VERSION_POLITIQUE],
            );
            match r {
                Ok(_) => break,
                Err(err) if est_doublon(&err) && nom_demande.is_none() && essai < 99 => essai += 1,
                Err(err) if est_doublon(&err) => return Err(Erreur::conflit("Ce nom est déjà pris.")),
                Err(err) => return Err(err.into()),
            }
        }
        tx.execute(
            "INSERT INTO bots (utilisateur_id, communaute_id, cree_par, description, cree_le, origine, verifie, droits_max, type_integre, config)
             VALUES (?1,?2,?3,?4,?5,'integre',1,?6,?7,?8)",
            params![
                id,
                comm,
                auth.id,
                if genre == "bienvenue" { "Accueille les nouvelles personnes." } else { "Écris /rappel 10m ton texte : je te le rappelle." },
                now,
                (VOIR_SALON | ENVOYER_MESSAGES | LIRE_HISTORIQUE) as i64,
                genre,
                config
            ],
        )?;
        tx.execute("INSERT INTO membres (communaute_id, utilisateur_id, rejoint_le) VALUES (?1,?2,?3)", params![comm, id, now])?;
        tx.execute(
            "UPDATE membres SET regles_acceptees = (SELECT regles_version FROM communautes WHERE id = ?1), accueil_fait = 1
             WHERE communaute_id = ?1 AND utilisateur_id = ?2",
            params![comm, id],
        )?;
        journaliser(tx, &comm, Some(&auth.id), "bot_integre_ajoute", Some(&id), genre)?;
        Ok(id)
    })?;
    let bot = e.db.avec(|c| crate::bots::lire_bot(c, &e, &bot_id))?;
    notifier_membre(&e, &comm, &bot_id);
    Ok((StatusCode::CREATED, Json(bot)))
}

// ───────────────────────────── Bienvenue ─────────────────────────────

/// À appeler quand quelqu'un vient de rejoindre `comm`.
pub fn bienvenue(e: &E, comm: &str, uid: &str) {
    let r: Res<Option<(String, String, String)>> = e.db.avec(|c| {
        let ligne: Option<(String, String)> = c
            .query_row(
                "SELECT utilisateur_id, config FROM bots WHERE communaute_id = ?1 AND type_integre = 'bienvenue' AND suspendu = 0",
                [comm],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((bot, config)) = ligne else { return Ok(None) };
        let pseudo: String = c.query_row("SELECT pseudo FROM utilisateurs WHERE id = ?1", [uid], |r| r.get(0))?;
        let est_bot: i64 = c.query_row("SELECT est_bot FROM utilisateurs WHERE id = ?1", [uid], |r| r.get(0))?;
        if est_bot != 0 {
            return Ok(None);
        }
        let v: serde_json::Value = serde_json::from_str(&config).unwrap_or_default();
        let salon = v["salon_id"].as_str().unwrap_or("").to_string();
        let texte = v["message"].as_str().unwrap_or(MESSAGE_BIENVENUE_DEFAUT).replace("{pseudo}", &pseudo);
        Ok(Some((bot, salon, texte)))
    });
    if let Ok(Some((bot, salon, texte))) = r {
        // Le salon a pu être supprimé depuis : on n'écrit alors nulle part.
        let existe = e.db.avec(|c| Ok(permissions::communaute_du_salon(c, &salon)?.as_deref() == Some(comm))).unwrap_or(false);
        if existe {
            let _ = publier(e, &bot, &salon, &texte);
        }
    }
}

// ───────────────────────────── Rappels ─────────────────────────────

/// `10m`, `2h`, `1j`, `30min` → millisecondes.
fn duree(s: &str) -> Option<i64> {
    let s = s.to_lowercase();
    let fin = s.find(|c: char| !c.is_ascii_digit())?;
    let (n, u) = s.split_at(fin);
    let n: i64 = n.parse().ok().filter(|n| *n > 0 && *n < 100_000)?;
    let u = match u {
        "m" | "min" | "mn" => 60_000,
        "h" => 3_600_000,
        "j" | "d" => 86_400_000,
        _ => return None,
    };
    Some(n * u)
}

fn texte_duree(ms: i64) -> String {
    let (j, h, m) = (ms / 86_400_000, ms / 3_600_000, ms / 60_000);
    if ms % 86_400_000 == 0 {
        format!("{j} j")
    } else if ms % 3_600_000 == 0 {
        format!("{h} h")
    } else {
        format!("{m} min")
    }
}

/// À appeler après l'envoi d'un message qui commence par « /rappel ».
pub fn commande_rappel(e: &E, salon: &str, uid: &str, texte: &str) {
    let r: Res<Option<(String, String, String)>> = e.db.avec(|c| {
        let Some(comm) = permissions::communaute_du_salon(c, salon)? else { return Ok(None) };
        let bot: Option<String> = c
            .query_row(
                "SELECT utilisateur_id FROM bots WHERE communaute_id = ?1 AND type_integre = 'rappels' AND suspendu = 0",
                [&comm],
                |r| r.get(0),
            )
            .optional()?;
        let Some(bot) = bot else { return Ok(None) };
        let pseudo: String = c.query_row("SELECT pseudo FROM utilisateurs WHERE id = ?1", [uid], |r| r.get(0))?;
        Ok(Some((comm, bot, pseudo)))
    });
    let Ok(Some((comm, bot, pseudo))) = r else { return };
    let usage = format!("{pseudo}, écris par exemple : /rappel 10m boire de l'eau (m = minutes, h = heures, j = jours ; de 1 min à 30 j).");
    let mut mots = texte.splitn(3, ' ');
    let _ = mots.next();
    let (d, t) = (mots.next().and_then(duree), mots.next().map(str::trim).unwrap_or(""));
    let reponse = match d {
        Some(d) if (RAPPEL_MIN_MS..=RAPPEL_MAX_MS).contains(&d) && !t.is_empty() && nb_caracteres(t) <= 200 && texte_propre(t, false) => {
            let ok: Res<bool> = e.db.avec(|c| {
                let nb: u32 = c.query_row("SELECT COUNT(*) FROM rappels WHERE utilisateur_id = ?1", [uid], |r| r.get(0))?;
                if nb >= RAPPELS_PAR_PERSONNE_MAX {
                    return Ok(false);
                }
                c.execute(
                    "INSERT INTO rappels (id, communaute_id, salon_id, utilisateur_id, texte, echeance, cree_le) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                    params![nouvel_id(), comm, salon, uid, t, maintenant_ms() + d, maintenant_ms()],
                )?;
                Ok(true)
            });
            match ok {
                Ok(true) => format!("✅ C'est noté {pseudo} : je te rappelle dans {} — « {t} »", texte_duree(d)),
                Ok(false) => format!("{pseudo}, tu as déjà {RAPPELS_PAR_PERSONNE_MAX} rappels en attente."),
                Err(_) => return,
            }
        }
        _ => usage,
    };
    let _ = publier(e, &bot, salon, &reponse);
}

/// Envoie les rappels arrivés à échéance. Appelé régulièrement.
pub fn echeances(e: &E) {
    let dus: Vec<(String, String, String, String, String)> = e
        .db
        .avec(|c| {
            let mut st = c.prepare(
                "SELECT r.id, r.communaute_id, r.salon_id, u.pseudo, r.texte FROM rappels r
                 JOIN utilisateurs u ON u.id = r.utilisateur_id
                 WHERE r.echeance <= ?1 ORDER BY r.echeance LIMIT 50",
            )?;
            let v = st
                .query_map([maintenant_ms()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(v)
        })
        .unwrap_or_default();
    for (id, comm, salon, pseudo, texte) in dus {
        let bot: Option<String> = e
            .db
            .avec(|c| {
                Ok(c.query_row(
                    "SELECT utilisateur_id FROM bots WHERE communaute_id = ?1 AND type_integre = 'rappels' AND suspendu = 0",
                    [&comm],
                    |r| r.get(0),
                )
                .optional()?)
            })
            .unwrap_or(None);
        if let Some(bot) = bot {
            let _ = publier(e, &bot, &salon, &format!("⏰ {pseudo}, rappel : {texte}"));
        }
        let _ = e.db.avec(|c| Ok(c.execute("DELETE FROM rappels WHERE id = ?1", [&id])?));
    }
}
