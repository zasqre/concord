//! Un vrai serveur Concord dans le test, et des « postes » (un poste = un Mac avec son propre
//! dossier de données et son propre trousseau).
#![allow(dead_code)]

use concord_coeur::client::Client;
use concord_coeur::stockage::CoffreMemoire;
use concord_protocole::{Inscription, VERSION_POLITIQUE};
use concord_serveur::config::Config;
use concord_serveur::db::Db;
use concord_serveur::etat::{Etat, E};
use concord_serveur::securite::CleServeur;
use concord_serveur::{auth, build_router};
use reqwest::Method;
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

pub const MDP: &str = "un-mot-de-passe-solide-42";
static COMPTEUR: AtomicU32 = AtomicU32::new(0);

pub struct Monde {
    pub e: E,
    pub url: String,
    code_premier: Mutex<Option<String>>,
}

pub struct Poste {
    pub dossier: PathBuf,
    pub coffre: CoffreMemoire,
}

impl Poste {
    pub fn nouveau() -> Poste {
        let n = COMPTEUR.fetch_add(1, Ordering::SeqCst);
        let dossier = std::env::temp_dir().join(format!("concord-coeur-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dossier);
        Poste { dossier, coffre: CoffreMemoire::default() }
    }
}

impl Drop for Poste {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dossier);
    }
}

pub async fn demarrer() -> Monde {
    let cfg = Config::pour_tests(std::env::temp_dir());
    let db = Db::ouvrir(None).expect("base en mémoire");
    let e = Etat::nouveau(db, cfg, CleServeur::pour_tests()).expect("état");
    let code = auth::code_de_demarrage(&e).expect("code de démarrage");
    let ecouteur = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("port libre");
    let addr = ecouteur.local_addr().unwrap();
    let app = build_router(e.clone()).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move {
        axum::serve(ecouteur, app).await.unwrap();
    });
    Monde { e, url: format!("http://{addr}"), code_premier: Mutex::new(code) }
}

impl Monde {
    /// Le code de démarrage affiché au premier lancement du serveur (valable pour le tout premier compte).
    pub fn code_premier(&self) -> Option<String> {
        self.code_premier.lock().unwrap().take()
    }

    pub async fn inscrire(&self, pseudo: &str, poste: &Poste) -> Client {
        let code = self.code_premier.lock().unwrap().take();
        Client::inscrire(
            &self.url,
            &poste.dossier,
            &poste.coffre,
            Inscription {
                pseudo: pseudo.into(),
                mot_de_passe: MDP.into(),
                code_invitation: code,
                politique_acceptee: Some(VERSION_POLITIQUE),
                age_confirme: true,
            },
        )
        .await
        .unwrap_or_else(|e| panic!("inscription de {pseudo} : {e}"))
    }

    pub async fn connecter(&self, pseudo: &str, poste: &Poste) -> Client {
        Client::connecter(&self.url, &poste.dossier, &poste.coffre, pseudo, MDP)
            .await
            .unwrap_or_else(|e| panic!("connexion de {pseudo} : {e}"))
    }

    /// `a` crée une communauté et y invite `autres` : ils peuvent alors s'écrire en privé.
    pub async fn rapprocher(&self, a: &Client, autres: &[&Client]) -> String {
        let v = a.api().appeler(Method::POST, "/communautes", Some(&json!({"nom": "Maison"}))).await.expect("communauté");
        let comm = v["communaute"]["id"].as_str().or(v["id"].as_str()).expect("id").to_string();
        for b in autres {
            let inv = a.api().appeler(Method::POST, &format!("/communautes/{comm}/invitations"), Some(&json!({}))).await.expect("invitation");
            let code = inv["code"].as_str().expect("code").to_string();
            b.api().appeler(Method::POST, &format!("/invitations/{code}/rejoindre"), Some(&json!({}))).await.expect("rejoindre");
        }
        comm
    }

    /// Tout ce que la base du serveur contient, en octets (pour chercher un secret dedans).
    pub fn toute_la_base(&self) -> Vec<Vec<u8>> {
        use concord_serveur::erreur::Res;
        let r: Res<Vec<Vec<u8>>> = self.e.db.avec(|c| {
            let mut sortie = vec![];
            let tables: Vec<String> = c
                .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            for t in tables {
                let mut st = c.prepare(&format!("SELECT * FROM \"{t}\""))?;
                let n = st.column_count();
                let mut lignes = st.query([])?;
                while let Some(l) = lignes.next()? {
                    for i in 0..n {
                        use rusqlite::types::ValueRef;
                        match l.get_ref(i)? {
                            ValueRef::Text(b) | ValueRef::Blob(b) => sortie.push(b.to_vec()),
                            ValueRef::Integer(x) => sortie.push(x.to_string().into_bytes()),
                            _ => {}
                        }
                    }
                }
            }
            Ok(sortie)
        });
        r.expect("lecture de la base")
    }

    pub fn sql(&self, requete: &str, params: &[&dyn rusqlite::ToSql]) -> usize {
        use concord_serveur::erreur::Res;
        let r: Res<usize> = self.e.db.avec(|c| Ok(c.execute(requete, params)?));
        r.expect("requête")
    }
}

/// Cherche `secret` dans les données brutes, en clair OU encodé en base64 (3 décalages) ou en hexadécimal.
pub fn contient_le_secret(donnees: &[Vec<u8>], secret: &str) -> bool {
    use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD};
    use base64::Engine;
    let mut formes: Vec<Vec<u8>> = vec![secret.as_bytes().to_vec()];
    let hex: String = secret.bytes().map(|b| format!("{b:02x}")).collect();
    formes.push(hex.into_bytes());
    for decalage in 0..3 {
        let mut d = vec![b'#'; decalage];
        d.extend(secret.as_bytes());
        for enc in [STANDARD.encode(&d), STANDARD_NO_PAD.encode(&d), URL_SAFE_NO_PAD.encode(&d)] {
            // Le début et la fin dépendent du décalage : on garde le milieu, stable.
            let milieu = &enc[4..enc.len().saturating_sub(4).max(5)];
            if milieu.len() >= 6 {
                formes.push(milieu.as_bytes().to_vec());
            }
        }
    }
    donnees.iter().any(|d| formes.iter().any(|f| d.windows(f.len()).any(|w| w == f.as_slice())))
}

pub fn texte_de(v: &Value, cle: &str) -> String {
    v[cle].as_str().unwrap_or_default().to_string()
}
