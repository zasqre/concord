//! Sauvegardes : une vieille sauvegarde restaurée ne doit jamais faire revenir un compte supprimé.
mod commun;
use commun::*;
use concord_serveur::db::Db;
use concord_serveur::rgpd;
use concord_serveur::sauvegardes;
use serde_json::json;

fn dossier_sauvegardes(nom: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("concord-sauvegardes-{nom}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn compter(db: &Db, sql: &str) -> i64 {
    db.avec(|c| Ok(c.query_row(sql, [], |r| r.get::<_, i64>(0))?)).unwrap()
}

#[tokio::test]
async fn une_restauration_refait_les_suppressions_demandees_depuis() {
    let s = demarrer().await;
    let _admin = s.inscrire("admin_instance").await;
    let zoe = s.inscrire("zoe_partie").await;
    let yann = s.inscrire("yann_reste").await;
    let (comm, salon) = s.communaute(&yann, "Maison").await;
    s.faire_rejoindre(&yann, &comm, &zoe).await;
    s.message(&zoe, &salon, "un message de zoé").await;
    s.message(&yann, &salon, "un message de yann").await;

    // La sauvegarde est faite AVANT que Zoé supprime son compte.
    let d = dossier_sauvegardes("restauration");
    let r = sauvegardes::faire(&s.e.db, &d, 5, 1_798_148_890_741).unwrap();

    let (st, v) = s.post("/moi/suppression", &zoe, json!({"mot_de_passe": MDP, "supprimer_messages": true})).await;
    assert_eq!(st, 204, "{v}");

    // Le journal ne contient ni identifiant ni pseudo, et reste lisible que par le propriétaire.
    let journal = std::fs::read_to_string(s.e.cfg.dossier.join(rgpd::FICHIER_SUPPRESSIONS)).unwrap();
    assert!(!journal.contains(&zoe.id) && !journal.contains("zoe_partie"), "{journal}");
    assert_eq!(journal.lines().count(), 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(s.e.cfg.dossier.join(rgpd::FICHIER_SUPPRESSIONS)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    // « Restauration » : on rouvre la vieille sauvegarde. Zoé y est encore.
    let restaure = Db::ouvrir(Some(&r.fichier)).unwrap();
    assert_eq!(compter(&restaure, "SELECT COUNT(*) FROM utilisateurs WHERE pseudo = 'zoe_partie'"), 1);
    assert_eq!(compter(&restaure, "SELECT COUNT(*) FROM messages"), 2);

    let res = rgpd::reappliquer_suppressions(&restaure, &s.e.cfg.dossier).unwrap();
    assert_eq!(res, rgpd::Reapplique { effaces: 1, a_traiter_a_la_main: 0 });
    assert_eq!(compter(&restaure, "SELECT COUNT(*) FROM utilisateurs WHERE pseudo = 'zoe_partie'"), 0);
    assert_eq!(compter(&restaure, "SELECT COUNT(*) FROM utilisateurs"), 2, "les autres comptes restent");
    assert_eq!(compter(&restaure, "SELECT COUNT(*) FROM messages"), 1, "elle avait demandé l'effacement de ses messages");
    assert_eq!(compter(&restaure, "SELECT COUNT(*) FROM membres WHERE utilisateur_id = (SELECT id FROM utilisateurs WHERE pseudo = 'yann_reste')"), 1);

    // On peut le refaire sans dégât.
    let encore = rgpd::reappliquer_suppressions(&restaure, &s.e.cfg.dossier).unwrap();
    assert_eq!(encore, rgpd::Reapplique::default());
    // Et une base sans journal à côté ne fait rien.
    let vide = std::env::temp_dir().join(format!("concord-sans-journal-{}", std::process::id()));
    std::fs::create_dir_all(&vide).unwrap();
    assert_eq!(rgpd::reappliquer_suppressions(&restaure, &vide).unwrap(), rgpd::Reapplique::default());
    std::fs::remove_dir_all(&d).ok();
    std::fs::remove_dir_all(&vide).ok();
}

#[tokio::test]
async fn un_compte_qui_possede_une_communaute_dans_la_sauvegarde_est_signale_pas_efface() {
    let s = demarrer().await;
    let _admin = s.inscrire("admin_instance").await;
    let zoe = s.inscrire("zoe_proprio").await;
    let (comm, _) = s.communaute(&zoe, "Ma communauté").await;
    let _ = comm;
    let d = dossier_sauvegardes("proprio");
    let r = sauvegardes::faire(&s.e.db, &d, 5, 1_798_148_890_741).unwrap();
    // Zoé supprime sa communauté, puis son compte.
    let (_, liste) = s.get("/communautes", &zoe).await;
    let id = liste[0]["id"].as_str().unwrap().to_string();
    let (st, v) = s.post(&format!("/communautes/{id}/suppression"), &zoe, json!({"confirmation": "Ma communauté"})).await;
    assert_eq!(st, 204, "{v}");
    assert_eq!(s.post("/moi/suppression", &zoe, json!({"mot_de_passe": MDP, "supprimer_messages": false})).await.0, 204);

    let restaure = Db::ouvrir(Some(&r.fichier)).unwrap();
    let res = rgpd::reappliquer_suppressions(&restaure, &s.e.cfg.dossier).unwrap();
    assert_eq!(res, rgpd::Reapplique { effaces: 0, a_traiter_a_la_main: 1 });
    assert_eq!(compter(&restaure, "SELECT COUNT(*) FROM utilisateurs WHERE pseudo = 'zoe_proprio'"), 1, "à traiter à la main, pas de suppression en cascade surprise");
    std::fs::remove_dir_all(&d).ok();
}

// ───────────────────────────── Commandes d'administration ─────────────────────────────

#[tokio::test]
async fn l_administrateur_peut_supprimer_un_compte_qui_a_perdu_son_acces() {
    let s = demarrer().await;
    let admin = s.inscrire("admin_instance").await;
    let zoe = s.inscrire("Zoe_Perdue").await;
    let yann = s.inscrire("yann_proprio").await;
    let (comm, salon) = s.communaute(&yann, "Maison").await;
    s.faire_rejoindre(&yann, &comm, &zoe).await;
    s.message(&zoe, &salon, "mon message").await;

    // Refus : inconnu, propriétaire du serveur, propriétaire d'une communauté.
    for (pseudo, motif) in [("personne", "Aucun compte"), ("admin_instance", "propriétaire du serveur"), ("yann_proprio", "possède encore une communauté")] {
        let err = rgpd::supprimer_par_pseudo(&s.e.db, &s.e.cfg.dossier, pseudo, false).unwrap_err();
        assert!(err.contains(motif), "{pseudo} : {err}");
    }
    assert_eq!(s.compter("SELECT COUNT(*) FROM utilisateurs"), 3, "un refus ne supprime rien");

    // Majuscules ignorées, comme à la connexion. Les messages restent, sans nom.
    rgpd::supprimer_par_pseudo(&s.e.db, &s.e.cfg.dossier, "  zoe_perdue ", true).unwrap();
    assert_eq!(s.compter("SELECT COUNT(*) FROM utilisateurs"), 2);
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages WHERE auteur_id IS NULL"), 1);
    assert_eq!(s.get("/moi", &zoe).await.0, 401);
    assert_eq!(s.get("/moi", &admin).await.0, 200, "les autres comptes ne sont pas touchés");
    // Et la suppression est notée pour être refaite après une restauration.
    let journal = std::fs::read_to_string(s.e.cfg.dossier.join(rgpd::FICHIER_SUPPRESSIONS)).unwrap();
    assert!(journal.lines().count() == 1 && journal.contains(" garde "), "{journal}");
}

#[tokio::test]
async fn deconnecter_tous_ferme_toutes_les_sessions() {
    let s = demarrer().await;
    let a = s.inscrire("alice_a").await;
    let b = s.inscrire("bob_b").await;
    assert_eq!(s.get("/moi", &a).await.0, 200);
    let n = rgpd::deconnecter_tous(&s.e.db).unwrap();
    assert!(n >= 2, "{n}");
    assert_eq!(s.get("/moi", &a).await.0, 401);
    assert_eq!(s.get("/moi", &b).await.0, 401);
    // On peut se reconnecter normalement.
    let a2 = s.connecter("alice_a").await;
    assert_eq!(s.get("/moi", &a2).await.0, 200);
}
