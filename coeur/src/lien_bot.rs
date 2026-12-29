//! Télécharger le manifeste d'un bot à partir d'un lien, sans jamais se faire piéger.
//!
//! Le manifeste est un petit fichier JSON (8 Ko au plus). On le récupère **depuis l'ordinateur de la
//! personne**, pas depuis le serveur : le serveur Concord ne va jamais chercher d'adresse choisie par un
//! inconnu. Les règles, dans l'ordre :
//!
//! 1. `https` seulement, port 443, ni nom ni mot de passe dans l'adresse ;
//! 2. un vrai nom de domaine : pas d'adresse IP, pas de `localhost`, pas de suffixe de réseau privé
//!    (`.local`, `.lan`, `.internal`…), pas de domaine en `xn--` (lettres qui en imitent d'autres) ;
//! 3. on résout le nom nous-mêmes et on **refuse** si une seule des adresses obtenues est privée (réseau
//!    de la maison, box, machine locale, métadonnées d'un hébergeur) ; la connexion est ensuite *forcée*
//!    vers l'adresse vérifiée, pour qu'un DNS qui change entre-temps ne puisse rien y faire ;
//! 4. au plus 3 redirections, chacune soumise aux mêmes règles ;
//! 5. 10 secondes en tout, 8 Ko au plus (on arrête de lire dès qu'on dépasse), type JSON ou texte.

use crate::erreur::{Erreur, Res};
use reqwest::{header, redirect::Policy, StatusCode};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;
use url::{Host, Url};

/// Taille maximale d'un manifeste (la même limite que côté serveur).
pub const MANIFESTE_MAX_OCTETS: usize = 8 * 1024;
const REDIRECTIONS_MAX: usize = 3;
const DELAI_TOTAL: Duration = Duration::from_secs(10);

const SUFFIXES_PRIVES: &[&str] = &[".local", ".localhost", ".lan", ".home", ".internal", ".intranet", ".corp", ".private", ".home.arpa", ".test", ".invalid", ".example", ".onion"];

fn invalide(m: &str) -> Erreur {
    Erreur::Invalide(m.into())
}

/// `true` si l'adresse est une adresse publique d'Internet (et pas celle d'un réseau privé, de la machine…).
pub fn ip_publique(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => ipv4_publique(v),
        IpAddr::V6(v) => ipv6_publique(v),
    }
}

fn ipv4_publique(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || o[0] == 0
        || o[0] >= 240 // réservé
        || (o[0] == 100 && (64..=127).contains(&o[1])) // partage d'adresses des opérateurs (dont Tailscale)
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 192 && o[1] == 0 && o[2] == 2)
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        || (o[0] == 198 && o[1] == 51 && o[2] == 100)
        || (o[0] == 203 && o[1] == 0 && o[2] == 113))
}

fn ipv6_publique(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return ipv4_publique(v4);
    }
    let s = ip.segments();
    // Seules les adresses « globales » (2000::/3) sont publiques ; on retire la plage de documentation.
    (s[0] & 0xe000) == 0x2000 && !(s[0] == 0x2001 && s[1] == 0x0db8) && !(s[0] == 0x2002) // 6to4 : cache une IPv4 quelconque
}

/// Vérifie l'adresse écrite (sans réseau). Renvoie l'adresse nettoyée et le nom de domaine.
pub fn verifier_adresse(brut: &str) -> Res<(Url, String)> {
    let brut = brut.trim();
    if brut.is_empty() || brut.len() > 2048 {
        return Err(invalide("Adresse vide ou trop longue."));
    }
    let u = Url::parse(brut).map_err(|_| invalide("Ce n'est pas une adresse valide."))?;
    if u.scheme() != "https" {
        return Err(invalide("Seules les adresses en https:// sont acceptées."));
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(invalide("L'adresse ne doit contenir ni nom ni mot de passe."));
    }
    if u.port().is_some_and(|p| p != 443) {
        return Err(invalide("Le port doit être le port habituel (443)."));
    }
    let domaine = match u.host() {
        Some(Host::Domain(d)) => d.to_ascii_lowercase(),
        Some(_) => return Err(invalide("Une adresse chiffrée (IP) n'est pas acceptée : il faut un nom de domaine.")),
        None => return Err(invalide("Adresse sans nom de domaine.")),
    };
    let domaine = domaine.trim_end_matches('.').to_string();
    if domaine == "localhost" || SUFFIXES_PRIVES.iter().any(|s| domaine.ends_with(s)) {
        return Err(invalide("Cette adresse désigne un réseau privé."));
    }
    if !domaine.contains('.') || domaine.split('.').any(|l| l.is_empty() || l.len() > 63) {
        return Err(invalide("Nom de domaine invalide."));
    }
    if domaine.split('.').any(|l| l.starts_with("xn--")) {
        return Err(invalide("Les noms de domaine à caractères spéciaux (xn--) sont refusés : ils servent à imiter d'autres sites."));
    }
    // Un nom tout en chiffres et en points (ex. « 2130706433 », « 0x7f.1 ») est une adresse IP déguisée.
    if domaine.split('.').next_back().is_some_and(|t| t.bytes().all(|b| b.is_ascii_digit()) || t.starts_with("0x")) {
        return Err(invalide("Une adresse chiffrée (IP) n'est pas acceptée : il faut un nom de domaine."));
    }
    Ok((u, domaine))
}

async fn resoudre(domaine: &str) -> Res<Vec<SocketAddr>> {
    let adresses: Vec<SocketAddr> = tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((domaine, 443)))
        .await
        .map_err(|_| Erreur::Reseau("le nom de domaine ne répond pas".into()))?
        .map_err(|_| Erreur::Reseau("ce nom de domaine n'existe pas".into()))?
        .collect();
    if adresses.is_empty() {
        return Err(Erreur::Reseau("ce nom de domaine n'existe pas".into()));
    }
    if let Some(a) = adresses.iter().find(|a| !ip_publique(a.ip())) {
        return Err(Erreur::Securite(format!("Cette adresse mène vers un réseau privé ({}) : refusé.", a.ip())));
    }
    Ok(adresses)
}

/// Télécharge le manifeste. Renvoie son texte, tel quel (c'est le serveur qui l'analysera).
pub async fn recuperer_manifeste(brut: &str) -> Res<String> {
    let debut = tokio::time::Instant::now();
    let (mut url, mut domaine) = verifier_adresse(brut)?;
    for _ in 0..=REDIRECTIONS_MAX {
        let reste = DELAI_TOTAL.checked_sub(debut.elapsed()).ok_or_else(|| Erreur::Reseau("trop long".into()))?;
        let adresses = resoudre(&domaine).await?;
        let http = reqwest::Client::builder()
            .redirect(Policy::none())
            .timeout(reste)
            .https_only(true)
            .user_agent("Concord (import de bot)")
            .resolve_to_addrs(&domaine, &adresses)
            .build()
            .map_err(|e| Erreur::Reseau(e.to_string()))?;
        let mut rep = http
            .get(url.clone())
            .header(header::ACCEPT, "application/json, text/plain;q=0.8")
            .send()
            .await
            .map_err(|e| Erreur::Reseau(if e.is_timeout() { "trop long".into() } else { "la page n'a pas pu être chargée".into() }))?;

        if rep.status().is_redirection() {
            let cible = rep
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| invalide("Redirection sans destination."))?;
            let suivant = url.join(cible).map_err(|_| invalide("Redirection invalide."))?;
            let (u2, d2) = verifier_adresse(suivant.as_str())?;
            url = u2;
            domaine = d2;
            continue;
        }
        if rep.status() != StatusCode::OK {
            return Err(Erreur::Reseau(format!("la page répond « {} »", rep.status().as_u16())));
        }
        let genre = rep.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
        if !(genre.is_empty() || genre.starts_with("application/json") || genre.starts_with("text/plain") || genre.contains("+json") || genre.starts_with("application/octet-stream")) {
            return Err(invalide("Ce lien ne mène pas à un fichier JSON."));
        }
        if rep.content_length().is_some_and(|n| n > MANIFESTE_MAX_OCTETS as u64) {
            return Err(invalide("Fichier trop gros pour un manifeste (8 Ko au plus)."));
        }
        let mut octets: Vec<u8> = Vec::new();
        while let Some(morceau) = rep.chunk().await.map_err(|_| Erreur::Reseau("lecture interrompue".into()))? {
            if octets.len() + morceau.len() > MANIFESTE_MAX_OCTETS {
                return Err(invalide("Fichier trop gros pour un manifeste (8 Ko au plus)."));
            }
            octets.extend_from_slice(&morceau);
        }
        return String::from_utf8(octets).map_err(|_| invalide("Le fichier n'est pas du texte."));
    }
    Err(invalide("Trop de redirections."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adresses_acceptees() {
        for ok in ["https://exemple.fr/bot.json", "https://raw.githubusercontent.com/a/b/main/bot.json", "https://Exemple.FR:443/x?y=1", "https://a.b.example.org/m.json"] {
            assert!(verifier_adresse(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn adresses_refusees() {
        for mauvais in [
            "http://exemple.fr/bot.json",
            "ftp://exemple.fr/bot.json",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://user:mdp@exemple.fr/b.json",
            "https://exemple.fr:8443/b.json",
            "https://127.0.0.1/b.json",
            "https://[::1]/b.json",
            "https://192.168.1.10/b.json",
            "https://2130706433/b.json",
            "https://0x7f.0.0.1/b.json",
            "https://localhost/b.json",
            "https://serveur.localhost/b.json",
            "https://imprimante.local/b.json",
            "https://nas.lan/b.json",
            "https://metadata.internal/b.json",
            "https://xn--pple-43d.com/b.json",
            "https://monsite/b.json",
            "https://exemple..fr/b.json",
            "",
            "pas une adresse",
        ] {
            assert!(verifier_adresse(mauvais).is_err(), "{mauvais}");
        }
    }

    #[test]
    fn ip_privees_et_publiques() {
        for privee in ["127.0.0.1", "10.1.2.3", "172.16.0.9", "172.31.255.1", "192.168.0.1", "169.254.169.254", "100.64.0.1", "100.127.1.1", "0.0.0.0", "224.0.0.1", "255.255.255.255", "198.18.0.1", "::1", "::", "fe80::1", "fc00::1", "fd12:3456::1", "::ffff:127.0.0.1", "::ffff:10.0.0.1", "2001:db8::1", "2002:7f00:1::1", "ff02::1"] {
            assert!(!ip_publique(privee.parse().unwrap()), "{privee} devrait être refusée");
        }
        for publique in ["8.8.8.8", "1.1.1.1", "140.82.112.3", "172.32.0.1", "100.63.0.1", "2606:4700:4700::1111", "::ffff:8.8.8.8"] {
            assert!(ip_publique(publique.parse().unwrap()), "{publique} devrait être acceptée");
        }
    }

    #[tokio::test]
    async fn localhost_ne_part_jamais_sur_le_reseau() {
        // Refusé avant toute résolution : même un serveur local qui répondrait ne serait pas contacté.
        let e = recuperer_manifeste("https://localhost/bot.json").await.unwrap_err();
        assert!(matches!(e, Erreur::Invalide(_)));
        let e = recuperer_manifeste("http://exemple.fr/bot.json").await.unwrap_err();
        assert!(matches!(e, Erreur::Invalide(_)));
    }
}
