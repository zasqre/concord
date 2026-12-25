//! Réglages du serveur, lus dans les variables d'environnement.
//!
//! CONCORD_ECOUTE      adresse d'écoute            (défaut 127.0.0.1:8443)
//! CONCORD_DONNEES     dossier des données         (défaut ./donnees)
//! CONCORD_INSCRIPTION invitation | ouverte        (défaut invitation)
//! CONCORD_PROXY       1 si derrière Caddy/nginx   (défaut 0)
//! CONCORD_MAX_VOIX    participants max par salon vocal (défaut 8)
//!
//! RGPD (à renseigner dès que d'autres personnes utilisent ton serveur) :
//! CONCORD_RESPONSABLE nom de la personne responsable des données (affiché dans la politique)
//! CONCORD_CONTACT     e-mail ou adresse pour exercer ses droits (affiché dans la politique)
//! CONCORD_CONSERVATION_JOURNAL_JOURS  durée de garde du journal de modération (défaut 365)
//! CONCORD_CONSERVATION_MP_JOURS       durée de garde d'un message privé non récupéré (défaut 90)
//! CONCORD_FICHIER_MAX_MIO             taille maximale d'un fichier envoyé, en Mio (défaut 8)

use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Limites {
    /// Essais de connexion/inscription par adresse IP et par fenêtre.
    pub auth_ip: (u32, u64),
    /// Échecs de connexion pour un même compte depuis une même IP.
    pub echec_compte_ip: (u32, u64),
    /// Échecs de connexion pour un même compte, toutes IP confondues (plus tolérant).
    pub echec_compte: (u32, u64),
    pub messages: (u32, u64),
    pub reactions: (u32, u64),
    pub creations: (u32, u64),
    pub invitations_rejoindre: (u32, u64),
    pub cles_reclamer: (u32, u64),
    /// Récupération de compte par code de secours : par adresse IP, et échecs par compte.
    pub recuperation_ip: (u32, u64),
    pub recuperation_compte: (u32, u64),
    /// Export de ses données (lourd) et lecture de la politique.
    pub export: (u32, u64),
    pub confidentialite: (u32, u64),
    /// Envoi de fichiers, téléchargements, signalements.
    pub fichiers_envoi: (u32, u64),
    pub fichiers_lecture: (u32, u64),
    pub signalements: (u32, u64),
    pub mp: (u32, u64),
    pub signal: (u32, u64),
    pub frappe: (u32, u64),
    /// Recherche de personnes, demandes de contact, invitations envoyées, envois d'images de profil.
    pub recherche: (u32, u64),
    pub demandes_contact: (u32, u64),
    pub invitations_envoyees: (u32, u64),
    pub images_profil: (u32, u64),
    pub communautes_par_proprietaire: u32,
    pub communautes_par_membre: u32,
    pub salons_par_communaute: u32,
    pub roles_par_communaute: u32,
    pub invitations_actives: u32,
    pub membres_par_communaute: u32,
    pub connexions_ws_par_utilisateur: usize,
}

impl Default for Limites {
    fn default() -> Self {
        Limites {
            auth_ip: (30, 600),
            echec_compte_ip: (6, 900),
            echec_compte: (40, 3600),
            messages: (20, 10),
            reactions: (40, 10),
            creations: (30, 3600),
            invitations_rejoindre: (20, 3600),
            cles_reclamer: (60, 3600),
            recuperation_ip: (10, 3600),
            recuperation_compte: (5, 3600),
            export: (3, 3600),
            confidentialite: (60, 60),
            fichiers_envoi: (20, 600),
            fichiers_lecture: (300, 60),
            signalements: (10, 3600),
            mp: (60, 10),
            signal: (400, 10),
            frappe: (10, 10),
            recherche: (30, 60),
            demandes_contact: (20, 3600),
            invitations_envoyees: (40, 3600),
            images_profil: (20, 600),
            communautes_par_proprietaire: 10,
            communautes_par_membre: 100,
            salons_par_communaute: 100,
            roles_par_communaute: 50,
            invitations_actives: 50,
            membres_par_communaute: 1000,
            connexions_ws_par_utilisateur: 5,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub ecoute: SocketAddr,
    pub dossier: PathBuf,
    pub inscription_ouverte: bool,
    pub proxy_de_confiance: bool,
    pub max_voix: usize,
    /// Serveurs STUN (« stun:hote:port ») donnés aux applications pour traverser les box. Vide par défaut :
    /// c'est à toi de choisir qui voit les adresses IP des gens qui appellent.
    pub stun: Vec<String>,
    /// Serveurs TURN (« turn:hote:port », « turns:… »), pour les réseaux où l'appel direct est impossible.
    pub turn: Vec<String>,
    /// Secret partagé avec coturn (`static-auth-secret`) : sert à fabriquer des identifiants TURN qui expirent.
    pub turn_secret: Option<String>,
    /// Argon2id : mémoire (Kio), passes. Minimum OWASP : 19456 Kio et 2 passes ; on prend 46 Mio et 2 passes.
    pub argon2_m_kib: u32,
    pub argon2_t: u32,
    pub session_jours: i64,
    pub session_max_jours: i64,
    pub hachages_simultanes: usize,
    pub limites: Limites,
    /// Responsable du traitement des données (RGPD) et moyen de le joindre. Vides tant que non réglés.
    pub responsable: String,
    pub contact: String,
    /// Durées de conservation (jours).
    pub conservation_journal_jours: i64,
    pub conservation_mp_jours: i64,
    /// Taille maximale d'un fichier (octets).
    pub fichier_max_octets: u64,
    /// Communauté officielle où toute nouvelle personne est accueillie (voir `officielle.rs`).
    pub officielle_active: bool,
    pub officielle_nom: String,
}

impl Config {
    pub fn depuis_env() -> Result<Config, String> {
        let get = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let ecoute = get("CONCORD_ECOUTE")
            .unwrap_or_else(|| "127.0.0.1:8443".into())
            .parse::<SocketAddr>()
            .map_err(|e| format!("CONCORD_ECOUTE invalide : {e}"))?;
        let inscription_ouverte = match get("CONCORD_INSCRIPTION").as_deref() {
            None | Some("invitation") => false,
            Some("ouverte") => true,
            Some(autre) => return Err(format!("CONCORD_INSCRIPTION : « {autre} » inconnu (invitation ou ouverte)")),
        };
        let max_voix = get("CONCORD_MAX_VOIX")
            .map(|v| v.parse::<usize>().map_err(|e| format!("CONCORD_MAX_VOIX invalide : {e}")))
            .transpose()?
            .unwrap_or(8)
            .clamp(2, 25);
        let liste = |k: &str, prefixes: &[&str]| -> Result<Vec<String>, String> {
            let mut v = vec![];
            for u in get(k).unwrap_or_default().split(',').map(str::trim).filter(|u| !u.is_empty()) {
                let ok = prefixes.iter().any(|p| u.starts_with(p)) && u.len() <= 200 && u.chars().all(|c| c.is_ascii_graphic());
                if !ok {
                    return Err(format!("{k} : « {u} » n'est pas une adresse valide (attendu : {})", prefixes.join(" ou ")));
                }
                v.push(u.to_string());
            }
            Ok(v)
        };
        let stun = liste("CONCORD_STUN", &["stun:", "stuns:"])?;
        let turn = liste("CONCORD_TURN", &["turn:", "turns:"])?;
        let turn_secret = get("CONCORD_TURN_SECRET");
        if !turn.is_empty() && turn_secret.as_deref().is_none_or(|s| s.len() < 16) {
            return Err("CONCORD_TURN demande CONCORD_TURN_SECRET (16 caractères au moins, le même que « static-auth-secret » de coturn)".into());
        }
        let texte = |k: &str, max: usize| -> Result<String, String> {
            let v = get(k).unwrap_or_default().trim().to_string();
            if v.chars().count() > max || v.chars().any(|c| c.is_control()) {
                return Err(format!("{k} : {max} caractères maximum, sans retour à la ligne"));
            }
            Ok(v)
        };
        let nombre = |k: &str, defaut: i64, min: i64, max: i64| -> Result<i64, String> {
            Ok(get(k)
                .map(|v| v.parse::<i64>().map_err(|e| format!("{k} invalide : {e}")))
                .transpose()?
                .unwrap_or(defaut)
                .clamp(min, max))
        };
        let officielle_active = match get("CONCORD_COMMUNAUTE_OFFICIELLE").as_deref() {
            None | Some("oui") => true,
            Some("non") => false,
            Some(autre) => return Err(format!("CONCORD_COMMUNAUTE_OFFICIELLE : « {autre} » inconnu (oui ou non)")),
        };
        let officielle_nom = {
            let n = texte("CONCORD_COMMUNAUTE_NOM", concord_protocole::limites::NOM_MAX)?;
            if n.is_empty() { "Communauté Concord".to_string() } else { n }
        };
        Ok(Config {
            officielle_active,
            officielle_nom,
            responsable: texte("CONCORD_RESPONSABLE", 120)?,
            contact: texte("CONCORD_CONTACT", 200)?,
            conservation_journal_jours: nombre("CONCORD_CONSERVATION_JOURNAL_JOURS", 365, 30, 1095)?,
            conservation_mp_jours: nombre("CONCORD_CONSERVATION_MP_JOURS", 90, 7, 365)?,
            fichier_max_octets: nombre("CONCORD_FICHIER_MAX_MIO", 8, 1, 50)? as u64 * 1024 * 1024,
            ecoute,
            dossier: PathBuf::from(get("CONCORD_DONNEES").unwrap_or_else(|| "donnees".into())),
            inscription_ouverte,
            proxy_de_confiance: get("CONCORD_PROXY").as_deref() == Some("1"),
            max_voix,
            stun,
            turn,
            turn_secret,
            argon2_m_kib: 47104,
            argon2_t: 2,
            session_jours: 30,
            session_max_jours: 90,
            hachages_simultanes: 4,
            limites: Limites::default(),
        })
    }

    /// Réglages pour les tests : hachage léger (sinon les tests durent des heures)
    /// et plafonds de débit larges, sauf là où un test les resserre exprès.
    pub fn pour_tests(dossier: PathBuf) -> Config {
        let l = Limites {
            auth_ip: (10_000, 600),
            messages: (10_000, 10),
            reactions: (10_000, 10),
            creations: (10_000, 3600),
            mp: (10_000, 10),
            cles_reclamer: (10_000, 3600),
            fichiers_envoi: (10_000, 600),
            fichiers_lecture: (10_000, 60),
            signalements: (10_000, 3600),
            export: (10_000, 3600),
            signal: (10_000, 10),
            frappe: (10_000, 10),
            invitations_rejoindre: (10_000, 3600),
            recherche: (10_000, 60),
            demandes_contact: (10_000, 3600),
            invitations_envoyees: (10_000, 3600),
            images_profil: (10_000, 600),
            ..Limites::default()
        };
        Config {
            ecoute: "127.0.0.1:0".parse().expect("adresse valide"),
            dossier,
            inscription_ouverte: true,
            proxy_de_confiance: false,
            max_voix: 4,
            stun: vec![],
            turn: vec![],
            turn_secret: None,
            argon2_m_kib: 8,
            argon2_t: 1,
            session_jours: 30,
            session_max_jours: 90,
            hachages_simultanes: 4,
            limites: l,
            responsable: "Responsable de test".into(),
            contact: "contact@exemple.test".into(),
            conservation_journal_jours: 365,
            conservation_mp_jours: 90,
            fichier_max_octets: 1024 * 1024,
            // Désactivée par défaut dans les tests (elle ajoute une communauté à chaque compte) ; les tests qui la
            // concernent l'allument explicitement.
            officielle_active: false,
            officielle_nom: "Communauté Concord".into(),
        }
    }
}
