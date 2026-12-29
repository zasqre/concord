//! Les commandes que l'interface peut demander au cœur. Aucune dépendance à Tauri : l'application
//! Tauri n'est qu'un fil qui relie `executer` à la fenêtre ; un petit pont de test relie les mêmes
//! commandes à un navigateur ordinaire.
//!
//! Ce que l'interface ne voit JAMAIS : le jeton de session, les clés de chiffrement, le mot de passe
//! après l'envoi. Elle ne reçoit que des résultats.

use crate::adresse::Adresse;
use crate::api::{Api, GenreImage};
use crate::client::{maintenant_ms, Client};
use crate::erreur::{Erreur, Res};
use crate::stockage::Coffre;
use crate::ws::{self, EvtFlux};
use base64::Engine;
use concord_protocole::{CommandeWs, Evenement, Inscription};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex};
use tokio::task::JoinHandle;

/// Comment envoyer un événement à l'interface (Tauri : `emit`; pont de test : flux d'événements).
pub type Emetteur = Arc<dyn Fn(&str, Value) + Send + Sync>;

/// Erreur renvoyée à l'interface : un texte lisible, plus de quoi réagir proprement.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct ErreurCommande {
    pub message: String,
    /// `reseau`, `serveur`, `invalide`, `chiffrement`, `stockage`, `securite`, `non_connecte`
    pub genre: &'static str,
    pub statut: Option<u16>,
    pub code: Option<String>,
    pub reessayer_dans: Option<u64>,
}

impl From<Erreur> for ErreurCommande {
    fn from(e: Erreur) -> Self {
        let message = e.to_string();
        match e {
            Erreur::Reseau(_) => ErreurCommande { message, genre: "reseau", statut: None, code: None, reessayer_dans: None },
            Erreur::Serveur { statut, code, reessayer_dans, .. } => {
                ErreurCommande { message, genre: "serveur", statut: Some(statut), code: Some(code), reessayer_dans }
            }
            Erreur::Invalide(_) => ErreurCommande { message, genre: "invalide", statut: None, code: None, reessayer_dans: None },
            Erreur::Chiffrement(_) => ErreurCommande { message, genre: "chiffrement", statut: None, code: None, reessayer_dans: None },
            Erreur::Stockage(_) => ErreurCommande { message, genre: "stockage", statut: None, code: None, reessayer_dans: None },
            Erreur::Securite(_) => ErreurCommande { message, genre: "securite", statut: None, code: None, reessayer_dans: None },
            Erreur::NonConnecte => ErreurCommande { message, genre: "non_connecte", statut: None, code: None, reessayer_dans: None },
        }
    }
}

/// Taille maximale d'un fichier échangé avec le serveur (le serveur a sa propre limite, plus basse).
const FICHIER_ENVOI_MAX: usize = 64 * 1024 * 1024;
/// Plus que la plus grosse image acceptée par le serveur (la bannière : 2 Mio) : on refuse avant d'envoyer.
const IMAGE_ENVOI_MAX: usize = 2 * 1024 * 1024 + 64 * 1024;

struct Connecte {
    client: Arc<Client>,
    commandes_ws: mpsc::Sender<CommandeWs>,
    tache: JoinHandle<()>,
}

impl Drop for Connecte {
    fn drop(&mut self) {
        self.tache.abort();
    }
}

pub struct Appli {
    dossier: PathBuf,
    coffre: Arc<dyn Coffre>,
    emetteur: Emetteur,
    etat: Mutex<Option<Connecte>>,
    /// Où enregistrer les fichiers reçus et les exports de données. Choisi par l'application (jamais par la page web).
    telechargements: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsInfo {
    adresse: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsInscription {
    adresse: String,
    pseudo: String,
    mot_de_passe: String,
    #[serde(default)]
    code_invitation: Option<String>,
    /// Version de la politique de confidentialité que la personne a lue et acceptée.
    politique_acceptee: u32,
    age_confirme: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsRecuperation {
    adresse: String,
    pseudo: String,
    code_secours: String,
    nouveau_mot_de_passe: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsFichierEnvoi {
    salon: String,
    nom: String,
    /// Contenu du fichier en base64 (la page web ne sait pas passer d'octets bruts au cœur).
    donnees: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsFichierEnregistrer {
    id: String,
    nom: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsConnexion {
    adresse: String,
    pseudo: String,
    mot_de_passe: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsApi {
    methode: String,
    chemin: String,
    #[serde(default)]
    corps: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsMpEnvoi {
    a: String,
    texte: String,
    /// Message éphémère : durée de vie en secondes.
    #[serde(default)]
    ttl: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsMpFichier {
    a: String,
    #[serde(default)]
    texte: String,
    nom: String,
    genre: String,
    /// Contenu du fichier en base64.
    donnees: String,
    /// Durée d'un message vocal, en millisecondes.
    #[serde(default)]
    duree_ms: Option<u32>,
    #[serde(default)]
    ttl: Option<u32>,
}

/// Garder un fichier fabriqué par la page (un enregistrement d'appel, un export de messages) dans « Téléchargements ».
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsEnregistrerLocal {
    nom: String,
    donnees: String,
}

/// Taille maximale d'un fichier gardé ainsi (un enregistrement d'une ou deux heures reste bien en dessous).
const LOCAL_MAX_OCTETS: usize = 200 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsMpMessage {
    avec: String,
    message: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsMpChercher {
    requete: String,
    #[serde(default)]
    avec: Option<String>,
    #[serde(default)]
    depuis: Option<i64>,
    #[serde(default)]
    limite: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsAvec {
    avec: String,
    #[serde(default)]
    limite: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsVerif {
    avec: String,
    code: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsNom {
    nom: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsNomValeur {
    nom: String,
    valeur: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsUrl {
    url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsId {
    id: String,
}

#[derive(Deserialize)]
struct ArgsImage {
    genre: GenreImage,
    /// Pour `lire` : la personne ou la communauté. Pour `envoyer`/`retirer` : la communauté (icône), sinon rien.
    #[serde(default)]
    id: Option<String>,
    /// `envoyer` seulement : le contenu en base64.
    #[serde(default)]
    donnees: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgsEmoji {
    communaute: String,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    nom: Option<String>,
    #[serde(default)]
    donnees: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct SessionEnregistree {
    adresse: String,
    utilisateur_id: String,
    pseudo: String,
}

fn args<T: for<'de> Deserialize<'de>>(v: Value) -> Res<T> {
    serde_json::from_value(v).map_err(|e| Erreur::Invalide(format!("arguments invalides : {e}")))
}

/// Chemins que l'interface ne peut pas appeler directement : ils passent par une commande qui s'occupe
/// du chiffrement ou de la session (sinon on risquerait d'effacer des messages non lus, ou de perdre le jeton).
fn chemin_reserve(chemin: &str) -> bool {
    let c = chemin.split('?').next().unwrap_or("");
    c == "/inscription"
        || c == "/connexion"
        || c == "/deconnexion"
        || c.starts_with("/compte/")
        || c == "/moi/export"
        || c.starts_with("/fichiers/")
        || c == "/moi/avatar"
        || c == "/moi/banniere"
        || (c.starts_with("/utilisateurs/") && (c.ends_with("/avatar") || c.ends_with("/banniere")))
        || (c.starts_with("/communautes/") && c.ends_with("/icone"))
        || (c.starts_with("/salons/") && c.ends_with("/fichiers"))
        || c.starts_with("/mp/")
        || c == "/ws"
        || (c.starts_with("/utilisateurs/") && c.ends_with("/appareils"))
}

impl Appli {
    pub fn nouvelle(dossier: PathBuf, coffre: Arc<dyn Coffre>, emetteur: Emetteur) -> Appli {
        Appli { dossier, coffre, emetteur, etat: Mutex::new(None), telechargements: None }
    }

    /// Indique le dossier « Téléchargements » de la personne (pour les fichiers reçus et l'export de ses données).
    pub fn avec_telechargements(mut self, dossier: PathBuf) -> Appli {
        self.telechargements = Some(dossier);
        self
    }

    fn dossier_telechargements(&self) -> Res<&PathBuf> {
        self.telechargements.as_ref().ok_or_else(|| Erreur::Invalide("Dossier de téléchargements inconnu sur cet appareil.".into()))
    }

    fn fichier_session(&self) -> PathBuf {
        self.dossier.join("session.json")
    }

    fn lire_session(&self) -> Option<SessionEnregistree> {
        let b = std::fs::read(self.fichier_session()).ok()?;
        serde_json::from_slice(&b).ok()
    }

    fn ecrire_session(&self, s: Option<&SessionEnregistree>) {
        let f = self.fichier_session();
        match s {
            Some(s) => {
                let _ = std::fs::create_dir_all(&self.dossier);
                if let Ok(b) = serde_json::to_vec(s) {
                    let _ = std::fs::write(&f, b);
                }
            }
            None => {
                let _ = std::fs::remove_file(&f);
            }
        }
    }

    /// Le point d'entrée unique : `commande` + `args` JSON → résultat JSON.
    pub async fn executer(&self, commande: &str, a: Value) -> Result<Value, ErreurCommande> {
        self.executer_interne(commande, a).await.map_err(ErreurCommande::from)
    }

    async fn client(&self) -> Res<(Arc<Client>, mpsc::Sender<CommandeWs>)> {
        let g = self.etat.lock().await;
        let c = g.as_ref().ok_or(Erreur::NonConnecte)?;
        Ok((c.client.clone(), c.commandes_ws.clone()))
    }

    async fn executer_interne(&self, commande: &str, a: Value) -> Res<Value> {
        match commande {
            "info_serveur" => {
                let a: ArgsInfo = args(a)?;
                let api = Api::nouveau(Adresse::analyser(&a.adresse)?)?;
                Ok(serde_json::to_value(api.info().await?)?)
            }
            "session_enregistree" => Ok(match self.lire_session() {
                Some(s) => json!({"adresse": s.adresse, "utilisateur_id": s.utilisateur_id, "pseudo": s.pseudo}),
                None => Value::Null,
            }),
            "politique" => {
                // Lisible avant même de s'inscrire.
                let a: ArgsInfo = args(a)?;
                let api = Api::nouveau(Adresse::analyser(&a.adresse)?)?;
                Ok(serde_json::to_value(api.politique().await?)?)
            }
            "inscrire" => {
                let a: ArgsInscription = args(a)?;
                let (c, code) = Client::inscrire_avec_code(
                    &a.adresse,
                    &self.dossier,
                    self.coffre.as_ref(),
                    Inscription {
                        pseudo: a.pseudo,
                        mot_de_passe: a.mot_de_passe,
                        code_invitation: a.code_invitation.filter(|c| !c.trim().is_empty()),
                        politique_acceptee: Some(a.politique_acceptee),
                        age_confirme: a.age_confirme,
                    },
                )
                .await?;
                self.ouvrir_session(c, &a.adresse, code).await
            }
            "connecter" => {
                let a: ArgsConnexion = args(a)?;
                let c = Client::connecter(&a.adresse, &self.dossier, self.coffre.as_ref(), &a.pseudo, &a.mot_de_passe).await?;
                self.ouvrir_session(c, &a.adresse, None).await
            }
            "recuperer" => {
                let a: ArgsRecuperation = args(a)?;
                let (c, code) = Client::recuperer(
                    &a.adresse,
                    &self.dossier,
                    self.coffre.as_ref(),
                    &a.pseudo,
                    &a.code_secours,
                    &a.nouveau_mot_de_passe,
                )
                .await?;
                self.ouvrir_session(c, &a.adresse, code).await
            }
            "reprendre" => {
                let s = self.lire_session().ok_or(Erreur::NonConnecte)?;
                let c = match Client::reprendre(&s.adresse, &self.dossier, self.coffre.as_ref(), &s.utilisateur_id).await {
                    Ok(c) => c,
                    Err(e) => {
                        // Session expirée ou refusée : on l'oublie, la personne se reconnectera.
                        if matches!(e.statut(), Some(401)) || matches!(e, Erreur::NonConnecte) {
                            self.ecrire_session(None);
                        }
                        return Err(e);
                    }
                };
                self.ouvrir_session(c, &s.adresse, None).await
            }
            "deconnecter" => {
                let pris = self.etat.lock().await.take();
                if let Some(c) = pris {
                    let _ = c.client.deconnecter().await;
                }
                self.ecrire_session(None);
                Ok(Value::Null)
            }
            "moi" => {
                let (c, _) = self.client().await?;
                Ok(serde_json::to_value(c.moi().await)?)
            }
            "api" => {
                let a: ArgsApi = args(a)?;
                let (c, _) = self.client().await?;
                let methode = match a.methode.to_ascii_uppercase().as_str() {
                    "GET" => Method::GET,
                    "POST" => Method::POST,
                    "PUT" => Method::PUT,
                    "PATCH" => Method::PATCH,
                    "DELETE" => Method::DELETE,
                    _ => return Err(Erreur::Invalide("Méthode non permise.".into())),
                };
                if chemin_reserve(&a.chemin) {
                    return Err(Erreur::Invalide("Ce chemin passe par une commande dédiée.".into()));
                }
                let suppression = methode == Method::POST && a.chemin.split('?').next() == Some("/moi/suppression");
                let rep = c.api().appeler(methode, &a.chemin, a.corps.as_ref()).await?;
                if suppression {
                    // Le compte n'existe plus : on efface aussi, sur cet appareil, les clés et l'historique chiffrés.
                    self.oublier_compte(&c).await;
                }
                Ok(rep)
            }
            "fichier_envoyer" => {
                let a: ArgsFichierEnvoi = args(a)?;
                let (c, _) = self.client().await?;
                let octets = base64::engine::general_purpose::STANDARD
                    .decode(a.donnees.as_bytes())
                    .map_err(|_| Erreur::Invalide("Fichier illisible.".into()))?;
                if octets.len() > FICHIER_ENVOI_MAX {
                    return Err(Erreur::Invalide("Ce fichier est trop gros.".into()));
                }
                Ok(serde_json::to_value(c.api().envoyer_fichier(&a.salon, &a.nom, octets).await?)?)
            }
            "fichier_telecharger" => {
                // Pour AFFICHER (images) : la page reçoit le contenu en base64, jamais un chemin du disque.
                let a: ArgsId = args(a)?;
                let (c, _) = self.client().await?;
                let (genre, octets) = c.api().telecharger_fichier(&a.id, FICHIER_ENVOI_MAX).await?;
                Ok(json!({"genre": genre, "donnees": base64::engine::general_purpose::STANDARD.encode(octets)}))
            }
            "image_envoyer" => {
                let a: ArgsImage = args(a)?;
                let (c, _) = self.client().await?;
                let octets = base64::engine::general_purpose::STANDARD
                    .decode(a.donnees.unwrap_or_default().as_bytes())
                    .map_err(|_| Erreur::Invalide("Image illisible.".into()))?;
                if octets.is_empty() || octets.len() > IMAGE_ENVOI_MAX {
                    return Err(Erreur::Invalide("Cette image est vide ou trop grosse.".into()));
                }
                c.api().envoyer_image(a.genre, a.id.as_deref(), octets).await
            }
            "image_retirer" => {
                let a: ArgsImage = args(a)?;
                let (c, _) = self.client().await?;
                c.api().retirer_image(a.genre, a.id.as_deref()).await?;
                Ok(Value::Null)
            }
            "image_lire" => {
                // Pour AFFICHER : la page reçoit le contenu en base64 et le garde en mémoire (clé = identifiant + version).
                let a: ArgsImage = args(a)?;
                let id = a.id.ok_or_else(|| Erreur::Invalide("Il faut dire de qui est l'image.".into()))?;
                let (c, _) = self.client().await?;
                let (genre, octets) = c.api().lire_image(a.genre, &id).await?;
                Ok(json!({"genre": genre, "donnees": base64::engine::general_purpose::STANDARD.encode(octets)}))
            }
            "emoji_lire" => {
                // Un émoji de communauté, pour l'afficher : octets en base64, gardés en mémoire par la page.
                let a: ArgsEmoji = args(a)?;
                let (c, _) = self.client().await?;
                let id = a.id.ok_or_else(|| Erreur::Invalide("Il faut dire quel émoji.".into()))?;
                let (genre, octets) = c.api().lire_emoji(&a.communaute, &id).await?;
                Ok(json!({"genre": genre, "donnees": base64::engine::general_purpose::STANDARD.encode(octets)}))
            }
            "emoji_envoyer" => {
                let a: ArgsEmoji = args(a)?;
                let (c, _) = self.client().await?;
                let nom = a.nom.ok_or_else(|| Erreur::Invalide("Il faut un nom pour l'émoji.".into()))?;
                let octets = base64::engine::general_purpose::STANDARD
                    .decode(a.donnees.unwrap_or_default().as_bytes())
                    .map_err(|_| Erreur::Invalide("Image illisible.".into()))?;
                if octets.is_empty() || octets.len() > concord_protocole::EMOJI_PERSO_MAX_OCTETS {
                    return Err(Erreur::Invalide("Cet émoji est vide ou trop gros (128 Ko au plus).".into()));
                }
                c.api().envoyer_emoji(&a.communaute, &nom, octets).await
            }
            "fichier_enregistrer" => {
                // Pour GARDER un fichier : écrit dans « Téléchargements » sans jamais écraser ni ouvrir quoi que ce soit.
                let a: ArgsFichierEnregistrer = args(a)?;
                let (c, _) = self.client().await?;
                let dossier = self.dossier_telechargements()?.clone();
                let (_, octets) = c.api().telecharger_fichier(&a.id, FICHIER_ENVOI_MAX).await?;
                let chemin = crate::export::ecrire_sans_ecraser(&dossier, &a.nom, &octets)?;
                Ok(json!({"chemin": chemin.display().to_string()}))
            }
            "enregistrer_local" => {
                // Le nom est assaini et le fichier ne remplace jamais un autre : même règle que pour les fichiers reçus.
                let a: ArgsEnregistrerLocal = args(a)?;
                if a.donnees.len() > LOCAL_MAX_OCTETS / 3 * 4 + 8 {
                    return Err(Erreur::Invalide("Ce fichier est trop gros pour être enregistré (200 Mo au plus).".into()));
                }
                let octets = base64::engine::general_purpose::STANDARD
                    .decode(a.donnees.as_bytes())
                    .map_err(|_| Erreur::Invalide("Fichier illisible.".into()))?;
                if octets.is_empty() {
                    return Err(Erreur::Invalide("Ce fichier est vide.".into()));
                }
                let dossier = self.dossier_telechargements()?.clone();
                let chemin = crate::export::ecrire_sans_ecraser(&dossier, &a.nom, &octets)?;
                Ok(json!({"chemin": chemin.display().to_string()}))
            }
            "mp_toutes" => {
                // Tous les messages d'une conversation, pour les exporter (les messages éphémères échus n'existent plus).
                let a: ArgsAvec = args(a)?;
                let (c, _) = self.client().await?;
                Ok(serde_json::to_value(c.conversation_toute(&a.avec)?)?)
            }
            "exporter_donnees" => {
                let (c, _) = self.client().await?;
                let dossier = self.dossier_telechargements()?.clone();
                Ok(serde_json::to_value(crate::export::exporter(&c, &dossier).await?)?)
            }
            "mp_envoyer" => {
                let a: ArgsMpEnvoi = args(a)?;
                let (c, _) = self.client().await?;
                let (m, avert) = c.envoyer_mp_ttl(&a.a, &a.texte, a.ttl).await?;
                Ok(json!({"message": m, "avertissements": avert}))
            }
            "mp_envoyer_fichier" => {
                let a: ArgsMpFichier = args(a)?;
                let (c, _) = self.client().await?;
                let octets = base64::engine::general_purpose::STANDARD
                    .decode(a.donnees.as_bytes())
                    .map_err(|_| Erreur::Invalide("Fichier illisible.".into()))?;
                let f = crate::client::FichierAJoindre { nom: a.nom, genre: a.genre, octets, duree_ms: a.duree_ms };
                let (m, avert) = c.envoyer_mp_fichier_ttl(&a.a, &a.texte, f, a.ttl).await?;
                Ok(json!({"message": m, "avertissements": avert}))
            }
            "mp_piece" => {
                // Pour AFFICHER ou ÉCOUTER : la page reçoit le contenu déchiffré en base64, jamais la clé.
                let a: ArgsMpMessage = args(a)?;
                let (c, _) = self.client().await?;
                let (genre, nom, octets) = c.lire_piece(&a.avec, &a.message).await?;
                Ok(json!({"genre": genre, "nom": nom, "donnees": base64::engine::general_purpose::STANDARD.encode(octets)}))
            }
            "mp_piece_enregistrer" => {
                let a: ArgsMpMessage = args(a)?;
                let (c, _) = self.client().await?;
                let dossier = self.dossier_telechargements()?.clone();
                let (_, nom, octets) = c.lire_piece(&a.avec, &a.message).await?;
                let chemin = crate::export::ecrire_sans_ecraser(&dossier, &nom, &octets)?;
                Ok(json!({"chemin": chemin.display().to_string()}))
            }
            "mp_supprimer" => {
                let a: ArgsMpMessage = args(a)?;
                let (c, _) = self.client().await?;
                c.supprimer_mp(&a.avec, &a.message).await?;
                Ok(Value::Null)
            }
            "mp_chercher" => {
                let a: ArgsMpChercher = args(a)?;
                let (c, _) = self.client().await?;
                Ok(serde_json::to_value(c.chercher_mp(&a.requete, a.avec.as_deref(), a.depuis.unwrap_or(0), a.limite.unwrap_or(100))?)?)
            }
            "mp_relever" => {
                let (c, _) = self.client().await?;
                let r = c.relever_mp().await?;
                Ok(json!({"nouveaux": r.nouveaux, "supprimes": r.supprimes, "avertissements": r.avertissements}))
            }
            "mp_conversation" => {
                let a: ArgsAvec = args(a)?;
                let (c, _) = self.client().await?;
                Ok(serde_json::to_value(c.conversation(&a.avec, a.limite.unwrap_or(200))?)?)
            }
            "mp_conversations" => {
                let (c, _) = self.client().await?;
                Ok(serde_json::to_value(c.conversations()?)?)
            }
            // Import d'un bot par lien : l'ordinateur de la personne télécharge le manifeste (voir lien_bot.rs).
            "bot_manifeste_lien" => {
                let a: ArgsUrl = args(a)?;
                Ok(json!({"manifeste": crate::lien_bot::recuperer_manifeste(&a.url).await?}))
            }
            // Petites données de l'interface (brouillons, messages programmés des MP…), scellées dans le coffre du compte.
            "ui_lire" => {
                let a: ArgsNom = args(a)?;
                let (c, _) = self.client().await?;
                Ok(match c.ui_lire(&a.nom)? { Some(v) => Value::String(v), None => Value::Null })
            }
            "ui_ecrire" => {
                let a: ArgsNomValeur = args(a)?;
                let (c, _) = self.client().await?;
                c.ui_ecrire(&a.nom, &a.valeur)?;
                Ok(Value::Null)
            }
            "mp_code" => {
                let a: ArgsAvec = args(a)?;
                let (c, _) = self.client().await?;
                Ok(serde_json::to_value(c.code_securite(&a.avec).await?)?)
            }
            "mp_verifier" => {
                let a: ArgsVerif = args(a)?;
                let (c, _) = self.client().await?;
                c.marquer_verifie(&a.avec, &a.code).await?;
                Ok(Value::Null)
            }
            "appareils" => {
                let (c, _) = self.client().await?;
                let moi = c.appareil_id().await;
                Ok(json!({"mon_appareil": moi, "appareils": c.mes_appareils().await?}))
            }
            "retirer_appareil" => {
                let a: ArgsId = args(a)?;
                let (c, _) = self.client().await?;
                c.retirer_appareil(&a.id).await?;
                Ok(Value::Null)
            }
            // Commandes temps réel (appels, frappe…) : le serveur répond par des événements.
            "ws" => {
                let cmd: CommandeWs = args(a)?;
                if matches!(cmd, CommandeWs::Auth { .. }) {
                    return Err(Erreur::Invalide("Commande non permise.".into()));
                }
                let (_, tx) = self.client().await?;
                tx.send(cmd).await.map_err(|_| Erreur::Reseau("connexion en direct fermée".into()))?;
                Ok(Value::Null)
            }
            autre => Err(Erreur::Invalide(format!("Commande inconnue : {autre}"))),
        }
    }

    /// Après la suppression du compte sur le serveur : coupe la connexion, oublie la session
    /// et efface les données locales de ce compte.
    async fn oublier_compte(&self, c: &Arc<Client>) {
        let moi = c.moi().await;
        let adresse = c.api().adresse().clone();
        let pris = self.etat.lock().await.take();
        drop(pris); // arrête la connexion en direct
        self.ecrire_session(None);
        // Sous Unix on peut effacer un fichier encore ouvert. Sous Windows non : si ça échoue,
        // on réessaie quelques secondes, le temps que la commande en cours lâche le client.
        if crate::client::effacer_donnees_locales(&adresse, &self.dossier, &*self.coffre, &moi.id).is_err() {
            let (dossier, coffre, id) = (self.dossier.clone(), self.coffre.clone(), moi.id.clone());
            tokio::spawn(async move {
                for _ in 0..40 {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    if crate::client::effacer_donnees_locales(&adresse, &dossier, &*coffre, &id).is_ok() {
                        return;
                    }
                }
                eprintln!("concord : les données locales de l'ancien compte n'ont pas pu être effacées");
            });
        }
    }

    async fn ouvrir_session(&self, client: Client, adresse: &str, code_secours: Option<String>) -> Res<Value> {
        let client = Arc::new(client);
        let moi = client.moi().await;
        let adr = Adresse::analyser(adresse)?;
        self.ecrire_session(Some(&SessionEnregistree { adresse: adr.texte(), utilisateur_id: moi.id.clone(), pseudo: moi.pseudo.clone() }));
        let appareil = client.appareil_id().await;
        let mut flux = ws::demarrer(client.api().clone(), Some(appareil.clone()));
        let commandes_ws = flux.envoyeur();
        let em = self.emetteur.clone();
        let c2 = client.clone();
        let tache = tokio::spawn(async move {
            // Toutes les 15 secondes : on efface les messages éphémères échus et on prévient l'interface.
            let mut horloge = tokio::time::interval(Duration::from_secs(15));
            horloge.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    evt = flux.recevoir() => {
                        let Some(evt) = evt else { break };
                        transmettre(&em, &c2, &evt).await;
                        if evt == EvtFlux::SessionTerminee {
                            break;
                        }
                    }
                    _ = horloge.tick() => {
                        if let Ok(faits) = c2.purger_ephemeres().await {
                            if !faits.is_empty() {
                                em("concord-mp", json!({"nouveaux": [], "supprimes": faits, "avertissements": [], "le": maintenant_ms()}));
                            }
                        }
                    }
                }
            }
        });
        let ancien = self.etat.lock().await.replace(Connecte { client, commandes_ws, tache });
        drop(ancien); // arrête l'ancienne connexion en direct
        Ok(json!({"moi": moi, "appareil_id": appareil, "adresse": adr.texte(), "code_secours": code_secours}))
    }
}

/// Transforme un événement du flux en événement pour l'interface ; relève les messages privés au besoin.
async fn transmettre(em: &Emetteur, client: &Arc<Client>, evt: &EvtFlux) {
    let (type_, evenement) = match evt {
        EvtFlux::Connecte => ("connecte", Value::Null),
        EvtFlux::Perdu => ("perdu", Value::Null),
        EvtFlux::SessionTerminee => ("session_terminee", Value::Null),
        EvtFlux::Serveur(e) => ("serveur", serde_json::to_value(e).unwrap_or(Value::Null)),
    };
    em("concord-evt", json!({"type": type_, "evenement": evenement}));
    // Un message privé est arrivé (ou on vient de se reconnecter) : on relève la boîte et on prévient l'interface.
    let relever = matches!(evt, EvtFlux::Connecte | EvtFlux::Serveur(Evenement::MpNouveau { .. }));
    if relever {
        match client.relever_mp().await {
            Ok(r) if !r.nouveaux.is_empty() || !r.supprimes.is_empty() || !r.avertissements.is_empty() => {
                em("concord-mp", json!({"nouveaux": r.nouveaux, "supprimes": r.supprimes, "avertissements": r.avertissements, "le": maintenant_ms()}));
            }
            Ok(_) => {}
            Err(e) => em("concord-mp", json!({"erreur": e.to_string()})),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chemins_reserves() {
        for r in [
            "/inscription",
            "/connexion",
            "/deconnexion",
            "/mp/boite?appareil=x",
            "/mp/envoyer",
            "/ws",
            "/utilisateurs/abc/appareils",
            "/compte/recuperation",
            "/moi/export",
            "/fichiers/abc",
            "/salons/abc/fichiers?nom=x",
            "/moi/avatar",
            "/moi/banniere",
            "/utilisateurs/abc/avatar",
            "/utilisateurs/abc/banniere",
            "/communautes/abc/icone",
        ] {
            assert!(chemin_reserve(r), "{r}");
        }
        for ok in [
            "/moi",
            "/communautes",
            "/salons/x/messages?limite=5",
            "/utilisateurs/abc",
            "/communautes/abc/bots",
            "/deconnexion-partout",
            "/bloques/x",
            "/moi/code-secours",
            "/moi/politique",
            "/confidentialite",
            "/messages/x/signalement",
        ] {
            assert!(!chemin_reserve(ok), "{ok}");
        }
    }
}
