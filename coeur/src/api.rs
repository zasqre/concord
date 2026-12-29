//! Client HTTP vers le serveur Concord.
//!
//! Règles de sécurité appliquées ici, une seule fois, pour tout le reste de l'application :
//! * l'adresse est validée (`Adresse`) : https partout, http seulement en local ou Tailscale ;
//! * **aucune redirection suivie** : un serveur (ou un intermédiaire) ne peut pas renvoyer le jeton
//!   de session vers un autre site ;
//! * le jeton n'est envoyé que dans l'en-tête `Authorization`, jamais dans l'adresse ;
//! * délais maximum et taille de réponse limitée (un serveur malveillant ne peut pas nous noyer) ;
//! * TLS 1.2 minimum.

use crate::adresse::Adresse;
use crate::erreur::{Erreur, Res};
use concord_protocole::*;
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use std::sync::RwLock;
use std::time::Duration;

const REPONSE_MAX: usize = 4 * 1024 * 1024;
/// Une image de profil fait au plus 2 Mio : au-delà, le serveur nous ment.
const IMAGE_LECTURE_MAX: usize = 3 * 1024 * 1024;

/// Les trois sortes d'images que le serveur garde.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GenreImage {
    Avatar,
    Banniere,
    Icone,
}

pub struct Api {
    adresse: Adresse,
    http: reqwest::Client,
    jeton: RwLock<Option<String>>,
}

impl Api {
    pub fn nouveau(adresse: Adresse) -> Res<Api> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(10))
            .min_tls_version(reqwest::tls::Version::TLS_1_2)
            .user_agent(concat!("Concord/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Api { adresse, http, jeton: RwLock::new(None) })
    }

    pub fn adresse(&self) -> &Adresse {
        &self.adresse
    }

    pub fn definir_jeton(&self, j: Option<String>) {
        *self.jeton.write().unwrap_or_else(|p| p.into_inner()) = j;
    }

    pub fn jeton(&self) -> Option<String> {
        self.jeton.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Appel générique. `chemin` commence par `/` (sans `/api/v1`). Renvoie `Value::Null` si le serveur répond sans contenu.
    pub async fn appeler(&self, methode: Method, chemin: &str, corps: Option<&Value>) -> Res<Value> {
        self.appeler_max(methode, chemin, corps, REPONSE_MAX).await
    }

    /// Comme `appeler`, avec une taille de réponse permise plus grande (export de données).
    pub async fn appeler_max(&self, methode: Method, chemin: &str, corps: Option<&Value>, max: usize) -> Res<Value> {
        let mut r = self.requete(methode, chemin)?;
        if let Some(c) = corps {
            r = r.json(c);
        }
        let (_, octets) = self.lire(r, max).await?;
        if octets.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&octets).map_err(|_| Erreur::Reseau("réponse du serveur illisible".into()))
    }

    fn requete(&self, methode: Method, chemin: &str) -> Res<reqwest::RequestBuilder> {
        let url = self.adresse.api(chemin)?;
        let mut r = self.http.request(methode, url);
        if let Some(j) = self.jeton() {
            r = r.bearer_auth(j);
        }
        Ok(r)
    }

    /// Envoie la requête, lit la réponse (au plus `max` octets) et traduit les erreurs.
    async fn lire(&self, r: reqwest::RequestBuilder, max: usize) -> Res<(Option<String>, Vec<u8>)> {
        let mut rep = r.send().await?;
        let statut = rep.status();
        let genre = rep.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(str::to_string);
        let mut octets: Vec<u8> = Vec::new();
        while let Some(morceau) = rep.chunk().await? {
            if octets.len() + morceau.len() > max {
                return Err(Erreur::Reseau("réponse du serveur anormalement grosse".into()));
            }
            octets.extend_from_slice(&morceau);
        }
        if statut.is_redirection() {
            return Err(Erreur::Securite("le serveur a répondu par une redirection : refusée".into()));
        }
        if !statut.is_success() {
            return Err(Erreur::depuis_reponse(statut.as_u16(), &String::from_utf8_lossy(&octets)));
        }
        Ok((genre, octets))
    }

    // ── fichiers ──
    /// Envoie un fichier dans un salon ; le serveur renvoie son descriptif, à joindre au message.
    pub async fn envoyer_fichier(&self, salon: &str, nom: &str, octets: Vec<u8>) -> Res<PieceJointe> {
        let nom: String = url::form_urlencoded::byte_serialize(nom.as_bytes()).collect();
        let chemin = format!("/salons/{}/fichiers?nom={nom}", id_sur(salon)?);
        let r = self
            .requete(Method::POST, &chemin)?
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .timeout(Duration::from_secs(180))
            .body(octets);
        let (_, rep) = self.lire(r, REPONSE_MAX).await?;
        serde_json::from_slice(&rep).map_err(|_| Erreur::Reseau("réponse du serveur inattendue".into()))
    }

    /// Télécharge un fichier : (type annoncé par le serveur, contenu).
    pub async fn telecharger_fichier(&self, id: &str, max: usize) -> Res<(String, Vec<u8>)> {
        let r = self.requete(Method::GET, &format!("/fichiers/{}", id_sur(id)?))?.timeout(Duration::from_secs(180));
        let (genre, octets) = self.lire(r, max).await?;
        Ok((genre.unwrap_or_else(|| "application/octet-stream".into()), octets))
    }

    // ── fichiers des messages privés (déjà chiffrés par l'application) ──
    /// Dépose un fichier DÉJÀ CHIFFRÉ pour `destinataire` ; renvoie son identifiant chez le serveur.
    pub async fn envoyer_fichier_mp(&self, destinataire: &str, chiffre: Vec<u8>) -> Res<String> {
        let chemin = format!("/mp/fichiers?a={}", id_sur(destinataire)?);
        let r = self
            .requete(Method::POST, &chemin)?
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .timeout(Duration::from_secs(180))
            .body(chiffre);
        let (_, rep) = self.lire(r, REPONSE_MAX).await?;
        let v: concord_protocole::ReponseFichierMp = serde_json::from_slice(&rep).map_err(|_| Erreur::Reseau("réponse du serveur inattendue".into()))?;
        Ok(v.id)
    }

    pub async fn telecharger_fichier_mp(&self, id: &str, max: usize) -> Res<Vec<u8>> {
        let r = self.requete(Method::GET, &format!("/mp/fichiers/{}", id_sur(id)?))?.timeout(Duration::from_secs(180));
        Ok(self.lire(r, max).await?.1)
    }

    pub async fn supprimer_fichier_mp(&self, id: &str) -> Res<()> {
        self.appeler(Method::DELETE, &format!("/mp/fichiers/{}", id_sur(id)?), None).await.map(|_| ())
    }

    // ── images de profil et d'icône ──
    /// Chemin d'une image. `id` = la personne (lecture d'avatar/bannière) ou la communauté (icône) ;
    /// sans `id`, c'est TON avatar ou TA bannière (envoi, retrait).
    fn chemin_image(genre: GenreImage, id: Option<&str>) -> Res<String> {
        Ok(match (genre, id) {
            (GenreImage::Avatar, None) => "/moi/avatar".to_string(),
            (GenreImage::Banniere, None) => "/moi/banniere".to_string(),
            (GenreImage::Avatar, Some(i)) => format!("/utilisateurs/{}/avatar", id_sur(i)?),
            (GenreImage::Banniere, Some(i)) => format!("/utilisateurs/{}/banniere", id_sur(i)?),
            (GenreImage::Icone, Some(i)) => format!("/communautes/{}/icone", id_sur(i)?),
            (GenreImage::Icone, None) => return Err(Erreur::Invalide("Il faut dire de quelle communauté.".into())),
        })
    }

    /// Envoie une image (déjà réduite par l'application) ; renvoie `{version}`.
    pub async fn envoyer_image(&self, genre: GenreImage, id: Option<&str>, octets: Vec<u8>) -> Res<Value> {
        let chemin = Self::chemin_image(genre, if genre == GenreImage::Icone { id } else { None })?;
        let r = self
            .requete(Method::PUT, &chemin)?
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .timeout(Duration::from_secs(60))
            .body(octets);
        let (_, rep) = self.lire(r, REPONSE_MAX).await?;
        serde_json::from_slice(&rep).map_err(|_| Erreur::Reseau("réponse du serveur inattendue".into()))
    }

    pub async fn retirer_image(&self, genre: GenreImage, id: Option<&str>) -> Res<()> {
        let chemin = Self::chemin_image(genre, if genre == GenreImage::Icone { id } else { None })?;
        let r = self.requete(Method::DELETE, &chemin)?;
        self.lire(r, REPONSE_MAX).await?;
        Ok(())
    }

    /// Lit une image : (type annoncé, contenu). 404 si la personne n'en a pas (ou si on n'a pas le droit de la voir).
    pub async fn lire_image(&self, genre: GenreImage, id: &str) -> Res<(String, Vec<u8>)> {
        let chemin = Self::chemin_image(genre, Some(id))?;
        let r = self.requete(Method::GET, &chemin)?.timeout(Duration::from_secs(30));
        let (g, octets) = self.lire(r, IMAGE_LECTURE_MAX).await?;
        Ok((g.unwrap_or_else(|| "application/octet-stream".into()), octets))
    }

    // ── émojis personnalisés d'une communauté ──
    /// Un nom d'émoji : minuscules, chiffres et tiret bas, de 2 à 24 caractères (rien d'autre ne passe dans une adresse).
    pub fn nom_emoji_sur(nom: &str) -> Res<&str> {
        if (2..=24).contains(&nom.chars().count()) && nom.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
            Ok(nom)
        } else {
            Err(Erreur::Invalide("Nom d'émoji : 2 à 24 minuscules, chiffres ou tirets bas.".into()))
        }
    }

    pub async fn envoyer_emoji(&self, communaute: &str, nom: &str, octets: Vec<u8>) -> Res<Value> {
        let chemin = format!("/communautes/{}/emojis/{}", id_sur(communaute)?, Self::nom_emoji_sur(nom)?);
        let r = self
            .requete(Method::PUT, &chemin)?
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .timeout(Duration::from_secs(60))
            .body(octets);
        let (_, rep) = self.lire(r, REPONSE_MAX).await?;
        serde_json::from_slice(&rep).map_err(|_| Erreur::Reseau("réponse du serveur inattendue".into()))
    }

    pub async fn lire_emoji(&self, communaute: &str, id: &str) -> Res<(String, Vec<u8>)> {
        let chemin = format!("/communautes/{}/emojis/{}", id_sur(communaute)?, id_sur(id)?);
        let r = self.requete(Method::GET, &chemin)?.timeout(Duration::from_secs(30));
        let (g, octets) = self.lire(r, IMAGE_LECTURE_MAX).await?;
        Ok((g.unwrap_or_else(|| "application/octet-stream".into()), octets))
    }

    // ── RGPD ──
    pub async fn politique(&self) -> Res<Confidentialite> {
        self.type_json::<Confidentialite>(Method::GET, "/confidentialite", None::<&()>).await
    }

    /// Mot de passe oublié : on prouve qu'on a le code de secours, on choisit un nouveau mot de passe.
    pub async fn recuperation(&self, req: &RecupererCompte) -> Res<ReponseAuth> {
        let r: ReponseAuth = self.type_json(Method::POST, "/compte/recuperation", Some(req)).await?;
        self.definir_jeton(Some(r.jeton.clone()));
        Ok(r)
    }

    async fn type_json<T: DeserializeOwned>(&self, m: Method, chemin: &str, corps: Option<&impl Serialize>) -> Res<T> {
        let c = corps.map(serde_json::to_value).transpose()?;
        let v = self.appeler(m, chemin, c.as_ref()).await?;
        serde_json::from_value(v).map_err(|_| Erreur::Reseau("réponse du serveur inattendue".into()))
    }

    // ── comptes ──
    pub async fn info(&self) -> Res<InfoServeur> {
        self.type_json::<InfoServeur>(Method::GET, "/info", None::<&()>).await
    }

    pub async fn inscription(&self, req: &Inscription) -> Res<ReponseAuth> {
        let r: ReponseAuth = self.type_json(Method::POST, "/inscription", Some(req)).await?;
        self.definir_jeton(Some(r.jeton.clone()));
        Ok(r)
    }

    pub async fn connexion(&self, req: &Connexion) -> Res<ReponseAuth> {
        let r: ReponseAuth = self.type_json(Method::POST, "/connexion", Some(req)).await?;
        self.definir_jeton(Some(r.jeton.clone()));
        Ok(r)
    }

    pub async fn deconnexion(&self) -> Res<()> {
        let r = self.appeler(Method::POST, "/deconnexion", None).await;
        self.definir_jeton(None);
        r.map(|_| ())
    }

    pub async fn moi(&self) -> Res<Moi> {
        self.type_json::<Moi>(Method::GET, "/moi", None::<&()>).await
    }

    // ── messages privés chiffrés ──
    pub async fn appareils_de(&self, utilisateur: &str) -> Res<Vec<AppareilPublic>> {
        self.type_json(Method::GET, &format!("/utilisateurs/{}/appareils", id_sur(utilisateur)?), None::<&()>).await
    }

    pub async fn enregistrer_appareil(&self, req: &EnregistrerAppareil) -> Res<ReponseCles> {
        self.type_json(Method::PUT, "/mp/appareil", Some(req)).await
    }

    pub async fn supprimer_appareil(&self, appareil: &str) -> Res<()> {
        self.appeler(Method::DELETE, &format!("/mp/appareils/{}", id_sur(appareil)?), None).await.map(|_| ())
    }

    pub async fn reclamer_cle(&self, req: &ReclamerCle) -> Res<CleReclamee> {
        self.type_json(Method::POST, "/mp/cles/reclamer", Some(req)).await
    }

    pub async fn envoyer_mp(&self, req: &EnvoyerMp) -> Res<Vec<String>> {
        self.type_json(Method::POST, "/mp/envoyer", Some(req)).await
    }

    pub async fn boite_mp(&self, appareil: &str, limite: u32) -> Res<Vec<MpRecu>> {
        self.type_json(Method::GET, &format!("/mp/boite?appareil={}&limite={limite}", id_sur(appareil)?), None::<&()>).await
    }

    pub async fn accuser_mp(&self, ids: &[String]) -> Res<()> {
        for lot in ids.chunks(100) {
            self.appeler(Method::POST, "/mp/accuser", Some(&serde_json::json!({ "ids": lot }))).await?;
        }
        Ok(())
    }
}

/// Un identifiant venant d'ailleurs ne doit jamais pouvoir ajouter un `/` ou un `?` dans une adresse.
pub(crate) fn id_sur(s: &str) -> Res<&str> {
    if (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        Ok(s)
    } else {
        Err(Erreur::Invalide("Identifiant invalide.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiants_surs() {
        assert!(id_sur("0123456789abcdef0123456789abcdef").is_ok());
        for ko in ["", "a/b", "a?b", "a b", "../x", "a#b", "é", &"a".repeat(65)] {
            assert!(id_sur(ko).is_err(), "{ko}");
        }
    }
}
