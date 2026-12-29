//! Tableau de bord d'une communauté : de quoi voir, en un coup d'œil, si elle vit (7 derniers jours).
//! Uniquement des totaux : aucun message, aucun nom de personne n'y figure.

use axum::extract::{Path, State};
use axum::Json;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::params;

use crate::erreur::Res;
use crate::etat::E;
use crate::extracteurs::Auth;
use crate::permissions;
use crate::util::maintenant_ms;
use crate::valid;

const JOUR_MS: i64 = 86_400_000;

pub async fn stats(State(e): State<E>, auth: Auth, Path(comm): Path<String>) -> Res<Json<StatsCommunaute>> {
    let comm = valid::id(&comm)?.to_string();
    Ok(Json(e.db.avec(|c| {
        let m = permissions::exiger_membre(c, &comm, &auth.id)?;
        if !m.a(VOIR_JOURNAL) && !m.a(GERER_COMMUNAUTE) {
            return Err(crate::erreur::Erreur::interdit("Réservé à celles et ceux qui gèrent la communauté."));
        }
        let maintenant = maintenant_ms();
        let aujourdhui = maintenant / JOUR_MS * JOUR_MS;
        let depuis = aujourdhui - 6 * JOUR_MS;

        let membres: u32 = c.query_row(
            "SELECT COUNT(*) FROM membres m JOIN utilisateurs u ON u.id = m.utilisateur_id WHERE m.communaute_id = ?1 AND u.est_bot = 0",
            [&comm],
            |r| r.get(0),
        )?;
        let actifs_7j: u32 = c.query_row(
            "SELECT COUNT(DISTINCT x.auteur_id) FROM messages x JOIN salons s ON s.id = x.salon_id
             WHERE s.communaute_id = ?1 AND x.cree_le >= ?2 AND x.auteur_id IS NOT NULL",
            params![comm, depuis],
            |r| r.get(0),
        )?;
        let nouveaux_7j: u32 = c.query_row(
            "SELECT COUNT(*) FROM membres WHERE communaute_id = ?1 AND rejoint_le >= ?2",
            params![comm, depuis],
            |r| r.get(0),
        )?;
        let mut jours = vec![];
        let mut messages_7j = 0;
        for i in 0..7 {
            let debut = depuis + i * JOUR_MS;
            let messages: u32 = c.query_row(
                "SELECT COUNT(*) FROM messages x JOIN salons s ON s.id = x.salon_id
                 WHERE s.communaute_id = ?1 AND x.cree_le >= ?2 AND x.cree_le < ?3",
                params![comm, debut, debut + JOUR_MS],
                |r| r.get(0),
            )?;
            let nouveaux: u32 = c.query_row(
                "SELECT COUNT(*) FROM membres WHERE communaute_id = ?1 AND rejoint_le >= ?2 AND rejoint_le < ?3",
                params![comm, debut, debut + JOUR_MS],
                |r| r.get(0),
            )?;
            messages_7j += messages;
            jours.push(JourStats { jour: debut, messages, nouveaux });
        }
        let mut st = c.prepare(
            "SELECT s.id, s.nom, COUNT(*) AS n FROM messages x JOIN salons s ON s.id = x.salon_id
             WHERE s.communaute_id = ?1 AND x.cree_le >= ?2 GROUP BY s.id ORDER BY n DESC LIMIT 5",
        )?;
        let salons = st
            .query_map(params![comm, depuis], |r| Ok(SalonStats { salon_id: r.get(0)?, nom: r.get(1)?, messages: r.get(2)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        let signalements_ouverts: u32 = c.query_row(
            "SELECT COUNT(*) FROM signalements WHERE communaute_id = ?1 AND traite_le IS NULL",
            [&comm],
            |r| r.get(0),
        )?;
        let bots: u32 = c.query_row("SELECT COUNT(*) FROM bots WHERE communaute_id = ?1", [&comm], |r| r.get(0))?;
        let bots_en_attente: u32 =
            c.query_row("SELECT COUNT(*) FROM bots_imports WHERE communaute_id = ?1 AND statut = 'en_attente'", [&comm], |r| r.get(0))?;
        let evenements_a_venir: u32 = c.query_row(
            "SELECT COUNT(*) FROM evenements WHERE communaute_id = ?1 AND COALESCE(fin, debut + 7200000) >= ?2",
            params![comm, maintenant],
            |r| r.get(0),
        )?;
        Ok(StatsCommunaute { membres, actifs_7j, nouveaux_7j, messages_7j, jours, salons, signalements_ouverts, bots, bots_en_attente, evenements_a_venir })
    })?))
}
