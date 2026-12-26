//! Outils communs aux tests : un vrai serveur Concord sur un port local libre,
//! un petit client HTTP et un petit client WebSocket.
#![allow(dead_code)]

use concord_protocole::{CommandeWs, Evenement};
use concord_serveur::config::Config;
use concord_serveur::db::Db;
use concord_serveur::etat::{Etat, E};
use concord_serveur::securite::CleServeur;
use concord_serveur::{auth, build_router};
use futures_util::{SinkExt, StreamExt};
use reqwest::Method;
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

pub struct Srv {
    pub e: E,
    pub base: String,
    pub ws_url: String,
    http: reqwest::Client,
    code_premier: std::sync::Mutex<Option<String>>,
}

#[derive(Clone, Debug)]
pub struct U {
    pub id: String,
    pub pseudo: String,
    pub jeton: String,
    /// Code de secours reçu à l'inscription (vide pour une simple connexion).
    pub secours: String,
}

/// Complète un corps d'inscription avec ce que la loi exige : âge confirmé et politique acceptée.
pub fn insc(mut corps: Value) -> Value {
    let o = corps.as_object_mut().expect("un objet JSON");
    o.insert("politique_acceptee".into(), json!(concord_protocole::VERSION_POLITIQUE));
    o.insert("age_confirme".into(), json!(true));
    corps
}

pub const MDP: &str = "un-mot-de-passe-solide-42";

pub async fn demarrer() -> Srv {
    demarrer_avec(|_| {}).await
}

pub async fn demarrer_avec(regler: impl FnOnce(&mut Config)) -> Srv {
    // Un dossier de données à part pour chaque serveur de test (journal des suppressions, etc.).
    static COMPTEUR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dossier = std::env::temp_dir().join(format!("concord-test-{}-{}", std::process::id(), COMPTEUR.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dossier).expect("dossier de test");
    let mut cfg = Config::pour_tests(dossier);
    regler(&mut cfg);
    let db = Db::ouvrir(None).expect("base en mémoire");
    let e = Etat::nouveau(db, cfg, CleServeur::pour_tests()).expect("état");
    let code = auth::code_de_demarrage(&e).expect("code de démarrage");
    let ecouteur = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("port libre");
    let addr = ecouteur.local_addr().unwrap();
    let app = build_router(e.clone()).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move {
        axum::serve(ecouteur, app).await.unwrap();
    });
    Srv {
        e,
        base: format!("http://{addr}/api/v1"),
        ws_url: format!("ws://{addr}/api/v1/ws"),
        http: reqwest::Client::builder().timeout(Duration::from_secs(20)).build().unwrap(),
        code_premier: std::sync::Mutex::new(code),
    }
}

impl Srv {
    pub async fn req(&self, m: Method, chemin: &str, jeton: Option<&str>, corps: Option<Value>) -> (u16, Value) {
        let (s, v, _) = self.req_complet(m, chemin, jeton, corps).await;
        (s, v)
    }

    pub async fn req_complet(
        &self,
        m: Method,
        chemin: &str,
        jeton: Option<&str>,
        corps: Option<Value>,
    ) -> (u16, Value, reqwest::header::HeaderMap) {
        let mut r = self.http.request(m, format!("{}{chemin}", self.base));
        if let Some(j) = jeton {
            r = r.bearer_auth(j);
        }
        if let Some(c) = corps {
            r = r.json(&c);
        }
        let rep = r.send().await.expect("requête");
        let statut = rep.status().as_u16();
        let h = rep.headers().clone();
        let txt = rep.text().await.unwrap_or_default();
        (statut, serde_json::from_str(&txt).unwrap_or(Value::Null), h)
    }

    /// Envoie du texte brut (pour tester les corps mal formés ou énormes).
    pub async fn brut(&self, m: Method, chemin: &str, jeton: Option<&str>, corps: Vec<u8>) -> u16 {
        let mut r = self.http.request(m, format!("{}{chemin}", self.base)).header("content-type", "application/json");
        if let Some(j) = jeton {
            r = r.bearer_auth(j);
        }
        r.body(corps).send().await.map(|r| r.status().as_u16()).unwrap_or(0)
    }

    pub async fn get(&self, chemin: &str, u: &U) -> (u16, Value) {
        self.req(Method::GET, chemin, Some(&u.jeton), None).await
    }
    pub async fn post(&self, chemin: &str, u: &U, c: Value) -> (u16, Value) {
        self.req(Method::POST, chemin, Some(&u.jeton), Some(c)).await
    }
    pub async fn put(&self, chemin: &str, u: &U, c: Value) -> (u16, Value) {
        self.req(Method::PUT, chemin, Some(&u.jeton), Some(c)).await
    }
    pub async fn put_vide(&self, chemin: &str, u: &U) -> (u16, Value) {
        self.req(Method::PUT, chemin, Some(&u.jeton), None).await
    }
    pub async fn patch(&self, chemin: &str, u: &U, c: Value) -> (u16, Value) {
        self.req(Method::PATCH, chemin, Some(&u.jeton), Some(c)).await
    }
    pub async fn delete(&self, chemin: &str, u: &U) -> (u16, Value) {
        self.req(Method::DELETE, chemin, Some(&u.jeton), None).await
    }

    /// Crée un compte. Le tout premier compte reçoit automatiquement le code de démarrage.
    pub async fn inscrire(&self, pseudo: &str) -> U {
        let code = self.code_premier.lock().unwrap().take();
        let (s, v) = self
            .req(
                Method::POST,
                "/inscription",
                None,
                Some(insc(json!({"pseudo": pseudo, "mot_de_passe": MDP, "code_invitation": code}))),
            )
            .await;
        assert_eq!(s, 201, "inscription de {pseudo} : {v}");
        U {
            id: v["moi"]["id"].as_str().unwrap().into(),
            pseudo: pseudo.into(),
            jeton: v["jeton"].as_str().unwrap().into(),
            secours: v["code_secours"].as_str().expect("code de secours à l'inscription").into(),
        }
    }

    pub async fn connecter(&self, pseudo: &str) -> U {
        let (s, v) = self.req(Method::POST, "/connexion", None, Some(json!({"pseudo": pseudo, "mot_de_passe": MDP}))).await;
        assert_eq!(s, 200, "connexion de {pseudo} : {v}");
        U {
            id: v["moi"]["id"].as_str().unwrap().into(),
            pseudo: pseudo.into(),
            jeton: v["jeton"].as_str().unwrap().into(),
            secours: String::new(),
        }
    }

    /// `u` crée une communauté ; renvoie (id communauté, id du premier salon texte).
    pub async fn communaute(&self, u: &U, nom: &str) -> (String, String) {
        let (s, v) = self.post("/communautes", u, json!({"nom": nom})).await;
        assert_eq!(s, 201, "création de communauté : {v}");
        let id = v["communaute"]["id"].as_str().or(v["id"].as_str()).expect("id communauté").to_string();
        let (s, d) = self.get(&format!("/communautes/{id}"), u).await;
        assert_eq!(s, 200, "détail : {d}");
        let salon = d["salons"].as_array().unwrap().iter().find(|x| x["genre"] == "texte").expect("un salon texte")["id"]
            .as_str()
            .unwrap()
            .to_string();
        (id, salon)
    }

    /// `proprio` invite, `invite` rejoint.
    pub async fn faire_rejoindre(&self, proprio: &U, comm: &str, invite: &U) {
        let (s, v) = self.post(&format!("/communautes/{comm}/invitations"), proprio, json!({})).await;
        assert_eq!(s, 201, "invitation : {v}");
        let code = v["code"].as_str().unwrap().to_string();
        let (s, v) = self.post(&format!("/invitations/{code}/rejoindre"), invite, json!({})).await;
        assert!(s == 200 || s == 201, "rejoindre : {s} {v}");
    }

    pub async fn salon(&self, u: &U, comm: &str, nom: &str, genre: &str) -> String {
        let (s, v) = self.post(&format!("/communautes/{comm}/salons"), u, json!({"nom": nom, "genre": genre})).await;
        assert_eq!(s, 201, "création de salon : {v}");
        v["id"].as_str().unwrap().to_string()
    }

    pub async fn role(&self, u: &U, comm: &str, nom: &str, permissions: u64) -> String {
        let (s, v) = self.post(&format!("/communautes/{comm}/roles"), u, json!({"nom": nom, "permissions": permissions})).await;
        assert_eq!(s, 201, "création de rôle : {v}");
        v["id"].as_str().unwrap().to_string()
    }

    /// L'identifiant du rôle « tout le monde » d'une communauté.
    pub async fn role_defaut(&self, u: &U, comm: &str) -> String {
        let (st, d) = self.get(&format!("/communautes/{comm}"), u).await;
        assert_eq!(st, 200, "détail : {d}");
        d["roles"].as_array().unwrap().iter().find(|r| r["defaut"] == true).expect("rôle par défaut")["id"].as_str().unwrap().to_string()
    }

    pub async fn message(&self, u: &U, salon: &str, texte: &str) -> Value {
        let (s, v) = self.post(&format!("/salons/{salon}/messages"), u, json!({"texte": texte})).await;
        assert_eq!(s, 201, "envoi de message : {v}");
        v
    }

    /// Envoie un fichier dans un salon (corps brut). Renvoie (statut, JSON).
    pub async fn televerser(&self, salon: &str, u: &U, nom: &str, octets: Vec<u8>) -> (u16, Value) {
        let (s, v, _) = self.televerser_complet(salon, Some(&u.jeton), nom, octets).await;
        (s, v)
    }

    pub async fn televerser_complet(
        &self,
        salon: &str,
        jeton: Option<&str>,
        nom: &str,
        octets: Vec<u8>,
    ) -> (u16, Value, reqwest::header::HeaderMap) {
        let mut r = self
            .http
            .post(format!("{}/salons/{salon}/fichiers", self.base))
            .query(&[("nom", nom)])
            .header("content-type", "application/octet-stream")
            .body(octets);
        if let Some(j) = jeton {
            r = r.bearer_auth(j);
        }
        let rep = r.send().await.expect("envoi du fichier");
        let statut = rep.status().as_u16();
        let h = rep.headers().clone();
        let txt = rep.text().await.unwrap_or_default();
        (statut, serde_json::from_str(&txt).unwrap_or(Value::Null), h)
    }

    /// Télécharge un fichier : (statut, en-têtes, octets).
    pub async fn telecharger(&self, id: &str, jeton: Option<&str>) -> (u16, reqwest::header::HeaderMap, Vec<u8>) {
        let mut r = self.http.get(format!("{}/fichiers/{id}", self.base));
        if let Some(j) = jeton {
            r = r.bearer_auth(j);
        }
        let rep = r.send().await.expect("téléchargement");
        let statut = rep.status().as_u16();
        let h = rep.headers().clone();
        (statut, h, rep.bytes().await.map(|b| b.to_vec()).unwrap_or_default())
    }

    /// Envoie des octets bruts (images de profil) avec la méthode donnée. Renvoie (statut, JSON).
    pub async fn octets(&self, m: Method, chemin: &str, jeton: Option<&str>, octets: Vec<u8>) -> (u16, Value) {
        let mut r = self.http.request(m, format!("{}{chemin}", self.base)).header("content-type", "application/octet-stream").body(octets);
        if let Some(j) = jeton {
            r = r.bearer_auth(j);
        }
        let rep = r.send().await.expect("envoi d'octets");
        let statut = rep.status().as_u16();
        let txt = rep.text().await.unwrap_or_default();
        (statut, serde_json::from_str(&txt).unwrap_or(Value::Null))
    }

    /// Lit des octets (image) : (statut, en-têtes, octets).
    pub async fn lire_octets(&self, chemin: &str, jeton: Option<&str>) -> (u16, reqwest::header::HeaderMap, Vec<u8>) {
        let mut r = self.http.get(format!("{}{chemin}", self.base));
        if let Some(j) = jeton {
            r = r.bearer_auth(j);
        }
        let rep = r.send().await.expect("lecture d'octets");
        let statut = rep.status().as_u16();
        let h = rep.headers().clone();
        (statut, h, rep.bytes().await.map(|b| b.to_vec()).unwrap_or_default())
    }

    pub fn compter(&self, sql: &str) -> i64 {
        self.e.db.avec(|c| Ok(c.query_row(sql, [], |r| r.get::<_, i64>(0))?)).unwrap()
    }
}

// ───────────────────────────── WebSocket ─────────────────────────────

pub struct Ws {
    s: WebSocketStream<MaybeTlsStream<TcpStream>>,
    /// La liste d'appels ouverts que le serveur envoie juste après `Pret`.
    pub actifs: Option<Evenement>,
}

impl Ws {
    /// Ouvre la connexion SANS s'authentifier.
    pub async fn ouvrir_nu(srv: &Srv) -> Ws {
        let (s, _) = tokio_tungstenite::connect_async(srv.ws_url.as_str()).await.expect("connexion ws");
        Ws { s, actifs: None }
    }

    /// Ouvre, s'authentifie et attend `Pret`.
    pub async fn ouvrir(srv: &Srv, u: &U) -> Ws {
        let mut w = Self::ouvrir_nu(srv).await;
        w.envoyer(CommandeWs::Auth { jeton: u.jeton.clone(), appareil_id: None }).await;
        match w.recevoir().await {
            Some(Evenement::Pret { utilisateur_id, .. }) => assert_eq!(utilisateur_id, u.id),
            autre => panic!("Pret attendu, reçu {autre:?}"),
        }
        match w.recevoir().await {
            Some(e @ Evenement::AppelsActifs { .. }) => w.actifs = Some(e),
            autre => panic!("AppelsActifs attendu après Pret, reçu {autre:?}"),
        }
        w
    }

    pub async fn envoyer(&mut self, c: CommandeWs) {
        self.s.send(Message::Text(serde_json::to_string(&c).unwrap().into())).await.expect("envoi ws");
    }

    pub async fn envoyer_brut(&mut self, t: &str) {
        let _ = self.s.send(Message::Text(t.to_string().into())).await;
    }

    /// Prochain événement (3 s max) ; `None` si la connexion est fermée ou silencieuse.
    pub async fn recevoir(&mut self) -> Option<Evenement> {
        loop {
            match tokio::time::timeout(Duration::from_secs(3), self.s.next()).await {
                Ok(Some(Ok(Message::Text(t)))) => {
                    return Some(serde_json::from_str::<Evenement>(&t).unwrap_or_else(|e| panic!("événement illisible ({e}) : {t}")))
                }
                Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => continue,
                _ => return None,
            }
        }
    }

    /// Attend un événement qui satisfait `f` (en ignorant les autres).
    pub async fn attendre(&mut self, f: impl Fn(&Evenement) -> bool) -> Evenement {
        for _ in 0..40 {
            match self.recevoir().await {
                Some(e) if f(&e) => return e,
                Some(_) => continue,
                None => panic!("la connexion s'est arrêtée avant l'événement attendu"),
            }
        }
        panic!("événement attendu jamais reçu");
    }

    /// Vrai si, pendant `ms` millisecondes, AUCUN événement ne satisfait `f`.
    pub async fn rien_pendant(&mut self, ms: u64, f: impl Fn(&Evenement) -> bool) -> bool {
        let fin = tokio::time::Instant::now() + Duration::from_millis(ms);
        loop {
            let reste = fin.saturating_duration_since(tokio::time::Instant::now());
            if reste.is_zero() {
                return true;
            }
            match tokio::time::timeout(reste, self.s.next()).await {
                Ok(Some(Ok(Message::Text(t)))) => {
                    if let Ok(e) = serde_json::from_str::<Evenement>(&t) {
                        if f(&e) {
                            return false;
                        }
                    }
                }
                Ok(Some(Ok(_))) => {}
                Ok(_) => return true, // connexion fermée : plus rien ne viendra
                Err(_) => return true,
            }
        }
    }

    /// Vrai si le serveur ferme la connexion dans les 3 secondes.
    pub async fn est_fermee(&mut self) -> bool {
        loop {
            match tokio::time::timeout(Duration::from_secs(3), self.s.next()).await {
                Ok(Some(Ok(Message::Close(_)))) | Ok(None) | Ok(Some(Err(_))) => return true,
                Ok(Some(Ok(_))) => continue,
                Err(_) => return false,
            }
        }
    }
}
