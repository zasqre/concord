//! Chiffrement de bout en bout des messages privés (protocole Olm, bibliothèque `vodozemac`).
//!
//! Ce module ne parle ni au réseau ni au disque : il ne fait que des calculs sur des clés.
//! Chaque APPAREIL a son identité : une clé de signature (Ed25519), une clé d'échange
//! (Curve25519) et des clés à usage unique. Les clés secrètes ne sortent jamais d'ici.

use crate::erreur::{Erreur, Res};
use crate::stockage::{Ops, Stockage};
use base64::engine::general_purpose::STANDARD_NO_PAD as B64;
use base64::Engine;
use concord_protocole::{AppareilPublic, CleUnique};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use vodozemac::olm::{Account, AccountPickle, Message, OlmMessage, PreKeyMessage, Session, SessionConfig, SessionPickle};
use vodozemac::{Curve25519PublicKey, Ed25519PublicKey, Ed25519Signature};

/// Combien de clés à usage unique on garde sur le serveur, et en dessous de quoi on en renvoie.
pub const CLES_CIBLE: usize = 50;
pub const CLES_SEUIL: u32 = 25;
const ROTATION_SECOURS_MS: i64 = 7 * 86_400_000;

// ───────────────────────────── Signatures des clés publiques ─────────────────────────────
//
// Le serveur ne vérifie rien de tout ça (il ne fait que stocker) : ce sont les APPLICATIONS
// qui vérifient. Chaque message signé commence par une étiquette de domaine qui empêche
// d'utiliser une signature pour autre chose que ce pour quoi elle a été faite.

pub fn texte_appareil(appareil_id: &str, cle_identite: &str, cle_signature: &str) -> String {
    format!("concord-appareil-v1|{appareil_id}|{cle_identite}|{cle_signature}")
}

pub fn texte_cle(appareil_id: &str, cle_id: &str, cle: &str, secours: bool) -> String {
    let etiquette = if secours { "concord-cle-secours-v1" } else { "concord-cle-v1" };
    format!("{etiquette}|{appareil_id}|{cle_id}|{cle}")
}

/// Clés publiques d'un appareil, déjà contrôlées (la signature de l'appareil sur lui-même est valide).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClesAppareil {
    pub identite: Curve25519PublicKey,
    pub signature: Ed25519PublicKey,
}

fn signature_depuis(s: &str) -> Res<Ed25519Signature> {
    Ed25519Signature::from_base64(s).map_err(|_| Erreur::Securite("signature mal formée".into()))
}

/// Vérifie qu'un appareil annoncé par le serveur s'est bien signé lui-même.
/// (Cela ne prouve PAS que l'appareil appartient à la bonne personne : pour cela il y a le
/// code de sécurité à comparer en personne.)
pub fn verifier_appareil(a: &AppareilPublic) -> Res<ClesAppareil> {
    let identite = Curve25519PublicKey::from_base64(&a.cle_identite).map_err(|_| Erreur::Securite("clé d'identité invalide".into()))?;
    let signature = Ed25519PublicKey::from_base64(&a.cle_signature).map_err(|_| Erreur::Securite("clé de signature invalide".into()))?;
    let msg = texte_appareil(&a.appareil_id, &a.cle_identite, &a.cle_signature);
    signature
        .verify(msg.as_bytes(), &signature_depuis(&a.signature)?)
        .map_err(|_| Erreur::Securite("la signature de l'appareil est fausse : clés falsifiées ?".into()))?;
    Ok(ClesAppareil { identite, signature })
}

/// Vérifie qu'une clé à usage unique a bien été signée par l'appareil à qui elle est censée appartenir.
pub fn verifier_cle_unique(appareil_id: &str, cles: &ClesAppareil, k: &CleUnique, secours: bool) -> Res<Curve25519PublicKey> {
    let cle = Curve25519PublicKey::from_base64(&k.cle).map_err(|_| Erreur::Securite("clé à usage unique invalide".into()))?;
    cles.signature
        .verify(texte_cle(appareil_id, &k.cle_id, &k.cle, secours).as_bytes(), &signature_depuis(&k.signature)?)
        .map_err(|_| Erreur::Securite("la signature d'une clé à usage unique est fausse : le serveur a-t-il fourni une fausse clé ?".into()))?;
    Ok(cle)
}

// ───────────────────────────── Identité de CET appareil ─────────────────────────────

pub struct Identite {
    appareil_id: String,
    compte: Account,
    secours_cree_le: i64,
}

#[derive(Serialize, Deserialize)]
struct CompteSauve {
    appareil_id: String,
    compte: AccountPickle,
    secours_cree_le: i64,
}

fn id_appareil_aleatoire() -> Res<String> {
    let mut o = [0u8; 12];
    getrandom::fill(&mut o).map_err(|e| Erreur::Chiffrement(e.to_string()))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(o))
}

impl Identite {
    /// Relit l'identité de ce Mac pour ce compte, ou en crée une toute neuve.
    pub fn charger_ou_creer(st: &Stockage, maintenant: i64) -> Res<Identite> {
        if let Some(b) = st.avec(|o| o.meta_lire("compte-olm"))? {
            let s: CompteSauve = serde_json::from_slice(&b)?;
            return Ok(Identite { appareil_id: s.appareil_id, compte: Account::from_pickle(s.compte), secours_cree_le: s.secours_cree_le });
        }
        let mut compte = Account::new();
        compte.generate_fallback_key();
        let id = Identite { appareil_id: id_appareil_aleatoire()?, compte, secours_cree_le: maintenant };
        st.avec(|o| id.sauver(o))?;
        Ok(id)
    }

    pub fn sauver(&self, o: &Ops<'_>) -> Res<()> {
        let s = CompteSauve { appareil_id: self.appareil_id.clone(), compte: self.compte.pickle(), secours_cree_le: self.secours_cree_le };
        o.meta_ecrire("compte-olm", &serde_json::to_vec(&s)?)
    }

    pub fn appareil_id(&self) -> &str {
        &self.appareil_id
    }

    pub fn cles(&self) -> ClesAppareil {
        let k = self.compte.identity_keys();
        ClesAppareil { identite: k.curve25519, signature: k.ed25519 }
    }

    /// Clés publiques de cet appareil, signées par lui-même.
    pub fn public(&self) -> AppareilPublic {
        let k = self.compte.identity_keys();
        let (ci, cs) = (k.curve25519.to_base64(), k.ed25519.to_base64());
        let signature = self.compte.sign(texte_appareil(&self.appareil_id, &ci, &cs)).to_base64();
        AppareilPublic { appareil_id: self.appareil_id.clone(), cle_identite: ci, cle_signature: cs, signature }
    }

    /// Prépare `combien` nouvelles clés à usage unique (en plus de celles déjà prêtes mais pas
    /// encore publiées) et, si la clé de secours a plus d'une semaine, la renouvelle.
    /// Rien n'est considéré comme publié tant que `marquer_publiees` n'a pas été appelé.
    pub fn preparer_cles(&mut self, combien: usize, maintenant: i64) -> (Vec<CleUnique>, Option<CleUnique>) {
        if combien > 0 {
            self.compte.generate_one_time_keys(combien);
        }
        if maintenant - self.secours_cree_le > ROTATION_SECOURS_MS {
            self.compte.forget_fallback_key();
            self.compte.generate_fallback_key();
            self.secours_cree_le = maintenant;
        }
        let aid = self.appareil_id.clone();
        let mut uniques: Vec<CleUnique> = self
            .compte
            .one_time_keys()
            .into_iter()
            .map(|(id, cle)| {
                let (id, cle) = (id.to_base64(), cle.to_base64());
                let signature = self.compte.sign(texte_cle(&aid, &id, &cle, false)).to_base64();
                CleUnique { cle_id: id, cle, signature }
            })
            .collect();
        uniques.sort_by(|a, b| a.cle_id.cmp(&b.cle_id));
        let secours = self.compte.fallback_key().into_iter().next().map(|(id, cle)| {
            let (id, cle) = (id.to_base64(), cle.to_base64());
            let signature = self.compte.sign(texte_cle(&aid, &id, &cle, true)).to_base64();
            CleUnique { cle_id: id, cle, signature }
        });
        (uniques, secours)
    }

    pub fn marquer_publiees(&mut self) {
        self.compte.mark_keys_as_published();
    }

    /// Crée une session pour écrire à un appareil, à partir d'une clé à usage unique qu'il a signée.
    pub fn session_sortante(&self, cles: &ClesAppareil, cle_unique: Curve25519PublicKey) -> Res<Session> {
        self.compte
            .create_outbound_session(SessionConfig::default(), cles.identite, cle_unique)
            .map_err(|e| Erreur::Chiffrement(format!("session impossible : {e}")))
    }

    /// Essaie de lire un message reçu : d'abord avec les sessions existantes, puis, si c'est un
    /// premier message, en créant une session. Rien n'est modifié si ça échoue
    /// (les sessions sont des copies).
    pub fn dechiffrer(&mut self, existantes: Vec<Session>, expediteur: &ClesAppareil, genre: u8, corps: &str) -> Res<(Session, Vec<u8>)> {
        let octets = B64.decode(corps).map_err(|_| Erreur::Chiffrement("message mal encodé".into()))?;
        let msg = match genre {
            0 => OlmMessage::PreKey(PreKeyMessage::from_bytes(&octets).map_err(|_| Erreur::Chiffrement("message mal formé".into()))?),
            1 => OlmMessage::Normal(Message::from_bytes(&octets).map_err(|_| Erreur::Chiffrement("message mal formé".into()))?),
            _ => return Err(Erreur::Chiffrement("type de message inconnu".into())),
        };
        for mut s in existantes {
            if let Ok(clair) = s.decrypt(&msg) {
                return Ok((s, clair));
            }
        }
        match msg {
            OlmMessage::PreKey(pk) => {
                let r = self
                    .compte
                    .create_inbound_session(SessionConfig::default(), expediteur.identite, &pk)
                    .map_err(|e| Erreur::Chiffrement(format!("premier message refusé : {e}")))?;
                Ok((r.session, r.plaintext))
            }
            OlmMessage::Normal(_) => Err(Erreur::Chiffrement("aucune session ne permet de lire ce message".into())),
        }
    }
}

pub fn chiffrer(session: &mut Session, clair: &[u8]) -> Res<(u8, String)> {
    let m = session.encrypt(clair).map_err(|e| Erreur::Chiffrement(format!("{e}")))?;
    let (genre, octets) = m.to_parts();
    Ok((genre as u8, B64.encode(octets)))
}

pub fn session_vers_octets(s: &Session) -> Res<Vec<u8>> {
    Ok(serde_json::to_vec(&s.pickle())?)
}

pub fn session_depuis_octets(b: &[u8]) -> Res<Session> {
    let p: SessionPickle = serde_json::from_slice(b)?;
    Ok(Session::from_pickle(p))
}

// ───────────────────────────── Enveloppe (ce qui est chiffré) ─────────────────────────────

/// Un fichier (ou un message vocal) joint à un message privé. Le fichier lui-même est chiffré par
/// l'application de l'expéditeur avec `cle` + `nonce`, puis déposé chez le serveur : seuls le serveur ne
/// peut donc pas le lire. `cle` et `nonce` voyagent DANS le message privé, chiffré de bout en bout.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PieceMp {
    /// Identifiant du fichier chiffré chez le serveur.
    pub id: String,
    pub nom: String,
    /// Type annoncé par l'expéditeur (ne sert qu'à choisir comment afficher ; jamais cru pour une image).
    pub genre: String,
    /// Taille du fichier en clair, en octets.
    pub taille: u64,
    /// Clé XChaCha20-Poly1305 (32 octets, base64).
    pub cle: String,
    /// Nonce (24 octets, base64).
    pub nonce: String,
    /// Durée d'un message vocal, en millisecondes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duree_ms: Option<u32>,
}

/// Plus gros fichier qu'on accepte de recevoir (le serveur a sa propre limite, plus basse).
pub const PIECE_MAX_OCTETS: u64 = 64 * 1024 * 1024;
/// Lie le chiffrement d'un fichier à cet usage : un fichier chiffré ici ne peut pas être « rejoué » ailleurs.
pub const PIECE_AAD: &[u8] = b"concord-mp-fichier-v1";

const GENRES_AFFICHABLES: [&str; 11] = [
    "image/png", "image/jpeg", "image/gif", "image/webp", "audio/mp4", "audio/webm", "audio/ogg", "audio/mpeg", "audio/wav",
    "audio/aac", "audio/x-m4a",
];

/// Le type retenu : l'un de ceux que l'application sait afficher, sinon « fichier quelconque » (qu'on enregistre).
pub fn genre_retenu(brut: &str) -> &'static str {
    let base = brut.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    GENRES_AFFICHABLES.iter().copied().find(|g| *g == base).unwrap_or("application/octet-stream")
}

/// Un nom de fichier sans chemin ni caractère de contrôle, de 100 caractères au plus.
pub fn nom_de_piece(brut: &str) -> String {
    let dernier = brut.rsplit(['/', '\\']).next().unwrap_or("");
    let mut n: String = dernier
        .chars()
        .map(|c| if c.is_alphanumeric() || " ._-()[]'+,&@#!".contains(c) { c } else { '_' })
        .collect();
    n = n.trim().trim_start_matches('.').to_string();
    if n.chars().count() > concord_protocole::limites::NOM_FICHIER_MAX {
        let v: Vec<char> = n.chars().collect();
        n = v[v.len() - concord_protocole::limites::NOM_FICHIER_MAX..].iter().collect();
    }
    if n.is_empty() {
        "fichier".to_string()
    } else {
        n
    }
}

/// Reconnaît une image d'après ses premiers octets (jamais d'après ce que l'expéditeur annonce).
pub fn detecter_image(o: &[u8]) -> Option<&'static str> {
    if o.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if o.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if o.starts_with(b"GIF87a") || o.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if o.len() >= 12 && &o[0..4] == b"RIFF" && &o[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

impl PieceMp {
    pub fn verifier(&self) -> Res<()> {
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD;
        let id_ok = self.id.len() == 32 && self.id.bytes().all(|b| b.is_ascii_hexdigit());
        let nom_ok = !self.nom.is_empty()
            && self.nom.chars().count() <= concord_protocole::limites::NOM_FICHIER_MAX
            && self.nom == nom_de_piece(&self.nom);
        let cle_ok = b64.decode(&self.cle).map(|v| v.len() == 32).unwrap_or(false);
        let nonce_ok = b64.decode(&self.nonce).map(|v| v.len() == 24).unwrap_or(false);
        let ok = id_ok
            && nom_ok
            && (1..=PIECE_MAX_OCTETS).contains(&self.taille)
            && cle_ok
            && nonce_ok
            && self.genre == genre_retenu(&self.genre)
            && self.duree_ms.is_none_or(|d| d <= 3_600_000);
        if ok {
            Ok(())
        } else {
            Err(Erreur::Chiffrement("fichier de message privé invalide".into()))
        }
    }
}

/// Le contenu d'un message privé AVANT chiffrement. Le serveur ne le voit jamais.
/// Il porte l'expéditeur et le destinataire pour qu'un message ne puisse pas être « recollé »
/// dans une autre conversation.
///
/// Trois sortes de contenu : un texte, un texte avec un fichier (le texte peut alors être vide),
/// ou une demande de suppression (`sup` : l'identifiant du message à effacer, que seul son auteur peut demander).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Enveloppe {
    pub v: u8,
    pub id: String,
    pub de: String,
    pub a: String,
    pub texte: String,
    pub t: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece: Option<PieceMp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sup: Option<String>,
    /// Message éphémère : durée de vie en secondes, comptée depuis l'envoi. Les deux côtés l'effacent à l'échéance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl: Option<u32>,
}

/// Durée de vie permise pour un message éphémère : de 1 minute à 30 jours.
pub const TTL_MIN_S: u32 = 60;
pub const TTL_MAX_S: u32 = 30 * 86_400;

fn id_message_ok(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl Enveloppe {
    pub fn verifier(&self) -> Res<()> {
        let id_ok = id_message_ok(&self.id);
        let texte_ok = self.texte.chars().count() <= concord_protocole::limites::MESSAGE_MAX
            && concord_protocole::texte_propre(&self.texte, true);
        let contenu_ok = match (&self.sup, &self.piece) {
            // Une suppression ne porte ni texte ni fichier.
            (Some(cible), None) => id_message_ok(cible) && cible != &self.id && self.texte.is_empty(),
            (Some(_), Some(_)) => false,
            // Un fichier : le texte est facultatif.
            (None, Some(p)) => p.verifier().is_ok() && texte_ok,
            (None, None) => !self.texte.trim().is_empty() && texte_ok,
        };
        let ttl_ok = match (self.ttl, &self.sup) {
            (None, _) => true,
            (Some(t), None) => (TTL_MIN_S..=TTL_MAX_S).contains(&t),
            (Some(_), Some(_)) => false,
        };
        if self.v == 1 && id_ok && contenu_ok && ttl_ok {
            Ok(())
        } else {
            Err(Erreur::Chiffrement("message privé invalide".into()))
        }
    }
}

// ───────────────────────────── Code de sécurité ─────────────────────────────

/// Un appareil tel qu'on le connaît, pour calculer le code de sécurité.
pub struct AppareilConnu<'a> {
    pub appareil_id: &'a str,
    pub cle_identite: &'a str,
    pub cle_signature: &'a str,
}

/// Code à comparer EN PERSONNE (ou par un autre canal sûr) avec son interlocuteur :
/// 12 groupes de 5 chiffres. Il ne dépend que des clés connues des deux côtés ; s'il est
/// identique chez les deux, personne (pas même le serveur) ne s'est glissé entre vous.
/// Il change dès qu'un appareil est ajouté ou qu'une clé change.
pub fn code_securite(
    a: (&str, &[AppareilConnu<'_>]),
    b: (&str, &[AppareilConnu<'_>]),
) -> String {
    let mut parties: Vec<(&str, Vec<&AppareilConnu<'_>>)> =
        vec![(a.0, a.1.iter().collect()), (b.0, b.1.iter().collect())];
    parties.sort_by(|x, y| x.0.cmp(y.0));
    let mut h = Sha512::new();
    h.update(b"concord-code-v1");
    for (uid, mut apps) in parties {
        apps.sort_by(|x, y| x.appareil_id.cmp(y.appareil_id));
        h.update(format!("|u:{uid}").as_bytes());
        for p in apps {
            h.update(format!("|{}|{}|{}", p.appareil_id, p.cle_identite, p.cle_signature).as_bytes());
        }
    }
    let d = h.finalize();
    (0..12)
        .map(|i| format!("{:05}", u32::from_be_bytes([d[4 * i], d[4 * i + 1], d[4 * i + 2], d[4 * i + 3]]) % 100_000))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identite() -> (Stockage, Identite) {
        let st = Stockage::ouvrir(None, [9u8; 32]).unwrap();
        let id = Identite::charger_ou_creer(&st, 1_000).unwrap();
        (st, id)
    }

    #[test]
    fn identite_stable_apres_rechargement() {
        let (st, id) = identite();
        let again = Identite::charger_ou_creer(&st, 5_000).unwrap();
        assert_eq!(id.appareil_id(), again.appareil_id());
        assert_eq!(id.cles(), again.cles());
    }

    #[test]
    fn l_appareil_public_est_signe_et_verifiable() {
        let (_, id) = identite();
        let p = id.public();
        assert_eq!(verifier_appareil(&p).unwrap(), id.cles());
        // Toute modification casse la signature.
        let mut faux = p.clone();
        faux.appareil_id = "autre-appareil".into();
        assert!(verifier_appareil(&faux).is_err());
        let (_, autre) = identite();
        let mut faux = p.clone();
        faux.cle_identite = autre.public().cle_identite;
        assert!(verifier_appareil(&faux).is_err(), "clé d'identité remplacée");
        let mut faux = p;
        faux.signature = autre.public().signature;
        assert!(verifier_appareil(&faux).is_err(), "signature d'un autre appareil");
    }

    #[test]
    fn les_cles_uniques_sont_signees_et_distinctes_du_secours() {
        let (_, mut id) = identite();
        let (uniques, secours) = id.preparer_cles(5, 1_000);
        assert_eq!(uniques.len(), 5);
        let cles = id.cles();
        for k in &uniques {
            verifier_cle_unique(id.appareil_id(), &cles, k, false).unwrap();
            // Une clé normale ne passe pas pour une clé de secours, ni l'inverse.
            assert!(verifier_cle_unique(id.appareil_id(), &cles, k, true).is_err());
            // Ni pour un autre appareil.
            assert!(verifier_cle_unique("un-autre-appareil", &cles, k, false).is_err());
        }
        let s = secours.expect("clé de secours");
        verifier_cle_unique(id.appareil_id(), &cles, &s, true).unwrap();
        assert!(verifier_cle_unique(id.appareil_id(), &cles, &s, false).is_err());
        // Tant que rien n'est publié, on retrouve les mêmes clés (envoi rejouable sans danger).
        let (encore, _) = id.preparer_cles(0, 1_000);
        assert_eq!(encore, uniques);
        id.marquer_publiees();
        let (apres, secours2) = id.preparer_cles(0, 1_000);
        assert!(apres.is_empty() && secours2.is_none());
    }

    #[test]
    fn le_secours_est_renouvele_apres_une_semaine() {
        let (_, mut id) = identite();
        let (_, s1) = id.preparer_cles(0, 1_000);
        id.marquer_publiees();
        let (_, aucun) = id.preparer_cles(0, 1_000 + 86_400_000);
        assert!(aucun.is_none(), "pas encore une semaine");
        let (_, s2) = id.preparer_cles(0, 1_000 + 8 * 86_400_000);
        assert!(s2.is_some() && s2 != s1);
    }

    /// Deux appareils échangent dans les deux sens, y compris dans le désordre.
    #[test]
    fn conversation_complete_entre_deux_appareils() {
        let (_, mut alice) = identite();
        let (_, mut bob) = identite();
        let (uniques, _) = bob.preparer_cles(3, 0);
        bob.marquer_publiees();
        let k = &uniques[0];
        let otk = verifier_cle_unique(bob.appareil_id(), &bob.cles(), k, false).unwrap();

        let mut sa = alice.session_sortante(&bob.cles(), otk).unwrap();
        let (g1, c1) = chiffrer(&mut sa, b"salut bob").unwrap();
        let (g1b, c1b) = chiffrer(&mut sa, b"tu es la ?").unwrap();
        assert_eq!((g1, g1b), (0, 0), "premiers messages : pré-clé");
        assert_ne!(c1, c1b);

        // Bob lit le premier : session créée.
        let (sb, clair) = bob.dechiffrer(vec![], &alice.cles(), g1, &c1).unwrap();
        assert_eq!(clair, b"salut bob");
        // Le deuxième message pré-clé passe par la session existante.
        let (mut sb, clair) = bob.dechiffrer(vec![sb], &alice.cles(), g1b, &c1b).unwrap();
        assert_eq!(clair, b"tu es la ?");
        // Bob répond ; Alice lit ; ensuite Alice envoie des messages normaux.
        let (gr, cr) = chiffrer(&mut sb, b"oui, salut").unwrap();
        assert_eq!(gr, 1);
        let (mut sa, clair) = alice.dechiffrer(vec![sa], &bob.cles(), gr, &cr).unwrap();
        assert_eq!(clair, b"oui, salut");
        let (gn, cn) = chiffrer(&mut sa, b"parfait").unwrap();
        assert_eq!(gn, 1, "la session est établie : messages normaux");
        let (_, clair) = bob.dechiffrer(vec![sb], &alice.cles(), gn, &cn).unwrap();
        assert_eq!(clair, b"parfait");
    }

    #[test]
    fn rejouer_un_message_echoue() {
        let (_, alice) = identite();
        let (_, mut bob) = identite();
        let (u, _) = bob.preparer_cles(1, 0);
        let otk = verifier_cle_unique(bob.appareil_id(), &bob.cles(), &u[0], false).unwrap();
        let mut sa = alice.session_sortante(&bob.cles(), otk).unwrap();
        let (g, c) = chiffrer(&mut sa, b"une fois").unwrap();
        let (sb, _) = bob.dechiffrer(vec![], &alice.cles(), g, &c).unwrap();
        // La même clé à usage unique ne sert qu'une fois : un rejeu n'ouvre pas de seconde session.
        assert!(bob.dechiffrer(vec![], &alice.cles(), g, &c).is_err());
        // Et la session qui a déjà lu ce message ne le relit pas.
        assert!(bob.dechiffrer(vec![sb], &alice.cles(), g, &c).is_err());
    }

    #[test]
    fn un_intrus_ne_peut_pas_lire_ni_se_faire_passer_pour_alice() {
        let (_, alice) = identite();
        let (_, mut bob) = identite();
        let (_, mut eve) = identite();
        let (u, _) = bob.preparer_cles(2, 0);
        let otk = verifier_cle_unique(bob.appareil_id(), &bob.cles(), &u[0], false).unwrap();
        let mut sa = alice.session_sortante(&bob.cles(), otk).unwrap();
        let (g, c) = chiffrer(&mut sa, b"secret").unwrap();
        // Ève ne peut pas lire.
        assert!(eve.dechiffrer(vec![], &alice.cles(), g, &c).is_err());
        // Bob refuse si on lui dit que l'expéditeur est Ève.
        assert!(bob.dechiffrer(vec![], &eve.cles(), g, &c).is_err());
        // Un message modifié est refusé.
        let mut octets = B64.decode(&c).unwrap();
        let n = octets.len();
        octets[n - 3] ^= 1;
        assert!(bob.dechiffrer(vec![], &alice.cles(), g, &B64.encode(octets)).is_err());
        // Le vrai message passe toujours.
        assert!(bob.dechiffrer(vec![], &alice.cles(), g, &c).is_ok());
    }

    #[test]
    fn la_cle_de_secours_permet_d_ouvrir_une_session() {
        let (_, alice) = identite();
        let (_, mut bob) = identite();
        let (_, secours) = bob.preparer_cles(0, 0);
        let s = secours.unwrap();
        let otk = verifier_cle_unique(bob.appareil_id(), &bob.cles(), &s, true).unwrap();
        let mut sa = alice.session_sortante(&bob.cles(), otk).unwrap();
        let (g, c) = chiffrer(&mut sa, b"via secours").unwrap();
        let (_, clair) = bob.dechiffrer(vec![], &alice.cles(), g, &c).unwrap();
        assert_eq!(clair, b"via secours");
        // La clé de secours sert plusieurs fois (c'est son rôle).
        let mut sa2 = alice.session_sortante(&bob.cles(), otk).unwrap();
        let (g, c) = chiffrer(&mut sa2, b"encore").unwrap();
        assert_eq!(bob.dechiffrer(vec![], &alice.cles(), g, &c).unwrap().1, b"encore");
    }

    #[test]
    fn session_sauvee_et_relue() {
        let (_, alice) = identite();
        let (_, mut bob) = identite();
        let (u, _) = bob.preparer_cles(1, 0);
        let otk = verifier_cle_unique(bob.appareil_id(), &bob.cles(), &u[0], false).unwrap();
        let sa = alice.session_sortante(&bob.cles(), otk).unwrap();
        let mut sa = session_depuis_octets(&session_vers_octets(&sa).unwrap()).unwrap();
        let (g, c) = chiffrer(&mut sa, b"apres relecture").unwrap();
        assert_eq!(bob.dechiffrer(vec![], &alice.cles(), g, &c).unwrap().1, b"apres relecture");
    }

    #[test]
    fn enveloppe_validee() {
        let ok = Enveloppe { v: 1, id: "abcdefgh12345678".into(), de: "a".into(), a: "b".into(), texte: "salut".into(), t: 1, piece: None, sup: None, ttl: None };
        ok.verifier().unwrap();
        for mauvais in [
            Enveloppe { v: 2, ..ok.clone() },
            Enveloppe { id: "court".into(), ..ok.clone() },
            Enveloppe { id: "a/b/c/d/e/f/g/h".into(), ..ok.clone() },
            Enveloppe { texte: "   ".into(), ..ok.clone() },
            Enveloppe { texte: "a\u{202E}b".into(), ..ok.clone() },
            Enveloppe { texte: "x".repeat(4001), ..ok.clone() },
        ] {
            assert!(mauvais.verifier().is_err(), "{mauvais:?}");
        }
        assert!(serde_json::from_str::<Enveloppe>(r#"{"v":1,"id":"abcdefgh","de":"a","a":"b","texte":"x","t":1,"extra":1}"#).is_err());
    }

    #[test]
    fn code_de_securite_symetrique_et_sensible() {
        let a = [AppareilConnu { appareil_id: "A1", cle_identite: "ci1", cle_signature: "cs1" }];
        let b = [AppareilConnu { appareil_id: "B1", cle_identite: "ci2", cle_signature: "cs2" }];
        let c1 = code_securite(("alice", &a), ("bob", &b));
        let c2 = code_securite(("bob", &b), ("alice", &a));
        assert_eq!(c1, c2, "même code des deux côtés");
        assert_eq!(c1.split(' ').count(), 12);
        assert!(c1.split(' ').all(|g| g.len() == 5 && g.bytes().all(|x| x.is_ascii_digit())));
        // Une clé change → le code change.
        let b2 = [AppareilConnu { appareil_id: "B1", cle_identite: "ci2", cle_signature: "XXX" }];
        assert_ne!(c1, code_securite(("alice", &a), ("bob", &b2)));
        // Un appareil s'ajoute → le code change.
        let b3 = [
            AppareilConnu { appareil_id: "B1", cle_identite: "ci2", cle_signature: "cs2" },
            AppareilConnu { appareil_id: "B2", cle_identite: "ci3", cle_signature: "cs3" },
        ];
        assert_ne!(c1, code_securite(("alice", &a), ("bob", &b3)));
        // L'ordre des appareils n'a pas d'importance.
        let b4 = [
            AppareilConnu { appareil_id: "B2", cle_identite: "ci3", cle_signature: "cs3" },
            AppareilConnu { appareil_id: "B1", cle_identite: "ci2", cle_signature: "cs2" },
        ];
        assert_eq!(code_securite(("alice", &a), ("bob", &b3)), code_securite(("alice", &a), ("bob", &b4)));
    }
}
