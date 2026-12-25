//! Limiteur de débit en mémoire (fenêtres fixes).
//!
//! Sert contre la force brute, le « credential stuffing » et le spam.
//! On ne garde rien sur disque : un redémarrage remet les compteurs à zéro.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Fenetre {
    debut: Instant,
    compte: u32,
}

#[derive(Default)]
pub struct Limiteur {
    cases: Mutex<HashMap<String, Fenetre>>,
}

const TAILLE_MAX: usize = 200_000;

impl Limiteur {
    pub fn nouveau() -> Self {
        Self::default()
    }

    fn verrou(&self) -> std::sync::MutexGuard<'_, HashMap<String, Fenetre>> {
        // Un verrou « empoisonné » (panique ailleurs) ne doit pas bloquer tout le serveur.
        self.cases.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Compte un essai. `Err(secondes)` si la limite est dépassée.
    pub fn essayer(&self, cle: &str, max: u32, fenetre_s: u64) -> Result<(), u64> {
        let fen = Duration::from_secs(fenetre_s);
        let maintenant = Instant::now();
        let mut m = self.verrou();
        if m.len() >= TAILLE_MAX && !m.contains_key(cle) {
            nettoyer(&mut m, maintenant);
            if m.len() >= TAILLE_MAX {
                // Table pleine d'entrées encore valides : on en sacrifie une partie plutôt
                // que de laisser grossir la mémoire sans limite.
                let a_retirer: Vec<String> = m.keys().take(TAILLE_MAX / 10).cloned().collect();
                for k in a_retirer {
                    m.remove(&k);
                }
            }
        }
        let f = m.entry(cle.to_string()).or_insert(Fenetre { debut: maintenant, compte: 0 });
        if maintenant.duration_since(f.debut) >= fen {
            f.debut = maintenant;
            f.compte = 0;
        }
        if f.compte >= max {
            let reste = fen.saturating_sub(maintenant.duration_since(f.debut));
            return Err(reste.as_secs().max(1));
        }
        f.compte += 1;
        Ok(())
    }

    /// Regarde sans compter : `Err(secondes)` si la limite est déjà atteinte.
    pub fn verifier(&self, cle: &str, max: u32, fenetre_s: u64) -> Result<(), u64> {
        let fen = Duration::from_secs(fenetre_s);
        let maintenant = Instant::now();
        let m = self.verrou();
        match m.get(cle) {
            Some(f) if maintenant.duration_since(f.debut) < fen && f.compte >= max => {
                Err(fen.saturating_sub(maintenant.duration_since(f.debut)).as_secs().max(1))
            }
            _ => Ok(()),
        }
    }

    /// Note un échec (sans bloquer tout de suite).
    pub fn noter(&self, cle: &str, fenetre_s: u64) {
        let fen = Duration::from_secs(fenetre_s);
        let maintenant = Instant::now();
        let mut m = self.verrou();
        let f = m.entry(cle.to_string()).or_insert(Fenetre { debut: maintenant, compte: 0 });
        if maintenant.duration_since(f.debut) >= fen {
            f.debut = maintenant;
            f.compte = 0;
        }
        f.compte = f.compte.saturating_add(1);
    }

    pub fn effacer(&self, cle: &str) {
        self.verrou().remove(cle);
    }

    pub fn nettoyer(&self, plus_vieux_que_s: u64) {
        let seuil = Duration::from_secs(plus_vieux_que_s);
        let now = Instant::now();
        self.verrou().retain(|_, f| now.duration_since(f.debut) < seuil);
    }

    #[cfg(test)]
    pub fn taille(&self) -> usize {
        self.verrou().len()
    }
}

fn nettoyer(m: &mut HashMap<String, Fenetre>, now: Instant) {
    // Les plus grandes fenêtres utilisées durent 1 h : au-delà, plus rien à retenir.
    m.retain(|_, f| now.duration_since(f.debut) < Duration::from_secs(3600));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bloque_apres_le_maximum() {
        let l = Limiteur::nouveau();
        for _ in 0..3 {
            assert!(l.essayer("a", 3, 60).is_ok());
        }
        let r = l.essayer("a", 3, 60);
        assert!(matches!(r, Err(s) if (1..=60).contains(&s)));
        // une autre clé n'est pas touchée
        assert!(l.essayer("b", 3, 60).is_ok());
    }

    #[test]
    fn verifier_ne_compte_pas() {
        let l = Limiteur::nouveau();
        for _ in 0..10 {
            assert!(l.verifier("x", 2, 60).is_ok());
        }
        l.noter("x", 60);
        l.noter("x", 60);
        assert!(l.verifier("x", 2, 60).is_err());
        l.effacer("x");
        assert!(l.verifier("x", 2, 60).is_ok());
    }

    #[test]
    fn la_fenetre_se_renouvelle() {
        let l = Limiteur::nouveau();
        assert!(l.essayer("k", 1, 1).is_ok());
        assert!(l.essayer("k", 1, 1).is_err());
        std::thread::sleep(Duration::from_millis(1100));
        assert!(l.essayer("k", 1, 1).is_ok());
    }

    #[test]
    fn nettoyage() {
        let l = Limiteur::nouveau();
        l.essayer("a", 5, 60).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        l.nettoyer(0);
        assert_eq!(l.taille(), 0);
    }
}
