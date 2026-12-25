//! Vérification de l'adresse du serveur.
//!
//! Règle : **toujours chiffré (https/wss)**, sauf pour deux cas où le trafic ne traverse pas
//! l'Internet public : la machine elle-même (127.0.0.1, ::1, localhost) et le réseau privé
//! Tailscale (100.64.0.0/10, déjà chiffré de bout en bout par Tailscale).

use crate::erreur::{Erreur, Res};
use std::net::{IpAddr, Ipv4Addr};
use url::{Host, Url};

fn est_tailscale(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 100 && (64..=127).contains(&o[1])
}

fn hote_prive(h: &Host<&str>) -> bool {
    match h {
        Host::Domain(d) => d.eq_ignore_ascii_case("localhost") || d.to_ascii_lowercase().ends_with(".localhost"),
        Host::Ipv4(ip) => ip.is_loopback() || est_tailscale(*ip),
        Host::Ipv6(ip) => ip.is_loopback(),
    }
}

/// Adresse de base de l'API, déjà validée : `https://hote[:port]` ou `http://…` en local/Tailscale.
#[derive(Clone, Debug, PartialEq)]
pub struct Adresse {
    base: Url,
}

impl Adresse {
    pub fn analyser(brut: &str) -> Res<Adresse> {
        let brut = brut.trim();
        let mut u = Url::parse(brut).map_err(|_| Erreur::Invalide("Adresse du serveur invalide.".into()))?;
        if !u.username().is_empty() || u.password().is_some() {
            return Err(Erreur::Invalide("L'adresse ne doit contenir ni nom ni mot de passe.".into()));
        }
        if u.query().is_some() || u.fragment().is_some() {
            return Err(Erreur::Invalide("L'adresse du serveur ne doit pas contenir de paramètres.".into()));
        }
        let host = u.host().ok_or_else(|| Erreur::Invalide("Adresse du serveur invalide.".into()))?;
        match u.scheme() {
            "https" => {}
            "http" => {
                if !hote_prive(&host) {
                    return Err(Erreur::Invalide(
                        "Adresse non chiffrée refusée : utilise https:// (http:// n'est accepté que pour cet ordinateur ou Tailscale).".into(),
                    ));
                }
            }
            _ => return Err(Erreur::Invalide("L'adresse doit commencer par https://".into())),
        }
        // Normalise : chemin vide ou « / » seulement.
        if u.path() != "/" && !u.path().is_empty() {
            return Err(Erreur::Invalide("L'adresse du serveur ne doit pas contenir de chemin.".into()));
        }
        u.set_path("/");
        Ok(Adresse { base: u })
    }

    /// `https://hote/api/v1` + chemin (qui doit commencer par `/` et rester dans l'API).
    pub fn api(&self, chemin: &str) -> Res<Url> {
        if !chemin.starts_with('/')
            || chemin.starts_with("//")
            || chemin.contains('\\')
            || chemin.contains('#')
            || chemin.bytes().any(|b| b < 0x20 || b == 0x7f)
        {
            return Err(Erreur::Invalide("Chemin d'API invalide.".into()));
        }
        let (chemin_seul, requete) = match chemin.split_once('?') {
            Some((c, r)) => (c, Some(r)),
            None => (chemin, None),
        };
        if chemin_seul.split('/').any(|seg| seg == ".." || seg == "." || seg.eq_ignore_ascii_case("%2e") || seg.eq_ignore_ascii_case("%2e%2e")) {
            return Err(Erreur::Invalide("Chemin d'API invalide.".into()));
        }
        if chemin_seul.to_ascii_lowercase().contains("%2f") || chemin_seul.to_ascii_lowercase().contains("%5c") {
            return Err(Erreur::Invalide("Chemin d'API invalide.".into()));
        }
        let mut u = self.base.clone();
        u.set_path(&format!("/api/v1{chemin_seul}"));
        u.set_query(requete);
        // Ceinture et bretelles : l'adresse finale doit rester sur le même serveur.
        if u.host_str() != self.base.host_str() || u.port_or_known_default() != self.base.port_or_known_default() {
            return Err(Erreur::Invalide("Chemin d'API invalide.".into()));
        }
        Ok(u)
    }

    /// Adresse du WebSocket (`wss://` ou `ws://` selon le cas).
    pub fn ws(&self) -> Res<Url> {
        let mut u = self.api("/ws")?;
        let schema = if u.scheme() == "https" { "wss" } else { "ws" };
        u.set_scheme(schema).map_err(|_| Erreur::Invalide("Adresse WebSocket invalide.".into()))?;
        Ok(u)
    }

    pub fn texte(&self) -> String {
        self.base.as_str().trim_end_matches('/').to_string()
    }

    pub fn hote_ip(&self) -> Option<IpAddr> {
        match self.base.host()? {
            Host::Ipv4(i) => Some(IpAddr::V4(i)),
            Host::Ipv6(i) => Some(IpAddr::V6(i)),
            Host::Domain(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_accepte() {
        assert_eq!(Adresse::analyser("https://concord.exemple.fr").unwrap().texte(), "https://concord.exemple.fr");
        assert_eq!(Adresse::analyser("https://exemple.fr:8443/").unwrap().texte(), "https://exemple.fr:8443");
    }

    #[test]
    fn http_seulement_en_local_ou_tailscale() {
        for ok in ["http://127.0.0.1:8443", "http://localhost:8443", "http://[::1]:8443", "http://100.101.102.103:8443", "http://100.64.0.1", "http://100.127.255.254"] {
            assert!(Adresse::analyser(ok).is_ok(), "{ok}");
        }
        for ko in [
            "http://exemple.fr",
            "http://192.168.1.10:8443",
            "http://10.0.0.1",
            "http://100.63.0.1",
            "http://100.128.0.1",
            "http://localhost.evil.com",
            "http://127.0.0.1.evil.com",
            "ftp://exemple.fr",
            "ws://127.0.0.1",
            "javascript:alert(1)",
            "https://user:mdp@exemple.fr",
            "https://exemple.fr/?a=b",
            "https://exemple.fr/chemin",
            "",
            "pas une adresse",
        ] {
            assert!(Adresse::analyser(ko).is_err(), "{ko}");
        }
    }

    #[test]
    fn chemins_surs() {
        let a = Adresse::analyser("https://exemple.fr").unwrap();
        assert_eq!(a.api("/moi").unwrap().as_str(), "https://exemple.fr/api/v1/moi");
        assert_eq!(a.api("/mp/boite?appareil=abcdefgh").unwrap().as_str(), "https://exemple.fr/api/v1/mp/boite?appareil=abcdefgh");
        for ko in ["moi", "//evil.com/x", "/../x", "/a/../b", "/a/./b", "/a\\b", "/a#b", "/a%2Fb", "/a%5cb", "/%2e%2e/x", "/a\nb", ""] {
            assert!(a.api(ko).is_err(), "{ko:?}");
        }
    }

    #[test]
    fn ws_suit_le_schema() {
        assert_eq!(Adresse::analyser("https://exemple.fr").unwrap().ws().unwrap().as_str(), "wss://exemple.fr/api/v1/ws");
        assert_eq!(Adresse::analyser("http://127.0.0.1:9").unwrap().ws().unwrap().as_str(), "ws://127.0.0.1:9/api/v1/ws");
    }
}
