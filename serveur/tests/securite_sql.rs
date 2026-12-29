//! Garde-fou contre les injections SQL : aucune requête ne doit être construite en collant du texte.
//!
//! Règle du projet : TOUTES les requêtes sont des textes fixes écrits dans le code, avec des
//! `?1`, `?2`… pour les valeurs. Ce test lit le code source et échoue si quelqu'un écrit,
//! par exemple, `format!("SELECT … WHERE pseudo = '{}'", pseudo)`.

use std::fs;
use std::path::Path;

const MOTS_SQL: &[&str] = &["select ", "insert ", "update ", "delete ", " from ", " where ", "drop ", "alter ", "create table", "pragma "];

/// Les seuls `format!` qui touchent à du SQL, et pourquoi c'est sans danger.
const PERMIS: &[(&str, &str)] = &[
    // La liste de `?,?,?` est fabriquée à partir d'un NOMBRE, jamais d'un texte venant d'un utilisateur.
    ("mp.rs", "DELETE FROM mp_boite WHERE a_utilisateur = ? AND id IN ({})"),
    ("lecteurs.rs", "FROM reactions WHERE message_id IN ({})"),
    ("lecteurs.rs", "FROM messages WHERE fil_de IN ({})"),
    // Le schéma est une constante écrite dans le code (aucune donnée extérieure).
    ("db.rs", "BEGIN; {SCHEMA_V1} PRAGMA user_version = 1; COMMIT;"),
    ("db.rs", "BEGIN; {SCHEMA_V2} PRAGMA user_version = 2; COMMIT;"),
    ("db.rs", "BEGIN; {SCHEMA_V3} PRAGMA user_version = 3; COMMIT;"),
    ("db.rs", "BEGIN; {SCHEMA_V4} PRAGMA user_version = 4; COMMIT;"),
    ("db.rs", "BEGIN; {SCHEMA_V5} PRAGMA user_version = 5; COMMIT;"),
    // Même principe : une liste de `?,?,?` fabriquée à partir d'un nombre.
    ("lecteurs.rs", "FROM fichiers WHERE message_id IN ({})"),
    ("lecteurs.rs", "FROM sondages WHERE message_id IN ({})"),
];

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

/// Toutes les chaînes écrites juste après `format!(` (sur plusieurs lignes si besoin).
fn formats(source: &str) -> Vec<String> {
    let mut res = vec![];
    let mut reste = source;
    while let Some(i) = reste.find("format!(") {
        reste = &reste[i + 8..];
        let t = reste.trim_start();
        if let Some(t) = t.strip_prefix('"') {
            let mut chaine = String::new();
            let mut chars = t.chars();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => {
                        if let Some(s) = chars.next() {
                            chaine.push(s);
                        }
                    }
                    '"' => break,
                    c => chaine.push(c),
                }
            }
            res.push(chaine);
        }
    }
    res
}

#[test]
fn aucun_format_ne_construit_du_sql() {
    let mut fichiers = vec![];
    fichiers_rust(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").as_path(), &mut fichiers);
    assert!(fichiers.len() > 10);
    let mut problemes = vec![];
    for f in &fichiers {
        let nom = f.file_name().unwrap().to_str().unwrap();
        let source = fs::read_to_string(f).unwrap();
        for chaine in formats(&source) {
            let bas = chaine.to_lowercase();
            if MOTS_SQL.iter().any(|m| bas.contains(m)) && !PERMIS.iter().any(|(fic, motif)| *fic == nom && chaine.contains(motif)) {
                problemes.push(format!("{nom} : format!(\"{chaine}\")"));
            }
        }
    }
    assert!(problemes.is_empty(), "du SQL est construit avec format! (risque d'injection) :\n{}", problemes.join("\n"));
}

#[test]
fn les_requetes_sont_des_textes_fixes() {
    // `.execute(&x)`, `.prepare(&x)`, `.query_row(&x, …)` : la requête vient d'une variable.
    // Autorisé seulement là où on sait d'où elle vient.
    let permis: &[(&str, &str)] = &[
        ("mp.rs", "c.execute(&sql,"),                       // voir ci-dessus
        ("lecteurs.rs", "c.prepare(&format!("),             // idem : `marques(n)` fabrique des « ?,?,? »
        ("db.rs", "c.execute_batch(&format!(\"BEGIN; {SCHEMA_V1}"), // schéma fixe, écrit dans le code
        ("db.rs", "c.execute_batch(&format!(\"BEGIN; {SCHEMA_V2}"), // idem, version 2
        ("db.rs", "c.execute_batch(&format!(\"BEGIN; {SCHEMA_V3}"), // idem, version 3
        ("db.rs", "c.execute_batch(&format!(\"BEGIN; {SCHEMA_V4}"), // idem, version 4
        ("db.rs", "c.execute_batch(&format!(\"BEGIN; {SCHEMA_V5}"), // idem, version 5
    ];
    let mut fichiers = vec![];
    fichiers_rust(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").as_path(), &mut fichiers);
    let mut problemes = vec![];
    for f in &fichiers {
        let nom = f.file_name().unwrap().to_str().unwrap();
        let source = fs::read_to_string(f).unwrap();
        for (n, ligne) in source.lines().enumerate() {
            let l = ligne.trim();
            if l.starts_with("//") {
                continue;
            }
            for appel in [".execute(&", ".execute_batch(&", ".prepare(&", ".prepare_cached(&", ".query_row(&", ".query_map(&"] {
                if l.contains(appel) && !permis.iter().any(|(fic, motif)| *fic == nom && l.contains(motif)) {
                    problemes.push(format!("{nom}:{} : {l}", n + 1));
                }
            }
        }
    }
    assert!(problemes.is_empty(), "requêtes non fixes :\n{}", problemes.join("\n"));
}

#[test]
fn le_garde_fou_detecte_bien_un_format_dangereux() {
    let faux = r#"let q = format!("SELECT * FROM utilisateurs WHERE pseudo = '{}'", pseudo);"#;
    let trouves = formats(faux);
    assert_eq!(trouves.len(), 1);
    assert!(MOTS_SQL.iter().any(|m| trouves[0].to_lowercase().contains(m)));
}
