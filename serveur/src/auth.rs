//! Comptes : inscription, connexion, sessions, profil, suppression du compte.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use concord_protocole::limites::*;
use concord_protocole::*;
use rusqlite::{params, Connection, OptionalExtension};

use crate::config::Config;
use crate::erreur::{est_doublon, Erreur, Res};
use crate::etat::E;
use crate::extracteurs::{Auth, Corps, Ip};
use crate::lecteurs;
use crate::permissions;
use crate::securite::{self, empreinte_jeton, normaliser_code, nouveau_jeton};
use crate::util::{maintenant_ms, nb_caracteres, nouvel_id, texte_propre};
use crate::valid;

const JOUR_MS: i64 = 24 * 3600 * 1000;

pub fn limite(e: &E, cle: &str, (max, fenetre): (u32, u64)) -> Res<()> {
    e.lim.essayer(cle, max, fenetre).map_err(Erreur::trop_de_requetes)
}

// ───────────────────────────── Hachage hors du fil principal ─────────────────────────────

pub(crate) async fn hacher(e: &E, mdp: String) -> Res<String> {
    let _place = e.hachages.acquire().await.map_err(|_| Erreur::interne())?;
    let (m, t) = (e.cfg.argon2_m_kib, e.cfg.argon2_t);
    tokio::task::spawn_blocking(move || securite::hacher_mdp(&mdp, m, t))
        .await
        .map_err(|_| Erreur::interne())?
        .map_err(|err| {
            tracing::error!("hachage : {err}");
            Erreur::interne()
        })
}

pub(crate) async fn verifier(e: &E, mdp: String, empreinte: String) -> Res<bool> {
    let _place = e.hachages.acquire().await.map_err(|_| Erreur::interne())?;
    tokio::task::spawn_blocking(move || securite::verifier_mdp(&mdp, &empreinte))
        .await
        .map_err(|_| Erreur::interne())
}

// ───────────────────────────── Sessions ─────────────────────────────

pub fn creer_session(c: &Connection, uid: &str, appareil: &str, cfg: &Config) -> Res<(String, i64)> {
    let jeton = nouveau_jeton();
    let hash = empreinte_jeton(&jeton);
    let maintenant = maintenant_ms();
    let expire = maintenant + cfg.session_jours * JOUR_MS;
    let appareil: String = appareil.chars().take(64).filter(|c| !c.is_control()).collect();
    c.execute(
        "INSERT INTO sessions (jeton_hash, utilisateur_id, cree_le, derniere_activite, expire_le, appareil)
         VALUES (?1, ?2, ?3, ?3, ?4, ?5)",
        params![hash, uid, maintenant, expire, appareil],
    )?;
    // Au plus 20 sessions par compte : les plus anciennes sont supprimées.
    c.execute(
        "DELETE FROM sessions WHERE utilisateur_id = ?1 AND jeton_hash NOT IN
           (SELECT jeton_hash FROM sessions WHERE utilisateur_id = ?1 ORDER BY cree_le DESC LIMIT 20)",
        [uid],
    )?;
    Ok((jeton, expire))
}

pub(crate) fn reponse_auth(c: &Connection, uid: &str, appareil: &str, cfg: &Config, code_secours: Option<String>) -> Res<ReponseAuth> {
    let (jeton, expire_le) = creer_session(c, uid, appareil, cfg)?;
    Ok(ReponseAuth { jeton, expire_le, moi: lecteurs::moi(c, uid)?, code_secours })
}

// ───────────────────────────── Invitations d'instance ─────────────────────────────

pub fn creer_invitation_instance(
    c: &Connection,
    cree_par: Option<&str>,
    utilisations: u32,
    duree_s: u64,
) -> Res<CodeInvitation> {
    let code = securite::nouveau_code_invitation();
    let expire = maintenant_ms() + (duree_s as i64) * 1000;
    c.execute(
        "INSERT INTO invitations_instance (code_hash, cree_par, cree_le, expire_le, utilisations_restantes)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![empreinte_jeton(&code), cree_par, maintenant_ms(), expire, utilisations],
    )?;
    Ok(CodeInvitation { code, expire_le: Some(expire), utilisations_max: Some(utilisations) })
}

/// Vrai si le code est valable. Avec `consommer`, retire une utilisation.
fn code_instance_valable(c: &Connection, code: &str, consommer: bool) -> Res<bool> {
    let hash = empreinte_jeton(&normaliser_code(code));
    let ligne: Option<(i64, Option<i64>)> = c
        .query_row(
            "SELECT utilisations_restantes, expire_le FROM invitations_instance WHERE code_hash = ?1",
            [&hash],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((restantes, expire)) = ligne else { return Ok(false) };
    if restantes <= 0 || expire.is_some_and(|e| e <= maintenant_ms()) {
        return Ok(false);
    }
    if consommer {
        c.execute(
            "UPDATE invitations_instance SET utilisations_restantes = utilisations_restantes - 1 WHERE code_hash = ?1",
            [&hash],
        )?;
        c.execute(
            "DELETE FROM invitations_instance WHERE utilisations_restantes <= 0 OR (expire_le IS NOT NULL AND expire_le <= ?1)",
            [maintenant_ms()],
        )?;
    }
    Ok(true)
}

/// Au premier démarrage (aucun compte), crée le code qui permettra au futur
/// propriétaire de s'inscrire, pour que personne d'autre ne s'empare du serveur.
pub fn code_de_demarrage(e: &E) -> Res<Option<String>> {
    e.db.avec(|c| {
        let nb: i64 = c.query_row("SELECT COUNT(*) FROM utilisateurs", [], |r| r.get(0))?;
        if nb > 0 {
            return Ok(None);
        }
        c.execute("DELETE FROM invitations_instance", [])?;
        Ok(Some(creer_invitation_instance(c, None, 1, 24 * 3600)?.code))
    })
}

// ───────────────────────────── Info publique ─────────────────────────────

pub async fn info(State(e): State<E>, Ip(ip): Ip) -> Res<Json<InfoServeur>> {
    limite(&e, &format!("info:{ip}"), (120, 60))?;
    let aucun = e.db.avec(|c| Ok(c.query_row("SELECT COUNT(*) FROM utilisateurs", [], |r| r.get::<_, i64>(0))? == 0))?;
    Ok(Json(InfoServeur {
        nom: "Concord".into(),
        version_protocole: VERSION_PROTOCOLE,
        inscription_ouverte: e.cfg.inscription_ouverte && !aucun,
        premier_demarrage: aucun,
        voix_max: e.cfg.max_voix as u32,
        politique_version: VERSION_POLITIQUE,
        age_minimum: AGE_MINIMUM,
        fichier_max_octets: e.cfg.fichier_max_octets,
    }))
}

// ───────────────────────────── Inscription / connexion ─────────────────────────────

pub async fn inscription(
    State(e): State<E>,
    Ip(ip): Ip,
    Corps(req): Corps<Inscription>,
) -> Res<(StatusCode, Json<ReponseAuth>)> {
    limite(&e, &format!("auth:{ip}"), e.cfg.limites.auth_ip)?;
    let pseudo = req.pseudo.trim().to_string();
    securite::pseudo_valide(&pseudo).map_err(Erreur::invalide)?;
    securite::verifier_politique_mdp(&req.mot_de_passe, &pseudo).map_err(Erreur::invalide)?;
    let code = req.code_invitation.clone().unwrap_or_default();
    // RGPD : on s'assure que la personne a bien vu la politique de confidentialité et qu'elle a l'âge requis.
    if !req.age_confirme {
        return Err(Erreur::invalide(format!("Il faut avoir au moins {AGE_MINIMUM} ans pour créer un compte.")));
    }
    if req.politique_acceptee != Some(VERSION_POLITIQUE) {
        return Err(Erreur::invalide("Lis et accepte la politique de confidentialité pour créer un compte."));
    }

    // Vérification peu coûteuse AVANT le hachage (qui, lui, coûte cher) :
    // un code faux ne doit pas pouvoir faire travailler le serveur pour rien.
    let besoin_code = e.db.avec(|c| {
        let nb: i64 = c.query_row("SELECT COUNT(*) FROM utilisateurs", [], |r| r.get(0))?;
        Ok(nb == 0 || !e.cfg.inscription_ouverte)
    })?;
    if besoin_code && !e.db.avec(|c| code_instance_valable(c, &code, false))? {
        return Err(Erreur::invalide("Code d'invitation invalide ou expiré."));
    }

    let empreinte = hacher(&e, req.mot_de_passe).await?;
    let appareil = req_appareil(None);
    // Code de secours : montré une seule fois ; on ne garde que son empreinte.
    let code_secours = securite::nouveau_code_secours();
    let hash_secours = securite::empreinte_code_secours(
        &securite::normaliser_code_secours(&code_secours).ok_or_else(Erreur::interne)?,
    );
    let reponse = e.db.transaction(|tx| {
        let nb: i64 = tx.query_row("SELECT COUNT(*) FROM utilisateurs", [], |r| r.get(0))?;
        if (nb == 0 || !e.cfg.inscription_ouverte) && !code_instance_valable(tx, &code, true)? {
            return Err(Erreur::invalide("Code d'invitation invalide ou expiré."));
        }
        let id = nouvel_id();
        let r = tx.execute(
            "INSERT INTO utilisateurs (id, pseudo, pseudo_min, mdp_hash, cree_le, proprietaire_instance,
                                       politique_version, politique_acceptee_le, age_confirme_le,
                                       code_secours_hash, code_secours_le)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?5, ?5, ?8, ?5)",
            params![
                id,
                pseudo,
                pseudo.to_ascii_lowercase(),
                empreinte,
                maintenant_ms(),
                (nb == 0) as i64,
                VERSION_POLITIQUE,
                hash_secours
            ],
        );
        match r {
            Ok(_) => {}
            Err(err) if est_doublon(&err) => return Err(Erreur::conflit("Ce pseudo est déjà pris.")),
            Err(err) => return Err(err.into()),
        }
        // Communauté officielle : le premier compte la crée, les suivants y sont accueillis.
        crate::officielle::accueillir_nouveau(tx, &e.cfg, &id, nb == 0)?;
        reponse_auth(tx, &id, &appareil, &e.cfg, Some(code_secours))
    })?;
    // Pas de pseudo dans les journaux du serveur : ils sont gardés longtemps et n'ont pas à contenir de données personnelles.
    tracing::info!("nouveau compte créé");
    Ok((StatusCode::CREATED, Json(reponse)))
}

pub(crate) fn req_appareil(nom: Option<&str>) -> String {
    nom.map(|n| n.trim().to_string()).filter(|n| texte_propre(n, false)).unwrap_or_default()
}

pub async fn connexion(
    State(e): State<E>,
    Ip(ip): Ip,
    Corps(req): Corps<Connexion>,
) -> Res<Json<ReponseAuth>> {
    limite(&e, &format!("auth:{ip}"), e.cfg.limites.auth_ip)?;
    let pseudo_min = req.pseudo.trim().to_ascii_lowercase();
    let cle_ip = format!("echec:{pseudo_min}:{ip}");
    let cle_cpt = format!("echec:{pseudo_min}");
    let (m1, f1) = e.cfg.limites.echec_compte_ip;
    let (m2, f2) = e.cfg.limites.echec_compte;
    // Trop d'échecs récents : on refuse même avant de regarder le mot de passe.
    e.lim.verifier(&cle_ip, m1, f1).map_err(Erreur::trop_de_requetes)?;
    e.lim.verifier(&cle_cpt, m2, f2).map_err(Erreur::trop_de_requetes)?;

    let ligne = if pseudo_min.len() <= 64 {
        e.db.avec(|c| {
            Ok(c.query_row(
                "SELECT id, mdp_hash, (desactive OR est_bot) FROM utilisateurs WHERE pseudo_min = ?1",
                [&pseudo_min],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)),
            )
            .optional()?)
        })?
    } else {
        None
    };
    // Dans TOUS les cas on calcule un hachage : pseudo inconnu ou connu, même durée.
    let (uid, empreinte, desactive) = match ligne {
        Some((id, h, d)) => (Some(id), h, d != 0),
        None => (None, e.faux_hash.clone(), false),
    };
    let mdp = if req.mot_de_passe.len() <= MDP_MAX * 4 { req.mot_de_passe } else { String::new() };
    let bon = verifier(&e, mdp, empreinte).await?;

    match (uid, bon, desactive) {
        (Some(uid), true, false) => {
            e.lim.effacer(&cle_ip);
            let appareil = req_appareil(req.appareil.as_deref());
            let r = e.db.avec(|c| reponse_auth(c, &uid, &appareil, &e.cfg, None))?;
            Ok(Json(r))
        }
        _ => {
            e.lim.noter(&cle_ip, f1);
            e.lim.noter(&cle_cpt, f2);
            // Ni pseudo ni adresse IP dans les journaux (RGPD) : les limites de débit font déjà le travail.
            tracing::debug!("échec de connexion");
            // Même message pour « pseudo inconnu », « mauvais mot de passe » et « compte désactivé ».
            Err(Erreur { message: "Pseudo ou mot de passe incorrect.".into(), ..Erreur::non_authentifie() })
        }
    }
}

pub async fn deconnexion(State(e): State<E>, auth: Auth) -> Res<StatusCode> {
    e.db.avec(|c| {
        c.execute("DELETE FROM sessions WHERE jeton_hash = ?1", [&auth.jeton_hash])?;
        Ok(())
    })?;
    e.hub.fermer_session(&auth.jeton_hash, "session terminée");
    Ok(StatusCode::NO_CONTENT)
}

pub async fn deconnexion_tout(State(e): State<E>, auth: Auth) -> Res<StatusCode> {
    e.db.avec(|c| {
        c.execute("DELETE FROM sessions WHERE utilisateur_id = ?1", [&auth.id])?;
        Ok(())
    })?;
    e.hub.fermer_utilisateur(&auth.id, None, "toutes les sessions ont été fermées");
    Ok(StatusCode::NO_CONTENT)
}

/// Vérifie le mot de passe actuel d'un utilisateur connecté (avec frein contre les essais répétés).
pub(crate) async fn confirmer_mdp(e: &E, uid: &str, mdp: String) -> Res<()> {
    let cle = format!("confirm:{uid}");
    let (m, f) = e.cfg.limites.echec_compte_ip;
    e.lim.verifier(&cle, m, f).map_err(Erreur::trop_de_requetes)?;
    let hash: String = e
        .db
        .avec(|c| Ok(c.query_row("SELECT mdp_hash FROM utilisateurs WHERE id = ?1", [uid], |r| r.get(0))?))?;
    if verifier(e, mdp, hash).await? {
        e.lim.effacer(&cle);
        Ok(())
    } else {
        e.lim.noter(&cle, f);
        Err(Erreur::interdit("Mot de passe incorrect."))
    }
}

pub async fn changer_mot_de_passe(
    State(e): State<E>,
    auth: Auth,
    Corps(req): Corps<ChangerMotDePasse>,
) -> Res<StatusCode> {
    securite::verifier_politique_mdp(&req.nouveau, &auth.pseudo).map_err(Erreur::invalide)?;
    confirmer_mdp(&e, &auth.id, req.ancien).await?;
    let empreinte = hacher(&e, req.nouveau).await?;
    e.db.transaction(|tx| {
        tx.execute("UPDATE utilisateurs SET mdp_hash = ?1 WHERE id = ?2", params![empreinte, auth.id])?;
        // Toutes les AUTRES sessions sont fermées : si quelqu'un avait volé un jeton, c'est fini.
        tx.execute(
            "DELETE FROM sessions WHERE utilisateur_id = ?1 AND jeton_hash <> ?2",
            params![auth.id, auth.jeton_hash],
        )?;
        Ok(())
    })?;
    e.hub.fermer_utilisateur(&auth.id, Some(&auth.jeton_hash), "mot de passe changé");
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────────── Profil ─────────────────────────────

pub async fn moi(State(e): State<E>, auth: Auth) -> Res<Json<Moi>> {
    Ok(Json(e.db.avec(|c| lecteurs::moi(c, &auth.id))?))
}

pub async fn modifier_profil(
    State(e): State<E>,
    auth: Auth,
    Corps(req): Corps<ModifierProfil>,
) -> Res<Json<Moi>> {
    auth.humain()?;
    let texte = req.statut_texte.as_deref().map(|t| valid::texte_court(t, STATUT_TEXTE_MAX, "Statut")).transpose()?;
    let apropos = req.apropos.as_deref().map(|t| valid::texte_court(t, APROPOS_MAX, "À propos")).transpose()?;
    let couleur = req.couleur.as_deref().map(valid::couleur).transpose()?;
    let maintenant = maintenant_ms();
    if let Some(exp) = req.statut_expire {
        if exp != 0 && (exp <= maintenant || exp > maintenant + 30 * JOUR_MS) {
            return Err(Erreur::invalide("Date d'expiration invalide (dans le futur, 30 jours maximum)."));
        }
    }
    let moi = e.db.transaction(|tx| {
        if let Some(s) = req.statut {
            tx.execute("UPDATE utilisateurs SET statut = ?1 WHERE id = ?2", params![s.en_texte(), auth.id])?;
        }
        if let Some(t) = &texte {
            tx.execute("UPDATE utilisateurs SET statut_texte = ?1 WHERE id = ?2", params![t, auth.id])?;
        }
        if let Some(exp) = req.statut_expire {
            let v: Option<i64> = if exp == 0 { None } else { Some(exp) };
            tx.execute("UPDATE utilisateurs SET statut_expire = ?1 WHERE id = ?2", params![v, auth.id])?;
        }
        if let Some(a) = &apropos {
            tx.execute("UPDATE utilisateurs SET apropos = ?1 WHERE id = ?2", params![a, auth.id])?;
        }
        if let Some(c) = &couleur {
            tx.execute("UPDATE utilisateurs SET couleur = ?1 WHERE id = ?2", params![c, auth.id])?;
        }
        lecteurs::moi(tx, &auth.id)
    })?;
    e.annoncer_presence(&auth.id);
    e.annoncer_profil(&auth.id);
    Ok(Json(moi))
}

pub async fn utilisateur(State(e): State<E>, auth: Auth, Path(id): Path<String>) -> Res<Json<UtilisateurPublic>> {
    let id = valid::id(&id)?.to_string();
    let u = e.db.avec(|c| {
        // Un profil n'est visible que pour soi-même ou pour quelqu'un qui partage une communauté.
        if !permissions::peut_voir_profil(c, &auth.id, &id)? {
            return Err(Erreur::introuvable());
        }
        lecteurs::utilisateur_public(c, &e.hub, &id)?.ok_or_else(Erreur::introuvable)
    })?;
    Ok(Json(u))
}

// ───────────────────────────── Suppression du compte ─────────────────────────────

/// Efface un message et tout son fil.
pub fn supprimer_message_et_fil(c: &Connection, id: &str) -> Res<()> {
    c.execute("DELETE FROM messages WHERE fil_de = ?1", [id])?;
    c.execute("DELETE FROM messages WHERE id = ?1", [id])?;
    Ok(())
}

/// Un message effacé avec le compte de son auteur : (salon, identifiant, message parent s'il était dans un fil).
type MessageEfface = (String, String, Option<String>);

/// Tout ce qui efface un compte (hors vérifications). Sert à la suppression demandée par la personne
/// et à la remise en ordre après une restauration de sauvegarde. Renvoie les communautés quittées
/// et les messages effacés (pour prévenir les écrans ouverts).
pub(crate) fn effacer_utilisateur(
    tx: &rusqlite::Connection,
    uid: &str,
    supprimer_messages: bool,
) -> Res<(Vec<String>, Vec<MessageEfface>)> {
    let mut st = tx.prepare("SELECT communaute_id FROM membres WHERE utilisateur_id = ?1")?;
    let communautes = st.query_map([uid], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    drop(st);
    let mut effaces = vec![];
    if supprimer_messages {
        let mut st = tx.prepare("SELECT id, salon_id, fil_de FROM messages WHERE auteur_id = ?1")?;
        let lignes = st
            .query_map([uid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(st);
        for (id, salon, fil_de) in lignes {
            supprimer_message_et_fil(tx, &id)?;
            effaces.push((salon, id, fil_de));
        }
    }
    tx.execute("DELETE FROM mp_boite WHERE de_utilisateur = ?1", [uid])?;
    crate::rgpd::effacer_traces(tx, uid)?;
    tx.execute("DELETE FROM utilisateurs WHERE id = ?1", [uid])?;
    Ok((communautes, effaces))
}

pub async fn supprimer_compte(
    State(e): State<E>,
    auth: Auth,
    Corps(req): Corps<SupprimerCompte>,
) -> Res<StatusCode> {
    confirmer_mdp(&e, &auth.id, req.mot_de_passe).await?;
    let (communautes, effaces): (Vec<String>, Vec<MessageEfface>) = e.db.transaction(|tx| {
        let possede: i64 = tx.query_row(
            "SELECT COUNT(*) FROM communautes WHERE proprietaire_id = ?1",
            [&auth.id],
            |r| r.get(0),
        )?;
        if possede > 0 {
            return Err(Erreur::conflit(
                "Tu possèdes encore une communauté : transfère-la ou supprime-la avant de supprimer ton compte.",
            ));
        }
        effacer_utilisateur(tx, &auth.id, req.supprimer_messages)
    })?;
    // Trace SANS donnée personnelle (une empreinte irréversible) : sert à refaire cette suppression si on restaure une vieille sauvegarde.
    crate::rgpd::noter_suppression(&e.cfg.dossier, &auth.id, req.supprimer_messages);
    crate::voix::retirer_utilisateur(&e, &auth.id);
    e.hub.fermer_utilisateur(&auth.id, None, "compte supprimé");
    // Les pages du journal SQLite qui contenaient encore ses données sont réécrites tout de suite.
    crate::rgpd::purger_journal_wal(&e);
    // Les messages effacés disparaissent aussi des écrans ouverts (les destinataires sont calculés une fois par salon).
    let mut destinataires: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for (salon, id, fil_de) in effaces {
        if !destinataires.contains_key(&salon) {
            let dest = e.en_ligne_voyant_salon(&salon).unwrap_or_default();
            destinataires.insert(salon.clone(), dest);
        }
        e.diffuser(&destinataires[&salon], &Evenement::MessageSupprime { salon_id: salon, id, fil_de });
    }
    for c in communautes {
        if let Ok(dest) = e.en_ligne_dans(&c) {
            e.diffuser(
                &dest,
                &Evenement::MembreParti { communaute_id: c, utilisateur_id: auth.id.clone(), raison: "compte supprimé".into() },
            );
        }
    }
    tracing::info!("compte supprimé");
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────────── Administration de l'instance ─────────────────────────────

pub async fn creer_invitation_serveur(
    State(e): State<E>,
    auth: Auth,
    Corps(req): Corps<CreerInvitationInstance>,
) -> Res<(StatusCode, Json<CodeInvitation>)> {
    let u = req.utilisations.unwrap_or(1).clamp(1, 100);
    let duree = req.duree_s.unwrap_or(7 * 24 * 3600).clamp(60, 30 * 24 * 3600);
    let code = e.db.avec(|c| {
        let proprio: i64 = c.query_row(
            "SELECT proprietaire_instance FROM utilisateurs WHERE id = ?1",
            [&auth.id],
            |r| r.get(0),
        )?;
        if proprio == 0 {
            return Err(Erreur::interdit("Réservé au propriétaire du serveur."));
        }
        creer_invitation_instance(c, Some(&auth.id), u, duree)
    })?;
    Ok((StatusCode::CREATED, Json(code)))
}

#[allow(dead_code)]
fn _utilise(_: usize) -> usize {
    nb_caracteres("")
}
