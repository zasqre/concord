//! Les journaux du serveur sont gardés longtemps et lus par l'administrateur : ils ne doivent
//! JAMAIS contenir de donnée personnelle (pseudo, adresse IP, texte de message). Ce test relit le
//! code source et refuse tout `tracing::…!` qui en mentionnerait.
use std::fs;
use std::path::Path;

fn fichiers_rust(dossier: &Path, sortie: &mut Vec<std::path::PathBuf>) {
    for e in fs::read_dir(dossier).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            fichiers_rust(&p, sortie);
        } else if p.extension().is_some_and(|x| x == "rs") {
            sortie.push(p);
        }
    }
}

/// Le texte de chaque appel `tracing::niveau!( … );`.
fn appels_de_journal(source: &str) -> Vec<String> {
    let mut res = vec![];
    for niveau in ["info", "warn", "error", "debug", "trace"] {
        let motif = format!("tracing::{niveau}!(");
        let mut reste = source;
        while let Some(i) = reste.find(&motif) {
            let apres = &reste[i + motif.len()..];
            // Fin de l'appel : première parenthèse fermante équilibrée.
            let mut profondeur = 1;
            let mut fin = apres.len();
            for (k, c) in apres.char_indices() {
                match c {
                    '(' => profondeur += 1,
                    ')' => {
                        profondeur -= 1;
                        if profondeur == 0 {
                            fin = k;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            res.push(apres[..fin].to_string());
            reste = &apres[fin..];
        }
    }
    res
}

#[test]
fn aucun_journal_ne_mentionne_de_donnee_personnelle() {
    let mut fichiers = vec![];
    fichiers_rust(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").as_path(), &mut fichiers);
    let interdits = ["pseudo", "{ip}", "ip)", "ip,", " ip ", "texte", "mot_de_passe", "jeton", "code_secours", "auth.", "adresse"];
    let mut problemes = vec![];
    let mut vus = 0;
    for f in &fichiers {
        let source = fs::read_to_string(f).unwrap();
        for appel in appels_de_journal(&source) {
            vus += 1;
            let bas = appel.to_lowercase();
            if let Some(mot) = interdits.iter().find(|m| bas.contains(**m)) {
                problemes.push(format!("{} : tracing!({appel}) — contient « {mot} »", f.file_name().unwrap().to_str().unwrap()));
            }
        }
    }
    assert!(vus >= 10, "le test ne voit presque aucun appel de journal ({vus}) : il est cassé");
    assert!(problemes.is_empty(), "des données personnelles pourraient aller dans les journaux :\n{}", problemes.join("\n"));
}

#[test]
fn le_garde_fou_voit_bien_un_journal_fautif() {
    let faux = r#"fn f() { tracing::warn!("échec pour {pseudo} depuis {ip}"); tracing::info!("ok"); }"#;
    let appels = appels_de_journal(faux);
    assert_eq!(appels.len(), 2);
    assert!(appels.iter().any(|a| a.contains("pseudo")));
}

#[test]
fn l_adresse_ip_n_est_ecrite_dans_aucune_table() {
    // Les colonnes de la base ne portent aucun nom qui ressemble à une adresse IP.
    let source = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/db.rs")).unwrap();
    let schema: String = source.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n").to_lowercase();
    for mot in [" ip ", " ip,", "adresse_ip", "ip_client", "remote_addr", "user_agent"] {
        assert!(!schema.contains(mot), "le schéma de la base contient « {mot} » : une adresse IP serait gardée");
    }
}
