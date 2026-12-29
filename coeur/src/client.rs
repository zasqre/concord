//! Le client : un compte connecté sur un serveur, avec ses clés et son historique local.
//!
//! C'est ici que le réseau, le chiffrement et le stockage sont assemblés pour les messages
//! privés. Règles clés :
//! * on ne fait JAMAIS confiance au serveur pour savoir à qui appartient une clé : chaque clé
//!   publique est vérifiée (signature) ; la première fois qu'on voit un appareil on retient ses
//!   clés (« confiance à la première vue ») ; si elles changent ensuite, on refuse et on prévient ;
//!   et on peut comparer un code de sécurité en personne pour être sûr à 100 % ;
//! * l'état du chiffrement est écrit sur disque AVANT d'envoyer un message (jamais deux messages
//!   avec la même clé) ;
//! * un message qu'on ne peut pas lire est écarté (avec un avertissement) au lieu de bloquer la boîte.

use crate::adresse::Adresse;
use crate::api::{id_sur, Api};
use crate::e2e::{self, AppareilConnu, ClesAppareil, Enveloppe, Identite, PieceMp, CLES_CIBLE, CLES_SEUIL, PIECE_AAD, PIECE_MAX_OCTETS};
use crate::erreur::{Erreur, Res};
use crate::stockage::{simplifier, Coffre, ContactAppareil, MessagePrive, PieceVue, Stockage, Suppression};
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use concord_protocole::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;
use vodozemac::Curve25519PublicKey;

pub fn maintenant_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn hex_aleatoire(octets: usize) -> Res<String> {
    let mut b = vec![0u8; octets];
    getrandom::fill(&mut b).map_err(|e| Erreur::Chiffrement(e.to_string()))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Les appareils d'une personne tels que l'application les retient.
pub struct Annuaire {
    /// Ceux à qui on peut écrire : clés vérifiées et inchangées.
    pub utilisables: Vec<ContactAppareil>,
    /// Ceux qui comptent pour le code de sécurité : les `utilisables` + les appareils dont le serveur
    /// annonce de nouvelles clés (on garde les ANCIENNES, de confiance : le code ne bouge pas tant
    /// qu'on n'a rien accepté de nouveau).
    pub pour_code: Vec<ContactAppareil>,
    pub avertissements: Vec<Avertissement>,
}

/// Quelque chose que la personne doit savoir, sans que l'opération échoue.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Avertissement {
    /// Un nouvel appareil est apparu chez quelqu'un qu'on connaissait déjà.
    NouvelAppareil { utilisateur_id: String, appareil_id: String },
    /// Les clés d'un appareil connu ont changé : appareil ignoré. Vérifier le code de sécurité.
    ClesChangees { utilisateur_id: String, appareil_id: String },
    /// Le serveur a donné un appareil dont la signature est fausse : ignoré.
    AppareilRejete { utilisateur_id: String, appareil_id: String },
    /// Un message reçu n'a pas pu être lu : écarté.
    MessageIllisible { de_utilisateur: String, de_appareil: String, raison: String },
    /// La copie du message n'a pas pu être envoyée à un de tes autres appareils.
    CopieNonEnvoyee { raison: String },
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CodeSecurite {
    pub code: String,
    pub verifie: bool,
    pub nb_appareils_moi: usize,
    pub nb_appareils_lui: usize,
}

/// Un message que l'autre personne (ou un de mes autres appareils) a effacé.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct MessageEfface {
    pub conversation: String,
    pub id: String,
}

pub struct ResultatReleve {
    pub nouveaux: Vec<MessagePrive>,
    pub supprimes: Vec<MessageEfface>,
    pub avertissements: Vec<Avertissement>,
}

/// Ce qu'un message reçu, une fois déchiffré, demande de faire.
enum Recu {
    Message(Box<MessagePrive>),
    Suppression { conversation: String, cible: String, de_moi: bool },
}

enum Effet {
    Message(bool),
    Suppression(Suppression),
    Rien,
}

/// Un fichier à joindre : lu sur l'appareil, pas encore chiffré.
pub struct FichierAJoindre {
    pub nom: String,
    pub genre: String,
    pub octets: Vec<u8>,
    pub duree_ms: Option<u32>,
}

pub struct Client {
    api: Arc<Api>,
    stock: Arc<Stockage>,
    /// Une seule opération de chiffrement à la fois (envoi, réception, clés) : évite les courses entre sessions.
    identite: Mutex<Identite>,
    moi: Mutex<Moi>,
}

/// Taille maximale d'une donnée d'interface.
pub const UI_MAX_OCTETS: usize = 256 * 1024;

/// `ui_` + 1 à 40 caractères (minuscules, chiffres, `_`, `-`) : rien d'autre ne passe.
fn nom_ui(nom: &str) -> Res<String> {
    let reste = nom.strip_prefix("ui_").unwrap_or("");
    if reste.is_empty() || reste.len() > 40 || !reste.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-') {
        return Err(Erreur::Invalide("Nom de donnée refusé.".into()));
    }
    Ok(nom.to_string())
}

fn connus(v: &[(String, String, String)]) -> Vec<AppareilConnu<'_>> {
    v.iter().map(|(a, i, s)| AppareilConnu { appareil_id: a, cle_identite: i, cle_signature: s }).collect()
}

fn dossier_compte(adresse: &Adresse, utilisateur_id: &str) -> String {
    let h = Sha256::digest(format!("{}|{utilisateur_id}", adresse.texte()).as_bytes());
    h.iter().take(10).map(|b| format!("{b:02x}")).collect()
}

fn etiquette_coffre(adresse: &Adresse, utilisateur_id: &str) -> String {
    format!("concord|{}|{utilisateur_id}", adresse.texte())
}

fn ouvrir_stockage(adresse: &Adresse, dossier: &Path, coffre: &dyn Coffre, utilisateur_id: &str) -> Res<Stockage> {
    let cle = coffre.cle(&etiquette_coffre(adresse, utilisateur_id))?;
    let fichier = dossier.join(dossier_compte(adresse, utilisateur_id)).join("client.db");
    Stockage::ouvrir(Some(&fichier), cle)
}

/// Efface de cet appareil tout ce qui concerne un compte : le dossier chiffré (clés, sessions,
/// historique des messages privés) et la clé qui l'ouvrait. À appeler après la suppression du compte.
pub fn effacer_donnees_locales(adresse: &Adresse, dossier: &Path, coffre: &dyn Coffre, utilisateur_id: &str) -> Res<()> {
    let id = id_sur(utilisateur_id)?;
    let rep = dossier.join(dossier_compte(adresse, id));
    match std::fs::remove_dir_all(&rep) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(Erreur::Stockage(format!("effacement local : {e}"))),
    }
    coffre.oublier(&etiquette_coffre(adresse, id))
}

impl Client {
    /// Crée un compte puis s'y connecte.
    pub async fn inscrire(adresse: &str, dossier: &Path, coffre: &dyn Coffre, req: Inscription) -> Res<Client> {
        Ok(Self::inscrire_avec_code(adresse, dossier, coffre, req).await?.0)
    }

    /// Comme `inscrire`, et rend aussi le code de secours (montré UNE seule fois : à faire noter tout de suite).
    pub async fn inscrire_avec_code(adresse: &str, dossier: &Path, coffre: &dyn Coffre, req: Inscription) -> Res<(Client, Option<String>)> {
        let adr = Adresse::analyser(adresse)?;
        let api = Arc::new(Api::nouveau(adr.clone())?);
        let rep = api.inscription(&req).await?;
        let c = Self::demarrer(api, &adr, dossier, coffre, rep.moi).await?;
        Ok((c, rep.code_secours))
    }

    /// Mot de passe oublié : le code de secours donne un nouveau mot de passe et ouvre une session.
    /// Rend le NOUVEAU code de secours (l'ancien ne sert qu'une fois).
    pub async fn recuperer(
        adresse: &str,
        dossier: &Path,
        coffre: &dyn Coffre,
        pseudo: &str,
        code_secours: &str,
        nouveau_mot_de_passe: &str,
    ) -> Res<(Client, Option<String>)> {
        let adr = Adresse::analyser(adresse)?;
        let api = Arc::new(Api::nouveau(adr.clone())?);
        let rep = api
            .recuperation(&RecupererCompte {
                pseudo: pseudo.into(),
                code_secours: code_secours.into(),
                nouveau_mot_de_passe: nouveau_mot_de_passe.into(),
                appareil: None,
            })
            .await?;
        let c = Self::demarrer(api, &adr, dossier, coffre, rep.moi).await?;
        Ok((c, rep.code_secours))
    }

    pub async fn connecter(adresse: &str, dossier: &Path, coffre: &dyn Coffre, pseudo: &str, mot_de_passe: &str) -> Res<Client> {
        let adr = Adresse::analyser(adresse)?;
        let api = Arc::new(Api::nouveau(adr.clone())?);
        let rep = api.connexion(&Connexion { pseudo: pseudo.into(), mot_de_passe: mot_de_passe.into(), appareil: None }).await?;
        Self::demarrer(api, &adr, dossier, coffre, rep.moi).await
    }

    /// Reprend une session déjà ouverte (jeton gardé dans le stockage chiffré), sans retaper le mot de passe.
    pub async fn reprendre(adresse: &str, dossier: &Path, coffre: &dyn Coffre, utilisateur_id: &str) -> Res<Client> {
        let adr = Adresse::analyser(adresse)?;
        let id = id_sur(utilisateur_id)?;
        let stock = ouvrir_stockage(&adr, dossier, coffre, id)?;
        let jeton = stock
            .avec(|o| o.meta_lire("jeton"))?
            .and_then(|b| String::from_utf8(b).ok())
            .filter(|j| !j.is_empty())
            .ok_or(Erreur::NonConnecte)?;
        let api = Arc::new(Api::nouveau(adr.clone())?);
        api.definir_jeton(Some(jeton));
        let moi = api.moi().await?;
        if moi.id != id {
            return Err(Erreur::Securite("la session ne correspond pas au compte attendu".into()));
        }
        Self::assembler(api, stock, moi).await
    }

    async fn demarrer(api: Arc<Api>, adr: &Adresse, dossier: &Path, coffre: &dyn Coffre, moi: Moi) -> Res<Client> {
        let stock = ouvrir_stockage(adr, dossier, coffre, &moi.id)?;
        if let Some(j) = api.jeton() {
            stock.avec(|o| o.meta_ecrire("jeton", j.as_bytes()))?;
        }
        Self::assembler(api, stock, moi).await
    }

    async fn assembler(api: Arc<Api>, stock: Stockage, moi: Moi) -> Res<Client> {
        let stock = Arc::new(stock);
        let identite = Identite::charger_ou_creer(&stock, maintenant_ms())?;
        let c = Client { api, stock, identite: Mutex::new(identite), moi: Mutex::new(moi) };
        c.assurer_cles().await?;
        Ok(c)
    }

    pub fn api(&self) -> &Arc<Api> {
        &self.api
    }

    pub async fn moi(&self) -> Moi {
        self.moi.lock().await.clone()
    }

    pub async fn appareil_id(&self) -> String {
        self.identite.lock().await.appareil_id().to_string()
    }

    /// Ferme la session côté serveur et oublie le jeton ici. Les clés et l'historique restent (pour se reconnecter).
    pub async fn deconnecter(&self) -> Res<()> {
        let r = self.api.deconnexion().await;
        self.stock.avec(|o| o.meta_ecrire("jeton", b""))?;
        r
    }

    // ───────────────────────── Données de l'interface (scellées comme le reste) ─────────────────────────

    /// Brouillons, messages programmés des conversations privées, épingles… : de petites données que l'interface veut garder
    /// d'une fois sur l'autre. Elles sont scellées avec la même clé (gardée dans le trousseau) que les messages privés : pas en clair sur le disque.
    /// Le nom commence par `ui_` : l'interface ne peut donc jamais toucher aux clés de chiffrement stockées à côté.
    pub fn ui_lire(&self, nom: &str) -> Res<Option<String>> {
        let n = nom_ui(nom)?;
        match self.stock.avec(|o| o.meta_lire(&n))? {
            Some(b) => Ok(Some(String::from_utf8(b).map_err(|_| Erreur::Stockage("donnée illisible".into()))?)),
            None => Ok(None),
        }
    }

    pub fn ui_ecrire(&self, nom: &str, valeur: &str) -> Res<()> {
        let n = nom_ui(nom)?;
        if valeur.len() > UI_MAX_OCTETS {
            return Err(Erreur::Invalide("Donnée trop grosse.".into()));
        }
        self.stock.avec(|o| o.meta_ecrire(&n, valeur.as_bytes()))
    }

    // ───────────────────────── Clés de cet appareil ─────────────────────────

    /// Publie cet appareil et garde assez de clés à usage unique sur le serveur.
    pub async fn assurer_cles(&self) -> Res<()> {
        let mut id = self.identite.lock().await;
        let maintenant = maintenant_ms();
        // 1. Ce qui est déjà prêt mais pas publié (clé de secours, restes d'un envoi interrompu).
        let (uniques, secours) = id.preparer_cles(0, maintenant);
        self.stock.avec(|o| id.sauver(o))?;
        let rep = self
            .api
            .enregistrer_appareil(&EnregistrerAppareil { appareil: id.public(), cles_uniques: uniques, cle_secours: secours })
            .await?;
        id.marquer_publiees();
        self.stock.avec(|o| id.sauver(o))?;
        // 2. On complète si le stock du serveur baisse.
        if rep.cles_uniques_restantes < CLES_SEUIL {
            let combien = CLES_CIBLE - rep.cles_uniques_restantes as usize;
            let (uniques, secours) = id.preparer_cles(combien, maintenant);
            // On écrit les clés SECRÈTES sur le disque avant de publier les clés publiques.
            self.stock.avec(|o| id.sauver(o))?;
            self.api
                .enregistrer_appareil(&EnregistrerAppareil { appareil: id.public(), cles_uniques: uniques, cle_secours: secours })
                .await?;
            id.marquer_publiees();
            self.stock.avec(|o| id.sauver(o))?;
        }
        Ok(())
    }

    // ───────────────────────── Annuaire d'appareils ─────────────────────────

    /// Les appareils d'une personne, vérifiés. Les clés d'un appareil déjà connu ne peuvent pas changer.
    async fn actualiser_contacts(&self, uid: &str, mon_appareil: Option<&AppareilPublic>) -> Res<Annuaire> {
        let uid = id_sur(uid)?;
        let liste = self.api.appareils_de(uid).await?;
        let connus = self.stock.avec(|o| o.contacts_de(uid))?;
        let deja_un_appareil = !connus.is_empty();
        let mut valides = vec![];
        let mut pour_code = vec![];
        let mut avert = vec![];
        for a in liste {
            if id_sur(&a.appareil_id).is_err() {
                continue;
            }
            if let Some(moi) = mon_appareil {
                if a.appareil_id == moi.appareil_id && a != *moi {
                    return Err(Erreur::Securite("le serveur annonce de fausses clés pour TON appareil".into()));
                }
            }
            if e2e::verifier_appareil(&a).is_err() {
                avert.push(Avertissement::AppareilRejete { utilisateur_id: uid.into(), appareil_id: a.appareil_id });
                continue;
            }
            match connus.iter().find(|c| c.appareil_id == a.appareil_id) {
                Some(c) if c.cle_identite != a.cle_identite || c.cle_signature != a.cle_signature => {
                    pour_code.push(c.clone());
                    avert.push(Avertissement::ClesChangees { utilisateur_id: uid.into(), appareil_id: a.appareil_id });
                }
                Some(c) => {
                    pour_code.push(c.clone());
                    valides.push(c.clone());
                }
                None => {
                    let c = ContactAppareil {
                        utilisateur_id: uid.into(),
                        appareil_id: a.appareil_id.clone(),
                        cle_identite: a.cle_identite,
                        cle_signature: a.cle_signature,
                        signature: a.signature,
                        vu_le: maintenant_ms(),
                    };
                    self.stock.avec(|o| o.enregistrer_contact(&c))?;
                    if deja_un_appareil {
                        avert.push(Avertissement::NouvelAppareil { utilisateur_id: uid.into(), appareil_id: a.appareil_id });
                    }
                    pour_code.push(c.clone());
                    valides.push(c);
                }
            }
        }
        Ok(Annuaire { utilisables: valides, pour_code, avertissements: avert })
    }

    fn cles_de(c: &ContactAppareil) -> Res<ClesAppareil> {
        e2e::verifier_appareil(&AppareilPublic {
            appareil_id: c.appareil_id.clone(),
            cle_identite: c.cle_identite.clone(),
            cle_signature: c.cle_signature.clone(),
            signature: c.signature.clone(),
        })
    }

    /// Tes appareils enregistrés sur le serveur (pour pouvoir retirer un appareil perdu).
    pub async fn mes_appareils(&self) -> Res<Vec<AppareilPublic>> {
        let moi = self.moi.lock().await.id.clone();
        self.api.appareils_de(&moi).await
    }

    /// Retire un de tes appareils : il ne recevra plus rien. (Les messages déjà reçus restent lisibles sur lui.)
    pub async fn retirer_appareil(&self, appareil_id: &str) -> Res<()> {
        self.api.supprimer_appareil(appareil_id).await
    }

    // ───────────────────────── Envoi ─────────────────────────

    /// Chiffre `clair` pour UN appareil (en ouvrant une session si besoin) ; l'état est écrit sur disque avant l'envoi.
    async fn chiffrer_pour(&self, id: &Identite, c: &ContactAppareil, clair: &[u8]) -> Res<MpPourAppareil> {
        let cles = Self::cles_de(c)?;
        let sessions = self.stock.avec(|o| o.sessions_de(&c.utilisateur_id, &c.appareil_id))?;
        let mut session = match sessions.first() {
            Some((_, octets)) => e2e::session_depuis_octets(octets)?,
            None => {
                let rep = self
                    .api
                    .reclamer_cle(&ReclamerCle { utilisateur_id: c.utilisateur_id.clone(), appareil_id: c.appareil_id.clone() })
                    .await?;
                // Le serveur doit nous donner EXACTEMENT l'appareil qu'on connaît, avec une clé signée par lui.
                if rep.appareil.appareil_id != c.appareil_id
                    || rep.appareil.cle_identite != c.cle_identite
                    || rep.appareil.cle_signature != c.cle_signature
                {
                    return Err(Erreur::Securite("le serveur a donné les clés d'un autre appareil".into()));
                }
                let otk: Curve25519PublicKey = e2e::verifier_cle_unique(&c.appareil_id, &cles, &rep.cle, rep.secours)?;
                id.session_sortante(&cles, otk)?
            }
        };
        let (genre, corps) = e2e::chiffrer(&mut session, clair)?;
        self.stock.avec(|o| {
            o.sauver_session(&c.utilisateur_id, &c.appareil_id, &session.session_id(), &e2e::session_vers_octets(&session)?, maintenant_ms())
        })?;
        Ok(MpPourAppareil { appareil_id: c.appareil_id.clone(), genre, corps })
    }

    /// Vérifie un texte de message privé. `peut_etre_vide` : un fichier peut partir sans texte.
    fn texte_valide(texte: &str, peut_etre_vide: bool) -> Res<String> {
        let texte = texte.trim_end().to_string();
        if texte.trim().is_empty() && !peut_etre_vide {
            return Err(Erreur::Invalide("Le message est vide.".into()));
        }
        if texte.chars().count() > limites::MESSAGE_MAX {
            return Err(Erreur::Invalide(format!("Message trop long ({} caractères au maximum).", limites::MESSAGE_MAX)));
        }
        if !texte_propre(&texte, true) {
            return Err(Erreur::Invalide("Le message contient des caractères interdits.".into()));
        }
        Ok(texte)
    }

    /// Envoie un message privé chiffré à `destinataire` (et une copie chiffrée à tes autres appareils).
    pub async fn envoyer_mp(&self, destinataire: &str, texte: &str) -> Res<(MessagePrive, Vec<Avertissement>)> {
        self.envoyer_mp_ttl(destinataire, texte, None).await
    }

    /// Comme `envoyer_mp`, avec une durée de vie en secondes (message éphémère : il s'efface chez les deux personnes).
    pub async fn envoyer_mp_ttl(&self, destinataire: &str, texte: &str, ttl: Option<u32>) -> Res<(MessagePrive, Vec<Avertissement>)> {
        let texte = Self::texte_valide(texte, false)?;
        self.envoyer_contenu(destinataire, texte, None, ttl).await
    }

    /// Envoie un fichier (ou un message vocal) avec, si on veut, un texte. Le fichier est chiffré ICI avec une clé
    /// aléatoire avant de partir : le serveur ne reçoit que des octets illisibles, la clé voyage dans le message privé.
    pub async fn envoyer_mp_fichier(&self, destinataire: &str, texte: &str, fichier: FichierAJoindre) -> Res<(MessagePrive, Vec<Avertissement>)> {
        self.envoyer_mp_fichier_ttl(destinataire, texte, fichier, None).await
    }

    pub async fn envoyer_mp_fichier_ttl(&self, destinataire: &str, texte: &str, fichier: FichierAJoindre, ttl: Option<u32>) -> Res<(MessagePrive, Vec<Avertissement>)> {
        let texte = Self::texte_valide(texte, true)?;
        if fichier.octets.is_empty() {
            return Err(Erreur::Invalide("Le fichier est vide.".into()));
        }
        if fichier.octets.len() as u64 > PIECE_MAX_OCTETS {
            return Err(Erreur::Invalide("Ce fichier est trop gros.".into()));
        }
        self.envoyer_contenu(destinataire, texte, Some(fichier), ttl).await
    }

    async fn envoyer_contenu(&self, destinataire: &str, texte: String, fichier: Option<FichierAJoindre>, ttl: Option<u32>) -> Res<(MessagePrive, Vec<Avertissement>)> {
        if ttl.is_some_and(|t| !(e2e::TTL_MIN_S..=e2e::TTL_MAX_S).contains(&t)) {
            return Err(Erreur::Invalide("Durée des messages éphémères : de 1 minute à 30 jours.".into()));
        }
        let dest = id_sur(destinataire)?.to_string();
        let moi_id = self.moi.lock().await.id.clone();
        if dest == moi_id {
            return Err(Erreur::Invalide("Écris à quelqu'un d'autre : les notes à soi-même ne sont pas encore possibles.".into()));
        }

        let id = self.identite.lock().await;
        let mon_public = id.public();
        let Annuaire { utilisables: cibles, avertissements: mut avert, .. } = self.actualiser_contacts(&dest, None).await?;
        if cibles.is_empty() {
            return Err(Erreur::Invalide("Cette personne n'a pas encore activé les messages privés chiffrés (elle doit ouvrir l'application une fois).".into()));
        }
        let mes = self.actualiser_contacts(&moi_id, Some(&mon_public)).await?;
        avert.extend(mes.avertissements);
        let autres: Vec<ContactAppareil> = mes.utilisables.into_iter().filter(|c| c.appareil_id != mon_public.appareil_id).collect();

        // Le fichier : chiffré, déposé chez le serveur, puis décrit dans le message (clé comprise).
        let mut secret: Option<PieceMp> = None;
        if let Some(f) = &fichier {
            secret = Some(self.deposer_fichier(&dest, f).await?);
        }

        let t = maintenant_ms();
        let mid = hex_aleatoire(16)?;
        let env = Enveloppe { v: 1, id: mid.clone(), de: moi_id.clone(), a: dest.clone(), texte: texte.clone(), t, piece: secret.clone(), sup: None, ttl };
        let appareil = match self.expedier(&id, &env, &dest, &moi_id, cibles, autres).await {
            Ok((avert2, appareil)) => {
                avert.extend(avert2);
                appareil
            }
            Err(e) => {
                if let Some(p) = &secret {
                    let _ = self.api.supprimer_fichier_mp(&p.id).await; // le message n'est pas parti : on ne laisse rien chez le serveur
                }
                return Err(e);
            }
        };
        let expire_le = ttl.map(|s| t + i64::from(s) * 1000);
        let m = MessagePrive { id: mid, conversation: dest, de_moi: true, appareil, cree_le: t, texte, piece: secret.as_ref().map(PieceVue::from), secret, expire_le };
        self.stock.avec(|o| o.ajouter_message(&m))?;
        if let (Some(f), Some(_)) = (&fichier, &m.secret) {
            // Ce qu'on vient d'envoyer reste lisible sur cet appareil, même quand le serveur aura oublié le fichier.
            self.stock.avec(|o| o.garder_fichier_local(&m.conversation, &m.id, &f.octets))?;
        }
        Ok((m, avert))
    }

    /// Chiffre un fichier avec une clé neuve et le dépose chez le serveur.
    async fn deposer_fichier(&self, dest: &str, f: &FichierAJoindre) -> Res<PieceMp> {
        let mut cle = [0u8; 32];
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut cle).map_err(|e| Erreur::Chiffrement(e.to_string()))?;
        getrandom::fill(&mut nonce).map_err(|e| Erreur::Chiffrement(e.to_string()))?;
        let chiffre = XChaCha20Poly1305::new(Key::from_slice(&cle))
            .encrypt(XNonce::from_slice(&nonce), Payload { msg: &f.octets, aad: PIECE_AAD })
            .map_err(|_| Erreur::Chiffrement("échec du chiffrement du fichier".into()))?;
        let id = self.api.envoyer_fichier_mp(dest, chiffre).await?;
        let b64 = base64::engine::general_purpose::STANDARD;
        Ok(PieceMp {
            id,
            nom: e2e::nom_de_piece(&f.nom),
            genre: e2e::genre_retenu(&f.genre).to_string(),
            taille: f.octets.len() as u64,
            cle: b64.encode(cle),
            nonce: b64.encode(nonce),
            duree_ms: f.duree_ms.map(|d| d.min(3_600_000)),
        })
    }

    /// Le contenu d'un fichier joint : d'abord sur cet appareil, sinon chez le serveur (déchiffré, vérifié, puis gardé).
    /// Renvoie (type sûr à afficher, nom, octets).
    pub async fn lire_piece(&self, avec: &str, message: &str) -> Res<(String, String, Vec<u8>)> {
        let conv = id_sur(avec)?.to_string();
        let piece = self
            .stock
            .avec(|o| o.piece_de(&conv, message))?
            .ok_or_else(|| Erreur::Invalide("Ce message n'a pas de fichier.".into()))?;
        let octets = match self.stock.avec(|o| o.fichier_local(&conv, message))? {
            Some(o) => o,
            None => {
                let chiffre = self.api.telecharger_fichier_mp(&piece.id, (PIECE_MAX_OCTETS + 1024) as usize).await.map_err(|e| match e {
                    Erreur::Serveur { statut: 404, .. } => Erreur::Invalide("Ce fichier n'est plus chez le serveur (il est effacé après un certain temps).".into()),
                    autre => autre,
                })?;
                let b64 = base64::engine::general_purpose::STANDARD;
                let cle = b64.decode(&piece.cle).map_err(|_| Erreur::Chiffrement("clé de fichier invalide".into()))?;
                let nonce = b64.decode(&piece.nonce).map_err(|_| Erreur::Chiffrement("nonce de fichier invalide".into()))?;
                if cle.len() != 32 || nonce.len() != 24 {
                    return Err(Erreur::Chiffrement("clé de fichier invalide".into()));
                }
                let clair = XChaCha20Poly1305::new(Key::from_slice(&cle))
                    .decrypt(XNonce::from_slice(&nonce), Payload { msg: &chiffre, aad: PIECE_AAD })
                    .map_err(|_| Erreur::Securite("le fichier a été modifié ou ne correspond pas au message".into()))?;
                if clair.len() as u64 != piece.taille {
                    return Err(Erreur::Securite("le fichier n'a pas la taille annoncée".into()));
                }
                self.stock.avec(|o| o.garder_fichier_local(&conv, message, &clair))?;
                clair
            }
        };
        // Une image est reconnue d'après ses octets, jamais d'après ce que l'expéditeur annonce.
        let genre = if piece.genre.starts_with("image/") {
            e2e::detecter_image(&octets).unwrap_or("application/octet-stream").to_string()
        } else {
            piece.genre.clone()
        };
        Ok((genre, piece.nom, octets))
    }

    /// Supprime un de TES messages, ici et chez l'autre personne (et sur tes autres appareils).
    pub async fn supprimer_mp(&self, avec: &str, message: &str) -> Res<()> {
        let dest = id_sur(avec)?.to_string();
        id_sur(message)?;
        match self.stock.avec(|o| o.message_de_moi(&dest, message))? {
            Some(true) => {}
            Some(false) => return Err(Erreur::Invalide("Tu peux supprimer seulement tes propres messages.".into())),
            None => return Err(Erreur::Invalide("Ce message n'existe plus.".into())),
        }
        let moi_id = self.moi.lock().await.id.clone();
        let id = self.identite.lock().await;
        let mon_public = id.public();
        let Annuaire { utilisables: cibles, .. } = self.actualiser_contacts(&dest, None).await?;
        if cibles.is_empty() {
            return Err(Erreur::Invalide("Cette personne n'est pas joignable en chiffré pour l'instant : réessaie plus tard.".into()));
        }
        let mes = self.actualiser_contacts(&moi_id, Some(&mon_public)).await?;
        let autres: Vec<ContactAppareil> = mes.utilisables.into_iter().filter(|c| c.appareil_id != mon_public.appareil_id).collect();
        let env = Enveloppe { v: 1, id: hex_aleatoire(16)?, de: moi_id.clone(), a: dest.clone(), texte: String::new(), t: maintenant_ms(), piece: None, sup: Some(message.to_string()), ttl: None };
        self.expedier(&id, &env, &dest, &moi_id, cibles, autres).await?;
        drop(id);
        let s = self.stock.avec(|o| o.supprimer_message(&dest, message, true, maintenant_ms()))?;
        if let Suppression::Faite(Some(p)) = s {
            let _ = self.api.supprimer_fichier_mp(&p.id).await; // le fichier chiffré disparaît aussi du serveur
        }
        Ok(())
    }

    /// Cherche dans les messages privés déjà déchiffrés sur cet appareil.
    pub fn chercher_mp(&self, requete: &str, avec: Option<&str>, depuis: i64, limite: u32) -> Res<Vec<MessagePrive>> {
        let mots: Vec<String> = simplifier(requete).split_whitespace().map(str::to_string).collect();
        if mots.is_empty() {
            return Ok(vec![]);
        }
        if let Some(a) = avec {
            id_sur(a)?;
        }
        self.stock.avec(|o| o.chercher(&mots, avec, depuis, limite.clamp(1, 200) as usize))
    }

    /// Chiffre l'enveloppe pour chaque appareil, écrit l'état sur disque, puis envoie.
    async fn expedier(
        &self,
        id: &Identite,
        env: &Enveloppe,
        dest: &str,
        moi_id: &str,
        cibles: Vec<ContactAppareil>,
        autres: Vec<ContactAppareil>,
    ) -> Res<(Vec<Avertissement>, String)> {
        env.verifier()?;
        let mon_appareil = id.appareil_id().to_string();
        let clair = serde_json::to_vec(env)?;
        let mut avert = vec![];

        let mut pour_lui = vec![];
        for c in &cibles {
            pour_lui.push(self.chiffrer_pour(id, c, &clair).await?);
        }
        let mut pour_moi = vec![];
        let mut echec_copie = None;
        for c in &autres {
            match self.chiffrer_pour(id, c, &clair).await {
                Ok(m) => pour_moi.push(m),
                Err(e) => echec_copie = Some(e.to_string()),
            }
        }

        self.api.envoyer_mp(&EnvoyerMp { a_utilisateur: dest.to_string(), de_appareil: mon_appareil.clone(), messages: pour_lui }).await?;
        if !pour_moi.is_empty() {
            if let Err(e) = self
                .api
                .envoyer_mp(&EnvoyerMp { a_utilisateur: moi_id.to_string(), de_appareil: mon_appareil.clone(), messages: pour_moi })
                .await
            {
                echec_copie = Some(e.to_string());
            }
        }
        if let Some(raison) = echec_copie {
            avert.push(Avertissement::CopieNonEnvoyee { raison });
        }
        Ok((avert, mon_appareil))
    }

    /// POUR LES TESTS SEULEMENT : envoie une enveloppe fabriquée (mauvais expéditeur, mauvais destinataire…).
    #[cfg(feature = "bancs-essai")]
    pub async fn envoyer_enveloppe_truquee(&self, dest: &str, env: &Enveloppe) -> Res<()> {
        let moi_id = self.moi.lock().await.id.clone();
        let id = self.identite.lock().await;
        let Annuaire { utilisables, .. } = self.actualiser_contacts(dest, None).await?;
        self.expedier(&id, env, dest, &moi_id, utilisables, vec![]).await.map(|_| ())
    }

    // ───────────────────────── Réception ─────────────────────────

    /// Va chercher les messages privés en attente, les déchiffre, les range, et prévient le serveur de les effacer.
    pub async fn relever_mp(&self) -> Res<ResultatReleve> {
        let mut id = self.identite.lock().await;
        let moi_id = self.moi.lock().await.id.clone();
        let mon_appareil = id.appareil_id().to_string();
        let mut nouveaux = vec![];
        let mut supprimes = vec![];
        let mut avertissements = vec![];
        let mut a_acquitter: Vec<String> = vec![];

        for _page in 0..20 {
            let lot = self.api.boite_mp(&mon_appareil, 100).await?;
            if lot.is_empty() {
                break;
            }
            let taille = lot.len();
            let mut ids_lot = vec![];
            for m in lot {
                ids_lot.push(m.id.clone());
                if self.stock.avec(|o| o.deja_vu(&m.id))? {
                    continue;
                }
                match self.traiter_recu(&mut id, &moi_id, &m, &mut avertissements).await {
                    Ok(Some(Recu::Message(msg))) => nouveaux.push(*msg),
                    Ok(Some(Recu::Suppression { conversation, cible, .. })) => supprimes.push(MessageEfface { conversation, id: cible }),
                    Ok(None) => {}
                    Err(Erreur::Stockage(e)) => return Err(Erreur::Stockage(e)),
                    Err(e) => {
                        avertissements.push(Avertissement::MessageIllisible {
                            de_utilisateur: m.de_utilisateur.clone(),
                            de_appareil: m.de_appareil.clone(),
                            raison: e.to_string(),
                        });
                        self.stock.avec(|o| o.marquer_vu(&m.id, maintenant_ms()))?;
                    }
                }
            }
            // On efface sur le serveur au fur et à mesure : la boîte suivante repart du début.
            self.api.accuser_mp(&ids_lot).await?;
            a_acquitter.extend(ids_lot);
            if taille < 100 {
                break;
            }
        }
        drop(id);
        if !a_acquitter.is_empty() {
            // Des clés à usage unique ont pu être consommées par de nouveaux interlocuteurs.
            let _ = self.assurer_cles().await;
        }
        Ok(ResultatReleve { nouveaux, supprimes, avertissements })
    }

    async fn traiter_recu(&self, id: &mut Identite, moi_id: &str, m: &MpRecu, avert: &mut Vec<Avertissement>) -> Res<Option<Recu>> {
        id_sur(&m.de_utilisateur)?;
        id_sur(&m.de_appareil)?;
        // L'appareil expéditeur : connu, ou on rafraîchit l'annuaire une fois.
        let mut contact = self.stock.avec(|o| o.contact(&m.de_utilisateur, &m.de_appareil))?;
        if contact.is_none() {
            let mon_public = id.public();
            let a = self
                .actualiser_contacts(&m.de_utilisateur, if m.de_utilisateur == moi_id { Some(&mon_public) } else { None })
                .await?;
            avert.extend(a.avertissements);
            contact = self.stock.avec(|o| o.contact(&m.de_utilisateur, &m.de_appareil))?;
        }
        let contact = contact.ok_or_else(|| Erreur::Securite("expéditeur inconnu ou clés refusées".into()))?;
        let cles = Self::cles_de(&contact)?;
        let sessions = self
            .stock
            .avec(|o| o.sessions_de(&m.de_utilisateur, &m.de_appareil))?
            .into_iter()
            .map(|(_, b)| e2e::session_depuis_octets(&b))
            .collect::<Res<Vec<_>>>()?;
        let (session, clair) = id.dechiffrer(sessions, &cles, m.genre, &m.corps)?;

        // À partir d'ici le message a été DÉCHIFFRÉ : la session et les clés ont avancé, et l'expéditeur a
        // avancé de son côté. On écrit donc tout de suite l'état du chiffrement, même si le contenu se
        // révèle ensuite invalide (sinon les messages suivants de cette personne deviendraient illisibles).
        let t = maintenant_ms();
        let verdict = Self::lire_enveloppe(&clair, moi_id, m, t);
        let ecrit = self.stock.transaction(|o| {
            o.sauver_session(&m.de_utilisateur, &m.de_appareil, &session.session_id(), &e2e::session_vers_octets(&session)?, t)?;
            id.sauver(o)?;
            o.marquer_vu(&m.id, t)?;
            match &verdict {
                Ok(Recu::Message(msg)) if msg.expire_le.is_some_and(|e| e <= t) => Ok(Effet::Rien), // déjà échu : on ne le garde pas
                Ok(Recu::Message(msg)) => Ok(Effet::Message(o.ajouter_message(msg.as_ref())?)),
                Ok(Recu::Suppression { conversation, cible, de_moi }) => Ok(Effet::Suppression(o.supprimer_message(conversation, cible, *de_moi, t)?)),
                Err(_) => Ok(Effet::Rien),
            }
        });
        match ecrit {
            Ok(effet) => match (verdict, effet) {
                (Err(e), _) => Err(e),
                (Ok(Recu::Message(msg)), Effet::Message(true)) => Ok(Some(Recu::Message(msg))),
                // Une suppression n'est annoncée à l'écran que si elle a vraiment effacé quelque chose.
                (Ok(r @ Recu::Suppression { .. }), Effet::Suppression(Suppression::Faite(_))) => Ok(Some(r)),
                _ => Ok(None),
            },
            Err(e) => {
                // Le disque n'a pas suivi : on repart de ce qui y est réellement écrit.
                if let Ok(i) = Identite::charger_ou_creer(&self.stock, t) {
                    *id = i;
                }
                Err(e)
            }
        }
    }

    /// Contrôle le contenu d'un message déjà déchiffré : il doit être cohérent avec ce que Olm a authentifié.
    fn lire_enveloppe(clair: &[u8], moi_id: &str, m: &MpRecu, maintenant: i64) -> Res<Recu> {
        let env: Enveloppe = serde_json::from_slice(clair).map_err(|_| Erreur::Chiffrement("contenu du message invalide".into()))?;
        env.verifier()?;
        if env.de != m.de_utilisateur {
            return Err(Erreur::Securite("l'expéditeur annoncé ne correspond pas à celui qui a chiffré".into()));
        }
        let (conversation, de_moi) = if m.de_utilisateur == moi_id {
            if env.a == moi_id {
                return Err(Erreur::Chiffrement("conversation invalide".into()));
            }
            (env.a.clone(), true)
        } else {
            if env.a != moi_id {
                return Err(Erreur::Securite("ce message n'était pas destiné à ce compte".into()));
            }
            (m.de_utilisateur.clone(), false)
        };
        id_sur(&conversation)?;
        if let Some(cible) = env.sup {
            // `de_moi` : c'est moi (sur un autre appareil) qui demande l'effacement. Seul l'auteur du message peut le faire :
            // la vérification se fait au moment d'effacer, contre ce qui est enregistré.
            return Ok(Recu::Suppression { conversation, cible, de_moi });
        }
        let secret = env.piece;
        // Éphémère : l'échéance se compte depuis l'envoi, sans jamais dépasser « maintenant + durée » (une date d'envoi truquée ne prolonge rien).
        let expire_le = env.ttl.map(|s| env.t.min(maintenant) + i64::from(s) * 1000);
        Ok(Recu::Message(Box::new(MessagePrive {
            id: env.id,
            conversation,
            de_moi,
            appareil: m.de_appareil.clone(),
            cree_le: env.t,
            texte: env.texte,
            piece: secret.as_ref().map(PieceVue::from),
            secret,
            expire_le,
        })))
    }

    // ───────────────────────── Messages éphémères ─────────────────────────

    /// Efface les messages éphémères arrivés à échéance (et retire leur fichier du serveur). Renvoie ce qui a disparu.
    pub async fn purger_ephemeres(&self) -> Res<Vec<MessageEfface>> {
        self.purger_ephemeres_a(maintenant_ms()).await
    }

    /// Pareil, à une heure donnée (pour les tests, qui ne veulent pas attendre une minute).
    #[doc(hidden)]
    pub async fn purger_ephemeres_a(&self, maintenant: i64) -> Res<Vec<MessageEfface>> {
        let faits = self.stock.avec(|o| o.purger_expires(maintenant))?;
        let mut sortie = Vec::with_capacity(faits.len());
        for (conversation, id, piece) in faits {
            if let Some(p) = piece {
                let _ = self.api.supprimer_fichier_mp(&p.id).await; // au mieux : le serveur oublie de toute façon les vieux fichiers
            }
            sortie.push(MessageEfface { conversation, id });
        }
        Ok(sortie)
    }

    // ───────────────────────── Lecture locale ─────────────────────────

    pub fn conversation(&self, avec: &str, limite: u32) -> Res<Vec<MessagePrive>> {
        let a = id_sur(avec)?;
        // Un message échu ne s'affiche jamais, même si la purge régulière n'est pas encore passée.
        let maintenant = maintenant_ms();
        Ok(self.stock.avec(|o| o.conversation(a, limite))?.into_iter().filter(|m| m.expire_le.is_none_or(|e| e > maintenant)).collect())
    }

    /// Tous les messages d'une conversation, du plus ancien au plus récent, sans ceux qui se sont déjà effacés.
    pub fn conversation_toute(&self, avec: &str) -> Res<Vec<MessagePrive>> {
        let maintenant = maintenant_ms();
        Ok(self.conversation_complete(avec)?.into_iter().filter(|m| m.expire_le.is_none_or(|e| e > maintenant)).collect())
    }

    pub fn conversations(&self) -> Res<Vec<String>> {
        self.stock.avec(|o| o.conversations())
    }

    /// TOUS les messages privés d'une conversation (pour l'export des données), du plus ancien au plus récent.
    pub fn conversation_complete(&self, avec: &str) -> Res<Vec<MessagePrive>> {
        let a = id_sur(avec)?;
        self.stock.avec(|o| o.conversation_complete(a))
    }

    // ───────────────────────── Code de sécurité ─────────────────────────

    async fn calcul_code(&self, avec: &str) -> Res<(String, usize, usize)> {
        let moi_id = self.moi.lock().await.id.clone();
        let mon_public = self.identite.lock().await.public();
        let lui = self.actualiser_contacts(avec, None).await?.pour_code;
        let moi = self.actualiser_contacts(&moi_id, Some(&mon_public)).await?.pour_code;
        let vers = |v: &[ContactAppareil]| -> Vec<(String, String, String)> {
            v.iter().map(|c| (c.appareil_id.clone(), c.cle_identite.clone(), c.cle_signature.clone())).collect()
        };
        let (l, m) = (vers(&lui), vers(&moi));
        let (cl, cm) = (connus(&l), connus(&m));
        Ok((e2e::code_securite((&moi_id, &cm), (avec, &cl)), m.len(), l.len()))
    }

    pub async fn code_securite(&self, avec: &str) -> Res<CodeSecurite> {
        let avec = id_sur(avec)?;
        let (code, nm, nl) = self.calcul_code(avec).await?;
        let verifie = self.stock.avec(|o| o.verification(avec))?.as_deref() == Some(code.as_str());
        Ok(CodeSecurite { code, verifie, nb_appareils_moi: nm, nb_appareils_lui: nl })
    }

    /// À appeler quand la personne confirme avoir comparé le code. `code_vu` doit être celui affiché :
    /// si les clés ont changé entre-temps, on refuse de valider un code périmé.
    pub async fn marquer_verifie(&self, avec: &str, code_vu: &str) -> Res<()> {
        let avec = id_sur(avec)?;
        let (code, _, _) = self.calcul_code(avec).await?;
        if code != code_vu {
            return Err(Erreur::Securite("le code a changé depuis son affichage : compare à nouveau".into()));
        }
        self.stock.avec(|o| o.definir_verification(avec, Some(&code)))
    }
}
