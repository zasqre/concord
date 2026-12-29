//! Construit les objets du protocole (utilisateur, salon, message…) à partir de la base.

use concord_protocole::perms::VOIR_SALON;
use concord_protocole::*;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::collections::HashMap;

use crate::db::marques;
use crate::erreur::{Erreur, Res};
use crate::etat::Hub;
use crate::permissions::{self, InfoMembre};
use crate::securite::CleServeur;
use crate::util::maintenant_ms;

pub const UTILISATEUR_SUPPRIME: &str = "Utilisateur supprimé";

// ───────────────────────────── Utilisateurs ─────────────────────────────

pub fn presence_visible(hub: &Hub, id: &str, statut: &str) -> String {
    if !hub.en_ligne(id) || statut == "invisible" {
        "hors-ligne".to_string()
    } else {
        statut.to_string()
    }
}

/// La version d'une image à montrer : 0 si elle a été retirée (le compteur négatif sert à ne jamais réutiliser un numéro).
pub fn version_visible(v: i64) -> u32 {
    v.max(0) as u32
}

pub fn utilisateur_public(c: &Connection, hub: &Hub, id: &str) -> Res<Option<UtilisateurPublic>> {
    let ligne = c
        .query_row(
            "SELECT id, pseudo, statut, statut_texte, statut_expire, apropos, avatar_version, banniere_version, couleur, est_bot
             FROM utilisateurs WHERE id = ?1 AND desactive = 0",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, i64>(9)?,
                ))
            },
        )
        .optional()?;
    Ok(ligne.map(|(id, pseudo, statut, texte, expire, apropos, avatar, banniere, couleur, bot)| {
        let texte = if expire.is_some_and(|e| e <= maintenant_ms()) { String::new() } else { texte };
        UtilisateurPublic {
            // Un bot est toujours « en ligne » tant que son jeton est valable : il n'a pas de présence à cacher.
            presence: if bot != 0 { "en-ligne".to_string() } else { presence_visible(hub, &id, &statut) },
            id,
            pseudo,
            statut_texte: texte,
            apropos,
            avatar: version_visible(avatar),
            banniere: version_visible(banniere),
            couleur,
            bot: bot != 0,
        }
    }))
}

/// Ce que voit quelqu'un qu'on ne connaît pas encore (trouvé par son pseudo exact) : le strict minimum.
pub fn utilisateur_minimal(u: UtilisateurPublic) -> UtilisateurPublic {
    UtilisateurPublic {
        id: u.id,
        pseudo: u.pseudo,
        presence: "hors-ligne".into(),
        statut_texte: String::new(),
        apropos: String::new(),
        avatar: 0,
        banniere: 0,
        couleur: String::new(),
        bot: u.bot,
    }
}

pub fn moi(c: &Connection, id: &str) -> Res<Moi> {
    c.query_row(
        "SELECT id, pseudo, cree_le, statut, statut_texte, statut_expire, apropos, proprietaire_instance,
                politique_version, code_secours_hash IS NOT NULL, avatar_version, banniere_version, couleur
         FROM utilisateurs WHERE id = ?1",
        [id],
        |r| {
            let statut: String = r.get(3)?;
            let expire: Option<i64> = r.get(5)?;
            let texte: String = r.get(4)?;
            let (texte, expire) = if expire.is_some_and(|e| e <= maintenant_ms()) {
                (String::new(), None)
            } else {
                (texte, expire)
            };
            Ok(Moi {
                id: r.get(0)?,
                pseudo: r.get(1)?,
                cree_le: r.get(2)?,
                statut: Statut::depuis_texte(&statut).unwrap_or_default(),
                statut_texte: texte,
                statut_expire: expire,
                apropos: r.get(6)?,
                proprietaire_instance: r.get::<_, i64>(7)? != 0,
                politique_acceptee: r.get::<_, i64>(8)?.max(0) as u32,
                a_code_secours: r.get::<_, i64>(9)? != 0,
                avatar: version_visible(r.get::<_, i64>(10)?),
                banniere: version_visible(r.get::<_, i64>(11)?),
                couleur: r.get(12)?,
            })
        },
    )
    .optional()?
    .ok_or_else(Erreur::non_authentifie)
}

// ───────────────────────────── Communautés ─────────────────────────────

pub fn communaute(c: &Connection, id: &str, mes_permissions: u64) -> Res<Communaute> {
    c.query_row(
        "SELECT id, nom, proprietaire_id, cree_le, regles, regles_version, officielle, description, icone_version, role_arrivee_id
         FROM communautes WHERE id = ?1",
        [id],
        |r| {
            let version = r.get::<_, i64>(5)?.max(0) as u32;
            Ok(Communaute {
                id: r.get(0)?,
                nom: r.get(1)?,
                proprietaire_id: r.get(2)?,
                cree_le: r.get(3)?,
                mes_permissions,
                regles: r.get(4)?,
                regles_version: version,
                // Corrigé juste après par `communaute_pour`, qui connaît la personne.
                regles_acceptees: version == 0,
                officielle: r.get::<_, i64>(6)? != 0,
                description: r.get(7)?,
                icone: version_visible(r.get::<_, i64>(8)?),
                role_arrivee_id: r.get(9)?,
            })
        },
    )
    .optional()?
    .ok_or_else(Erreur::introuvable)
}

/// La communauté telle que la voit CE membre (ses droits, et s'il a accepté les règles).
pub fn communaute_vu_par(c: &Connection, id: &str, m: &InfoMembre) -> Res<Communaute> {
    let mut co = communaute(c, id, m.base)?;
    let acceptees: i64 = c.query_row(
        "SELECT regles_acceptees FROM membres WHERE communaute_id = ?1 AND utilisateur_id = ?2",
        params![id, m.utilisateur_id],
        |r| r.get(0),
    )?;
    co.regles_acceptees = co.regles_version == 0 || acceptees >= co.regles_version as i64;
    Ok(co)
}

pub fn communaute_pour(c: &Connection, id: &str, utilisateur: &str) -> Res<Communaute> {
    let m = permissions::exiger_membre(c, id, utilisateur)?;
    communaute_vu_par(c, id, &m)
}

pub fn communautes_de(c: &Connection, utilisateur: &str) -> Res<Vec<Communaute>> {
    let mut st = c.prepare_cached(
        "SELECT m.communaute_id FROM membres m JOIN communautes co ON co.id = m.communaute_id
         WHERE m.utilisateur_id = ?1 ORDER BY co.cree_le, co.id",
    )?;
    let ids = st.query_map([utilisateur], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    let mut res = vec![];
    for id in ids {
        res.push(communaute_pour(c, &id, utilisateur)?);
    }
    Ok(res)
}

// ───────────────────────────── Salons ─────────────────────────────

fn salon_ligne(r: &Row<'_>, mes_permissions: u64) -> rusqlite::Result<Salon> {
    let genre: String = r.get(3)?;
    Ok(Salon {
        id: r.get(0)?,
        communaute_id: r.get(1)?,
        nom: r.get(2)?,
        genre: GenreSalon::depuis_texte(&genre).unwrap_or(GenreSalon::Texte),
        sujet: r.get(4)?,
        position: r.get(5)?,
        mode_lent_s: r.get(6)?,
        mes_permissions,
    })
}

pub fn salon(c: &Connection, id: &str, mes_permissions: u64) -> Res<Salon> {
    c.query_row(
        "SELECT id, communaute_id, nom, genre, sujet, position, mode_lent_s FROM salons WHERE id = ?1",
        [id],
        |r| salon_ligne(r, mes_permissions),
    )
    .optional()?
    .ok_or_else(Erreur::introuvable)
}

/// Les salons que ce membre a le droit de voir.
pub fn salons_visibles(c: &Connection, m: &InfoMembre) -> Res<Vec<Salon>> {
    let mut st = c.prepare_cached(
        "SELECT id, communaute_id, nom, genre, sujet, position, mode_lent_s FROM salons
         WHERE communaute_id = ?1 ORDER BY genre, position, id",
    )?;
    let ids = st
        .query_map([&m.communaute_id], |r| salon_ligne(r, 0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut res = vec![];
    for mut s in ids {
        let p = permissions::perms_salon(c, m, &s.id)?;
        if p & VOIR_SALON != 0 {
            s.mes_permissions = p;
            res.push(s);
        }
    }
    Ok(res)
}

pub fn salon_pour(c: &Connection, salon_id: &str, utilisateur: &str) -> Res<Salon> {
    let acces = permissions::acces_salon(c, salon_id, utilisateur)?;
    salon(c, salon_id, acces.droits)
}

// ───────────────────────────── Rôles et membres ─────────────────────────────

pub fn role(c: &Connection, id: &str) -> Res<Role> {
    c.query_row(
        "SELECT id, communaute_id, nom, couleur, position, permissions, defaut FROM roles WHERE id = ?1",
        [id],
        |r| {
            Ok(Role {
                id: r.get(0)?,
                communaute_id: r.get(1)?,
                nom: r.get(2)?,
                couleur: r.get(3)?,
                position: r.get(4)?,
                permissions: r.get::<_, i64>(5)? as u64,
                defaut: r.get::<_, i64>(6)? != 0,
            })
        },
    )
    .optional()?
    .ok_or_else(Erreur::introuvable)
}

pub fn roles(c: &Connection, communaute_id: &str) -> Res<Vec<Role>> {
    let mut st = c.prepare_cached("SELECT id FROM roles WHERE communaute_id = ?1 ORDER BY position, id")?;
    let ids = st.query_map([communaute_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    ids.iter().map(|id| role(c, id)).collect()
}

pub fn membre(c: &Connection, hub: &Hub, communaute_id: &str, utilisateur: &str) -> Res<Option<Membre>> {
    let ligne = c
        .query_row(
            "SELECT surnom, rejoint_le, sourdine_jusqua FROM membres WHERE communaute_id = ?1 AND utilisateur_id = ?2",
            [communaute_id, utilisateur],
            |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<i64>>(2)?)),
        )
        .optional()?;
    let Some((surnom, rejoint_le, sourdine)) = ligne else { return Ok(None) };
    let Some(u) = utilisateur_public(c, hub, utilisateur)? else { return Ok(None) };
    let mut st = c.prepare_cached(
        "SELECT role_id FROM membre_roles WHERE communaute_id = ?1 AND utilisateur_id = ?2 ORDER BY role_id",
    )?;
    let roles = st
        .query_map([communaute_id, utilisateur], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(Membre {
        utilisateur: u,
        surnom,
        roles,
        rejoint_le,
        sourdine_jusqua: sourdine.filter(|s| *s > maintenant_ms()),
    }))
}

pub fn nb_membres(c: &Connection, communaute_id: &str) -> Res<u32> {
    Ok(c.query_row("SELECT COUNT(*) FROM membres WHERE communaute_id = ?1", [communaute_id], |r| r.get(0))?)
}

pub fn detail_communaute(c: &Connection, m: &InfoMembre) -> Res<DetailCommunaute> {
    Ok(DetailCommunaute {
        communaute: communaute_vu_par(c, &m.communaute_id, m)?,
        salons: salons_visibles(c, m)?,
        roles: roles(c, &m.communaute_id)?,
        nb_membres: nb_membres(c, &m.communaute_id)?,
    })
}

// ───────────────────────────── Messages ─────────────────────────────

/// Le début de toute requête qui lit des messages (un littéral, donc sans danger).
macro_rules! select_message {
    () => {
        "SELECT m.id, m.salon_id, m.auteur_id, u.pseudo, m.nonce, m.chiffre, m.cree_le, m.modifie_le,
                m.reponse_a, m.fil_de, m.aussi_dans_salon, m.nonce_client
         FROM messages m LEFT JOIN utilisateurs u ON u.id = m.auteur_id"
    };
}
pub(crate) use select_message;

pub struct LigneMessage {
    id: String,
    salon_id: String,
    auteur_id: Option<String>,
    auteur_pseudo: Option<String>,
    nonce: Vec<u8>,
    chiffre: Vec<u8>,
    cree_le: i64,
    modifie_le: Option<i64>,
    reponse_a: Option<String>,
    fil_de: Option<String>,
    aussi: bool,
    nonce_client: Option<String>,
}

pub fn ligne_message(r: &Row<'_>) -> rusqlite::Result<LigneMessage> {
    Ok(LigneMessage {
        id: r.get(0)?,
        salon_id: r.get(1)?,
        auteur_id: r.get(2)?,
        auteur_pseudo: r.get(3)?,
        nonce: r.get(4)?,
        chiffre: r.get(5)?,
        cree_le: r.get(6)?,
        modifie_le: r.get(7)?,
        reponse_a: r.get(8)?,
        fil_de: r.get(9)?,
        aussi: r.get::<_, i64>(10)? != 0,
        nonce_client: r.get(11)?,
    })
}

/// Le texte lié (authentifié) à un message : recopier un texte chiffré dans un autre message
/// ou un autre salon le rend illisible.
pub fn lien_message(id: &str, salon_id: &str) -> Vec<u8> {
    format!("msg|{id}|{salon_id}").into_bytes()
}

fn dechiffrer(cle: &CleServeur, l: &LigneMessage) -> String {
    match cle.ouvrir(&lien_message(&l.id, &l.salon_id), &l.nonce, &l.chiffre) {
        Some(o) => String::from_utf8(o).unwrap_or_else(|_| "[message illisible]".into()),
        None => {
            tracing::error!("message {} impossible à déchiffrer (clé changée ou base altérée)", l.id);
            "[message illisible]".into()
        }
    }
}

fn extrait(texte: &str) -> String {
    let t: String = texte.chars().take(80).collect();
    if texte.chars().count() > 80 {
        format!("{t}…")
    } else {
        t
    }
}

/// Transforme des lignes brutes en messages complets (texte déchiffré, réactions, aperçus).
pub fn completer(c: &Connection, cle: &CleServeur, lignes: Vec<LigneMessage>) -> Res<Vec<Message>> {
    if lignes.is_empty() {
        return Ok(vec![]);
    }
    let ids: Vec<&str> = lignes.iter().map(|l| l.id.as_str()).collect();

    // Réactions
    let mut reactions: HashMap<String, Vec<Reaction>> = HashMap::new();
    {
        let mut st = c.prepare(&format!(
            "SELECT message_id, emoji, utilisateur_id FROM reactions WHERE message_id IN ({}) ORDER BY cree_le, rowid",
            marques(ids.len())
        ))?;
        let rows = st
            .query_map(rusqlite::params_from_iter(ids.iter()), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (mid, emoji, uid) in rows {
            let v = reactions.entry(mid).or_default();
            match v.iter_mut().find(|x| x.emoji == emoji) {
                Some(x) => x.utilisateurs.push(uid),
                None => v.push(Reaction { emoji, utilisateurs: vec![uid] }),
            }
        }
    }
    // Fichiers joints (le contenu reste en base, seul le descriptif voyage avec le message)
    let mut fichiers: HashMap<String, Vec<PieceJointe>> = HashMap::new();
    {
        let mut st = c.prepare(&format!(
            "SELECT message_id, id, nom, genre, taille FROM fichiers WHERE message_id IN ({}) ORDER BY cree_le, rowid",
            marques(ids.len())
        ))?;
        let rows = st
            .query_map(rusqlite::params_from_iter(ids.iter()), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    PieceJointe { id: r.get(1)?, nom: r.get(2)?, genre: r.get(3)?, taille: r.get::<_, i64>(4)?.max(0) as u64 },
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (mid, f) in rows {
            fichiers.entry(mid).or_default().push(f);
        }
    }
    // Sondages (rares : un message sur mille, on lit chacun à part une fois repérés)
    let mut sondages: HashMap<String, Sondage> = HashMap::new();
    {
        let mut st = c.prepare(&format!(
            "SELECT message_id, id FROM sondages WHERE message_id IN ({})",
            marques(ids.len())
        ))?;
        let rows = st
            .query_map(rusqlite::params_from_iter(ids.iter()), |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        for (mid, sid) in rows {
            sondages.insert(mid, sondage(c, &sid)?);
        }
    }
    // Nombre de réponses dans le fil de chaque message
    let mut fils: HashMap<String, u32> = HashMap::new();
    {
        let mut st = c.prepare(&format!(
            "SELECT fil_de, COUNT(*) FROM messages WHERE fil_de IN ({}) GROUP BY fil_de",
            marques(ids.len())
        ))?;
        let rows = st
            .query_map(rusqlite::params_from_iter(ids.iter()), |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        fils.extend(rows);
    }

    let mut res = Vec::with_capacity(lignes.len());
    for l in lignes {
        let apercu = match &l.reponse_a {
            Some(cible) => {
                let t = c
                    .query_row(concat!(select_message!(), " WHERE m.id = ?1"), [cible], ligne_message)
                    .optional()?;
                // L'aperçu ne sort jamais d'un autre salon que celui du message.
                t.filter(|t| t.salon_id == l.salon_id).map(|t| ApercuReponse {
                    id: t.id.clone(),
                    auteur_pseudo: t.auteur_pseudo.clone().unwrap_or_else(|| UTILISATEUR_SUPPRIME.into()),
                    extrait: extrait(&dechiffrer(cle, &t)),
                })
            }
            None => None,
        };
        let texte = dechiffrer(cle, &l);
        res.push(Message {
            reactions: reactions.remove(&l.id).unwrap_or_default(),
            fichiers: fichiers.remove(&l.id).unwrap_or_default(),
            sondage: sondages.remove(&l.id),
            nb_reponses_fil: fils.get(&l.id).copied().unwrap_or(0),
            id: l.id,
            salon_id: l.salon_id,
            auteur_id: l.auteur_id,
            auteur_pseudo: l.auteur_pseudo.unwrap_or_else(|| UTILISATEUR_SUPPRIME.into()),
            texte,
            cree_le: l.cree_le,
            modifie_le: l.modifie_le,
            reponse_a: l.reponse_a,
            apercu_reponse: apercu,
            fil_de: l.fil_de,
            aussi_dans_salon: l.aussi,
            nonce: l.nonce_client,
        });
    }
    Ok(res)
}

/// Un sondage avec ses choix et ceux qui ont voté pour chacun.
pub fn sondage(c: &Connection, sondage_id: &str) -> Res<Sondage> {
    let (question, multiple, ferme_le, clos): (String, i64, Option<i64>, i64) = c
        .query_row("SELECT question, multiple, ferme_le, clos FROM sondages WHERE id = ?1", [sondage_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map_err(|_| Erreur::introuvable())?;
    let mut options: Vec<OptionSondage> = vec![];
    {
        let mut st = c.prepare_cached("SELECT id, texte FROM sondage_options WHERE sondage_id = ?1 ORDER BY position")?;
        let rows = st.query_map([sondage_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        for (id, texte) in rows {
            options.push(OptionSondage { id, texte, votants: vec![] });
        }
    }
    {
        let mut st = c.prepare_cached("SELECT option_id, utilisateur_id FROM sondage_votes WHERE sondage_id = ?1 ORDER BY cree_le, rowid")?;
        let rows = st.query_map([sondage_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        for (oid, uid) in rows {
            if let Some(o) = options.iter_mut().find(|o| o.id == oid) {
                o.votants.push(uid);
            }
        }
    }
    Ok(Sondage { id: sondage_id.to_string(), question, multiple: multiple != 0, options, ferme_le, clos: clos != 0 })
}

pub fn message(c: &Connection, cle: &CleServeur, id: &str) -> Res<Option<Message>> {
    let l = c
        .query_row(concat!(select_message!(), " WHERE m.id = ?1"), [id], ligne_message)
        .optional()?;
    match l {
        Some(l) => Ok(completer(c, cle, vec![l])?.pop()),
        None => Ok(None),
    }
}

/// Tous les messages écrits par `uid` (au plus `limite`), déchiffrés : pour l'export des données.
/// Renvoie aussi `true` si la liste a été coupée.
pub fn messages_de_auteur(c: &Connection, cle: &CleServeur, uid: &str, limite: i64) -> Res<(Vec<Message>, bool)> {
    let mut st = c.prepare(concat!(select_message!(), " WHERE m.auteur_id = ?1 ORDER BY m.id LIMIT ?2"))?;
    let mut lignes = st.query_map(params![uid, limite + 1], ligne_message)?.collect::<Result<Vec<_>, _>>()?;
    let coupe = lignes.len() as i64 > limite;
    lignes.truncate(limite as usize);
    let mut res = Vec::with_capacity(lignes.len());
    while !lignes.is_empty() {
        let reste = lignes.split_off(lignes.len().min(300));
        res.extend(completer(c, cle, std::mem::replace(&mut lignes, reste))?);
    }
    Ok((res, coupe))
}

pub fn reactions_de(c: &Connection, message_id: &str) -> Res<Vec<Reaction>> {
    let mut st = c.prepare_cached(
        "SELECT emoji, utilisateur_id FROM reactions WHERE message_id = ?1 ORDER BY cree_le, rowid",
    )?;
    let rows = st
        .query_map([message_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut v: Vec<Reaction> = vec![];
    for (emoji, uid) in rows {
        match v.iter_mut().find(|x| x.emoji == emoji) {
            Some(x) => x.utilisateurs.push(uid),
            None => v.push(Reaction { emoji, utilisateurs: vec![uid] }),
        }
    }
    Ok(v)
}
