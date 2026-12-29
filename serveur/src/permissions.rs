//! Qui a le droit de faire quoi.
//!
//! C'est LA pièce la plus sensible du serveur : chaque action passe par ici.
//! Principe : on part de ce que le rôle donne, on applique les réglages du salon, et
//! à la moindre incertitude on refuse.

use concord_protocole::perms::*;
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashSet;

use crate::erreur::{Erreur, Res};

/// Ce qu'on sait d'un membre dans une communauté.
#[derive(Clone, Debug)]
pub struct InfoMembre {
    pub communaute_id: String,
    pub utilisateur_id: String,
    pub proprietaire: bool,
    /// Rôles attribués (hors « tout le monde », qui s'applique à tous).
    pub roles: Vec<String>,
    pub role_defaut: String,
    /// Droits de base : somme des rôles. Le propriétaire et les administrateurs ont tout.
    pub base: u64,
    /// Plus haute position de rôle. Le propriétaire est au-dessus de tout le monde.
    pub position: i32,
    pub sourdine_jusqua: Option<i64>,
    /// Plafond de droits d'un bot importé : ce que la personne qui l'a approuvé lui a accordé, rien de plus,
    /// quels que soient ses rôles et les réglages des salons.
    pub plafond: Option<u64>,
}

impl InfoMembre {
    pub fn a(&self, droit: u64) -> bool {
        self.base & droit == droit
    }
    pub fn est_admin(&self) -> bool {
        self.proprietaire || self.base & ADMINISTRATEUR != 0
    }
}

/// Vrai si la communauté a des règles que ce membre n'a pas (encore) acceptées dans leur version actuelle.
pub fn regles_a_accepter(c: &Connection, communaute_id: &str, utilisateur: &str) -> Res<bool> {
    let v: Option<(String, i64, i64)> = c
        .query_row(
            "SELECT c.regles, c.regles_version, m.regles_acceptees FROM communautes c
             JOIN membres m ON m.communaute_id = c.id
             WHERE c.id = ?1 AND m.utilisateur_id = ?2",
            [communaute_id, utilisateur],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(v.is_some_and(|(regles, version, acceptee)| !regles.is_empty() && acceptee < version))
}

/// Refuse (403 `regles_non_acceptees`) tant que les règles de la communauté n'ont pas été acceptées.
pub fn exiger_regles_acceptees(c: &Connection, communaute_id: &str, utilisateur: &str) -> Res<()> {
    if regles_a_accepter(c, communaute_id, utilisateur)? {
        return Err(Erreur::regles_non_acceptees());
    }
    Ok(())
}

pub fn communaute_du_salon(c: &Connection, salon_id: &str) -> Res<Option<String>> {
    Ok(c.query_row("SELECT communaute_id FROM salons WHERE id = ?1", [salon_id], |r| r.get(0))
        .optional()?)
}

/// `None` si `utilisateur` n'est pas membre de la communauté.
pub fn info_membre(c: &Connection, communaute_id: &str, utilisateur: &str) -> Res<Option<InfoMembre>> {
    let membre: Option<Option<i64>> = c
        .query_row(
            "SELECT sourdine_jusqua FROM membres WHERE communaute_id = ?1 AND utilisateur_id = ?2",
            [communaute_id, utilisateur],
            |r| r.get(0),
        )
        .optional()?;
    let Some(sourdine_jusqua) = membre else { return Ok(None) };

    let proprietaire: String = c.query_row(
        "SELECT proprietaire_id FROM communautes WHERE id = ?1",
        [communaute_id],
        |r| r.get(0),
    )?;
    let (role_defaut, perm_defaut): (String, i64) = c.query_row(
        "SELECT id, permissions FROM roles WHERE communaute_id = ?1 AND defaut = 1",
        [communaute_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    let mut st = c.prepare_cached(
        "SELECT r.id, r.permissions, r.position FROM membre_roles m
         JOIN roles r ON r.id = m.role_id
         WHERE m.communaute_id = ?1 AND m.utilisateur_id = ?2",
    )?;
    let rows = st
        .query_map([communaute_id, utilisateur], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i32>(2)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut base = perm_defaut as u64 & TOUTES;
    let mut position = 0;
    let mut roles = vec![];
    for (id, p, pos) in rows {
        base |= p as u64 & TOUTES;
        position = position.max(pos);
        roles.push(id);
    }
    let est_proprietaire = proprietaire == utilisateur;
    if est_proprietaire || base & ADMINISTRATEUR != 0 {
        base = TOUTES;
    }
    if est_proprietaire {
        position = i32::MAX;
    }
    // Un bot importé n'a jamais plus que ce qu'on a approuvé (voir `bots_import`).
    let plafond: Option<u64> = c
        .query_row("SELECT droits_max FROM bots WHERE utilisateur_id = ?1", [utilisateur], |r| r.get::<_, Option<i64>>(0))
        .optional()?
        .flatten()
        .map(|p| p as u64 & TOUTES);
    if let Some(p) = plafond {
        base &= p;
    }
    Ok(Some(InfoMembre {
        communaute_id: communaute_id.to_string(),
        utilisateur_id: utilisateur.to_string(),
        proprietaire: est_proprietaire,
        roles,
        role_defaut,
        base,
        position,
        sourdine_jusqua,
        plafond,
    }))
}

/// Exige que `utilisateur` soit membre ; sinon « introuvable » (on ne révèle pas
/// l'existence d'une communauté à quelqu'un qui n'en fait pas partie).
pub fn exiger_membre(c: &Connection, communaute_id: &str, utilisateur: &str) -> Res<InfoMembre> {
    info_membre(c, communaute_id, utilisateur)?.ok_or_else(Erreur::introuvable)
}

/// Exige un droit au niveau communauté.
pub fn exiger(m: &InfoMembre, droit: u64) -> Res<()> {
    if m.a(droit) {
        Ok(())
    } else {
        Err(Erreur::interdit("Tu n'as pas la permission de faire ça."))
    }
}

/// Droits effectifs dans un salon : droits de base, puis réglages du salon
/// (d'abord « tout le monde », puis les rôles, puis le membre lui-même).
pub fn perms_salon(c: &Connection, m: &InfoMembre, salon_id: &str) -> Res<u64> {
    if m.est_admin() {
        return Ok(TOUTES);
    }
    let mut st = c.prepare_cached(
        "SELECT cible_type, cible_id, autoriser, refuser FROM salon_droits WHERE salon_id = ?1",
    )?;
    let lignes = st
        .query_map([salon_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)? as u64, r.get::<_, i64>(3)? as u64))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mes_roles: HashSet<&str> = m.roles.iter().map(String::as_str).collect();
    let mut p = m.base;

    // 1. « tout le monde »
    for (t, id, a, r) in &lignes {
        if t == "role" && *id == m.role_defaut {
            p = (p & !r) | a;
        }
    }
    // 2. mes rôles (tous ensemble : on cumule les refus, puis les autorisations)
    let (mut refus, mut auto) = (0u64, 0u64);
    for (t, id, a, r) in &lignes {
        if t == "role" && mes_roles.contains(id.as_str()) {
            refus |= r;
            auto |= a;
        }
    }
    p = (p & !refus) | auto;
    // 3. moi en particulier
    for (t, id, a, r) in &lignes {
        if t == "membre" && *id == m.utilisateur_id {
            p = (p & !r) | a;
        }
    }
    if let Some(plafond) = m.plafond {
        p &= plafond;
    }
    // Sans le droit de voir un salon, on n'y a aucun autre droit.
    if p & VOIR_SALON == 0 {
        p &= !DE_SALON;
    }
    Ok(p)
}

/// Charge le salon + vérifie que `utilisateur` est membre de sa communauté.
/// Renvoie (membre, communauté, genre, droits effectifs dans le salon).
/// Un salon invisible pour l'utilisateur est « introuvable ».
pub struct AccesSalon {
    pub membre: InfoMembre,
    pub communaute_id: String,
    pub genre: String,
    pub mode_lent_s: u32,
    pub droits: u64,
}

pub fn acces_salon(c: &Connection, salon_id: &str, utilisateur: &str) -> Res<AccesSalon> {
    let ligne: Option<(String, String, u32)> = c
        .query_row(
            "SELECT communaute_id, genre, mode_lent_s FROM salons WHERE id = ?1",
            [salon_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((communaute_id, genre, mode_lent_s)) = ligne else { return Err(Erreur::introuvable()) };
    let membre = exiger_membre(c, &communaute_id, utilisateur)?;
    let droits = perms_salon(c, &membre, salon_id)?;
    if droits & VOIR_SALON == 0 {
        return Err(Erreur::introuvable());
    }
    Ok(AccesSalon { membre, communaute_id, genre, mode_lent_s, droits })
}

/// Pour modérer `cible` : on ne touche pas au propriétaire, ni à soi-même, ni à quelqu'un
/// de rang égal ou supérieur (sauf le propriétaire, qui peut tout).
pub fn peut_moderer(acteur: &InfoMembre, cible: &InfoMembre) -> Res<()> {
    if cible.proprietaire {
        return Err(Erreur::interdit("On ne peut pas agir sur le propriétaire."));
    }
    if acteur.utilisateur_id == cible.utilisateur_id {
        return Err(Erreur::interdit("Tu ne peux pas faire ça sur toi-même."));
    }
    if !acteur.proprietaire && cible.position >= acteur.position {
        return Err(Erreur::interdit("Son rôle est égal ou supérieur au tien."));
    }
    Ok(())
}

/// On ne peut donner à un rôle que des droits qu'on possède soi-même.
pub fn peut_accorder(acteur: &InfoMembre, droits: u64) -> Res<()> {
    if droits & !TOUTES != 0 {
        return Err(Erreur::invalide("Permissions inconnues."));
    }
    if acteur.proprietaire {
        return Ok(());
    }
    if droits & ADMINISTRATEUR != 0 && !acteur.est_admin() {
        return Err(Erreur::interdit("Seul un administrateur peut donner ce droit."));
    }
    if droits & !acteur.base != 0 {
        return Err(Erreur::interdit("Tu ne peux pas donner des droits que tu n'as pas."));
    }
    Ok(())
}

/// Peut-on gérer ce rôle ? Il doit être strictement sous notre rôle le plus haut.
pub fn peut_gerer_role(acteur: &InfoMembre, position_role: i32) -> Res<()> {
    if acteur.proprietaire || position_role < acteur.position {
        Ok(())
    } else {
        Err(Erreur::interdit("Ce rôle est égal ou supérieur au tien."))
    }
}

/// Exige un droit PRÉCIS dans CE salon (réglages du salon compris).
pub fn exiger_droit_salon(a: &AccesSalon, droit: u64) -> Res<()> {
    if a.droits & droit == droit {
        Ok(())
    } else {
        Err(Erreur::interdit("Tu n'as pas la permission de faire ça dans ce salon."))
    }
}

/// Deux personnes partagent-elles au moins une communauté ?
/// (Condition pour se voir, s'écrire en privé, s'appeler.)
pub fn partagent_communaute(c: &Connection, a: &str, b: &str) -> Res<bool> {
    Ok(c.query_row(
        "SELECT EXISTS (SELECT 1 FROM membres x JOIN membres y ON x.communaute_id = y.communaute_id
                        WHERE x.utilisateur_id = ?1 AND y.utilisateur_id = ?2)",
        [a, b],
        |r| r.get::<_, i64>(0),
    )? != 0)
}

/// Partagent-ils une communauté qui n'est PAS la communauté officielle ? (Être tous dans la communauté
/// officielle ne suffit pas pour s'écrire : sinon n'importe qui pourrait écrire à n'importe qui.)
pub fn partagent_communaute_privee(c: &Connection, a: &str, b: &str) -> Res<bool> {
    Ok(c.query_row(
        "SELECT EXISTS (SELECT 1 FROM membres x
                        JOIN membres y ON x.communaute_id = y.communaute_id
                        JOIN communautes co ON co.id = x.communaute_id
                        WHERE x.utilisateur_id = ?1 AND y.utilisateur_id = ?2 AND co.officielle = 0)",
        [a, b],
        |r| r.get::<_, i64>(0),
    )? != 0)
}

/// Sont-ils contacts (demande acceptée) ?
pub fn sont_contacts(c: &Connection, a: &str, b: &str) -> Res<bool> {
    let (x, y) = if a < b { (a, b) } else { (b, a) };
    Ok(c.query_row("SELECT EXISTS (SELECT 1 FROM contacts WHERE a_id = ?1 AND b_id = ?2)", [x, y], |r| r.get::<_, i64>(0))? != 0)
}

/// Se « connaissent » : contacts, ou une communauté non officielle en commun. C'est la condition pour
/// s'écrire en privé et s'appeler.
pub fn se_connaissent(c: &Connection, a: &str, b: &str) -> Res<bool> {
    Ok(sont_contacts(c, a, b)? || partagent_communaute_privee(c, a, b)?)
}

/// Peut-on voir le profil de `lui` ? Soi-même, une personne qu'on connaît, ou quelqu'un avec qui une
/// demande de contact ou une invitation est en cours (il faut bien voir qui nous écrit).
pub fn peut_voir_profil(c: &Connection, moi: &str, lui: &str) -> Res<bool> {
    if moi == lui || sont_contacts(c, moi, lui)? || partagent_communaute(c, moi, lui)? {
        return Ok(true);
    }
    Ok(c.query_row(
        "SELECT EXISTS (SELECT 1 FROM demandes_contact WHERE (de_id = ?1 AND a_id = ?2) OR (de_id = ?2 AND a_id = ?1))
             OR EXISTS (SELECT 1 FROM invitations_directes WHERE de_id = ?2 AND a_id = ?1)",
        [moi, lui],
        |r| r.get::<_, i64>(0),
    )? != 0)
}

/// L'un des deux a-t-il bloqué l'autre ?
pub fn bloque_entre(c: &Connection, a: &str, b: &str) -> Res<bool> {
    Ok(c.query_row(
        "SELECT EXISTS (SELECT 1 FROM bloques WHERE (utilisateur_id = ?1 AND bloque_id = ?2)
                                                   OR (utilisateur_id = ?2 AND bloque_id = ?1))",
        [a, b],
        |r| r.get::<_, i64>(0),
    )? != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn membre(base: u64, position: i32, proprietaire: bool) -> InfoMembre {
        InfoMembre {
            communaute_id: "c".into(),
            utilisateur_id: "u".into(),
            proprietaire,
            roles: vec![],
            role_defaut: "d".into(),
            base,
            position,
            sourdine_jusqua: None,
            plafond: None,
        }
    }

    #[test]
    fn hierarchie_de_moderation() {
        let mut moi = membre(EXCLURE, 5, false);
        moi.utilisateur_id = "moi".into();
        let mut bas = membre(0, 2, false);
        bas.utilisateur_id = "bas".into();
        let mut egal = membre(0, 5, false);
        egal.utilisateur_id = "egal".into();
        let mut haut = membre(0, 9, false);
        haut.utilisateur_id = "haut".into();
        let mut chef = membre(TOUTES, i32::MAX, true);
        chef.utilisateur_id = "chef".into();
        assert!(peut_moderer(&moi, &bas).is_ok());
        assert!(peut_moderer(&moi, &egal).is_err());
        assert!(peut_moderer(&moi, &haut).is_err());
        assert!(peut_moderer(&moi, &chef).is_err());
        assert!(peut_moderer(&moi, &moi).is_err());
        assert!(peut_moderer(&chef, &haut).is_ok());
    }

    #[test]
    fn on_ne_donne_pas_ce_qu_on_n_a_pas() {
        let moi = membre(GERER_ROLES | REAGIR, 5, false);
        assert!(peut_accorder(&moi, REAGIR).is_ok());
        assert!(peut_accorder(&moi, BANNIR).is_err());
        assert!(peut_accorder(&moi, ADMINISTRATEUR).is_err());
        assert!(peut_accorder(&moi, 1 << 40).is_err());
        let chef = membre(TOUTES, i32::MAX, true);
        assert!(peut_accorder(&chef, ADMINISTRATEUR).is_ok());
        assert!(peut_accorder(&chef, 1 << 40).is_err(), "bit inconnu refusé même pour le chef");
    }

    #[test]
    fn gerer_un_role_exige_d_etre_au_dessus() {
        let moi = membre(GERER_ROLES, 5, false);
        assert!(peut_gerer_role(&moi, 4).is_ok());
        assert!(peut_gerer_role(&moi, 5).is_err());
        assert!(peut_gerer_role(&moi, 6).is_err());
    }
}
