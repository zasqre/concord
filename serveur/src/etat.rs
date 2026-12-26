//! L'état partagé du serveur : base, clés, limiteur, connexions en direct, salons vocaux.

use concord_protocole::{Evenement, EtatAppel, ParticipantVoix};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::{mpsc, Semaphore};

use crate::config::Config;
use crate::db::Db;
use crate::erreur::Res;
use crate::limiteur::Limiteur;
use crate::securite::{self, CleServeur};
use crate::util::maintenant_ms;

pub type E = Arc<Etat>;

pub struct Etat {
    pub db: Db,
    pub cfg: Config,
    pub cle: CleServeur,
    pub lim: Limiteur,
    pub hub: Hub,
    pub voix: Voix,
    /// Limite le nombre de hachages Argon2 en même temps (mémoire et processeur).
    pub hachages: Semaphore,
    /// Empreinte factice : sert à « faire semblant » de vérifier un mot de passe quand le
    /// pseudo n'existe pas, pour qu'on ne puisse pas deviner quels pseudos existent
    /// en mesurant le temps de réponse.
    pub faux_hash: String,
    /// Dernier message de chaque (salon, utilisateur), pour le mode lent.
    pub lent: Mutex<HashMap<(String, String), i64>>,
}

impl Etat {
    pub fn nouveau(db: Db, cfg: Config, cle: CleServeur) -> Result<E, String> {
        let faux_hash = securite::hacher_mdp("mot de passe factice", cfg.argon2_m_kib, cfg.argon2_t)?;
        let hachages = Semaphore::new(cfg.hachages_simultanes);
        Ok(Arc::new(Etat {
            db,
            cfg,
            cle,
            lim: Limiteur::nouveau(),
            hub: Hub::default(),
            voix: Voix::default(),
            hachages,
            faux_hash,
            lent: Mutex::new(HashMap::new()),
        }))
    }

    /// Adresse du client. Derrière un reverse-proxy de confiance (Caddy, nginx…), on lit le
    /// DERNIER élément de `X-Forwarded-For`, celui que NOTRE proxy a ajouté. Les éléments
    /// précédents peuvent être inventés par l'attaquant.
    pub fn ip_client(&self, pair: SocketAddr, x_forwarded_for: Option<&str>) -> IpAddr {
        if self.cfg.proxy_de_confiance {
            if let Some(v) = x_forwarded_for {
                if let Some(dernier) = v.rsplit(',').next() {
                    if let Ok(ip) = dernier.trim().parse::<IpAddr>() {
                        return ip;
                    }
                }
            }
        }
        pair.ip()
    }

    pub fn diffuser(&self, destinataires: &[String], ev: &Evenement) {
        if destinataires.is_empty() {
            return;
        }
        let Ok(txt) = serde_json::to_string(ev) else { return };
        let msg = Arc::new(txt);
        for u in destinataires {
            self.hub.envoyer(u, &msg);
        }
    }

    /// Variante où le contenu dépend du destinataire (ex. tes droits dans un salon).
    pub fn diffuser_par(&self, destinataires: &[String], f: impl Fn(&str) -> Option<Evenement>) {
        for u in destinataires {
            if let Some(ev) = f(u) {
                if let Ok(txt) = serde_json::to_string(&ev) {
                    self.hub.envoyer(u, &Arc::new(txt));
                }
            }
        }
    }

    /// Membres d'une communauté qui sont connectés en ce moment.
    pub fn en_ligne_dans(&self, communaute_id: &str) -> Res<Vec<String>> {
        let en_ligne: HashSet<String> = self.hub.utilisateurs_en_ligne().into_iter().collect();
        if en_ligne.is_empty() {
            return Ok(vec![]);
        }
        self.db.avec(|c| {
            let mut st = c.prepare_cached("SELECT utilisateur_id FROM membres WHERE communaute_id = ?1")?;
            let ids = st
                .query_map([communaute_id], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ids.into_iter().filter(|u| en_ligne.contains(u)).collect())
        })
    }

    /// Membres connectés qui ont le droit de VOIR ce salon.
    pub fn en_ligne_voyant_salon(&self, salon_id: &str) -> Res<Vec<String>> {
        let en_ligne: HashSet<String> = self.hub.utilisateurs_en_ligne().into_iter().collect();
        if en_ligne.is_empty() {
            return Ok(vec![]);
        }
        self.db.avec(|c| {
            let Some(comm) = crate::permissions::communaute_du_salon(c, salon_id)? else {
                return Ok(vec![]);
            };
            let mut st = c.prepare_cached("SELECT utilisateur_id FROM membres WHERE communaute_id = ?1")?;
            let ids = st
                .query_map([&comm], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            let mut res = vec![];
            for u in ids.into_iter().filter(|u| en_ligne.contains(u)) {
                if let Some(m) = crate::permissions::info_membre(c, &comm, &u)? {
                    let p = crate::permissions::perms_salon(c, &m, salon_id)?;
                    if p & concord_protocole::perms::VOIR_SALON != 0 {
                        res.push(u);
                    }
                }
            }
            Ok(res)
        })
    }

    /// Tous ceux qui partagent au moins une communauté avec `utilisateur` et sont connectés
    /// (pour annoncer sa présence).
    pub fn voisins_en_ligne(&self, utilisateur: &str) -> Res<Vec<String>> {
        let en_ligne: HashSet<String> = self.hub.utilisateurs_en_ligne().into_iter().collect();
        self.db.avec(|c| {
            let mut st = c.prepare_cached(
                "SELECT DISTINCT b.utilisateur_id FROM membres a
                 JOIN membres b ON a.communaute_id = b.communaute_id
                 WHERE a.utilisateur_id = ?1",
            )?;
            let ids = st
                .query_map([utilisateur], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ids.into_iter().filter(|u| en_ligne.contains(u)).collect())
        })
    }

    /// Coupe les connexions d'une session et prévient les autres que la personne est partie.
    pub fn fermer_session(&self, jeton_hash: &str, raison: &str) {
        for uid in self.hub.fermer_session(jeton_hash, raison) {
            self.annoncer_presence(&uid);
        }
    }

    /// Coupe toutes les connexions d'une personne (sauf celles d'une session) et annonce son départ si elle n'en a plus.
    pub fn fermer_utilisateur(&self, utilisateur: &str, sauf_jeton_hash: Option<&str>, raison: &str) {
        for uid in self.hub.fermer_utilisateur(utilisateur, sauf_jeton_hash, raison) {
            self.annoncer_presence(&uid);
        }
    }

    pub fn annoncer_presence(&self, utilisateur: &str) {
        let Ok(voisins) = self.voisins_en_ligne(utilisateur) else { return };
        let Ok(Some(u)) = self.db.avec(|c| crate::lecteurs::utilisateur_public(c, &self.hub, utilisateur)) else {
            return;
        };
        self.diffuser(
            &voisins,
            &Evenement::Presence {
                utilisateur_id: u.id,
                presence: u.presence,
                statut_texte: u.statut_texte,
            },
        );
    }

    /// Envoie à toutes les personnes connectées qui peuvent voir ce profil (et à tes autres appareils) la version à jour.
    pub fn annoncer_profil(&self, utilisateur: &str) {
        let Ok(mut dest) = self.voisins_en_ligne(utilisateur) else { return };
        let Ok(Some(u)) = self.db.avec(|c| crate::lecteurs::utilisateur_public(c, &self.hub, utilisateur)) else {
            return;
        };
        if !dest.iter().any(|d| d == utilisateur) {
            dest.push(utilisateur.to_string());
        }
        // Les contacts (hors communauté commune) la reçoivent aussi.
        let contacts = self
            .db
            .avec(|c| {
                let mut st = c.prepare_cached("SELECT CASE WHEN a_id = ?1 THEN b_id ELSE a_id END FROM contacts WHERE a_id = ?1 OR b_id = ?1")?;
                let lignes = st.query_map([utilisateur], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
                Ok(lignes)
            })
            .unwrap_or_default();
        for c in contacts {
            if self.hub.en_ligne(&c) && !dest.contains(&c) {
                dest.push(c);
            }
        }
        self.diffuser(&dest, &Evenement::ProfilMaj(u));
    }

    /// Mode lent : vrai si `utilisateur` doit encore attendre dans ce salon.
    pub fn mode_lent_restant(&self, salon: &str, utilisateur: &str, delai_s: u32) -> Option<u64> {
        if delai_s == 0 {
            return None;
        }
        let maintenant = maintenant_ms();
        let mut m = self.lent.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() > 50_000 {
            m.retain(|_, t| maintenant - *t < 6 * 3600 * 1000);
        }
        let cle = (salon.to_string(), utilisateur.to_string());
        if let Some(dernier) = m.get(&cle) {
            let ecoule = maintenant - dernier;
            let attendre = delai_s as i64 * 1000;
            if ecoule < attendre {
                return Some(((attendre - ecoule) as u64).div_ceil(1000));
            }
        }
        m.insert(cle, maintenant);
        None
    }
}

// ───────────────────────────── Connexions en direct ─────────────────────────────

pub struct Connexion {
    pub id: u64,
    pub utilisateur_id: String,
    pub jeton_hash: String,
    pub tx: mpsc::Sender<Arc<String>>,
}

#[derive(Default)]
pub struct Hub {
    par_utilisateur: Mutex<HashMap<String, Vec<Connexion>>>,
    prochain: AtomicU64,
}

impl Hub {
    fn verrou(&self) -> MutexGuard<'_, HashMap<String, Vec<Connexion>>> {
        self.par_utilisateur.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn nouvel_id(&self) -> u64 {
        self.prochain.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn ajouter(&self, c: Connexion) -> usize {
        let mut m = self.verrou();
        let v = m.entry(c.utilisateur_id.clone()).or_default();
        v.push(c);
        v.len()
    }

    /// Retire une connexion. Renvoie `true` si c'était la dernière de cet utilisateur.
    pub fn retirer(&self, utilisateur: &str, id: u64) -> bool {
        let mut m = self.verrou();
        if let Some(v) = m.get_mut(utilisateur) {
            v.retain(|c| c.id != id);
            if v.is_empty() {
                m.remove(utilisateur);
                return true;
            }
        }
        false
    }

    pub fn en_ligne(&self, utilisateur: &str) -> bool {
        self.verrou().contains_key(utilisateur)
    }

    pub fn nb_connexions(&self, utilisateur: &str) -> usize {
        self.verrou().get(utilisateur).map_or(0, |v| v.len())
    }

    pub fn utilisateurs_en_ligne(&self) -> Vec<String> {
        self.verrou().keys().cloned().collect()
    }

    /// Envoie à toutes les connexions de l'utilisateur. Une connexion trop lente
    /// (file pleine) est coupée plutôt que de faire grossir la mémoire du serveur.
    pub fn envoyer(&self, utilisateur: &str, msg: &Arc<String>) {
        let mut m = self.verrou();
        if let Some(v) = m.get_mut(utilisateur) {
            v.retain(|c| c.tx.try_send(msg.clone()).is_ok());
            if v.is_empty() {
                m.remove(utilisateur);
            }
        }
    }

    /// Envoie à UNE connexion précise (utile pour la voix).
    pub fn envoyer_connexion(&self, utilisateur: &str, id: u64, msg: &Arc<String>) {
        let mut m = self.verrou();
        if let Some(v) = m.get_mut(utilisateur) {
            v.retain(|c| c.id != id || c.tx.try_send(msg.clone()).is_ok());
            if v.is_empty() {
                m.remove(utilisateur);
            }
        }
    }

    /// Coupe les connexions d'une session (déconnexion, session révoquée).
    /// Renvoie les personnes qui n'ont plus aucune connexion (il faut alors annoncer qu'elles sont hors ligne).
    pub fn fermer_session(&self, jeton_hash: &str, raison: &str) -> Vec<String> {
        self.fermer_si(|c| c.jeton_hash == jeton_hash, raison)
    }

    /// Coupe toutes les connexions d'un utilisateur, sauf éventuellement celles d'une session.
    pub fn fermer_utilisateur(&self, utilisateur: &str, sauf_jeton_hash: Option<&str>, raison: &str) -> Vec<String> {
        self.fermer_si(
            |c| c.utilisateur_id == utilisateur && Some(c.jeton_hash.as_str()) != sauf_jeton_hash,
            raison,
        )
    }

    fn fermer_si(&self, test: impl Fn(&Connexion) -> bool, raison: &str) -> Vec<String> {
        let txt = serde_json::to_string(&Evenement::Fermeture { raison: raison.to_string() }).unwrap_or_default();
        let msg = Arc::new(txt);
        let mut m = self.verrou();
        let mut hors_ligne = Vec::new();
        for (uid, v) in m.iter_mut() {
            v.retain(|c| {
                if test(c) {
                    let _ = c.tx.try_send(msg.clone());
                    false // on retire : l'expéditeur est détruit, la tâche WebSocket se termine
                } else {
                    true
                }
            });
            if v.is_empty() {
                hors_ligne.push(uid.clone());
            }
        }
        m.retain(|_, v| !v.is_empty());
        hors_ligne
    }
}

// ───────────────────────────── Voix et appels ─────────────────────────────

#[derive(Clone, Debug)]
pub struct EnVoix {
    pub connexion: u64,
    pub participant: ParticipantVoix,
}

#[derive(Clone, Debug)]
pub struct SalonVoix {
    pub communaute_id: String,
    pub participants: Vec<EnVoix>,
}

/// Une personne seule dans un appel : au bout de ce délai, l'appel se ferme.
pub const DELAI_SEUL_MS: i64 = 5 * 60_000;

/// Le délai réellement appliqué : 5 minutes, sauf `CONCORD_DELAI_APPEL_SEUL_MS` (entre 1 s et 1 h), qui sert aux essais
/// automatiques (on n'attend pas 5 minutes pour vérifier que l'appel se ferme).
pub fn delai_seul_ms() -> i64 {
    static D: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *D.get_or_init(|| {
        std::env::var("CONCORD_DELAI_APPEL_SEUL_MS")
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|v| (1000..=3_600_000).contains(v))
            .unwrap_or(DELAI_SEUL_MS)
    })
}

/// Un appel direct entre deux personnes.
///
/// Quitter un appel ne le coupe PAS pour l'autre : chacun a une « présence » (la connexion avec laquelle
/// il est dans l'appel, ou rien s'il est parti ou n'est pas encore venu). L'appel se ferme quand plus
/// personne n'y est, ou quand une seule personne y reste plus de `DELAI_SEUL_MS`.
#[derive(Clone, Debug)]
pub struct Appel {
    pub id: String,
    pub appelant: String,
    pub pseudo_appelant: String,
    pub appele: String,
    /// `Sonne` tant que la personne appelée n'est jamais venue, `EnCours` ensuite.
    pub etat: EtatAppel,
    pub conn_appelant: Option<u64>,
    pub conn_appele: Option<u64>,
    pub cree_le: i64,
    /// Depuis quand une seule personne (ou aucune) est dans l'appel ; `None` quand ils sont deux.
    pub seul_depuis: Option<i64>,
}

impl Appel {
    pub fn participant(&self, uid: &str) -> bool {
        self.appelant == uid || self.appele == uid
    }
    pub fn autre(&self, uid: &str) -> &str {
        if self.appelant == uid {
            &self.appele
        } else {
            &self.appelant
        }
    }
    pub fn conn_de(&self, uid: &str) -> Option<u64> {
        if self.appelant == uid {
            self.conn_appelant
        } else if self.appele == uid {
            self.conn_appele
        } else {
            None
        }
    }
    pub fn mettre_conn(&mut self, uid: &str, c: Option<u64>) {
        if self.appelant == uid {
            self.conn_appelant = c;
        } else if self.appele == uid {
            self.conn_appele = c;
        }
    }
    pub fn presents(&self) -> Vec<String> {
        let mut v = vec![];
        if self.conn_appelant.is_some() {
            v.push(self.appelant.clone());
        }
        if self.conn_appele.is_some() {
            v.push(self.appele.clone());
        }
        v
    }
    pub fn nb_presents(&self) -> usize {
        usize::from(self.conn_appelant.is_some()) + usize::from(self.conn_appele.is_some())
    }
    /// Quand l'appel se fermera tout seul (si une seule personne y reste).
    pub fn expire_le(&self) -> Option<i64> {
        self.seul_depuis.map(|t| t + delai_seul_ms())
    }
}

/// Un appel manqué pendant qu'on était hors ligne : (appelant, pseudo, quand).
pub type AppelManque = (String, String, i64);

#[derive(Default)]
pub struct VoixInterne {
    pub salons: HashMap<String, SalonVoix>,
    /// Où est chaque utilisateur en ce moment : (salon, connexion).
    pub place: HashMap<String, (String, u64)>,
    pub appels: HashMap<String, Appel>,
    /// L'appel dans lequel chaque utilisateur est PRÉSENT à cet instant (pas ceux qu'il a quittés).
    pub appel_de: HashMap<String, String>,
    /// Appels manqués par quelqu'un de hors ligne, à lui annoncer à sa prochaine connexion.
    pub manques: HashMap<String, Vec<AppelManque>>,
}

#[derive(Default)]
pub struct Voix {
    inner: Mutex<VoixInterne>,
}

impl Voix {
    pub fn verrou(&self) -> MutexGuard<'_, VoixInterne> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}
