//! Protection des données personnelles (RGPD) : politique de confidentialité, export des
//! données d'une personne, effacement sans reste, durées de conservation.
//!
//! Principe : on ne garde que ce qui sert, le moins longtemps possible, et on peut le montrer.

use axum::extract::State;
use axum::Json;
use concord_protocole::*;
use rusqlite::{params, Connection, Params, Row};
use sha2::Digest;
use serde_json::{json, Value};

use crate::auth::limite;
use crate::erreur::{Erreur, Res};
use crate::etat::E;
use crate::extracteurs::{Auth, Corps, Ip};
use crate::lecteurs;
use crate::util::maintenant_ms;

const JOUR_MS: i64 = 24 * 3600 * 1000;
/// Un signalement traité est effacé au bout de ce délai.
pub const CONSERVATION_SIGNALEMENTS_JOURS: i64 = 90;
/// Un fichier envoyé mais jamais attaché à un message est effacé au bout d'une heure.
pub const FICHIER_ORPHELIN_MS: i64 = 3600 * 1000;
/// Nombre maximal de messages d'une personne dans un export.
pub const EXPORT_MESSAGES_MAX: i64 = 200_000;

// ───────────────────────────── Politique de confidentialité ─────────────────────────────

/// Le texte de la politique, écrit d'après les VRAIS réglages de ce serveur (durées, serveurs d'appel…).
pub fn texte_politique(cfg: &crate::config::Config) -> String {
    let responsable = if cfg.responsable.is_empty() {
        "**la personne qui gère ce serveur** (elle n'a pas encore indiqué son nom : demande-le-lui avant de t'inscrire)".to_string()
    } else {
        format!("**{}**", cfg.responsable)
    };
    let contact = if cfg.contact.is_empty() {
        "le moyen que cette personne t'a donné (aucun contact n'est encore renseigné sur le serveur)".to_string()
    } else {
        format!("**{}**", cfg.contact)
    };
    let appels = if cfg.stun.is_empty() && cfg.turn.is_empty() {
        "Aucun serveur d'aide à la connexion n'est configuré : les appels se font en direct entre les appareils, \
         et peuvent ne pas aboutir derrière certaines box."
            .to_string()
    } else {
        let mut hotes: Vec<String> = cfg
            .stun
            .iter()
            .chain(cfg.turn.iter())
            .map(|u| u.split_once(':').map_or(u.as_str(), |(_, reste)| reste).to_string())
            .collect();
        hotes.sort();
        hotes.dedup();
        format!(
            "Pour établir un appel, l'application contacte ces serveurs d'aide à la connexion : {}. \
             Ils voient ton adresse IP pendant l'appel, mais jamais le contenu (la voix et la vidéo sont chiffrées).",
            hotes.join(", ")
        )
    };
    format!(
        r#"# Politique de confidentialité

Version {version}.

## 1. Qui est responsable de tes données ?

Ce serveur est géré par {responsable}, joignable via {contact}. C'est cette personne qui décide pourquoi et comment tes données sont utilisées : le RGPD l'appelle le « responsable de traitement ». Concord est un logiciel : ses auteurs n'ont accès à aucune donnée de ce serveur.

## 2. Ce qui est enregistré, pourquoi, et combien de temps

| Donnée | Pourquoi | Combien de temps |
|---|---|---|
| Ton pseudo et la date de création du compte | Te reconnaître | Jusqu'à la suppression de ton compte |
| Ton mot de passe, **jamais en clair** : seulement une empreinte Argon2id | Te connecter | Jusqu'à la suppression de ton compte |
| Ton statut, ton texte de statut, ton « à propos » (facultatifs) | Que les autres te reconnaissent | Jusqu'à ce que tu les effaces |
| Ta photo de profil, ta bannière et ta couleur de profil (facultatives). Les images sont nettoyées de leurs métadonnées (position GPS, appareil…) dans l'application avant l'envoi, puis chiffrées sur le disque du serveur | Que les autres te reconnaissent | Jusqu'à ce que tu les retires ou que tu supprimes ton compte |
| Tes contacts, tes demandes de contact et les invitations à une communauté qu'on t'adresse | Te permettre d'écrire à des personnes et de rejoindre des communautés | Contacts : jusqu'à ce que l'un de vous les retire. Demandes et invitations non traitées : {jours_attente} jours |
| Les bots que tu crées dans une communauté (nom, description, date) | Faire fonctionner ces comptes automatiques | Jusqu'à ce que tu ou un administrateur les supprimiez |
| Tes messages dans les salons, tes réactions, tes fichiers | Faire fonctionner les discussions | Jusqu'à ce que toi ou un modérateur les supprimiez, ou que la communauté soit supprimée |
| Tes messages privés, chiffrés de bout en bout : le serveur ne garde que des données illisibles | Les livrer à ton correspondant | Effacés du serveur dès que l'appareil destinataire les a reçus, et au plus tard après {jours_mp} jours |
| Les clés **publiques** de tes appareils | Permettre le chiffrement des messages privés | Tant que l'appareil est enregistré |
| Tes sessions : nom de l'appareil, dates, empreinte du jeton | Te garder connecté | Jusqu'à ta déconnexion, ou {jours_session} jours sans t'en servir |
| Le journal de modération d'une communauté : qui a fait quoi (rôles, exclusions, suppressions de messages…) | Sécurité et modération | {jours_journal} jours |
| Les signalements de messages | Traiter les abus | Jusqu'à {jours_signalements} jours après leur traitement |
| L'empreinte de ton code de secours | Récupérer ton compte si tu oublies ton mot de passe | Jusqu'à ce que tu en fasses un autre ou que tu supprimes ton compte |
| La date à laquelle tu as accepté cette politique et confirmé ton âge | Prouver que tu en as été informé | Jusqu'à la suppression de ton compte |
| Ton adresse IP | Freiner les abus (essais de mots de passe, envois en rafale) | Seulement dans la mémoire du serveur, au plus une heure. Elle n'est **jamais** écrite sur le disque ni dans les journaux de Concord |

Si le responsable met un relais web (proxy) devant le serveur, ce relais peut garder des journaux d'adresses IP selon ses propres réglages : demande-lui lesquels.

## 3. Sur quoi repose chaque usage

- Gérer ton compte et tes discussions : c'est le service que tu demandes (article 6.1.b du RGPD).
- Freiner les abus, modérer, sécuriser le serveur : c'est l'intérêt légitime du responsable et de la communauté (article 6.1.f).
- Garder la preuve de ton acceptation et de ton âge : obligation de pouvoir démontrer l'information donnée (article 6.1.c et 7.1).

Il n'y a **aucune publicité**, aucun pisteur, aucun cookie, aucune analyse de ton usage, aucune revente de données et aucune décision automatique qui te concerne.

## 4. Qui voit quoi

- Les membres d'une communauté voient ton pseudo, ton statut, ton surnom, ta photo de profil, ta bannière, ta couleur et tes messages dans cette communauté. Tes contacts voient ton profil même sans communauté en commun.
- **La communauté officielle** (si le responsable en a activé une) accueille automatiquement chaque nouveau compte : ses membres voient donc ton profil, mais **cela ne leur donne pas le droit de t'écrire en privé ni de t'appeler** : il faut pour cela être contacts, ou partager une autre communauté. Tu peux la quitter quand tu veux.
- N'importe qui connaissant ton pseudo **exact** (3 lettres au moins) peut te retrouver et t'envoyer une demande de contact ; il ne voit alors que ton pseudo, ni ta photo ni ton « à propos ». Tu peux refuser la demande ou bloquer la personne.
- Les **bots** d'une communauté sont des comptes automatiques créés par ses administrateurs : ils lisent et écrivent comme un membre, selon les droits qu'on leur donne, mais ne peuvent ni t'écrire en privé ni t'appeler.
- Les messages des salons sont chiffrés sur le disque du serveur, mais le serveur doit pouvoir les lire pour fonctionner (historique, recherche, modération) : **le responsable du serveur peut donc techniquement les lire**. Seuls les messages privés sont chiffrés de bout en bout : personne d'autre que toi et ton correspondant ne peut les lire, pas même le responsable.
- Les fichiers envoyés dans un salon sont soumis à la même règle que les messages du salon.
- Personne d'autre n'a accès à tes données. Elles ne sont ni vendues ni transmises.

## 5. Ce qui sort de ce serveur

- **Mises à jour** : l'application demande à GitHub s'il existe une nouvelle version. GitHub (États-Unis) reçoit alors ton adresse IP, comme pour toute visite d'un site. Rien d'autre n'est envoyé.
- **Appels** : {appels}
- Le serveur lui-même n'envoie aucune donnée à un tiers.

## 6. Tes droits et comment les exercer

- **Savoir ce que le serveur sait de toi, et l'emporter** : dans l'application, *Réglages → Mes données → Télécharger mes données*. Tu reçois un dossier lisible (format JSON) avec ton profil, tes communautés, tes messages, tes sessions, tes signalements… et tes messages privés gardés sur ton appareil.
- **Corriger** : *Réglages → Mon compte → Modifier mon profil* pour ton pseudo, ton statut et ton « à propos ».
- **Effacer** : *Réglages → Mes données → Supprimer mon compte*. C'est immédiat et définitif : ton compte, tes sessions, tes clés, tes réactions et tes messages privés en attente sont effacés. Tu choisis si tes messages de salon sont effacés ou gardés sans ton nom. Si tu possèdes une communauté, transfère-la ou supprime-la d'abord.
- **T'opposer ou limiter un usage, retirer ton accord** : écris à {contact}. Retirer ton accord revient à supprimer ton compte.
- Une réponse t'est donnée sous un mois au plus.
- Si tu estimes que tes droits ne sont pas respectés, tu peux te plaindre auprès de la CNIL (cnil.fr), l'autorité de protection des données française.

Si le responsable fait des sauvegardes du serveur, les données que tu as supprimées restent dans ces copies jusqu'à leur remplacement (les plus anciennes sont détruites au fil du temps). Elles ne sont jamais remises en service sans réappliquer les suppressions demandées.

## 7. Sécurité

Mots de passe protégés par Argon2id, messages et fichiers des salons chiffrés sur le disque, messages privés chiffrés de bout en bout, connexions chiffrées (TLS) quand le serveur est publié, limites contre les essais répétés, base de données protégée contre les injections. En cas de violation de données susceptible de te nuire, le responsable te prévient et prévient la CNIL dans les 72 heures, comme la loi l'exige.

## 8. Mineurs

Il faut avoir au moins **{age} ans** pour créer un compte, âge de consentement numérique en France. Si tu penses qu'un compte appartient à une personne plus jeune, écris à {contact} : il sera supprimé.

## 9. Changements

Quand cette politique change de façon importante, son numéro de version augmente et l'application te la montre de nouveau pour que tu l'acceptes avant de continuer.
"#,
        version = VERSION_POLITIQUE,
        jours_attente = crate::social::ATTENTE_MAX_JOURS,
        responsable = responsable,
        contact = contact,
        jours_mp = cfg.conservation_mp_jours,
        jours_session = cfg.session_jours,
        jours_journal = cfg.conservation_journal_jours,
        jours_signalements = CONSERVATION_SIGNALEMENTS_JOURS,
        appels = appels,
        age = AGE_MINIMUM,
    )
}

pub async fn politique(State(e): State<E>, Ip(ip): Ip) -> Res<Json<Confidentialite>> {
    limite(&e, &format!("politique:{ip}"), e.cfg.limites.confidentialite)?;
    Ok(Json(Confidentialite {
        version: VERSION_POLITIQUE,
        responsable: e.cfg.responsable.clone(),
        contact: e.cfg.contact.clone(),
        texte: texte_politique(&e.cfg),
    }))
}

/// « J'ai lu la politique en vigueur » (quand elle a changé depuis mon inscription).
pub async fn accepter_politique(State(e): State<E>, auth: Auth, Corps(req): Corps<AccepterPolitique>) -> Res<Json<Moi>> {
    if req.version != VERSION_POLITIQUE {
        return Err(Erreur::invalide("Ce n'est pas la version en vigueur de la politique de confidentialité."));
    }
    let moi = e.db.transaction(|tx| {
        tx.execute(
            "UPDATE utilisateurs SET politique_version = ?1, politique_acceptee_le = ?2 WHERE id = ?3",
            params![VERSION_POLITIQUE, maintenant_ms(), auth.id],
        )?;
        lecteurs::moi(tx, &auth.id)
    })?;
    Ok(Json(moi))
}

// ───────────────────────────── Export des données ─────────────────────────────

fn lignes<P: Params>(c: &Connection, sql: &str, p: P, f: impl Fn(&Row<'_>) -> rusqlite::Result<Value>) -> Res<Vec<Value>> {
    let mut st = c.prepare(sql)?;
    let v = st.query_map(p, f)?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

fn compter<P: Params>(c: &Connection, sql: &str, p: P) -> Res<i64> {
    Ok(c.query_row(sql, p, |r| r.get::<_, i64>(0))?)
}

/// Tout ce que le serveur sait de `uid`, sous une forme lisible. Les messages privés n'y sont pas :
/// le serveur ne peut pas les lire (c'est l'application qui exporte ceux qu'elle garde sur l'appareil).
pub fn donnees_de(e: &E, uid: &str) -> Res<Value> {
    e.db.avec(|c| {
        let profil = c.query_row(
            "SELECT id, pseudo, cree_le, statut, statut_texte, statut_expire, apropos, proprietaire_instance,
                    politique_version, politique_acceptee_le, age_confirme_le, code_secours_le, couleur
             FROM utilisateurs WHERE id = ?1",
            [uid],
            |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "pseudo": r.get::<_, String>(1)?,
                    "compte_cree_le": r.get::<_, i64>(2)?,
                    "statut": r.get::<_, String>(3)?,
                    "statut_texte": r.get::<_, String>(4)?,
                    "statut_expire_le": r.get::<_, Option<i64>>(5)?,
                    "a_propos": r.get::<_, String>(6)?,
                    "proprietaire_du_serveur": r.get::<_, i64>(7)? != 0,
                    "politique_version_acceptee": r.get::<_, i64>(8)?,
                    "politique_acceptee_le": r.get::<_, Option<i64>>(9)?,
                    "age_confirme_le": r.get::<_, Option<i64>>(10)?,
                    "code_secours_cree_le": r.get::<_, Option<i64>>(11)?,
                    "couleur_de_profil": r.get::<_, String>(12)?,
                }))
            },
        )?;

        let communautes = lignes(
            c,
            "SELECT m.communaute_id, c.nom, m.surnom, m.rejoint_le, m.sourdine_jusqua, m.regles_acceptees,
                    c.proprietaire_id = m.utilisateur_id
             FROM membres m JOIN communautes c ON c.id = m.communaute_id
             WHERE m.utilisateur_id = ?1 ORDER BY m.rejoint_le",
            [uid],
            |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "nom": r.get::<_, String>(1)?,
                    "surnom": r.get::<_, Option<String>>(2)?,
                    "rejoint_le": r.get::<_, i64>(3)?,
                    "sourdine_jusqua": r.get::<_, Option<i64>>(4)?,
                    "regles_acceptees_version": r.get::<_, i64>(5)?,
                    "proprietaire": r.get::<_, bool>(6)?,
                }))
            },
        )?;
        let roles = lignes(
            c,
            "SELECT mr.communaute_id, r.nom FROM membre_roles mr JOIN roles r ON r.id = mr.role_id
             WHERE mr.utilisateur_id = ?1 ORDER BY r.nom",
            [uid],
            |r| Ok(json!({"communaute_id": r.get::<_, String>(0)?, "role": r.get::<_, String>(1)?})),
        )?;
        let salons = lignes(
            c,
            "SELECT s.id, s.nom, s.communaute_id FROM salons s
             WHERE s.id IN (SELECT DISTINCT salon_id FROM messages WHERE auteur_id = ?1)",
            [uid],
            |r| {
                Ok(json!({"id": r.get::<_, String>(0)?, "nom": r.get::<_, String>(1)?, "communaute_id": r.get::<_, String>(2)?}))
            },
        )?;

        let (messages, tronque) = lecteurs::messages_de_auteur(c, &e.cle, uid, EXPORT_MESSAGES_MAX)?;
        let messages: Vec<Value> = messages
            .into_iter()
            .map(|m| {
                json!({
                    "id": m.id,
                    "salon_id": m.salon_id,
                    "texte": m.texte,
                    "cree_le": m.cree_le,
                    "modifie_le": m.modifie_le,
                    "reponse_a": m.reponse_a,
                    "fil_de": m.fil_de,
                    "fichiers": m.fichiers,
                })
            })
            .collect();

        let reactions = lignes(
            c,
            "SELECT message_id, emoji, cree_le FROM reactions WHERE utilisateur_id = ?1 ORDER BY cree_le LIMIT 50000",
            [uid],
            |r| {
                Ok(json!({"message_id": r.get::<_, String>(0)?, "emoji": r.get::<_, String>(1)?, "cree_le": r.get::<_, i64>(2)?}))
            },
        )?;
        let fichiers_en_attente = lignes(
            c,
            "SELECT id, salon_id, nom, genre, taille, cree_le FROM fichiers WHERE auteur_id = ?1 AND message_id IS NULL",
            [uid],
            |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "salon_id": r.get::<_, String>(1)?, "nom": r.get::<_, String>(2)?,
                    "genre": r.get::<_, String>(3)?, "taille": r.get::<_, i64>(4)?, "envoye_le": r.get::<_, i64>(5)?,
                }))
            },
        )?;
        let invitations = lignes(
            c,
            "SELECT communaute_id, cree_le, expire_le, utilisations, utilisations_max FROM invitations WHERE cree_par = ?1",
            [uid],
            |r| {
                Ok(json!({
                    "communaute_id": r.get::<_, String>(0)?, "cree_le": r.get::<_, i64>(1)?,
                    "expire_le": r.get::<_, Option<i64>>(2)?, "utilisations": r.get::<_, i64>(3)?,
                    "utilisations_max": r.get::<_, Option<i64>>(4)?,
                }))
            },
        )?;
        let signalements_faits = lignes(
            c,
            "SELECT id, communaute_id, message_id, motif, details, cree_le, traite_le, decision
             FROM signalements WHERE signale_par = ?1 ORDER BY cree_le",
            [uid],
            |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "communaute_id": r.get::<_, String>(1)?, "message_id": r.get::<_, String>(2)?,
                    "motif": r.get::<_, String>(3)?, "details": r.get::<_, String>(4)?, "cree_le": r.get::<_, i64>(5)?,
                    "traite_le": r.get::<_, Option<i64>>(6)?, "decision": r.get::<_, Option<String>>(7)?,
                }))
            },
        )?;
        let sessions = lignes(
            c,
            "SELECT appareil, cree_le, derniere_activite, expire_le FROM sessions WHERE utilisateur_id = ?1 ORDER BY cree_le",
            [uid],
            |r| {
                Ok(json!({
                    "appareil": r.get::<_, String>(0)?, "cree_le": r.get::<_, i64>(1)?,
                    "derniere_activite": r.get::<_, i64>(2)?, "expire_le": r.get::<_, i64>(3)?,
                }))
            },
        )?;
        let appareils = lignes(
            c,
            "SELECT appareil_id, cle_identite, cle_signature, cree_le FROM appareils WHERE utilisateur_id = ?1",
            [uid],
            |r| {
                Ok(json!({
                    "appareil_id": r.get::<_, String>(0)?, "cle_identite": r.get::<_, String>(1)?,
                    "cle_signature": r.get::<_, String>(2)?, "cree_le": r.get::<_, i64>(3)?,
                }))
            },
        )?;
        let bloques = lignes(
            c,
            "SELECT b.bloque_id, u.pseudo FROM bloques b JOIN utilisateurs u ON u.id = b.bloque_id WHERE b.utilisateur_id = ?1",
            [uid],
            |r| Ok(json!({"id": r.get::<_, String>(0)?, "pseudo": r.get::<_, String>(1)?})),
        )?;
        let bannissements = lignes(
            c,
            "SELECT communaute_id, raison, cree_le FROM bannis WHERE utilisateur_id = ?1",
            [uid],
            |r| {
                Ok(json!({"communaute_id": r.get::<_, String>(0)?, "raison": r.get::<_, String>(1)?, "cree_le": r.get::<_, i64>(2)?}))
            },
        )?;
        let journal = lignes(
            c,
            "SELECT communaute_id, action, CASE WHEN acteur_id = ?1 THEN 'acteur' ELSE 'cible' END, details, cree_le
             FROM journal WHERE acteur_id = ?1 OR cible_id = ?1 ORDER BY id LIMIT 5000",
            [uid],
            |r| {
                Ok(json!({
                    "communaute_id": r.get::<_, String>(0)?, "action": r.get::<_, String>(1)?, "ton_role": r.get::<_, String>(2)?,
                    "details": r.get::<_, String>(3)?, "date": r.get::<_, i64>(4)?,
                }))
            },
        )?;
        // Photo de profil, bannière : on liste ce qui est gardé (le fichier lui-même se télécharge depuis ton profil).
        let images = lignes(
            c,
            "SELECT genre, mime, taille, cree_le FROM images WHERE utilisateur_id = ?1 ORDER BY genre",
            [uid],
            |r| {
                Ok(json!({
                    "genre": r.get::<_, String>(0)?, "type": r.get::<_, String>(1)?,
                    "taille_octets": r.get::<_, i64>(2)?, "envoyee_le": r.get::<_, i64>(3)?,
                }))
            },
        )?;
        let contacts = lignes(
            c,
            "SELECT u.id, u.pseudo, ct.cree_le FROM contacts ct
             JOIN utilisateurs u ON u.id = CASE WHEN ct.a_id = ?1 THEN ct.b_id ELSE ct.a_id END
             WHERE ct.a_id = ?1 OR ct.b_id = ?1 ORDER BY u.pseudo_min",
            [uid],
            |r| Ok(json!({"id": r.get::<_, String>(0)?, "pseudo": r.get::<_, String>(1)?, "depuis": r.get::<_, i64>(2)?})),
        )?;
        let demandes_de_contact = lignes(
            c,
            "SELECT CASE WHEN d.de_id = ?1 THEN 'envoyee' ELSE 'recue' END, u.id, u.pseudo, d.cree_le
             FROM demandes_contact d
             JOIN utilisateurs u ON u.id = CASE WHEN d.de_id = ?1 THEN d.a_id ELSE d.de_id END
             WHERE d.de_id = ?1 OR d.a_id = ?1 ORDER BY d.cree_le",
            [uid],
            |r| {
                Ok(json!({
                    "sens": r.get::<_, String>(0)?, "id": r.get::<_, String>(1)?,
                    "pseudo": r.get::<_, String>(2)?, "date": r.get::<_, i64>(3)?,
                }))
            },
        )?;
        let invitations_directes = lignes(
            c,
            "SELECT CASE WHEN i.a_id = ?1 THEN 'recue' ELSE 'envoyee' END, i.communaute_id, cm.nom, i.cree_le
             FROM invitations_directes i JOIN communautes cm ON cm.id = i.communaute_id
             WHERE i.a_id = ?1 OR i.de_id = ?1 ORDER BY i.cree_le",
            [uid],
            |r| {
                Ok(json!({
                    "sens": r.get::<_, String>(0)?, "communaute_id": r.get::<_, String>(1)?,
                    "communaute": r.get::<_, String>(2)?, "date": r.get::<_, i64>(3)?,
                }))
            },
        )?;
        let bots_crees = lignes(
            c,
            "SELECT b.utilisateur_id, u.pseudo, b.communaute_id, b.cree_le FROM bots b
             JOIN utilisateurs u ON u.id = b.utilisateur_id WHERE b.cree_par = ?1 ORDER BY b.cree_le",
            [uid],
            |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "nom": r.get::<_, String>(1)?,
                    "communaute_id": r.get::<_, String>(2)?, "cree_le": r.get::<_, i64>(3)?,
                }))
            },
        )?;
        let signalements_contre_moi = compter(
            c,
            "SELECT COUNT(*) FROM signalements s JOIN messages m ON m.id = s.message_id WHERE m.auteur_id = ?1",
            [uid],
        )?;
        let mp_a_livrer = compter(c, "SELECT COUNT(*) FROM mp_boite WHERE a_utilisateur = ?1", [uid])?;
        let mp_envoyes_non_livres = compter(c, "SELECT COUNT(*) FROM mp_boite WHERE de_utilisateur = ?1", [uid])?;
        let mp_fichiers_conserves = compter(c, "SELECT COUNT(*) FROM mp_fichiers WHERE de_id = ?1 OR a_id = ?1", [uid])?;

        let votes_de_sondage = lignes(
            c,
            "SELECT sv.sondage_id, so.texte, sv.cree_le FROM sondage_votes sv JOIN sondage_options so ON so.id = sv.option_id
             WHERE sv.utilisateur_id = ?1 ORDER BY sv.cree_le",
            [uid],
            |r| Ok(json!({"sondage_id": r.get::<_, String>(0)?, "choix": r.get::<_, String>(1)?, "vote_le": r.get::<_, i64>(2)?})),
        )?;
        let messages_programmes = lignes(
            c,
            "SELECT id, salon_id, texte, envoi_le FROM messages_programmes WHERE auteur_id = ?1 ORDER BY envoi_le",
            [uid],
            |r| {
                Ok(json!({"id": r.get::<_, String>(0)?, "salon_id": r.get::<_, String>(1)?, "texte": r.get::<_, String>(2)?, "envoi_le": r.get::<_, i64>(3)?}))
            },
        )?;
        let rappels = lignes(
            c,
            "SELECT id, salon_id, texte, echeance FROM rappels WHERE utilisateur_id = ?1 ORDER BY echeance",
            [uid],
            |r| Ok(json!({"id": r.get::<_, String>(0)?, "salon_id": r.get::<_, String>(1)?, "texte": r.get::<_, String>(2)?, "echeance": r.get::<_, i64>(3)?})),
        )?;
        let reponses_evenements = lignes(
            c,
            "SELECT er.evenement_id, e.titre, er.reponse FROM evenement_reponses er JOIN evenements e ON e.id = er.evenement_id
             WHERE er.utilisateur_id = ?1 ORDER BY e.debut",
            [uid],
            |r| Ok(json!({"evenement_id": r.get::<_, String>(0)?, "titre": r.get::<_, String>(1)?, "reponse": r.get::<_, String>(2)?})),
        )?;
        let imports_de_bots_demandes = lignes(
            c,
            "SELECT id, communaute_id, statut, risque, cree_le FROM bots_imports WHERE demande_par = ?1 ORDER BY cree_le",
            [uid],
            |r| {
                Ok(json!({"id": r.get::<_, String>(0)?, "communaute_id": r.get::<_, String>(1)?, "statut": r.get::<_, String>(2)?,
                          "risque": r.get::<_, String>(3)?, "demande_le": r.get::<_, i64>(4)?}))
            },
        )?;

        Ok(json!({
            "format": 1,
            "genere_le": maintenant_ms(),
            "serveur": {"responsable": e.cfg.responsable, "contact": e.cfg.contact},
            "profil": profil,
            "communautes": communautes,
            "roles": roles,
            "salons_ou_tu_as_ecrit": salons,
            "messages": messages,
            "messages_coupes": tronque,
            "reactions": reactions,
            "fichiers_envoyes_non_attaches": fichiers_en_attente,
            "invitations_creees": invitations,
            "signalements_faits": signalements_faits,
            "signalements_contre_tes_messages": signalements_contre_moi,
            "sessions": sessions,
            "appareils_messagerie_privee": appareils,
            "personnes_bloquees": bloques,
            "images_de_profil": images,
            "contacts": contacts,
            "demandes_de_contact": demandes_de_contact,
            "invitations_a_des_communautes": invitations_directes,
            "bots_crees": bots_crees,
            "votes_de_sondage": votes_de_sondage,
            "messages_programmes_en_attente": messages_programmes,
            "rappels_en_attente": rappels,
            "reponses_aux_evenements": reponses_evenements,
            "demandes_d_import_de_bots": imports_de_bots_demandes,
            "bannissements": bannissements,
            "journal_de_moderation": journal,
            "messages_prives_en_attente_chez_le_serveur": {
                "pour_toi": mp_a_livrer,
                "de_ta_part": mp_envoyes_non_livres,
            },
            "fichiers_prives_chiffres_chez_le_serveur": mp_fichiers_conserves,
            "notes": [
                "Les messages privés sont chiffrés de bout en bout : le serveur ne peut pas les lire. Ceux qui sont gardés sur ton appareil sont exportés par l'application.",
                "Les fichiers et messages vocaux des messages privés sont chiffrés par ton application avant l'envoi : le serveur n'en garde que des octets illisibles, pour la durée de conservation des messages privés.",
                "Les mots de passe et le code de secours ne sont pas exportables : le serveur n'en garde qu'une empreinte à sens unique.",
            ],
        }))
    })
}

pub async fn exporter(State(e): State<E>, auth: Auth) -> Res<Json<Value>> {
    limite(&e, &format!("export:{}", auth.id), e.cfg.limites.export)?;
    Ok(Json(donnees_de(&e, &auth.id)?))
}

// ───────────────────────────── Effacement ─────────────────────────────

/// À appeler dans la transaction de suppression d'un compte, AVANT d'effacer la ligne `utilisateurs` :
/// retire tout ce que les liens entre tables (cascade / mise à vide) ne couvrent pas.
pub fn effacer_traces(tx: &Connection, uid: &str) -> Res<()> {
    // Le journal garde « quelqu'un a fait ceci » mais plus la personne visée ni le motif donné à son sujet.
    tx.execute("UPDATE journal SET cible_id = NULL, details = '' WHERE cible_id = ?1", [uid])?;
    // Colonnes qui contiennent un identifiant sans lien déclaré entre tables.
    tx.execute("UPDATE bannis SET par = NULL WHERE par = ?1", [uid])?;
    tx.execute("UPDATE invitations_instance SET cree_par = NULL WHERE cree_par = ?1", [uid])?;
    tx.execute("DELETE FROM salon_droits WHERE cible_type = 'membre' AND cible_id = ?1", [uid])?;
    // Les invitations qu'elle a envoyées n'ont plus d'expéditeur : on les retire plutôt que de les laisser sans nom.
    tx.execute("DELETE FROM invitations_directes WHERE de_id = ?1", [uid])?;
    // Les fichiers envoyés mais pas encore attachés à un message n'ont plus de raison d'exister.
    tx.execute("DELETE FROM fichiers WHERE auteur_id = ?1 AND message_id IS NULL", [uid])?;
    Ok(())
}

/// Force SQLite à réécrire le fichier de la base (les anciennes pages du journal WAL peuvent encore contenir des données effacées).
pub fn purger_journal_wal(e: &E) {
    let _ = e.db.avec(|c| {
        let _ = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        Ok(())
    });
}

// ───────────────────────────── Suppressions et sauvegardes ─────────────────────────────

/// Fichier (dans le dossier de données, jamais dans la base ni dans les sauvegardes) où l'on garde,
/// pour chaque compte supprimé, une EMPREINTE de son identifiant : rien qui permette de le retrouver
/// ou de savoir qui c'était. Sert uniquement à refaire la suppression si on restaure une vieille sauvegarde.
pub const FICHIER_SUPPRESSIONS: &str = "suppressions.log";

fn empreinte_suppression(uid: &str) -> String {
    crate::securite::hex(&sha2::Sha256::digest(format!("concord-suppression|{uid}").as_bytes()))
}

/// À appeler une fois le compte effacé. Échec d'écriture : on le dit dans les journaux, la suppression, elle, a eu lieu.
pub fn noter_suppression(dossier: &std::path::Path, uid: &str, messages_effaces: bool) {
    use std::io::Write;
    let ligne = format!("{} {} {}\n", empreinte_suppression(uid), if messages_effaces { "tout" } else { "garde" }, maintenant_ms() / 1000);
    let mut options = std::fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    if let Err(err) = options.open(dossier.join(FICHIER_SUPPRESSIONS)).and_then(|mut f| f.write_all(ligne.as_bytes())) {
        tracing::error!("impossible de noter la suppression d'un compte ({err}) : à refaire à la main après une restauration");
    }
}

/// Suppression d'un compte demandée à l'administrateur du serveur (la personne a perdu mot de passe ET code de secours).
/// À ne faire qu'après avoir vérifié, par un autre moyen que Concord, que la demande vient bien de la personne.
pub fn supprimer_par_pseudo(db: &crate::db::Db, dossier: &std::path::Path, pseudo: &str, garder_messages: bool) -> Result<(), String> {
    let pseudo_min = pseudo.trim().to_ascii_lowercase();
    let id = db
        .transaction(|tx| {
            let (id, proprio_instance): (String, i64) = tx
                .query_row("SELECT id, proprietaire_instance FROM utilisateurs WHERE pseudo_min = ?1", [&pseudo_min], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(|_| Erreur::invalide("Aucun compte avec ce pseudo."))?;
            if proprio_instance != 0 {
                return Err(Erreur::conflit("C'est le compte du propriétaire du serveur : il doit se supprimer lui-même dans l'application."));
            }
            let possede: i64 = tx.query_row("SELECT COUNT(*) FROM communautes WHERE proprietaire_id = ?1", [&id], |r| r.get(0))?;
            if possede > 0 {
                return Err(Erreur::conflit("Cette personne possède encore une communauté : il faut d'abord la transférer ou la supprimer."));
            }
            crate::auth::effacer_utilisateur(tx, &id, !garder_messages)?;
            Ok(id)
        })
        .map_err(|e| e.message)?;
    noter_suppression(dossier, &id, !garder_messages);
    let _ = db.avec(|c| {
        let _ = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        Ok(())
    });
    Ok(())
}

/// Ferme toutes les sessions : tout le monde devra se reconnecter (après un incident de sécurité, par exemple).
pub fn deconnecter_tous(db: &crate::db::Db) -> Result<usize, String> {
    db.transaction(|tx| Ok(tx.execute("DELETE FROM sessions", [])?)).map_err(|e| e.message)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reapplique {
    /// Comptes encore présents dans la base restaurée, et maintenant effacés.
    pub effaces: usize,
    /// Comptes qui possèdent une communauté dans la base restaurée : à traiter à la main.
    pub a_traiter_a_la_main: usize,
}

/// Après une restauration : refait les suppressions de comptes demandées depuis la date de la sauvegarde.
pub fn reappliquer_suppressions(db: &crate::db::Db, dossier: &std::path::Path) -> Result<Reapplique, String> {
    let texte = match std::fs::read_to_string(dossier.join(FICHIER_SUPPRESSIONS)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Reapplique::default()),
        Err(e) => return Err(format!("lecture de {FICHIER_SUPPRESSIONS} : {e}")),
    };
    let mut demandes: std::collections::HashMap<String, bool> = std::collections::HashMap::new();
    for l in texte.lines() {
        let mut m = l.split_whitespace();
        if let (Some(h), Some(choix)) = (m.next(), m.next()) {
            demandes.insert(h.to_string(), choix == "tout");
        }
    }
    if demandes.is_empty() {
        return Ok(Reapplique::default());
    }
    let mut res = Reapplique::default();
    let ids: Vec<String> = db.avec(|c| {
        let mut st = c.prepare("SELECT id FROM utilisateurs")?;
        let ids = st.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        Ok(ids)
    }).map_err(|e| e.message)?;
    for id in ids {
        let Some(&tout) = demandes.get(&empreinte_suppression(&id)) else { continue };
        let fait = db
            .transaction(|tx| {
                let possede: i64 = tx.query_row("SELECT COUNT(*) FROM communautes WHERE proprietaire_id = ?1", [&id], |r| r.get(0))?;
                if possede > 0 {
                    return Ok(false);
                }
                crate::auth::effacer_utilisateur(tx, &id, tout)?;
                Ok(true)
            })
            .map_err(|e| e.message)?;
        if fait { res.effaces += 1 } else { res.a_traiter_a_la_main += 1 }
    }
    if res.effaces > 0 {
        let _ = db.avec(|c| {
            let _ = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
            Ok(())
        });
    }
    Ok(res)
}

// ───────────────────────────── Durées de conservation ─────────────────────────────

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Purge {
    pub evenements_passes: usize,
    pub imports_de_bots: usize,
    pub sessions: usize,
    pub invitations: usize,
    pub journal: usize,
    pub signalements: usize,
    pub fichiers_orphelins: usize,
    pub messages_prives: usize,
    pub fichiers_prives: usize,
    pub demandes_et_invitations: usize,
}

/// Efface ce qui a dépassé sa durée de conservation. Appelé régulièrement par le serveur.
pub fn purger(e: &E) -> Res<Purge> {
    let maintenant = maintenant_ms();
    let p = e.db.avec(|c| {
        Ok(Purge {
            sessions: c.execute("DELETE FROM sessions WHERE expire_le <= ?1", [maintenant])?,
            invitations: c.execute(
                "DELETE FROM invitations_instance WHERE expire_le IS NOT NULL AND expire_le <= ?1",
                [maintenant],
            )?,
            journal: c.execute(
                "DELETE FROM journal WHERE cree_le <= ?1",
                [maintenant - e.cfg.conservation_journal_jours * JOUR_MS],
            )?,
            signalements: c.execute(
                "DELETE FROM signalements WHERE traite_le IS NOT NULL AND traite_le <= ?1",
                [maintenant - CONSERVATION_SIGNALEMENTS_JOURS * JOUR_MS],
            )?,
            fichiers_orphelins: c.execute(
                "DELETE FROM fichiers WHERE message_id IS NULL AND cree_le <= ?1",
                [maintenant - FICHIER_ORPHELIN_MS],
            )?,
            messages_prives: c.execute(
                "DELETE FROM mp_boite WHERE cree_le <= ?1",
                [maintenant - e.cfg.conservation_mp_jours * JOUR_MS],
            )?,
            fichiers_prives: c.execute(
                "DELETE FROM mp_fichiers WHERE cree_le <= ?1",
                [maintenant - e.cfg.conservation_mp_jours * JOUR_MS],
            )?,
            // Une demande de contact ou une invitation sans réponse ne reste pas éternellement dans la base.
            // Un événement passé depuis plus de 90 jours, et une demande de bot décidée depuis plus de 180 jours, ne servent plus.
            evenements_passes: c.execute(
                "DELETE FROM evenements WHERE COALESCE(fin, debut) <= ?1",
                [maintenant - 90 * JOUR_MS],
            )?,
            imports_de_bots: c.execute(
                "DELETE FROM bots_imports WHERE statut <> 'en_attente' AND decide_le IS NOT NULL AND decide_le <= ?1",
                [maintenant - 180 * JOUR_MS],
            )?,
            demandes_et_invitations: c.execute(
                "DELETE FROM demandes_contact WHERE cree_le <= ?1",
                [maintenant - crate::social::ATTENTE_MAX_JOURS * JOUR_MS],
            )? + c.execute(
                "DELETE FROM invitations_directes WHERE cree_le <= ?1",
                [maintenant - crate::social::ATTENTE_MAX_JOURS * JOUR_MS],
            )?,
        })
    })?;
    Ok(p)
}
