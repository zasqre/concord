//! Contrat entre le serveur Concord et l'application.
//!
//! Tout ce qui voyage sur le réseau (requêtes, réponses, événements en direct)
//! est défini ICI, une seule fois. Le serveur et l'application utilisent les
//! mêmes types : si l'un change, l'autre ne compile plus, donc pas de décalage.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type Id = String;

/// Numéro du protocole : le client refuse un serveur trop différent.
pub const VERSION_PROTOCOLE: u32 = 1;

/// Numéro de la politique de confidentialité. À augmenter dès que le TEXTE change vraiment :
/// chaque personne devra alors la relire et l'accepter de nouveau.
pub const VERSION_POLITIQUE: u32 = 2;

/// Âge minimum pour créer un compte (âge du consentement numérique en France).
pub const AGE_MINIMUM: u32 = 15;

// ───────────────────────────── Limites ─────────────────────────────

pub mod limites {
    pub const PSEUDO_MIN: usize = 3;
    pub const PSEUDO_MAX: usize = 24;
    pub const MDP_MIN: usize = 10;
    pub const MDP_MAX: usize = 128;
    pub const MESSAGE_MAX: usize = 4000;
    pub const NOM_MAX: usize = 32;
    pub const SUJET_MAX: usize = 200;
    pub const SURNOM_MAX: usize = 32;
    pub const APROPOS_MAX: usize = 160;
    pub const STATUT_TEXTE_MAX: usize = 60;
    pub const RAISON_MAX: usize = 200;
    pub const EMOJI_MAX_OCTETS: usize = 16;
    pub const REACTIONS_DIFFERENTES_MAX: usize = 20;
    pub const PAGE_DEFAUT: u32 = 50;
    pub const PAGE_MAX: u32 = 100;
    /// Taille maximale d'un message de signalisation d'appel (offre, réponse, ICE).
    pub const SIGNAL_MAX_OCTETS: usize = 16 * 1024;
    /// Taille maximale du corps chiffré d'un message privé (texte base64).
    pub const MP_CORPS_MAX: usize = 32 * 1024;
    pub const CLES_UNIQUES_MAX: usize = 100;
    /// Règles d'une communauté.
    pub const REGLES_MAX: usize = 2000;
    pub const FICHIERS_PAR_MESSAGE_MAX: usize = 4;
    pub const NOM_FICHIER_MAX: usize = 100;
    pub const SIGNALEMENT_DETAILS_MAX: usize = 300;
    /// Place totale qu'une personne peut occuper avec ses fichiers (octets).
    pub const FICHIERS_QUOTA_OCTETS: u64 = 100 * 1024 * 1024;
    pub const APPAREILS_MAX: usize = 10;
    /// Images de profil : le client les réduit avant l'envoi, le serveur refuse tout ce qui dépasse.
    pub const AVATAR_MAX_OCTETS: usize = 1024 * 1024;
    pub const BANNIERE_MAX_OCTETS: usize = 2 * 1024 * 1024;
    pub const DESCRIPTION_MAX: usize = 300;
    pub const BOTS_PAR_COMMUNAUTE: u32 = 20;
    pub const CONTACTS_MAX: u32 = 500;
    pub const DEMANDES_ENVOYEES_MAX: u32 = 50;
    pub const INVITATIONS_DIRECTES_MAX: u32 = 100;
}

// ───────────────────────────── Permissions ─────────────────────────────

/// Les permissions sont des bits dans un entier : une case par droit.
pub mod perms {
    pub const VOIR_SALON: u64 = 1 << 0;
    pub const ENVOYER_MESSAGES: u64 = 1 << 1;
    pub const LIRE_HISTORIQUE: u64 = 1 << 2;
    pub const REAGIR: u64 = 1 << 3;
    pub const GERER_MESSAGES: u64 = 1 << 4;
    pub const CONNEXION_VOCALE: u64 = 1 << 5;
    pub const PARLER: u64 = 1 << 6;
    pub const VIDEO: u64 = 1 << 7;
    pub const PARTAGE_ECRAN: u64 = 1 << 8;
    pub const COUPER_AUTRES: u64 = 1 << 9;
    pub const CREER_INVITATION: u64 = 1 << 10;
    pub const EXCLURE: u64 = 1 << 11;
    pub const BANNIR: u64 = 1 << 12;
    pub const METTRE_EN_SOURDINE: u64 = 1 << 13;
    pub const GERER_SALONS: u64 = 1 << 14;
    pub const GERER_ROLES: u64 = 1 << 15;
    pub const GERER_COMMUNAUTE: u64 = 1 << 16;
    pub const VOIR_JOURNAL: u64 = 1 << 17;
    pub const ADMINISTRATEUR: u64 = 1 << 18;
    /// Joindre des images et des fichiers à un message (réglable salon par salon).
    pub const JOINDRE_FICHIERS: u64 = 1 << 19;
    /// Changer son propre surnom dans la communauté.
    pub const CHANGER_SURNOM: u64 = 1 << 20;
    /// Ajouter, retirer et réinitialiser les bots de la communauté.
    pub const GERER_BOTS: u64 = 1 << 21;

    /// Tous les bits qui existent. Tout autre bit est refusé.
    pub const TOUTES: u64 = (1 << 22) - 1;

    /// Droits des membres ordinaires (le rôle « tout le monde »).
    pub const DEFAUT: u64 = VOIR_SALON
        | ENVOYER_MESSAGES
        | LIRE_HISTORIQUE
        | REAGIR
        | CONNEXION_VOCALE
        | PARLER
        | VIDEO
        | PARTAGE_ECRAN
        | CREER_INVITATION
        | JOINDRE_FICHIERS
        | CHANGER_SURNOM;

    /// Droits qui ne s'appliquent qu'à un salon (les seuls qu'un salon peut changer).
    pub const DE_SALON: u64 = VOIR_SALON
        | ENVOYER_MESSAGES
        | LIRE_HISTORIQUE
        | REAGIR
        | GERER_MESSAGES
        | CONNEXION_VOCALE
        | PARLER
        | VIDEO
        | PARTAGE_ECRAN
        | COUPER_AUTRES
        | JOINDRE_FICHIERS;
}

// ───────────────────────────── Erreurs ─────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CorpsErreur {
    pub erreur: DetailErreur,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DetailErreur {
    /// Code stable lisible par la machine (`non_authentifie`, `interdit`, `introuvable`…).
    pub code: String,
    /// Phrase lisible par l'humain.
    pub message: String,
    /// Pour `trop_de_requetes` : dans combien de secondes réessayer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reessayer_dans: Option<u64>,
}

// ───────────────────────────── Utilisateurs ─────────────────────────────

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Statut {
    #[default]
    EnLigne,
    Absent,
    NePasDeranger,
    Invisible,
}

impl Statut {
    pub fn en_texte(self) -> &'static str {
        match self {
            Statut::EnLigne => "en-ligne",
            Statut::Absent => "absent",
            Statut::NePasDeranger => "ne-pas-deranger",
            Statut::Invisible => "invisible",
        }
    }
    pub fn depuis_texte(t: &str) -> Option<Statut> {
        Some(match t {
            "en-ligne" => Statut::EnLigne,
            "absent" => Statut::Absent,
            "ne-pas-deranger" => Statut::NePasDeranger,
            "invisible" => Statut::Invisible,
            _ => return None,
        })
    }
}

/// Ce que les autres voient de quelqu'un.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct UtilisateurPublic {
    pub id: Id,
    pub pseudo: String,
    /// `en-ligne`, `absent`, `ne-pas-deranger` ou `hors-ligne` (l'invisible apparaît hors ligne).
    pub presence: String,
    pub statut_texte: String,
    pub apropos: String,
    /// Version de la photo de profil (0 = aucune) : sert à savoir quand la télécharger de nouveau.
    #[serde(default)]
    pub avatar: u32,
    /// Version de la bannière (0 = aucune).
    #[serde(default)]
    pub banniere: u32,
    /// Couleur du profil (`#rrggbb`), affichée derrière la bannière.
    #[serde(default)]
    pub couleur: String,
    /// `true` pour un bot (un compte automatique, pas une personne).
    #[serde(default)]
    pub bot: bool,
}

/// Ton propre compte.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Moi {
    pub id: Id,
    pub pseudo: String,
    pub cree_le: i64,
    pub statut: Statut,
    pub statut_texte: String,
    pub statut_expire: Option<i64>,
    pub apropos: String,
    pub proprietaire_instance: bool,
    /// Dernière version de la politique de confidentialité acceptée (0 = jamais).
    pub politique_acceptee: u32,
    /// `true` si un code de secours existe (le code lui-même n'est jamais renvoyé).
    pub a_code_secours: bool,
    #[serde(default)]
    pub avatar: u32,
    #[serde(default)]
    pub banniere: u32,
    #[serde(default)]
    pub couleur: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Inscription {
    pub pseudo: String,
    pub mot_de_passe: String,
    #[serde(default)]
    pub code_invitation: Option<String>,
    /// Version de la politique de confidentialité que la personne a lue et acceptée.
    #[serde(default)]
    pub politique_acceptee: Option<u32>,
    /// La personne déclare avoir au moins `AGE_MINIMUM` ans.
    #[serde(default)]
    pub age_confirme: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Connexion {
    pub pseudo: String,
    pub mot_de_passe: String,
    #[serde(default)]
    pub appareil: Option<String>,
}

/// Ce que le serveur répond à `GET /api/v1/info` (sans être connecté).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct InfoServeur {
    pub nom: String,
    pub version_protocole: u32,
    /// `true` si on peut s'inscrire sans code d'invitation.
    pub inscription_ouverte: bool,
    /// `true` tant qu'aucun compte n'existe : le premier inscrit devient propriétaire.
    pub premier_demarrage: bool,
    pub voix_max: u32,
    pub politique_version: u32,
    pub age_minimum: u32,
    /// Taille maximale d'un fichier envoyé, en octets.
    pub fichier_max_octets: u64,
}

/// La politique de confidentialité de CE serveur (générée d'après ses vrais réglages).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Confidentialite {
    pub version: u32,
    /// Qui est responsable du traitement des données (vide si l'administrateur ne l'a pas renseigné).
    pub responsable: String,
    pub contact: String,
    /// Le texte complet, en Markdown simple.
    pub texte: String,
}

/// Un serveur STUN ou TURN à donner à WebRTC (même forme que `RTCIceServer`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ServeurIce {
    pub urls: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

/// `GET /appels` : les appels directs encore ouverts qui te concernent (le client s'en sert pour vérifier ce qu'il affiche).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ReponseAppels {
    pub appels: Vec<ResumeAppel>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReponseIce {
    pub serveurs: Vec<ServeurIce>,
    /// Durée de validité des identifiants TURN, en secondes.
    pub duree_s: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ReponseAuth {
    pub jeton: String,
    pub expire_le: i64,
    pub moi: Moi,
    /// Code de secours, montré UNE seule fois (à l'inscription, après une récupération ou une régénération).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_secours: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct RecupererCompte {
    pub pseudo: String,
    pub code_secours: String,
    pub nouveau_mot_de_passe: String,
    #[serde(default)]
    pub appareil: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct DemanderCodeSecours {
    pub mot_de_passe: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CodeSecours {
    pub code: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct AccepterPolitique {
    pub version: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ChangerMotDePasse {
    pub ancien: String,
    pub nouveau: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct SupprimerCompte {
    pub mot_de_passe: String,
    /// `true` : efface aussi tous tes messages. `false` : ils restent, sans nom.
    pub supprimer_messages: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct ModifierProfil {
    #[serde(default)]
    pub statut: Option<Statut>,
    #[serde(default)]
    pub statut_texte: Option<String>,
    /// `Some(None)` n'existe pas en JSON simple : on utilise 0 pour « jamais ».
    #[serde(default)]
    pub statut_expire: Option<i64>,
    #[serde(default)]
    pub apropos: Option<String>,
    /// Couleur du profil (`#rrggbb`) ; chaîne vide = aucune.
    #[serde(default)]
    pub couleur: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct CreerInvitationInstance {
    #[serde(default)]
    pub utilisations: Option<u32>,
    #[serde(default)]
    pub duree_s: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CodeInvitation {
    pub code: String,
    pub expire_le: Option<i64>,
    pub utilisations_max: Option<u32>,
}

// ───────────────────────────── Contacts, invitations à une personne, bots ─────────────────────────────

/// Où en est la relation avec quelqu'un.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    /// Toi-même.
    Moi,
    /// Vous êtes contacts : vous pouvez vous écrire et vous appeler.
    Contact,
    /// Vous partagez une communauté (pas encore contacts).
    Communaute,
    /// Tu lui as envoyé une demande.
    DemandeEnvoyee,
    /// Il ou elle t'a envoyé une demande.
    DemandeRecue,
    /// Trouvé par son pseudo exact, sans lien pour l'instant.
    Inconnu,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Personne {
    pub utilisateur: UtilisateurPublic,
    pub relation: Relation,
}

/// Tes contacts et les demandes en attente.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Contacts {
    pub contacts: Vec<UtilisateurPublic>,
    pub recues: Vec<UtilisateurPublic>,
    pub envoyees: Vec<UtilisateurPublic>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct InviterPersonne {
    pub utilisateur_id: Id,
}

/// Une invitation envoyée à toi, en attente de ta réponse.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct InvitationRecue {
    pub id: Id,
    pub communaute_id: Id,
    pub communaute_nom: String,
    pub communaute_description: String,
    pub icone: u32,
    pub nb_membres: u32,
    pub de: Option<UtilisateurPublic>,
    pub cree_le: i64,
}

/// Une invitation envoyée à quelqu'un, vue par les gestionnaires.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct InvitationEnvoyee {
    pub id: Id,
    pub a: UtilisateurPublic,
    pub de_id: Option<Id>,
    pub cree_le: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Bot {
    pub utilisateur: UtilisateurPublic,
    pub description: String,
    pub cree_par: Option<Id>,
    pub cree_le: i64,
    /// `manuel` (créé à la main), `importe` (manifeste examiné et approuvé) ou `integre` (fourni avec le serveur).
    #[serde(default = "origine_manuelle")]
    pub origine: String,
    /// Le manifeste de ce bot figure dans la liste des bots vérifiés par la personne qui gère le serveur (ou le bot est intégré).
    #[serde(default)]
    pub verifie: bool,
    /// Un bot suspendu n'a plus de jeton valable tant qu'on ne l'a pas réactivé.
    #[serde(default)]
    pub suspendu: bool,
    /// Droits maximum qu'on lui a accordés à l'approbation (`None` : bot créé à la main, sans plafond).
    #[serde(default)]
    pub droits_max: Option<u64>,
    /// Sites qu'il a déclarés (seuls liens qu'il peut écrire).
    #[serde(default)]
    pub hotes: Vec<String>,
    /// `bienvenue` ou `rappels` pour un bot intégré.
    #[serde(default)]
    pub type_integre: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub auteur: Option<String>,
}

fn origine_manuelle() -> String {
    "manuel".into()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct CreerBot {
    pub nom: String,
    #[serde(default)]
    pub description: Option<String>,
}

/// Réponse à la création (ou à la réinitialisation) d'un bot : le jeton n'est montré qu'UNE fois.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BotAvecJeton {
    pub bot: Bot,
    pub jeton: String,
}

/// Réponse à l'envoi d'une image de profil, de bannière ou d'icône.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct VersionImage {
    pub version: u32,
}

// ───────────────────────────── Communautés ─────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Communaute {
    pub id: Id,
    pub nom: String,
    pub proprietaire_id: Id,
    pub cree_le: i64,
    /// Tes droits de base ici (avant les réglages propres à chaque salon).
    pub mes_permissions: u64,
    /// Règles de la communauté (vide : pas de règles à accepter).
    #[serde(default)]
    pub regles: String,
    #[serde(default)]
    pub regles_version: u32,
    /// `true` si tu as accepté la version actuelle des règles (ou s'il n'y en a pas).
    #[serde(default)]
    pub regles_acceptees: bool,
    /// `true` pour la communauté officielle du serveur (tout le monde y est accueilli).
    #[serde(default)]
    pub officielle: bool,
    #[serde(default)]
    pub description: String,
    /// Version de l'icône (0 = aucune).
    #[serde(default)]
    pub icone: u32,
    /// Rôle donné automatiquement à chaque nouvelle personne.
    #[serde(default)]
    pub role_arrivee_id: Option<Id>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GenreSalon {
    Texte,
    Vocal,
}

impl GenreSalon {
    pub fn en_texte(self) -> &'static str {
        match self {
            GenreSalon::Texte => "texte",
            GenreSalon::Vocal => "vocal",
        }
    }
    pub fn depuis_texte(t: &str) -> Option<GenreSalon> {
        match t {
            "texte" => Some(GenreSalon::Texte),
            "vocal" => Some(GenreSalon::Vocal),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Salon {
    pub id: Id,
    pub communaute_id: Id,
    pub nom: String,
    pub genre: GenreSalon,
    pub sujet: String,
    pub position: i32,
    pub mode_lent_s: u32,
    /// Tes droits dans CE salon (réglages du salon compris).
    pub mes_permissions: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Role {
    pub id: Id,
    pub communaute_id: Id,
    pub nom: String,
    /// Couleur `#rrggbb`, ou vide.
    pub couleur: String,
    pub position: i32,
    pub permissions: u64,
    /// `true` pour le rôle « tout le monde » (impossible à supprimer).
    pub defaut: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Membre {
    pub utilisateur: UtilisateurPublic,
    pub surnom: Option<String>,
    pub roles: Vec<Id>,
    pub rejoint_le: i64,
    pub sourdine_jusqua: Option<i64>,
}

/// Tout ce dont l'application a besoin pour afficher une communauté.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DetailCommunaute {
    pub communaute: Communaute,
    pub salons: Vec<Salon>,
    pub roles: Vec<Role>,
    pub nb_membres: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct CreerCommunaute {
    pub nom: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct ModifierCommunaute {
    #[serde(default)]
    pub nom: Option<String>,
    /// Chaîne vide = supprimer les règles. Toute modification oblige chacun à les accepter de nouveau.
    #[serde(default)]
    pub regles: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// Identifiant d'un rôle à donner à chaque nouvelle personne ; chaîne vide = aucun.
    #[serde(default)]
    pub role_arrivee: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct SupprimerCommunaute {
    /// Il faut retaper le nom exact pour confirmer.
    pub confirmation: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct CreerSalon {
    pub nom: String,
    pub genre: GenreSalon,
    #[serde(default)]
    pub sujet: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct TransfererCommunaute {
    pub utilisateur_id: Id,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct ModifierSalon {
    #[serde(default)]
    pub nom: Option<String>,
    #[serde(default)]
    pub sujet: Option<String>,
    #[serde(default)]
    pub mode_lent_s: Option<u32>,
    #[serde(default)]
    pub position: Option<i32>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CibleDroits {
    Role,
    Membre,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct DroitsSalon {
    pub autoriser: u64,
    pub refuser: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DroitsSalonCible {
    pub cible: CibleDroits,
    pub cible_id: Id,
    pub autoriser: u64,
    pub refuser: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct CreerRole {
    pub nom: String,
    #[serde(default)]
    pub couleur: Option<String>,
    #[serde(default)]
    pub permissions: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct ModifierRole {
    #[serde(default)]
    pub nom: Option<String>,
    #[serde(default)]
    pub couleur: Option<String>,
    #[serde(default)]
    pub permissions: Option<u64>,
    #[serde(default)]
    pub position: Option<i32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct ModifierMembre {
    /// Chaîne vide = retirer le surnom.
    #[serde(default)]
    pub surnom: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Sanction {
    #[serde(default)]
    pub raison: Option<String>,
    /// Pour la mise en sourdine : durée en secondes (max 28 jours).
    #[serde(default)]
    pub duree_s: Option<u64>,
    /// Pour le bannissement : efface les messages des N derniers jours (0 à 7).
    #[serde(default)]
    pub effacer_messages_jours: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Banni {
    pub utilisateur_id: Id,
    pub pseudo: String,
    pub raison: String,
    pub par: Option<Id>,
    pub cree_le: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct CreerInvitation {
    #[serde(default)]
    pub utilisations_max: Option<u32>,
    #[serde(default)]
    pub duree_s: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Invitation {
    pub code: String,
    pub communaute_id: Id,
    pub cree_par: Option<Id>,
    pub cree_le: i64,
    pub expire_le: Option<i64>,
    pub utilisations_max: Option<u32>,
    pub utilisations: u32,
}

/// Ce qu'on montre avant de rejoindre (pas d'identifiant interne).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ApercuInvitation {
    pub communaute_nom: String,
    pub nb_membres: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EntreeJournal {
    pub id: Id,
    pub acteur_id: Option<Id>,
    pub acteur_pseudo: Option<String>,
    pub action: String,
    pub cible_id: Option<Id>,
    pub details: String,
    pub cree_le: i64,
}

// ───────────────────────────── Messages ─────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ApercuReponse {
    pub id: Id,
    pub auteur_pseudo: String,
    pub extrait: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Reaction {
    pub emoji: String,
    pub utilisateurs: Vec<Id>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Message {
    pub id: Id,
    pub salon_id: Id,
    pub auteur_id: Option<Id>,
    pub auteur_pseudo: String,
    pub texte: String,
    /// Millisecondes depuis 1970.
    pub cree_le: i64,
    pub modifie_le: Option<i64>,
    /// Identifiant de ce à quoi il répond (même si le message cité a été supprimé).
    pub reponse_a: Option<Id>,
    /// Présent seulement si le message cité existe encore.
    pub apercu_reponse: Option<ApercuReponse>,
    /// Si c'est une réponse dans un fil : le message d'origine du fil.
    pub fil_de: Option<Id>,
    pub aussi_dans_salon: bool,
    pub nb_reponses_fil: u32,
    pub reactions: Vec<Reaction>,
    /// Numéro choisi par l'application pour éviter les doublons à l'envoi.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
    #[serde(default)]
    pub fichiers: Vec<PieceJointe>,
    /// Présent si le message est un sondage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sondage: Option<Sondage>,
}

/// Un fichier attaché à un message (le contenu se télécharge à part).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PieceJointe {
    pub id: Id,
    pub nom: String,
    /// Type reconnu par le serveur : `image/png`, `image/jpeg`, `image/gif`, `image/webp`
    /// ou `application/octet-stream` pour tout le reste.
    pub genre: String,
    pub taille: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct EnvoyerMessage {
    pub texte: String,
    /// Identifiants de fichiers déjà envoyés dans ce salon (voir `POST /salons/{id}/fichiers`).
    #[serde(default)]
    pub fichiers: Vec<Id>,
    #[serde(default)]
    pub reponse_a: Option<Id>,
    #[serde(default)]
    pub fil_de: Option<Id>,
    #[serde(default)]
    pub aussi_dans_salon: bool,
    #[serde(default)]
    pub nonce: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ModifierMessage {
    pub texte: String,
}

// ───────────────────────────── Signalements ─────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Signaler {
    /// `spam`, `harcelement`, `illegal`, `autre`.
    pub motif: String,
    #[serde(default)]
    pub details: Option<String>,
}

pub const MOTIFS_SIGNALEMENT: &[&str] = &["spam", "harcelement", "illegal", "autre"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Signalement {
    pub id: Id,
    pub communaute_id: Id,
    pub salon_id: Id,
    pub salon_nom: String,
    pub message_id: Id,
    /// Texte du message tel qu'il est en ce moment.
    pub message_texte: String,
    pub auteur_id: Option<Id>,
    pub auteur_pseudo: String,
    pub signale_par: Option<Id>,
    pub signale_par_pseudo: String,
    pub motif: String,
    pub details: String,
    pub cree_le: i64,
    /// `None` tant que personne ne l'a traité.
    pub traite_le: Option<i64>,
    pub traite_par_pseudo: Option<String>,
    /// `traite` ou `classe` (aucune suite).
    pub decision: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct TraiterSignalement {
    /// `traite` ou `classe`.
    pub decision: String,
}

// ───────────────────────────── Messages privés chiffrés ─────────────────────────────

/// Clés publiques d'un appareil (les clés secrètes ne quittent jamais l'appareil).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AppareilPublic {
    pub appareil_id: String,
    /// Curve25519, base64 sans remplissage.
    pub cle_identite: String,
    /// Ed25519, base64 sans remplissage.
    pub cle_signature: String,
    /// Signature de l'appareil sur ses propres clés.
    pub signature: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CleUnique {
    pub cle_id: String,
    pub cle: String,
    pub signature: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct EnregistrerAppareil {
    pub appareil: AppareilPublic,
    pub cles_uniques: Vec<CleUnique>,
    #[serde(default)]
    pub cle_secours: Option<CleUnique>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReponseCles {
    pub cles_uniques_restantes: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ReclamerCle {
    pub utilisateur_id: Id,
    pub appareil_id: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CleReclamee {
    pub appareil: AppareilPublic,
    pub cle: CleUnique,
    /// `true` si c'était la clé de secours (plus de clé à usage unique disponible).
    pub secours: bool,
}

/// Un message chiffré pour UN appareil précis.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MpPourAppareil {
    pub appareil_id: String,
    /// 0 = premier message d'une session, 1 = message normal (convention Olm).
    pub genre: u8,
    /// Message chiffré, base64. Le serveur ne peut PAS le lire.
    pub corps: String,
}

/// Réponse à l'envoi d'un fichier de message privé (déjà chiffré par l'application).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ReponseFichierMp {
    pub id: Id,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct EnvoyerMp {
    pub a_utilisateur: Id,
    pub de_appareil: String,
    pub messages: Vec<MpPourAppareil>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MpRecu {
    pub id: Id,
    pub de_utilisateur: Id,
    pub de_appareil: String,
    pub a_appareil: String,
    pub genre: u8,
    pub corps: String,
    pub cree_le: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct AccuserMp {
    pub ids: Vec<Id>,
}


// ───────────────────────────── Bots importables ─────────────────────────────

/// Version du format de manifeste qu'on sait lire.
pub const SCHEMA_BOT: &str = "concord-bot/1";

/// Ce qu'un bot déclare de lui-même. Le serveur ne lui fait pas confiance : il l'analyse (voir `AnalyseBot`),
/// une personne approuve, et c'est ce qu'elle a approuvé qui sert de plafond au bot.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ManifesteBot {
    pub schema: String,
    pub nom: String,
    #[serde(default)]
    pub description: String,
    pub auteur: String,
    pub version: String,
    /// Page de présentation (https).
    #[serde(default)]
    pub page: Option<String>,
    /// Politique de confidentialité (https). Demandée dès que le bot parle à un site extérieur.
    #[serde(default)]
    pub confidentialite: Option<String>,
    /// Noms des droits demandés (`ENVOYER_MESSAGES`, `REAGIR`…).
    #[serde(default)]
    pub droits: Vec<String>,
    /// Sites extérieurs que le bot contacte ou vers lesquels il peut écrire des liens.
    #[serde(default)]
    pub hotes: Vec<String>,
    #[serde(default)]
    pub commandes: Vec<CommandeBot>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CommandeBot {
    pub nom: String,
    #[serde(default)]
    pub description: String,
}

/// Une remarque de l'analyse automatique. `niveau` : `info`, `attention`, `danger` ou `bloquant`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ConstatBot {
    pub niveau: String,
    pub code: String,
    pub message: String,
}

/// Résultat de l'analyse automatique d'un manifeste. `risque` : `faible`, `moyen`, `eleve` ou `refuse`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AnalyseBot {
    pub risque: String,
    pub constats: Vec<ConstatBot>,
    /// Droits demandés, reconnus et acceptables (les autres sont refusés d'office).
    pub droits: Vec<String>,
    /// Empreinte SHA-256 du manifeste : deux fichiers identiques ont la même.
    pub empreinte: String,
    /// Cette empreinte figure dans la liste des bots vérifiés par la personne qui gère le serveur.
    pub verifie: bool,
    /// Le manifeste est interdit sur ce serveur (liste noire) ou invalide : on ne peut pas le demander.
    pub refuse: bool,
    pub nom: String,
    pub description: String,
    pub auteur: String,
    pub version: String,
    pub hotes: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct DemanderImportBot {
    /// Le texte JSON du manifeste, tel qu'on l'a reçu.
    pub manifeste: String,
}

/// Une demande d'import. `statut` : `en_attente`, `approuve` ou `refuse`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ImportBot {
    pub id: Id,
    pub communaute_id: Id,
    pub statut: String,
    pub demande_par: Option<Id>,
    pub demande_par_pseudo: String,
    pub cree_le: i64,
    pub decide_par: Option<Id>,
    pub decide_le: Option<i64>,
    pub analyse: AnalyseBot,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ApprouverImportBot {
    /// Les droits qu'on accepte de lui donner (au plus ceux qu'il a demandés).
    pub droits: Vec<String>,
    /// « J'ai lu le rapport et je veux ce bot dans ma communauté. »
    pub confirmation: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct CreerBotIntegre {
    /// `bienvenue` ou `rappels`.
    pub genre: String,
    #[serde(default)]
    pub nom: Option<String>,
    /// Salon où le bot de bienvenue écrit.
    #[serde(default)]
    pub salon_id: Option<Id>,
    /// Texte de bienvenue (`{pseudo}` est remplacé par le nom de la personne).
    #[serde(default)]
    pub message: Option<String>,
}

/// Une empreinte de manifeste mise sur la liste des bots vérifiés (ou bloqués) du serveur.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EmpreinteBot {
    pub empreinte: String,
    pub nom: String,
    pub note: String,
    pub ajoute_le: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct NoterEmpreinteBot {
    #[serde(default)]
    pub nom: String,
    #[serde(default)]
    pub note: String,
}

/// Noms des droits, tels qu'on les écrit dans un manifeste.
pub const NOMS_DROITS: &[(&str, u64)] = &[
    ("VOIR_SALON", perms::VOIR_SALON),
    ("ENVOYER_MESSAGES", perms::ENVOYER_MESSAGES),
    ("LIRE_HISTORIQUE", perms::LIRE_HISTORIQUE),
    ("REAGIR", perms::REAGIR),
    ("GERER_MESSAGES", perms::GERER_MESSAGES),
    ("CONNEXION_VOCALE", perms::CONNEXION_VOCALE),
    ("PARLER", perms::PARLER),
    ("VIDEO", perms::VIDEO),
    ("PARTAGE_ECRAN", perms::PARTAGE_ECRAN),
    ("COUPER_AUTRES", perms::COUPER_AUTRES),
    ("CREER_INVITATION", perms::CREER_INVITATION),
    ("EXCLURE", perms::EXCLURE),
    ("BANNIR", perms::BANNIR),
    ("METTRE_EN_SOURDINE", perms::METTRE_EN_SOURDINE),
    ("GERER_SALONS", perms::GERER_SALONS),
    ("GERER_ROLES", perms::GERER_ROLES),
    ("GERER_COMMUNAUTE", perms::GERER_COMMUNAUTE),
    ("VOIR_JOURNAL", perms::VOIR_JOURNAL),
    ("ADMINISTRATEUR", perms::ADMINISTRATEUR),
    ("JOINDRE_FICHIERS", perms::JOINDRE_FICHIERS),
    ("CHANGER_SURNOM", perms::CHANGER_SURNOM),
    ("GERER_BOTS", perms::GERER_BOTS),
];

// ───────────────────────────── Sondages ─────────────────────────────

pub const SONDAGE_OPTIONS_MIN: usize = 2;
pub const SONDAGE_OPTIONS_MAX: usize = 10;
pub const SONDAGE_QUESTION_MAX: usize = 200;
pub const SONDAGE_OPTION_MAX: usize = 80;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct OptionSondage {
    pub id: Id,
    pub texte: String,
    /// Qui a voté pour ce choix (un sondage n'est pas anonyme, comme les réactions).
    pub votants: Vec<Id>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Sondage {
    pub id: Id,
    pub question: String,
    pub multiple: bool,
    pub options: Vec<OptionSondage>,
    /// Heure de clôture automatique (ms), si on en a choisi une.
    pub ferme_le: Option<i64>,
    pub clos: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct CreerSondage {
    pub question: String,
    pub options: Vec<String>,
    #[serde(default)]
    pub multiple: bool,
    /// Durée avant clôture automatique, en minutes (1 à 10080 : une semaine). Vide : jamais.
    #[serde(default)]
    pub duree_min: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct VoterSondage {
    /// Les choix retenus (vide : retirer son vote).
    pub options: Vec<Id>,
}

// ───────────────────────────── Messages programmés ─────────────────────────────

pub const PROGRAMMES_MAX: u32 = 25;
pub const PROGRAMME_HORIZON_JOURS: i64 = 30;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ProgrammerMessage {
    pub texte: String,
    /// Heure d'envoi (ms depuis 1970), entre 1 minute et 30 jours dans le futur.
    pub envoi_le: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MessageProgramme {
    pub id: Id,
    pub salon_id: Id,
    pub salon_nom: String,
    pub communaute_nom: String,
    pub texte: String,
    pub envoi_le: i64,
}

// ───────────────────────────── Événements d'une communauté ─────────────────────────────

pub const EVENEMENT_TITRE_MAX: usize = 80;
pub const EVENEMENT_DESCRIPTION_MAX: usize = 500;
pub const EVENEMENTS_A_VENIR_MAX: u32 = 100;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReponseEvenement {
    pub utilisateur_id: Id,
    pub pseudo: String,
    /// `oui`, `peut-etre` ou `non`.
    pub reponse: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EvenementCommunaute {
    pub id: Id,
    pub communaute_id: Id,
    pub salon_id: Option<Id>,
    pub titre: String,
    pub description: String,
    pub debut: i64,
    pub fin: Option<i64>,
    pub cree_par: Option<Id>,
    pub reponses: Vec<ReponseEvenement>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct CreerEvenement {
    pub titre: String,
    #[serde(default)]
    pub description: String,
    pub debut: i64,
    #[serde(default)]
    pub fin: Option<i64>,
    #[serde(default)]
    pub salon_id: Option<Id>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct RepondreEvenement {
    /// `oui`, `peut-etre`, `non`.
    pub reponse: String,
}

// ───────────────────────────── Rôles automatiques, accueil guidé, tableau de bord ─────────────────────────────

pub const REGLES_ROLES_MAX: u32 = 10;
pub const ACCUEIL_CHOIX_MAX: usize = 6;

/// `anciennete_jours` : on a rejoint il y a au moins N jours. `messages` : on a écrit au moins N messages.
/// `nouveau_jours` : le rôle est donné à l'arrivée et retiré après N jours.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RegleRole {
    pub id: Id,
    pub role_id: Id,
    pub genre: String,
    pub seuil: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct CreerRegleRole {
    pub role_id: Id,
    pub genre: String,
    pub seuil: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChoixAccueil {
    pub id: Id,
    pub libelle: String,
    pub role_id: Option<Id>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Accueil {
    pub question: String,
    pub choix: Vec<ChoixAccueil>,
    /// Cette personne y a déjà répondu (ou on ne le lui demande pas).
    pub fait: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct DefinirAccueil {
    pub question: String,
    pub choix: Vec<DefinirChoixAccueil>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct DefinirChoixAccueil {
    pub libelle: String,
    #[serde(default)]
    pub role_id: Option<Id>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct RepondreAccueil {
    /// `None` : « passer ».
    #[serde(default)]
    pub choix_id: Option<Id>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct JourStats {
    /// Début du jour (ms, UTC).
    pub jour: i64,
    pub messages: u32,
    pub nouveaux: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SalonStats {
    pub salon_id: Id,
    pub nom: String,
    pub messages: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StatsCommunaute {
    pub membres: u32,
    pub actifs_7j: u32,
    pub nouveaux_7j: u32,
    pub messages_7j: u32,
    pub jours: Vec<JourStats>,
    pub salons: Vec<SalonStats>,
    pub signalements_ouverts: u32,
    pub bots: u32,
    pub bots_en_attente: u32,
    pub evenements_a_venir: u32,
}

// ───────────────────────────── Émojis de la communauté ─────────────────────────────

pub const EMOJIS_PAR_COMMUNAUTE: u32 = 50;
pub const EMOJI_PERSO_MAX_OCTETS: usize = 128 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EmojiPerso {
    pub id: Id,
    pub communaute_id: Id,
    /// Ce qu'on écrit entre deux « : » (lettres, chiffres, tiret bas ; 2 à 24 caractères).
    pub nom: String,
    pub cree_le: i64,
}

// ───────────────────────────── Temps réel (WebSocket) ─────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ParticipantVoix {
    pub utilisateur_id: Id,
    pub pseudo: String,
    pub muet: bool,
    pub sourd: bool,
    pub camera: bool,
    pub ecran: bool,
    /// Rendu muet par un modérateur (le client doit l'appliquer).
    pub muet_force: bool,
    /// A levé la main pour demander la parole.
    #[serde(default)]
    pub main_levee: bool,
}

/// Un appel ouvert, vu par l'une des deux personnes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ResumeAppel {
    pub appel_id: Id,
    /// L'autre personne.
    pub avec: Id,
    /// Son pseudo (rempli quand c'est elle qui appelle).
    pub avec_pseudo: Option<String>,
    pub etat: EtatAppel,
    pub presents: Vec<Id>,
    pub expire_le: Option<i64>,
    pub restant_ms: Option<i64>,
    /// Depuis combien de temps l'appel a été lancé (pour savoir s'il faut encore faire sonner).
    pub age_ms: i64,
    /// `true` : c'est toi qu'on appelle et tu n'as pas encore rejoint l'appel.
    pub entrant: bool,
    /// `true` : tu es dans cet appel avec CETTE connexion (utile pour repérer un appel resté ouvert après un plantage de l'écran).
    #[serde(default)]
    pub ici: bool,
}

/// Ce que le client envoie au serveur sur la connexion en direct.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "t", content = "d", rename_all = "snake_case")]
pub enum CommandeWs {
    Auth { jeton: String, appareil_id: Option<String> },
    Ping,
    Frappe { salon_id: Id },
    VoixRejoindre { salon_id: Id },
    VoixQuitter,
    VoixEtat {
        muet: bool,
        sourd: bool,
        camera: bool,
        ecran: bool,
        /// Main levée pour demander la parole.
        #[serde(default)]
        main: bool,
    },
    VoixCouper { salon_id: Id, utilisateur_id: Id, muet: bool },
    /// Message de coordination d'appel (offre, réponse, candidat ICE…) pour un autre participant.
    Signal { a: Id, donnees: Value },
    AppelInviter { a: Id },
    AppelRepondre { appel_id: Id, accepter: bool },
    /// Quitter l'appel. L'appel continue pour l'autre personne : il ne s'arrête que si plus personne n'y est,
    /// ou si une seule personne y reste plus de 5 minutes.
    AppelTerminer { appel_id: Id },
    /// Revenir dans un appel qu'on a quitté (ou qui a été lancé pendant qu'on était hors ligne).
    AppelRejoindre { appel_id: Id },
    /// Redemande la liste des appels ouverts (réponse : `AppelsActifs`, pour cette connexion seulement).
    AppelsSync,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EtatAppel {
    Sonne,
    EnCours,
    Termine,
    Refuse,
    Manque,
}

/// Ce que le serveur envoie au client en direct.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "t", content = "d", rename_all = "snake_case")]
pub enum Evenement {
    Pret { utilisateur_id: Id, battement_s: u32 },
    Pong,
    MessageCree(Message),
    MessageModifie(Message),
    MessageSupprime { salon_id: Id, id: Id, fil_de: Option<Id> },
    ReactionMaj { salon_id: Id, message_id: Id, reactions: Vec<Reaction> },
    SalonMaj(Salon),
    SalonSupprime { communaute_id: Id, id: Id },
    CommunauteMaj(Communaute),
    CommunauteSupprimee { id: Id },
    MembreMaj { communaute_id: Id, membre: Membre },
    MembreParti { communaute_id: Id, utilisateur_id: Id, raison: String },
    RoleMaj(Role),
    RoleSupprime { communaute_id: Id, id: Id },
    Presence { utilisateur_id: Id, presence: String, statut_texte: String },
    Frappe { salon_id: Id, utilisateur_id: Id },
    VoixEtat { communaute_id: Id, salon_id: Id, participants: Vec<ParticipantVoix> },
    Signal { de: Id, donnees: Value },
    AppelEntrant { appel_id: Id, de: Id, de_pseudo: String },
    /// L'état d'un appel. `presents` : qui est dans l'appel à cet instant. `expire_le` : si une seule personne y reste,
    /// l'heure (ms) à laquelle il se fermera tout seul ; `restant_ms` : le temps qu'il lui reste, mesuré par le serveur
    /// (c'est celui-là qu'il faut afficher : il ne dépend pas de l'horloge de l'appareil).
    AppelEtat {
        appel_id: Id,
        etat: EtatAppel,
        avec: Id,
        #[serde(default)]
        presents: Vec<Id>,
        #[serde(default)]
        expire_le: Option<i64>,
        #[serde(default)]
        restant_ms: Option<i64>,
    },
    /// Tous les appels encore ouverts qui te concernent. Envoyé à chaque (re)connexion : le client s'en sert pour
    /// effacer ce qui n'existe plus (appel « fantôme ») et pour faire sonner ce qu'il a manqué hors ligne.
    AppelsActifs { appels: Vec<ResumeAppel> },
    /// Quelqu'un a essayé de t'appeler pendant que tu étais hors ligne, puis a raccroché ou n'a pas eu de réponse.
    AppelManque { de: Id, de_pseudo: String, a_le: i64 },
    MpNouveau { id: Id, de_utilisateur: Id },
    /// Il y a des signalements à regarder dans cette communauté (envoyé à ceux qui peuvent les traiter).
    SignalementsMaj { communaute_id: Id, ouverts: u32 },
    /// Un sondage a reçu un vote ou a été clos : met à jour le message correspondant.
    SondageMaj { salon_id: Id, message_id: Id, sondage: Sondage },
    /// Les événements de cette communauté ont changé : recharge la liste.
    EvenementsMaj { communaute_id: Id },
    /// Un événement auquel tu as répondu « oui » ou « peut-être » commence bientôt.
    EvenementRappel { communaute_id: Id, id: Id, titre: String, debut: i64 },
    /// Des bots attendent une décision dans cette communauté (envoyé à ceux qui peuvent les approuver).
    BotsMaj { communaute_id: Id },
    /// Le profil de quelqu'un a changé (photo, bannière, couleur, à propos) : à mettre à jour partout où il apparaît.
    ProfilMaj(UtilisateurPublic),
    /// Tes contacts ou tes demandes ont changé : recharge la liste.
    ContactsMaj,
    /// Tu as reçu (ou on a retiré) une invitation à une communauté : recharge la liste.
    InvitationsMaj,
    /// Une commande reçue par WebSocket a échoué (salon vocal plein, droit manquant…).
    Erreur { commande: String, code: String, message: String },
    /// Le serveur ferme la connexion (session révoquée, trop lent…).
    Fermeture { raison: String },
}

// ───────────────────────────── Texte ─────────────────────────────

/// Caractères invisibles ou qui inversent le sens de lecture : ils servent à se faire passer
/// pour quelqu'un d'autre (« Admin » + espace de largeur nulle), à écrire des messages
/// invisibles ou à cacher du texte. On les refuse partout.
/// (Le « liant » U+200D et le « non-liant » U+200C restent permis : les emojis composés
/// et l'écriture persane en ont besoin.)
pub fn caractere_dangereux(c: char) -> bool {
    matches!(c,
        '\u{200B}'                    // espace de largeur nulle
        | '\u{2060}'..='\u{2064}'      // joint de mots, opérateurs invisibles
        | '\u{FEFF}'                   // marque d'ordre des octets
        | '\u{180E}'                   // séparateur mongol
        | '\u{202A}'..='\u{202E}'      // inclusions et forçages de direction
        | '\u{2066}'..='\u{2069}'      // isolats de direction
        | '\u{2028}' | '\u{2029}'      // séparateurs de ligne et de paragraphe
        | '\u{FFF9}'..='\u{FFFB}'      // annotations interlinéaires
        | '\u{E0000}'..='\u{E007F}'    // caractères « étiquette » (texte caché)
        | '\u{E0100}'..='\u{E01EF}'    // sélecteurs de variation supplémentaires
    )
}

/// Texte sans caractère de contrôle (sauf retour à la ligne et tabulation si `multiligne`)
/// et sans caractère invisible ou trompeur.
pub fn texte_propre(s: &str, multiligne: bool) -> bool {
    s.chars().all(|c| {
        if c == '\n' || c == '\t' || c == '\r' {
            multiligne
        } else {
            !c.is_control() && !caractere_dangereux(c)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_par_defaut_ne_donnent_aucun_droit_de_moderation() {
        let dangereux = perms::EXCLURE
            | perms::BANNIR
            | perms::METTRE_EN_SOURDINE
            | perms::GERER_SALONS
            | perms::GERER_ROLES
            | perms::GERER_COMMUNAUTE
            | perms::ADMINISTRATEUR
            | perms::GERER_MESSAGES;
        assert_eq!(perms::DEFAUT & dangereux, 0);
        assert_eq!(perms::DEFAUT & !perms::TOUTES, 0);
    }

    #[test]
    fn statut_aller_retour() {
        for s in [Statut::EnLigne, Statut::Absent, Statut::NePasDeranger, Statut::Invisible] {
            assert_eq!(Statut::depuis_texte(s.en_texte()), Some(s));
            let json = serde_json::to_string(&s).unwrap();
            assert_eq!(json, format!("\"{}\"", s.en_texte()));
        }
    }

    #[test]
    fn les_champs_inconnus_sont_refuses() {
        let r: Result<Connexion, _> =
            serde_json::from_str(r#"{"pseudo":"a","mot_de_passe":"b","admin":true}"#);
        assert!(r.is_err(), "un champ inattendu doit être rejeté (anti mass-assignment)");
    }

    #[test]
    fn evenement_aller_retour() {
        let e = Evenement::MessageSupprime { salon_id: "s".into(), id: "m".into(), fil_de: None };
        let t = serde_json::to_string(&e).unwrap();
        let e2: Evenement = serde_json::from_str(&t).unwrap();
        assert_eq!(e, e2);
    }

    #[test]
    fn texte_propre_refuse_invisibles_et_controles() {
        assert!(texte_propre("bonjour é 😀 👨\u{200D}👩", false));
        assert!(!texte_propre("a\u{200B}b", true));
        assert!(!texte_propre("a\u{202E}b", true));
        assert!(!texte_propre("a\u{E0041}b", true));
        assert!(!texte_propre("a\u{0}b", true));
        assert!(!texte_propre("a\nb", false));
        assert!(texte_propre("a\nb", true));
    }
}
