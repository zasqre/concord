//! Lancement du serveur Concord et petites commandes d'administration.
//!
//!   concord-serveur                      démarre le serveur
//!   concord-serveur invitation           crée un code d'invitation (pour inscrire quelqu'un)
//!   concord-serveur sauvegarde <fichier> copie cohérente de la base (à garder au chaud, chiffrée)
//!   concord-serveur sauvegarde-auto <dossier> [--garder N]
//!                                        sauvegarde datée + ménage (garde les N plus récentes, 14 par défaut)
//!   concord-serveur supprimer-compte <pseudo> [--garder-messages] --oui
//!                                        efface un compte à la demande de la personne (elle a perdu son accès)
//!   concord-serveur deconnecter-tous      ferme toutes les sessions (après un incident de sécurité)
//!   concord-serveur reappliquer-suppressions
//!                                        après une restauration : refait les suppressions de comptes déjà demandées
//!   concord-serveur version

use concord_serveur::auth;
use concord_serveur::config::Config;
use concord_serveur::db::Db;
use concord_serveur::etat::Etat;
use concord_serveur::securite::CleServeur;
use concord_serveur::{build_router, rgpd, voix};
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

fn ouvrir(cfg: &Config) -> Result<(Db, CleServeur), String> {
    std::fs::create_dir_all(&cfg.dossier).map_err(|e| format!("dossier de données : {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&cfg.dossier, std::fs::Permissions::from_mode(0o700));
    }
    let db = Db::ouvrir(Some(&cfg.dossier.join("concord.db")))?;
    let cle = CleServeur::charger_ou_creer(&cfg.dossier.join("cle-serveur.key"))?;
    Ok((db, cle))
}

fn argument(args: &[String], nom: &str) -> Option<String> {
    args.iter().position(|a| a == nom).and_then(|i| args.get(i + 1)).cloned()
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_max_level(tracing::Level::INFO).init();
    if let Err(e) = lancer().await {
        eprintln!("Erreur : {e}");
        std::process::exit(1);
    }
}

async fn lancer() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = Config::depuis_env()?;
    match args.first().map(String::as_str) {
        Some("version") => {
            println!("concord-serveur {} (protocole {})", env!("CARGO_PKG_VERSION"), concord_protocole::VERSION_PROTOCOLE);
            Ok(())
        }
        Some("invitation") => {
            let (db, _) = ouvrir(&cfg)?;
            let n = argument(&args, "--utilisations").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1).clamp(1, 100);
            let jours = argument(&args, "--jours").and_then(|v| v.parse::<u64>().ok()).unwrap_or(7).clamp(1, 30);
            let code = db
                .avec(|c| auth::creer_invitation_instance(c, None, n, jours * 24 * 3600))
                .map_err(|e| e.message)?;
            println!("Code d'invitation (valable {jours} jour(s), {n} utilisation(s)) : {}", code.code);
            Ok(())
        }
        Some("sauvegarde") => {
            let dest = args.get(1).ok_or("usage : concord-serveur sauvegarde <fichier>")?;
            let (db, _) = ouvrir(&cfg)?;
            db.sauvegarder(Path::new(dest))?;
            println!("Sauvegarde écrite dans {dest} (droits 600).");
            println!("Garde AUSSI une copie de {}/cle-serveur.key : sans elle, les messages sont illisibles.", cfg.dossier.display());
            Ok(())
        }
        Some("sauvegarde-auto") => {
            let dossier = args.get(1).filter(|a| !a.starts_with("--")).ok_or("usage : concord-serveur sauvegarde-auto <dossier> [--garder N]")?;
            let garder = argument(&args, "--garder").map(|v| v.parse::<usize>().map_err(|_| "--garder attend un nombre")).transpose()?.unwrap_or(14);
            let (db, _) = ouvrir(&cfg)?;
            let maintenant = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
            let r = concord_serveur::sauvegardes::faire(&db, Path::new(dossier), garder, maintenant)?;
            println!("Sauvegarde écrite : {} (droits 600).", r.fichier.display());
            for v in &r.effacees {
                println!("Ancienne sauvegarde effacée : {}", v.display());
            }
            println!("Rappel : la clé {}/cle-serveur.key n'est PAS dans cette sauvegarde. Garde-en une copie ailleurs.", cfg.dossier.display());
            Ok(())
        }
        Some("reappliquer-suppressions") => {
            let (db, _) = ouvrir(&cfg)?;
            let r = rgpd::reappliquer_suppressions(&db, &cfg.dossier)?;
            println!("{} compte(s) supprimé(s) de nouveau, comme demandé avant la restauration.", r.effaces);
            if r.a_traiter_a_la_main > 0 {
                println!("{} compte(s) à supprimer À LA MAIN : ils possèdent une communauté dans cette sauvegarde.", r.a_traiter_a_la_main);
            }
            Ok(())
        }
        Some("supprimer-compte") => {
            let usage = "usage : concord-serveur supprimer-compte <pseudo> [--garder-messages] --oui";
            let pseudo = args.get(1).filter(|a| !a.starts_with("--")).ok_or(usage)?;
            if !args.iter().any(|a| a == "--oui") {
                return Err(format!("Cette suppression est définitive. Vérifie d'abord, par un autre moyen que Concord, que la demande vient bien de la personne, puis relance avec --oui.\n{usage}"));
            }
            let garder = args.iter().any(|a| a == "--garder-messages");
            let (db, _) = ouvrir(&cfg)?;
            rgpd::supprimer_par_pseudo(&db, &cfg.dossier, pseudo, garder)?;
            println!("Compte « {pseudo} » supprimé{}.", if garder { " (ses messages restent, sans son nom)" } else { " avec ses messages" });
            println!("Pense à répondre à la personne : elle doit être informée dans le mois.");
            Ok(())
        }
        Some("deconnecter-tous") => {
            let (db, _) = ouvrir(&cfg)?;
            let n = rgpd::deconnecter_tous(&db)?;
            println!("{n} session(s) fermée(s) : tout le monde devra se reconnecter.");
            Ok(())
        }
        None | Some("demarrer") => demarrer(cfg).await,
        Some(autre) => Err(format!("commande inconnue : {autre}")),
    }
}

async fn demarrer(cfg: Config) -> Result<(), String> {
    let (db, cle) = ouvrir(&cfg)?;
    let ecoute = cfg.ecoute;
    if cfg.responsable.is_empty() || cfg.contact.is_empty() {
        println!("────────────────────────────────────────────────────────────");
        println!(" RGPD : indique qui est responsable de ce serveur, sinon la politique de");
        println!(" confidentialité montrée aux inscrits restera vague. Règle :");
        println!("     CONCORD_RESPONSABLE=\"Ton nom\"   CONCORD_CONTACT=\"ton-email@exemple.fr\"");
        println!("────────────────────────────────────────────────────────────");
    }
    let e = Etat::nouveau(db, cfg, cle)?;
    if let Some(_id) = concord_serveur::officielle::assurer(&e).map_err(|x| x.message)? {
        tracing::info!("communauté officielle prête");
    }

    if let Some(code) = auth::code_de_demarrage(&e).map_err(|x| x.message)? {
        println!("────────────────────────────────────────────────────────────");
        println!(" Premier démarrage : aucun compte n'existe encore.");
        println!(" Le premier compte créé sera le PROPRIÉTAIRE du serveur.");
        println!(" Code à saisir à l'inscription (valable 24 h, une seule fois) :");
        println!();
        println!("     {code}");
        println!("────────────────────────────────────────────────────────────");
    }

    // Tâches de fond : nettoyage des compteurs, des sessions et invitations périmées, appels qui sonnent trop longtemps.
    {
        let e = e.clone();
        tokio::spawn(async move {
            let mut t = tokio::time::interval(Duration::from_secs(5));
            let mut n: u64 = 0;
            loop {
                t.tick().await;
                n += 1;
                voix::nettoyer_appels_expires(&e);
                concord_serveur::taches::passage(&e);
                if n.is_multiple_of(12) {
                    concord_serveur::taches::passage_lent(&e);
                }
                if n.is_multiple_of(120) {
                    e.lim.nettoyer(3600);
                    // Durées de conservation (sessions, invitations, journal, signalements, fichiers orphelins, messages privés).
                    match rgpd::purger(&e) {
                        Ok(p) if p != rgpd::Purge::default() => tracing::info!("nettoyage : {p:?}"),
                        Ok(_) => {}
                        Err(err) => tracing::warn!("nettoyage impossible : {}", err.message),
                    }
                }
                // Toutes les heures : on réécrit le journal de la base pour qu'elle ne garde pas de traces d'effacements.
                if n.is_multiple_of(720) {
                    rgpd::purger_journal_wal(&e);
                }
            }
        });
    }

    let ecouteur = tokio::net::TcpListener::bind(ecoute)
        .await
        .map_err(|x| format!("impossible d'écouter sur {ecoute} : {x}"))?;
    tracing::info!("Concord écoute sur http://{ecoute} (mets un proxy TLS devant dès que tu sors de ce Mac)");
    let app = build_router(e).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(ecouteur, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
            tracing::info!("arrêt demandé, fermeture propre…");
        })
        .await
        .map_err(|x| format!("serveur : {x}"))
}
