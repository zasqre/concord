//! La communauté officielle : un endroit où toute personne qui s'inscrit sur ce serveur est accueillie.
//!
//! - créée automatiquement (par le propriétaire du serveur) à la première inscription, ou au démarrage d'un
//!   serveur qui existait déjà ; elle ne peut pas être supprimée, mais on peut la quitter ;
//! - chaque nouveau compte y entre avec le rôle « Concordien » (c'est le rôle d'arrivée) ; ceux qui l'ont quittée
//!   n'y sont jamais remis de force ;
//! - être tous dedans ne permet PAS de s'écrire en privé : il faut une demande de contact ou une communauté commune ;
//! - on la désactive avec `CONCORD_COMMUNAUTE_OFFICIELLE=non`, on la renomme avec `CONCORD_COMMUNAUTE_NOM`.

use concord_protocole::perms::*;
use rusqlite::{params, Connection, OptionalExtension};

use crate::config::Config;
use crate::erreur::Res;
use crate::etat::E;
use crate::util::{maintenant_ms, nouvel_id};

pub const COULEUR_CONCORDIEN: &str = "#cc785c";

const DESCRIPTION: &str = "L'endroit où tout le monde se retrouve sur ce serveur : dis bonjour, pose tes questions, propose tes idées.";

const REGLES: &str = "1. Sois respectueux : ni insultes, ni harcèlement, ni discrimination.\n\
2. Rien d'illégal ni de choquant, et jamais de contenu sexuel qui concerne des mineurs.\n\
3. Ne partage pas les informations privées des autres (adresse, téléphone, photos).\n\
4. Pas de spam ni de publicité que personne n'a demandée.\n\
5. Un message te gêne ? Utilise « Signaler » : l'équipe regarde chaque signalement.\n\
6. Ici, tout est géré par des personnes : sois patient et bienveillant.";

/// Droits de l'équipe de modération (rôle « Équipe »).
const DROITS_EQUIPE: u64 = GERER_MESSAGES
    | EXCLURE
    | BANNIR
    | METTRE_EN_SOURDINE
    | COUPER_AUTRES
    | VOIR_JOURNAL
    | CREER_INVITATION;

fn id_officielle(c: &Connection) -> Res<Option<String>> {
    Ok(c.query_row("SELECT id FROM communautes WHERE officielle = 1", [], |r| r.get(0)).optional()?)
}

/// Crée la communauté officielle, ses rôles, ses salons et son rôle d'arrivée. Ne vérifie rien : l'appelant s'en charge.
fn creer(tx: &Connection, cfg: &Config, proprietaire: &str) -> Res<String> {
    let (id, now) = (nouvel_id(), maintenant_ms());
    tx.execute(
        "INSERT INTO communautes (id, nom, proprietaire_id, cree_le, officielle, description, regles, regles_version)
         VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, 1)",
        params![id, cfg.officielle_nom, proprietaire, now, DESCRIPTION, REGLES],
    )?;
    let role = |nom: &str, couleur: &str, position: i32, permissions: u64, defaut: bool| -> Res<String> {
        let rid = nouvel_id();
        tx.execute(
            "INSERT INTO roles (id, communaute_id, nom, couleur, position, permissions, defaut) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![rid, id, nom, couleur, position, permissions as i64, defaut as i64],
        )?;
        Ok(rid)
    };
    let tout_le_monde = role("tout le monde", "", 0, DEFAUT, true)?;
    let concordien = role("Concordien", COULEUR_CONCORDIEN, 1, 0, false)?;
    let equipe = role("Équipe", "#4f8a55", 2, DROITS_EQUIPE, false)?;
    tx.execute("UPDATE communautes SET role_arrivee_id = ?1 WHERE id = ?2", params![concordien, id])?;

    // (nom, genre, sujet, lecture seule)
    let salons: [(&str, &str, &str, bool); 5] = [
        ("bienvenue", "texte", "Bienvenue sur Concord ! Lis les règles, présente-toi dans #général.", true),
        ("annonces", "texte", "Les nouveautés du serveur.", true),
        ("général", "texte", "Discute de tout et de rien.", false),
        ("aide-et-idées", "texte", "Une question, un bug, une idée ? C'est ici.", false),
        ("Salon vocal", "vocal", "", false),
    ];
    for (i, (nom, genre, sujet, lecture_seule)) in salons.iter().enumerate() {
        let sid = nouvel_id();
        tx.execute(
            "INSERT INTO salons (id, communaute_id, nom, genre, sujet, position, cree_le) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![sid, id, nom, genre, sujet, i as i64, now],
        )?;
        if *lecture_seule {
            tx.execute(
                "INSERT INTO salon_droits (salon_id, cible_type, cible_id, autoriser, refuser) VALUES (?1,'role',?2,0,?3)",
                params![sid, tout_le_monde, ENVOYER_MESSAGES as i64],
            )?;
            tx.execute(
                "INSERT INTO salon_droits (salon_id, cible_type, cible_id, autoriser, refuser) VALUES (?1,'role',?2,?3,0)",
                params![sid, equipe, ENVOYER_MESSAGES as i64],
            )?;
        }
    }
    // Le propriétaire est dedans, avec les règles lues.
    tx.execute(
        "INSERT INTO membres (communaute_id, utilisateur_id, rejoint_le, regles_acceptees) VALUES (?1,?2,?3,1)",
        params![id, proprietaire, now],
    )?;
    tx.execute(
        "INSERT INTO membre_roles (communaute_id, utilisateur_id, role_id) VALUES (?1,?2,?3)",
        params![id, proprietaire, concordien],
    )?;
    crate::communautes::journaliser(tx, &id, Some(proprietaire), "communaute_creee", Some(&id), &cfg.officielle_nom)?;
    Ok(id)
}

/// À appeler dans la transaction d'une inscription : le premier compte crée la communauté officielle,
/// les suivants y entrent (avec le rôle d'arrivée).
pub fn accueillir_nouveau(tx: &Connection, cfg: &Config, uid: &str, premier_compte: bool) -> Res<()> {
    if !cfg.officielle_active {
        return Ok(());
    }
    match id_officielle(tx)? {
        Some(id) => crate::communautes::inserer_membre(tx, &id, uid),
        None if premier_compte => creer(tx, cfg, uid).map(|_| ()),
        // Une communauté officielle supprimée à la main (base modifiée) : on n'en recrée pas sous les pieds de quelqu'un.
        None => Ok(()),
    }
}

/// Au démarrage : sur un serveur qui existait avant cette fonction, crée la communauté officielle
/// (au nom du propriétaire du serveur) et y met tous les comptes actuels, une seule fois.
pub fn assurer(e: &E) -> Res<Option<String>> {
    assurer_db(&e.db, &e.cfg)
}

/// Comme `assurer`, avec la base et la configuration données (les tests s'en servent).
pub fn assurer_db(db: &crate::db::Db, cfg: &Config) -> Res<Option<String>> {
    if !cfg.officielle_active {
        return Ok(None);
    }
    db.transaction(|tx| {
        if let Some(id) = id_officielle(tx)? {
            return Ok(Some(id));
        }
        let proprio: Option<String> = tx
            .query_row("SELECT id FROM utilisateurs WHERE proprietaire_instance = 1 AND desactive = 0", [], |r| r.get(0))
            .optional()?;
        let Some(proprio) = proprio else { return Ok(None) };
        let id = creer(tx, cfg, &proprio)?;
        let arrivee: String = tx.query_row("SELECT role_arrivee_id FROM communautes WHERE id = ?1", [&id], |r| r.get(0))?;
        tx.execute(
            "INSERT OR IGNORE INTO membres (communaute_id, utilisateur_id, rejoint_le)
             SELECT ?1, id, ?2 FROM utilisateurs WHERE desactive = 0 AND est_bot = 0",
            params![id, maintenant_ms()],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO membre_roles (communaute_id, utilisateur_id, role_id)
             SELECT communaute_id, utilisateur_id, ?2 FROM membres WHERE communaute_id = ?1",
            params![id, arrivee],
        )?;
        Ok(Some(id))
    })
}
