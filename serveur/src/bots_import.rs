//! Importer un bot : on ne lui fait JAMAIS confiance sur parole.
//!
//! Le chemin est toujours le même :
//!   1. un manifeste (un petit fichier JSON) décrit le bot : son nom, ce qu'il demande, les sites qu'il contacte ;
//!   2. le serveur l'ANALYSE tout seul (format, droits, adresses, mots d'hameçonnage, listes du serveur) ;
//!   3. une PERSONNE lit le rapport et approuve (ou non) en choisissant les droits qu'elle accepte ;
//!   4. le bot n'a ensuite jamais plus que ce plafond de droits, et ne peut écrire de liens que vers les sites
//!      qu'il a déclarés. La personne peut le suspendre à tout moment.
//!
//! Rien n'est téléchargé ni exécuté par le serveur : un manifeste n'est que du texte analysé.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use concord_protocole::limites::*;
use concord_protocole::perms::*;
use concord_protocole::*;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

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

/// Taille maximale d'un manifeste (octets).
pub const MANIFESTE_MAX_OCTETS: usize = 8 * 1024;
const HOTES_MAX: usize = 5;
const COMMANDES_MAX: usize = 20;

/// Droits qu'un bot importé ne peut JAMAIS avoir : ils donnent la main sur la communauté.
const INTERDITS: u64 = ADMINISTRATEUR | GERER_ROLES | GERER_COMMUNAUTE | GERER_BOTS | GERER_SALONS | VOIR_JOURNAL | CREER_INVITATION;
/// Droits qui n'ont pas de sens pour un programme (voix, surnom) : on les ignore.
const INAPPLICABLES: u64 = CONNEXION_VOCALE | PARLER | VIDEO | PARTAGE_ECRAN | COUPER_AUTRES | CHANGER_SURNOM;
/// Droits de modération : possibles, mais seul un administrateur peut les accorder à un bot.
const ELEVES: u64 = GERER_MESSAGES | EXCLURE | BANNIR | METTRE_EN_SOURDINE;
/// Droits qui permettent d'écrire dans la communauté.
const ECRITURE: u64 = ENVOYER_MESSAGES | JOINDRE_FICHIERS;

/// Noms qu'un bot ne peut pas prendre : ils servent à se faire passer pour l'équipe ou pour le serveur.
const NOMS_RESERVES: &[&str] = &[
    "concord", "admin", "administrateur", "administrator", "moderateur", "moderator", "modo", "support", "officiel",
    "official", "staff", "system", "systeme", "everyone", "here", "securite", "security", "anthropic", "claude",
];

/// Services de raccourcissement d'adresses : ils cachent la vraie destination.
const RACCOURCISSEURS: &[&str] = &[
    "bit.ly", "t.co", "tinyurl.com", "goo.gl", "is.gd", "ow.ly", "buff.ly", "cutt.ly", "rb.gy", "shorturl.at", "tiny.cc",
    "rebrand.ly", "s.id", "lnkd.in", "t.ly",
];

/// Fins de nom d'hôte qui désignent un réseau privé : un bot n'a rien à y faire.
const SUFFIXES_PRIVES: &[&str] = &[
    ".local", ".internal", ".lan", ".localhost", ".home", ".corp", ".intranet", ".invalid", ".example", ".test", ".arpa",
];

/// Expressions typiques de l'hameçonnage et des arnaques.
const MOTS_SUSPECTS: &[&str] = &[
    "mot de passe", "password", "motdepasse", "jeton", "token", "carte bancaire", "carte bleue", "iban", "seed phrase",
    "phrase secrete", "phrase secrète", "giveaway", "nitro gratuit", "cadeau gratuit", "gagne ", "gagner ", "verifie ton compte",
    "vérifie ton compte", "verify your account", "cliquez ici", "clique ici", "telegram", "whatsapp", "crypto", "airdrop",
    "code de verification", "code de vérification",
];

// ───────────────────────────── Outils d'analyse ─────────────────────────────

/// Le nom, simplifié pour repérer les imitations : minuscules, sans accents ni séparateurs, « 4dm1n » → « admin ».
pub fn nom_simplifie(nom: &str) -> String {
    nom.chars()
        .filter_map(|c| {
            let c = c.to_lowercase().next().unwrap_or(c);
            let c = match c {
                'à' | 'â' | 'ä' | '@' | '4' => 'a',
                'é' | 'è' | 'ê' | 'ë' | '3' => 'e',
                'î' | 'ï' | '1' | '!' | '|' => 'i',
                'ô' | 'ö' | '0' => 'o',
                'ù' | 'û' | 'ü' => 'u',
                'ç' | '$' | '5' => 's',
                '7' => 't',
                other => other,
            };
            c.is_ascii_alphanumeric().then_some(c)
        })
        .collect()
}

/// Vérifie un nom d'hôte (« exemple.fr »). Renvoie `Err((code, message))` s'il est refusé.
pub fn hote_valide(h: &str) -> Result<String, (&'static str, String)> {
    let h = h.trim().to_lowercase();
    if h.len() < 4 || h.len() > 253 || !h.contains('.') {
        return Err(("hote_invalide", format!("« {h} » n'est pas un nom de site valide.")));
    }
    let etiquettes: Vec<&str> = h.split('.').collect();
    for e in &etiquettes {
        let ok = !e.is_empty()
            && e.len() <= 63
            && !e.starts_with('-')
            && !e.ends_with('-')
            && e.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !ok {
            return Err(("hote_invalide", format!("« {h} » n'est pas un nom de site valide (lettres, chiffres et tirets seulement).")));
        }
        if e.starts_with("xn--") {
            return Err(("hote_punycode", format!("« {h} » utilise des caractères qui imitent d'autres lettres : refusé.")));
        }
    }
    let tld = etiquettes[etiquettes.len() - 1];
    if tld.len() < 2 || !tld.bytes().all(|b| b.is_ascii_lowercase()) {
        return Err(("hote_invalide", format!("« {h} » n'est pas un nom de site (les adresses IP sont refusées).")));
    }
    if SUFFIXES_PRIVES.iter().any(|s| h.ends_with(s)) || h == "localhost" {
        return Err(("hote_prive", format!("« {h} » désigne un réseau privé : refusé.")));
    }
    if RACCOURCISSEURS.iter().any(|r| h == *r) {
        return Err(("hote_raccourcisseur", format!("« {h} » est un raccourcisseur d'adresses : il cache la vraie destination.")));
    }
    Ok(h)
}

/// Analyse une adresse « https://hote/chemin » et rend son hôte. Pas d'identifiants dans l'adresse, pas d'autre port que 443.
pub fn url_https(u: &str) -> Result<String, (&'static str, String)> {
    let u = u.trim();
    if u.len() > 200 || !concord_protocole::texte_propre(u, false) || u.chars().any(char::is_whitespace) {
        return Err(("url_invalide", "Adresse trop longue ou contenant des caractères interdits.".into()));
    }
    let Some(reste) = u.strip_prefix("https://") else {
        return Err(("url_pas_https", format!("« {u} » : seules les adresses en https:// sont acceptées.")));
    };
    let autorite = reste.split(['/', '?', '#']).next().unwrap_or("");
    if autorite.contains('@') {
        return Err(("url_identifiants", "Une adresse ne doit pas contenir d'identifiants (« nom@site »).".into()));
    }
    let hote = match autorite.rsplit_once(':') {
        Some((h, "443")) => h,
        Some(_) => return Err(("url_port", "Seul le port habituel (443) est accepté.".into())),
        None => autorite,
    };
    hote_valide(hote)
}

fn constat(niveau: &str, code: &str, message: impl Into<String>) -> ConstatBot {
    ConstatBot { niveau: niveau.into(), code: code.into(), message: message.into() }
}

fn empreinte_de(m: &ManifesteBot) -> String {
    // Forme canonique : mêmes champs, mêmes valeurs → même empreinte, quelle que soit la mise en page du fichier.
    let mut v = serde_json::to_value(m).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        for k in ["droits", "hotes"] {
            if let Some(a) = o.get_mut(k).and_then(|a| a.as_array_mut()) {
                a.sort_by_key(|x| x.to_string());
            }
        }
    }
    securite::hex(&Sha256::digest(serde_json::to_string(&v).unwrap_or_default().as_bytes()))
}

fn analyse_refusee(constats: Vec<ConstatBot>, empreinte: String) -> AnalyseBot {
    AnalyseBot {
        risque: "refuse".into(),
        constats,
        droits: vec![],
        empreinte,
        verifie: false,
        refuse: true,
        nom: String::new(),
        description: String::new(),
        auteur: String::new(),
        version: String::new(),
        hotes: vec![],
    }
}

/// L'analyse automatique. Ne fait que lire : aucune écriture, aucune requête vers l'extérieur.
pub fn analyser(c: &Connection, brut: &str) -> Res<AnalyseBot> {
    let empreinte_brute = securite::hex(&Sha256::digest(brut.as_bytes()));
    if brut.len() > MANIFESTE_MAX_OCTETS {
        return Ok(analyse_refusee(
            vec![constat("bloquant", "taille", format!("Le manifeste dépasse {} Kio.", MANIFESTE_MAX_OCTETS / 1024))],
            empreinte_brute,
        ));
    }
    let m: ManifesteBot = match serde_json::from_str(brut) {
        Ok(m) => m,
        Err(err) => {
            // Le message de serde ne cite que le nom du champ fautif, jamais la valeur.
            return Ok(analyse_refusee(
                vec![constat("bloquant", "format", format!("Ce n'est pas un manifeste Concord valable : {}", err.to_string().chars().take(200).collect::<String>()))],
                empreinte_brute,
            ));
        }
    };
    let empreinte = empreinte_de(&m);
    let mut constats: Vec<ConstatBot> = vec![];
    let mut bloque = false;
    let mut danger = false;
    let mut attention = false;

    if m.schema != SCHEMA_BOT {
        constats.push(constat("bloquant", "schema", format!("Format inconnu : on attend « {SCHEMA_BOT} ».")));
        bloque = true;
    }

    // ── Nom ──
    let nom = m.nom.trim().to_string();
    if let Err(msg) = securite::pseudo_valide(&nom) {
        constats.push(constat("bloquant", "nom", msg));
        bloque = true;
    } else {
        let simple = nom_simplifie(&nom);
        if NOMS_RESERVES.iter().any(|r| simple == *r || simple.starts_with(r) && simple.len() <= r.len() + 3) {
            constats.push(constat("bloquant", "nom_reserve", "Ce nom imite l'équipe ou le serveur (« Admin », « Support »…) : refusé."));
            bloque = true;
        }
        let pris: bool = c.query_row(
            "SELECT EXISTS (SELECT 1 FROM utilisateurs WHERE pseudo_min = ?1)",
            [nom.to_ascii_lowercase()],
            |r| r.get::<_, i64>(0),
        )? != 0;
        if pris {
            constats.push(constat("bloquant", "nom_pris", "Ce nom est déjà pris par quelqu'un sur ce serveur."));
            bloque = true;
        }
    }

    // ── Textes ──
    let description = m.description.trim().to_string();
    if description.chars().count() > DESCRIPTION_MAX || !texte_propre(&description, false) {
        constats.push(constat("bloquant", "description", format!("La description doit faire {DESCRIPTION_MAX} caractères au plus, sans caractère invisible.")));
        bloque = true;
    }
    let auteur = m.auteur.trim().to_string();
    if auteur.is_empty() || auteur.chars().count() > 64 || !texte_propre(&auteur, false) {
        constats.push(constat("bloquant", "auteur", "L'auteur doit être indiqué (64 caractères au plus)."));
        bloque = true;
    }
    let version = m.version.trim().to_string();
    if version.is_empty() || version.len() > 20 || !version.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'+') {
        constats.push(constat("bloquant", "version", "La version doit ressembler à « 1.2.0 » (20 caractères au plus)."));
        bloque = true;
    }

    // ── Commandes ──
    if m.commandes.len() > COMMANDES_MAX {
        constats.push(constat("bloquant", "commandes", format!("{COMMANDES_MAX} commandes au plus.")));
        bloque = true;
    }
    for cmd in &m.commandes {
        let ok = !cmd.nom.is_empty()
            && cmd.nom.len() <= 32
            && cmd.nom.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            && cmd.description.chars().count() <= 100
            && texte_propre(&cmd.description, false);
        if !ok {
            constats.push(constat("bloquant", "commande", format!("Commande invalide : « {} » (minuscules, chiffres, - et _ ; description de 100 caractères au plus).", cmd.nom.chars().take(32).collect::<String>())));
            bloque = true;
        }
    }

    // ── Adresses ──
    let mut hotes: Vec<String> = vec![];
    if m.hotes.len() > HOTES_MAX {
        constats.push(constat("bloquant", "hotes", format!("{HOTES_MAX} sites au plus.")));
        bloque = true;
    }
    for h in m.hotes.iter().take(HOTES_MAX) {
        match hote_valide(h) {
            Ok(h) => {
                if !hotes.contains(&h) {
                    hotes.push(h);
                }
            }
            Err((code, msg)) => {
                constats.push(constat("bloquant", code, msg));
                bloque = true;
            }
        }
    }
    for (quoi, u) in [("page", &m.page), ("confidentialite", &m.confidentialite)] {
        if let Some(u) = u.as_ref().filter(|u| !u.trim().is_empty()) {
            if let Err((code, msg)) = url_https(u) {
                constats.push(constat("bloquant", code, format!("{quoi} : {msg}")));
                bloque = true;
            }
        }
    }
    let a_confidentialite = m.confidentialite.as_ref().is_some_and(|u| !u.trim().is_empty());
    if !hotes.is_empty() {
        constats.push(constat(
            "attention",
            "hotes_declares",
            format!("Ce bot parle à des sites extérieurs ({}) : ce qu'il leur envoie échappe à Concord.", hotes.join(", ")),
        ));
        attention = true;
        if !a_confidentialite {
            constats.push(constat("attention", "confidentialite_manquante", "Aucune politique de confidentialité n'est indiquée alors que le bot contacte des sites extérieurs."));
        }
    }

    // ── Mots d'hameçonnage ──
    let texte_a_lire = format!(
        "{} {} {}",
        nom,
        description,
        m.commandes.iter().map(|c| format!("{} {}", c.nom, c.description)).collect::<Vec<_>>().join(" ")
    )
    .to_lowercase();
    let trouves: Vec<&str> = MOTS_SUSPECTS.iter().copied().filter(|w| texte_a_lire.contains(w)).collect();
    if trouves.len() >= 2 {
        constats.push(constat("danger", "mots_suspects", format!("Le texte ressemble à une arnaque (« {} »).", trouves.iter().map(|s| s.trim()).collect::<Vec<_>>().join("», «"))));
        danger = true;
    } else if let Some(w) = trouves.first() {
        constats.push(constat("attention", "mots_suspects", format!("Le texte parle de « {} » : vérifie que c'est normal pour ce bot.", w.trim())));
        attention = true;
    }

    // ── Droits ──
    let mut bits: u64 = VOIR_SALON;
    for d in &m.droits {
        match NOMS_DROITS.iter().find(|(n, _)| *n == d.as_str()) {
            None => {
                constats.push(constat("bloquant", "droit_inconnu", format!("Droit inconnu : « {} ».", d.chars().take(40).collect::<String>())));
                bloque = true;
            }
            Some((n, b)) if b & INTERDITS != 0 => {
                constats.push(constat("bloquant", "droit_interdit", format!("« {n} » ne peut jamais être donné à un bot : il donnerait la main sur la communauté.")));
                bloque = true;
            }
            Some((n, b)) if b & INAPPLICABLES != 0 => {
                constats.push(constat("info", "droit_ignore", format!("« {n} » n'a pas de sens pour un bot : ignoré.")));
            }
            Some((n, b)) => {
                bits |= b;
                if b & ELEVES != 0 {
                    constats.push(constat("danger", "droit_eleve", format!("« {n} » permet de modérer : seul un administrateur peut l'accorder.")));
                    danger = true;
                }
            }
        }
    }
    if bits & LIRE_HISTORIQUE != 0 || bits & VOIR_SALON != 0 {
        constats.push(constat("info", "lecture", "Il lira les messages des salons que vous lui rendez visibles."));
    }
    if bits & ECRITURE != 0 {
        constats.push(constat("info", "ecriture", "Il pourra écrire dans les salons : 30 messages par minute au plus, et des liens seulement vers les sites déclarés."));
    }
    let droits: Vec<String> = NOMS_DROITS.iter().filter(|(_, b)| bits & b != 0 && b.is_power_of_two()).map(|(n, _)| (*n).to_string()).collect();

    // ── Listes du serveur ──
    let bloque_par_liste: Option<String> = c
        .query_row("SELECT note FROM bots_bloques WHERE empreinte = ?1", [&empreinte], |r| r.get(0))
        .optional()?;
    if let Some(note) = bloque_par_liste {
        constats.push(constat(
            "bloquant",
            "liste_noire",
            if note.is_empty() { "La personne qui gère ce serveur a interdit ce bot.".to_string() } else { format!("Interdit sur ce serveur : {note}") },
        ));
        bloque = true;
    }
    let verifie: bool = c.query_row("SELECT EXISTS (SELECT 1 FROM bots_verifies WHERE empreinte = ?1)", [&empreinte], |r| r.get::<_, i64>(0))? != 0;
    if verifie && !bloque {
        constats.push(constat("info", "verifie", "La personne qui gère ce serveur a vérifié ce manifeste exact (n'importe quelle modification annule la vérification)."));
    }

    let risque = if bloque {
        "refuse"
    } else if danger || bits & ELEVES != 0 {
        "eleve"
    } else if attention || bits & ECRITURE != 0 {
        "moyen"
    } else {
        "faible"
    };
    Ok(AnalyseBot {
        risque: risque.into(),
        constats,
        droits,
        empreinte,
        verifie,
        refuse: bloque,
        nom,
        description,
        auteur,
        version,
        hotes,
    })
}

fn bits_de(noms: &[String]) -> u64 {
    noms.iter().filter_map(|n| NOMS_DROITS.iter().find(|(x, _)| x == n)).fold(0, |a, (_, b)| a | b)
}

pub fn proprietaire_instance(c: &Connection, uid: &str) -> Res<bool> {
    Ok(c.query_row("SELECT proprietaire_instance FROM utilisateurs WHERE id = ?1", [uid], |r| r.get::<_, i64>(0))? != 0)
}

fn lire_import(r: &rusqlite::Row<'_>) -> rusqlite::Result<(ImportBot, String)> {
    let analyse: String = r.get(8)?;
    let a: AnalyseBot = serde_json::from_str(&analyse).unwrap_or_else(|_| analyse_refusee(vec![], String::new()));
    Ok((
        ImportBot {
            id: r.get(0)?,
            communaute_id: r.get(1)?,
            statut: r.get(2)?,
            demande_par: r.get(3)?,
            demande_par_pseudo: r.get::<_, Option<String>>(4)?.unwrap_or_else(|| "personne supprimée".into()),
            cree_le: r.get(5)?,
            decide_par: r.get(6)?,
            decide_le: r.get(7)?,
            analyse: a,
        },
        r.get(9)?,
    ))
}

macro_rules! select_import {
    () => {
        "SELECT i.id, i.communaute_id, i.statut, i.demande_par, u.pseudo, i.cree_le, i.decide_par, i.decide_le, i.analyse, i.manifeste
         FROM bots_imports i LEFT JOIN utilisateurs u ON u.id = i.demande_par"
    };
}

// ───────────────────────────── Routes : analyse, demande, décision ─────────────────────────────

/// Aperçu : analyse un manifeste sans rien enregistrer.
pub async fn analyse(State(e): State<E>, auth: Auth, Path(comm): Path<String>, Corps(req): Corps<DemanderImportBot>) -> Res<Json<AnalyseBot>> {
    auth.humain()?;
    let comm = valid::id(&comm)?.to_string();
    limite(&e, &format!("creer:{}", auth.id), e.cfg.limites.creations)?;
    Ok(Json(e.db.avec(|c| {
        let m = permissions::exiger_membre(c, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_BOTS)?;
        analyser(c, &req.manifeste)
    })?))
}

pub async fn demander(
    State(e): State<E>,
    auth: Auth,
    Path(comm): Path<String>,
    Corps(req): Corps<DemanderImportBot>,
) -> Res<(StatusCode, Json<ImportBot>)> {
    auth.humain()?;
    let comm = valid::id(&comm)?.to_string();
    limite(&e, &format!("creer:{}", auth.id), e.cfg.limites.creations)?;
    let imp = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_BOTS)?;
        let a = analyser(tx, &req.manifeste)?;
        if a.refuse {
            let raisons: Vec<String> = a.constats.iter().filter(|c| c.niveau == "bloquant").map(|c| c.message.clone()).collect();
            return Err(Erreur::invalide(format!("Manifeste refusé : {}", raisons.join(" "))));
        }
        let en_attente: u32 = tx.query_row(
            "SELECT COUNT(*) FROM bots_imports WHERE communaute_id = ?1 AND statut = 'en_attente'",
            [&comm],
            |r| r.get(0),
        )?;
        if en_attente >= 10 {
            return Err(Erreur::conflit("10 demandes attendent déjà une décision : traite-les d'abord."));
        }
        let doublon: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM bots_imports WHERE communaute_id = ?1 AND empreinte = ?2 AND statut = 'en_attente')",
            params![comm, a.empreinte],
            |r| r.get::<_, i64>(0),
        )? != 0;
        if doublon {
            return Err(Erreur::conflit("Ce bot attend déjà une décision."));
        }
        let id = nouvel_id();
        let manifeste: ManifesteBot = serde_json::from_str(&req.manifeste).map_err(|_| Erreur::invalide("Manifeste illisible."))?;
        tx.execute(
            "INSERT INTO bots_imports (id, communaute_id, demande_par, manifeste, empreinte, analyse, risque, cree_le)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                id,
                comm,
                auth.id,
                serde_json::to_string(&manifeste).unwrap_or_default(),
                a.empreinte,
                serde_json::to_string(&a).unwrap_or_default(),
                a.risque,
                maintenant_ms()
            ],
        )?;
        journaliser(tx, &comm, Some(&auth.id), "bot_import_demande", None, &a.nom)?;
        let l = tx.query_row(concat!(select_import!(), " WHERE i.id = ?1"), [&id], lire_import)?;
        Ok(l.0)
    })?;
    prevenir_approbateurs(&e, &comm);
    Ok((StatusCode::CREATED, Json(imp)))
}

fn prevenir_approbateurs(e: &E, comm: &str) {
    if let Ok(dest) = e.en_ligne_dans(comm) {
        let a_prevenir: Vec<String> = e
            .db
            .avec(|c| {
                Ok(dest
                    .into_iter()
                    .filter(|u| permissions::info_membre(c, comm, u).ok().flatten().is_some_and(|m| m.a(GERER_BOTS)))
                    .collect())
            })
            .unwrap_or_default();
        e.diffuser(&a_prevenir, &Evenement::BotsMaj { communaute_id: comm.to_string() });
    }
}

pub async fn lister(State(e): State<E>, auth: Auth, Path(comm): Path<String>) -> Res<Json<Vec<ImportBot>>> {
    let comm = valid::id(&comm)?.to_string();
    Ok(Json(e.db.avec(|c| {
        let m = permissions::exiger_membre(c, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_BOTS)?;
        let mut st = c.prepare(concat!(select_import!(), " WHERE i.communaute_id = ?1 ORDER BY i.cree_le DESC LIMIT 50"))?;
        let v = st.query_map([&comm], lire_import)?.collect::<Result<Vec<_>, _>>()?;
        Ok(v.into_iter().map(|(i, _)| i).collect())
    })?))
}

pub async fn approuver(
    State(e): State<E>,
    auth: Auth,
    Path((comm, iid)): Path<(String, String)>,
    Corps(req): Corps<ApprouverImportBot>,
) -> Res<(StatusCode, Json<BotAvecJeton>)> {
    auth.humain()?;
    let (comm, iid) = (valid::id(&comm)?.to_string(), valid::id(&iid)?.to_string());
    limite(&e, &format!("creer:{}", auth.id), e.cfg.limites.creations)?;
    if !req.confirmation {
        return Err(Erreur::invalide("Il faut confirmer que tu as lu le rapport."));
    }
    let (bot_id, jeton) = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_BOTS)?;
        let (imp, manifeste) = tx
            .query_row(concat!(select_import!(), " WHERE i.id = ?1 AND i.communaute_id = ?2"), params![iid, comm], lire_import)
            .optional()?
            .ok_or_else(Erreur::introuvable)?;
        if imp.statut != "en_attente" {
            return Err(Erreur::conflit("Cette demande a déjà reçu une réponse."));
        }
        // On refait l'analyse : les listes du serveur ou les noms pris ont pu changer depuis la demande.
        let a = analyser(tx, &manifeste)?;
        if a.refuse {
            let raisons: Vec<String> = a.constats.iter().filter(|c| c.niveau == "bloquant").map(|c| c.message.clone()).collect();
            return Err(Erreur::conflit(format!("Ce bot n'est plus acceptable : {}", raisons.join(" "))));
        }
        if a.risque == "eleve" && !m.est_admin() {
            return Err(Erreur::interdit("Ce bot demande des droits de modération ou paraît suspect : seul un administrateur peut l'approuver."));
        }
        let accordes = bits_de(&req.droits) | VOIR_SALON;
        let demandes = bits_de(&a.droits);
        if accordes & !demandes != 0 {
            return Err(Erreur::invalide("Tu ne peux pas accorder plus de droits que le bot n'en a demandé."));
        }
        let nb: u32 = tx.query_row("SELECT COUNT(*) FROM bots WHERE communaute_id = ?1", [&comm], |r| r.get(0))?;
        if nb >= BOTS_PAR_COMMUNAUTE {
            return Err(Erreur::conflit("Nombre maximum de bots atteint dans cette communauté."));
        }
        if lecteurs::nb_membres(tx, &comm)? >= e.cfg.limites.membres_par_communaute {
            return Err(Erreur::conflit("Cette communauté est pleine."));
        }
        let (id, now) = (nouvel_id(), maintenant_ms());
        let r = tx.execute(
            "INSERT INTO utilisateurs (id, pseudo, pseudo_min, mdp_hash, cree_le, est_bot, politique_version)
             VALUES (?1, ?2, ?3, '!', ?4, 1, ?5)",
            params![id, a.nom, a.nom.to_ascii_lowercase(), now, VERSION_POLITIQUE],
        );
        match r {
            Ok(_) => {}
            Err(err) if est_doublon(&err) => return Err(Erreur::conflit("Ce nom est déjà pris.")),
            Err(err) => return Err(err.into()),
        }
        tx.execute(
            "INSERT INTO bots (utilisateur_id, communaute_id, cree_par, description, cree_le, origine, verifie, droits_max, hotes, empreinte, version, auteur)
             VALUES (?1,?2,?3,?4,?5,'importe',?6,?7,?8,?9,?10,?11)",
            params![
                id,
                comm,
                auth.id,
                a.description,
                now,
                a.verifie as i64,
                accordes as i64,
                serde_json::to_string(&a.hotes).unwrap_or_else(|_| "[]".into()),
                a.empreinte,
                a.version,
                a.auteur
            ],
        )?;
        tx.execute("INSERT INTO membres (communaute_id, utilisateur_id, rejoint_le) VALUES (?1,?2,?3)", params![comm, id, now])?;
        tx.execute(
            "UPDATE membres SET regles_acceptees = (SELECT regles_version FROM communautes WHERE id = ?1), accueil_fait = 1
             WHERE communaute_id = ?1 AND utilisateur_id = ?2",
            params![comm, id],
        )?;
        let (jeton, _) = creer_session(tx, &id, "bot", &e.cfg)?;
        tx.execute(
            "UPDATE bots_imports SET statut = 'approuve', decide_par = ?1, decide_le = ?2 WHERE id = ?3",
            params![auth.id, now, iid],
        )?;
        journaliser(tx, &comm, Some(&auth.id), "bot_importe", Some(&id), &format!("{} {} ({})", a.nom, a.version, a.risque))?;
        Ok((id, jeton))
    })?;
    let bot = e.db.avec(|c| crate::bots::lire_bot(c, &e, &bot_id))?;
    notifier_membre(&e, &comm, &bot_id);
    prevenir_approbateurs(&e, &comm);
    Ok((StatusCode::CREATED, Json(BotAvecJeton { bot, jeton })))
}

pub async fn refuser(State(e): State<E>, auth: Auth, Path((comm, iid)): Path<(String, String)>) -> Res<StatusCode> {
    auth.humain()?;
    let (comm, iid) = (valid::id(&comm)?.to_string(), valid::id(&iid)?.to_string());
    e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_BOTS)?;
        let (imp, _) = tx
            .query_row(concat!(select_import!(), " WHERE i.id = ?1 AND i.communaute_id = ?2"), params![iid, comm], lire_import)
            .optional()?
            .ok_or_else(Erreur::introuvable)?;
        if imp.statut != "en_attente" {
            return Err(Erreur::conflit("Cette demande a déjà reçu une réponse."));
        }
        tx.execute("UPDATE bots_imports SET statut = 'refuse', decide_par = ?1, decide_le = ?2 WHERE id = ?3", params![auth.id, maintenant_ms(), iid])?;
        journaliser(tx, &comm, Some(&auth.id), "bot_import_refuse", None, &imp.analyse.nom)?;
        Ok(())
    })?;
    prevenir_approbateurs(&e, &comm);
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────────── Suspension ─────────────────────────────

/// Coupe le bot tout de suite : son jeton ne marche plus, il est déconnecté.
pub async fn suspendre(State(e): State<E>, auth: Auth, Path((comm, bid)): Path<(String, String)>) -> Res<Json<Bot>> {
    auth.humain()?;
    let (comm, bid) = (valid::id(&comm)?.to_string(), valid::id(&bid)?.to_string());
    e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_BOTS)?;
        crate::bots::bot_de(tx, &comm, &bid)?;
        tx.execute("UPDATE bots SET suspendu = 1 WHERE utilisateur_id = ?1", [&bid])?;
        tx.execute("DELETE FROM sessions WHERE utilisateur_id = ?1", [&bid])?;
        journaliser(tx, &comm, Some(&auth.id), "bot_suspendu", Some(&bid), "")?;
        Ok(())
    })?;
    e.fermer_utilisateur(&bid, None, "bot suspendu");
    let bot = e.db.avec(|c| crate::bots::lire_bot(c, &e, &bid))?;
    notifier_membre(&e, &comm, &bid);
    Ok(Json(bot))
}

/// Remet le bot en service avec un NOUVEAU jeton (l'ancien ne revient jamais).
pub async fn reactiver(State(e): State<E>, auth: Auth, Path((comm, bid)): Path<(String, String)>) -> Res<Json<BotAvecJeton>> {
    auth.humain()?;
    let (comm, bid) = (valid::id(&comm)?.to_string(), valid::id(&bid)?.to_string());
    let jeton = e.db.transaction(|tx| {
        let m = permissions::exiger_membre(tx, &comm, &auth.id)?;
        permissions::exiger(&m, GERER_BOTS)?;
        crate::bots::bot_de(tx, &comm, &bid)?;
        tx.execute("UPDATE bots SET suspendu = 0 WHERE utilisateur_id = ?1", [&bid])?;
        tx.execute("DELETE FROM sessions WHERE utilisateur_id = ?1", [&bid])?;
        let (jeton, _) = creer_session(tx, &bid, "bot", &e.cfg)?;
        journaliser(tx, &comm, Some(&auth.id), "bot_reactive", Some(&bid), "")?;
        Ok(jeton)
    })?;
    let bot = e.db.avec(|c| crate::bots::lire_bot(c, &e, &bid))?;
    notifier_membre(&e, &comm, &bid);
    Ok(Json(BotAvecJeton { bot, jeton }))
}

// ───────────────────────────── Listes du serveur (vérifiés / interdits) ─────────────────────────────

fn empreinte_valide(s: &str) -> Res<String> {
    let s = s.trim().to_ascii_lowercase();
    if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(s)
    } else {
        Err(Erreur::invalide("Empreinte invalide (64 chiffres hexadécimaux)."))
    }
}

fn lister_table(e: &E, auth: &Auth, table: &str) -> Res<Vec<EmpreinteBot>> {
    e.db.avec(|c| {
        if !proprietaire_instance(c, &auth.id)? {
            return Err(Erreur::interdit("Réservé à la personne qui gère ce serveur."));
        }
        // `table` ne vient jamais de l'extérieur : c'est l'une des deux constantes ci-dessous.
        let sql = if table == "verifies" {
            "SELECT empreinte, nom, note, ajoute_le FROM bots_verifies ORDER BY ajoute_le DESC"
        } else {
            "SELECT empreinte, nom, note, ajoute_le FROM bots_bloques ORDER BY ajoute_le DESC"
        };
        let mut st = c.prepare(sql)?;
        let v = st
            .query_map([], |r| Ok(EmpreinteBot { empreinte: r.get(0)?, nom: r.get(1)?, note: r.get(2)?, ajoute_le: r.get(3)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    })
}

fn noter_table(e: &E, auth: &Auth, table: &str, empreinte: &str, req: &NoterEmpreinteBot) -> Res<()> {
    let nom = valid::texte_court(&req.nom, 64, "Nom")?;
    let note = valid::texte_court(&req.note, 200, "Note")?;
    e.db.avec(|c| {
        if !proprietaire_instance(c, &auth.id)? {
            return Err(Erreur::interdit("Réservé à la personne qui gère ce serveur."));
        }
        let sql = if table == "verifies" {
            "INSERT INTO bots_verifies (empreinte, nom, note, ajoute_le) VALUES (?1,?2,?3,?4)
             ON CONFLICT(empreinte) DO UPDATE SET nom = ?2, note = ?3"
        } else {
            "INSERT INTO bots_bloques (empreinte, nom, note, ajoute_le) VALUES (?1,?2,?3,?4)
             ON CONFLICT(empreinte) DO UPDATE SET nom = ?2, note = ?3"
        };
        c.execute(sql, params![empreinte, nom, note, maintenant_ms()])?;
        Ok(())
    })
}

fn retirer_table(e: &E, auth: &Auth, table: &str, empreinte: &str) -> Res<()> {
    e.db.avec(|c| {
        if !proprietaire_instance(c, &auth.id)? {
            return Err(Erreur::interdit("Réservé à la personne qui gère ce serveur."));
        }
        let sql = if table == "verifies" { "DELETE FROM bots_verifies WHERE empreinte = ?1" } else { "DELETE FROM bots_bloques WHERE empreinte = ?1" };
        c.execute(sql, [empreinte])?;
        Ok(())
    })
}

pub async fn verifies(State(e): State<E>, auth: Auth) -> Res<Json<Vec<EmpreinteBot>>> {
    auth.humain()?;
    Ok(Json(lister_table(&e, &auth, "verifies")?))
}
pub async fn verifier(State(e): State<E>, auth: Auth, Path(emp): Path<String>, Corps(req): Corps<NoterEmpreinteBot>) -> Res<StatusCode> {
    auth.humain()?;
    noter_table(&e, &auth, "verifies", &empreinte_valide(&emp)?, &req)?;
    // Une liste noire et une liste blanche ne peuvent pas se contredire.
    e.db.avec(|c| Ok(c.execute("DELETE FROM bots_bloques WHERE empreinte = ?1", [empreinte_valide(&emp)?])?))?;
    Ok(StatusCode::NO_CONTENT)
}
pub async fn ne_plus_verifier(State(e): State<E>, auth: Auth, Path(emp): Path<String>) -> Res<StatusCode> {
    auth.humain()?;
    retirer_table(&e, &auth, "verifies", &empreinte_valide(&emp)?)?;
    Ok(StatusCode::NO_CONTENT)
}
pub async fn bloques(State(e): State<E>, auth: Auth) -> Res<Json<Vec<EmpreinteBot>>> {
    auth.humain()?;
    Ok(Json(lister_table(&e, &auth, "bloques")?))
}
/// Interdire un manifeste : il ne pourra plus être importé, et les bots déjà créés avec lui sont suspendus partout.
pub async fn bloquer(State(e): State<E>, auth: Auth, Path(emp): Path<String>, Corps(req): Corps<NoterEmpreinteBot>) -> Res<Json<u32>> {
    auth.humain()?;
    let emp = empreinte_valide(&emp)?;
    noter_table(&e, &auth, "bloques", &emp, &req)?;
    let suspendus: Vec<(String, String)> = e.db.transaction(|tx| {
        tx.execute("DELETE FROM bots_verifies WHERE empreinte = ?1", [&emp])?;
        let mut st = tx.prepare("SELECT utilisateur_id, communaute_id FROM bots WHERE empreinte = ?1 AND suspendu = 0")?;
        let v = st.query_map([&emp], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        drop(st);
        for (b, comm) in &v {
            tx.execute("UPDATE bots SET suspendu = 1, verifie = 0 WHERE utilisateur_id = ?1", [b])?;
            tx.execute("DELETE FROM sessions WHERE utilisateur_id = ?1", [b])?;
            journaliser(tx, comm, Some(&auth.id), "bot_suspendu", Some(b), "interdit par la personne qui gère le serveur")?;
        }
        Ok(v)
    })?;
    for (b, comm) in &suspendus {
        e.fermer_utilisateur(b, None, "bot interdit");
        notifier_membre(&e, comm, b);
    }
    Ok(Json(suspendus.len() as u32))
}
pub async fn debloquer(State(e): State<E>, auth: Auth, Path(emp): Path<String>) -> Res<StatusCode> {
    auth.humain()?;
    retirer_table(&e, &auth, "bloques", &empreinte_valide(&emp)?)?;
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────────── Contrôles à l'exécution ─────────────────────────────

/// Adresses (http/https ou « www. ») écrites dans un texte.
fn liens_du_texte(texte: &str) -> Vec<String> {
    let bas = texte.to_lowercase();
    let mut v = vec![];
    for mot in bas.split(|c: char| c.is_whitespace() || "<>\"'()[]{}`".contains(c)) {
        let reste = mot
            .strip_prefix("https://")
            .or_else(|| mot.strip_prefix("http://"))
            .or_else(|| mot.strip_prefix("www."));
        if let Some(r) = reste {
            let hote = r.split(['/', '?', '#', ':']).next().unwrap_or("");
            let hote = if mot.starts_with("www.") { format!("www.{hote}") } else { hote.to_string() };
            v.push(hote.trim_end_matches(['.', ',', ';', '!']).to_string());
        } else if mot.contains("://") {
            v.push(mot.to_string());
        }
    }
    v
}

/// Ce qu'on vérifie quand un bot écrit : s'il est suspendu ou importé, et si ses liens mènent bien aux sites déclarés.
pub fn controle_envoi_bot(c: &Connection, uid: &str, texte: &str) -> Res<()> {
    let ligne: Option<(i64, String, String)> = c
        .query_row("SELECT suspendu, origine, hotes FROM bots WHERE utilisateur_id = ?1", [uid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    let Some((suspendu, origine, hotes)) = ligne else { return Ok(()) };
    if suspendu != 0 {
        return Err(Erreur::interdit("Ce bot est suspendu."));
    }
    if origine != "importe" {
        return Ok(());
    }
    let declares: Vec<String> = serde_json::from_str(&hotes).unwrap_or_default();
    for h in liens_du_texte(texte) {
        let ok = declares.iter().any(|d| h == *d || h.ends_with(&format!(".{d}")));
        if !ok {
            return Err(Erreur::interdit("Ce bot n'a pas déclaré ce site : il ne peut pas écrire ce lien."));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_imitant_l_equipe() {
        assert_eq!(nom_simplifie("4dm1n"), "admin");
        assert_eq!(nom_simplifie("Sùpport"), "support");
        assert_eq!(nom_simplifie("C0ncord"), "concord");
    }

    #[test]
    fn hotes_acceptes_et_refuses() {
        assert!(hote_valide("api.exemple.fr").is_ok());
        for mauvais in ["127.0.0.1", "localhost", "192.168.1.10", "serveur.local", "xn--pple-43d.com", "bit.ly", "a", "exemple", "-x.fr", "exemple.f1"] {
            assert!(hote_valide(mauvais).is_err(), "{mauvais} aurait dû être refusé");
        }
    }

    #[test]
    fn adresses_https_seulement() {
        assert_eq!(url_https("https://exemple.fr/page?a=1").unwrap(), "exemple.fr");
        assert_eq!(url_https("https://exemple.fr:443/").unwrap(), "exemple.fr");
        for mauvais in [
            "http://exemple.fr",
            "https://user:mdp@exemple.fr",
            "https://exemple.fr:8080/",
            "https://127.0.0.1/",
            "https://exemple.fr/a b",
            "ftp://exemple.fr",
            "https://[::1]/",
        ] {
            assert!(url_https(mauvais).is_err(), "{mauvais} aurait dû être refusée");
        }
    }

    #[test]
    fn liens_reperes() {
        let l = liens_du_texte("Voir https://Exemple.fr/a, ou www.autre.org! (http://x.io/y)");
        assert_eq!(l, vec!["exemple.fr", "www.autre.org", "x.io"]);
    }

    #[test]
    fn empreinte_independante_de_la_mise_en_page() {
        let a: ManifesteBot = serde_json::from_str(r#"{"schema":"concord-bot/1","nom":"Truc","auteur":"A","version":"1.0.0","droits":["REAGIR","ENVOYER_MESSAGES"]}"#).unwrap();
        let b: ManifesteBot = serde_json::from_str("{\n \"version\":\"1.0.0\", \"auteur\":\"A\", \"nom\":\"Truc\",\n \"schema\":\"concord-bot/1\", \"droits\":[\"ENVOYER_MESSAGES\",\"REAGIR\"]}").unwrap();
        assert_eq!(empreinte_de(&a), empreinte_de(&b));
    }
}
