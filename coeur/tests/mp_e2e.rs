//! Messages privés chiffrés de bout en bout, avec de vrais comptes sur le vrai serveur.

mod commun;
use commun::*;
use concord_coeur::client::Avertissement;
use concord_coeur::e2e::{texte_appareil, texte_cle};

#[tokio::test]
async fn alice_et_bob_conversent() {
    let m = demarrer().await;
    let (pa, pb) = (Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let (ida, idb) = (alice.moi().await.id, bob.moi().await.id);

    let (envoye, avert) = alice.envoyer_mp(&idb, "Salut Bob, ça va ? 😀").await.unwrap();
    assert!(avert.is_empty(), "{avert:?}");
    assert!(envoye.de_moi && envoye.conversation == idb);

    let r = bob.relever_mp().await.unwrap();
    assert!(r.avertissements.is_empty(), "{:?}", r.avertissements);
    assert_eq!(r.nouveaux.len(), 1);
    assert_eq!(r.nouveaux[0].texte, "Salut Bob, ça va ? 😀");
    assert_eq!(r.nouveaux[0].conversation, ida);
    assert!(!r.nouveaux[0].de_moi);
    // Une deuxième relève ne redonne rien : le serveur a effacé le message.
    assert!(bob.relever_mp().await.unwrap().nouveaux.is_empty());

    bob.envoyer_mp(&ida, "Très bien et toi ?").await.unwrap();
    let r = alice.relever_mp().await.unwrap();
    assert_eq!(r.nouveaux.len(), 1);
    assert_eq!(r.nouveaux[0].texte, "Très bien et toi ?");

    // Une longue conversation, avec des rafales dans les deux sens.
    for i in 0..30 {
        alice.envoyer_mp(&idb, &format!("a{i}")).await.unwrap();
    }
    for i in 0..30 {
        bob.envoyer_mp(&ida, &format!("b{i}")).await.unwrap();
    }
    let rb = bob.relever_mp().await.unwrap();
    let ra = alice.relever_mp().await.unwrap();
    assert!(rb.avertissements.is_empty() && ra.avertissements.is_empty());
    assert_eq!(rb.nouveaux.len(), 30);
    assert_eq!(ra.nouveaux.len(), 30);
    // Historique local complet et ordonné chez chacun.
    let h = bob.conversation(&ida, 200).unwrap();
    assert_eq!(h.len(), 1 + 1 + 30 + 30);
    assert_eq!(h[0].texte, "Salut Bob, ça va ? 😀");
    assert!(h.windows(2).all(|w| w[0].cree_le <= w[1].cree_le));
    let h2 = alice.conversation(&idb, 200).unwrap();
    assert_eq!(h2.len(), h.len(), "même nombre de messages des deux côtés");
    assert_eq!(bob.conversations().unwrap(), vec![ida]);
}

#[tokio::test]
async fn le_serveur_ne_voit_que_du_charabia() {
    let m = demarrer().await;
    let (pa, pb) = (Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let secret = "le-mot-de-passe-du-coffre-est-ORANGE-4242";
    alice.envoyer_mp(&bob.moi().await.id, secret).await.unwrap();

    // Le message est en attente chez le serveur : il est chiffré.
    let base = m.toute_la_base();
    assert!(!contient_le_secret(&base, secret), "le serveur voit le message en clair !");
    assert!(base.iter().any(|d| d.len() > 100), "il doit bien y avoir un message chiffré en attente");
    // Contrôle du détecteur : il trouve bien un secret quand il y est.
    assert!(contient_le_secret(&[format!("xx{secret}yy").into_bytes()], secret));
    assert!(contient_le_secret(&[b"x".to_vec(), base64_de(secret).into_bytes()], secret));

    // Une fois lu et effacé, plus rien ne subsiste côté serveur.
    let r = bob.relever_mp().await.unwrap();
    assert_eq!(r.nouveaux[0].texte, secret);
    assert!(!contient_le_secret(&m.toute_la_base(), secret));
    // Et le fichier local de Bob ne contient pas le message en clair non plus.
    for entree in walk(&pb.dossier) {
        let octets = std::fs::read(&entree).unwrap();
        assert!(!contient_le_secret(&[octets], secret), "message en clair sur le disque : {entree:?}");
    }
}

fn base64_de(s: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(s)
}

fn walk(d: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(d) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                v.extend(walk(&p));
            } else {
                v.push(p);
            }
        }
    }
    v
}

#[tokio::test]
async fn plusieurs_appareils() {
    let m = demarrer().await;
    let (pa1, pa2, pb1, pb2) = (Poste::nouveau(), Poste::nouveau(), Poste::nouveau(), Poste::nouveau());
    let alice1 = m.inscrire("alice", &pa1).await;
    let bob1 = m.inscrire("bobby", &pb1).await;
    m.rapprocher(&alice1, &[&bob1]).await;
    // Deuxièmes appareils des mêmes comptes.
    let alice2 = m.connecter("alice", &pa2).await;
    let bob2 = m.connecter("bobby", &pb2).await;
    let (ida, idb) = (alice1.moi().await.id, bob1.moi().await.id);
    assert_ne!(alice1.appareil_id().await, alice2.appareil_id().await);

    alice1.envoyer_mp(&idb, "pour tous tes appareils").await.unwrap();
    for b in [&bob1, &bob2] {
        let r = b.relever_mp().await.unwrap();
        assert_eq!(r.nouveaux.len(), 1);
        assert_eq!(r.nouveaux[0].texte, "pour tous tes appareils");
        assert_eq!(r.nouveaux[0].conversation, ida);
    }
    // Le 2e appareil d'Alice reçoit une copie de ce qu'elle a écrit depuis le 1er.
    let r = alice2.relever_mp().await.unwrap();
    assert_eq!(r.nouveaux.len(), 1, "{:?}", r.avertissements);
    assert!(r.nouveaux[0].de_moi);
    assert_eq!(r.nouveaux[0].conversation, idb);
    assert_eq!(r.nouveaux[0].texte, "pour tous tes appareils");
    // Et réponse depuis le 2e appareil de Bob : tout le monde s'y retrouve.
    bob2.envoyer_mp(&ida, "réponse depuis mon portable").await.unwrap();
    for a in [&alice1, &alice2] {
        let r = a.relever_mp().await.unwrap();
        assert_eq!(r.nouveaux.len(), 1, "{:?}", r.avertissements);
        assert_eq!(r.nouveaux[0].texte, "réponse depuis mon portable");
        assert!(!r.nouveaux[0].de_moi);
    }
    let r = bob1.relever_mp().await.unwrap();
    assert_eq!(r.nouveaux.len(), 1);
    assert!(r.nouveaux[0].de_moi, "copie de ce que Bob a écrit sur son autre appareil");
}

#[tokio::test]
async fn un_tiers_ne_recoit_ni_ne_lit_rien() {
    let m = demarrer().await;
    let (pa, pb, pe) = (Poste::nouveau(), Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    let eve = m.inscrire("eveline", &pe).await;
    m.rapprocher(&alice, &[&bob, &eve]).await;
    let idb = bob.moi().await.id;
    alice.envoyer_mp(&idb, "confidentiel").await.unwrap();

    // Ève demande la boîte de l'appareil de Bob avec son propre jeton : rien.
    let boite = eve.api().boite_mp(&bob.appareil_id().await, 100).await.unwrap();
    assert!(boite.is_empty());
    // Ève essaie d'effacer les messages de Bob : sans effet.
    let ids: Vec<String> = m
        .toute_la_base()
        .iter()
        .filter_map(|d| String::from_utf8(d.clone()).ok())
        .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect();
    let _ = eve.api().accuser_mp(&ids).await;
    let r = bob.relever_mp().await.unwrap();
    assert_eq!(r.nouveaux.len(), 1, "Ève n'a pas pu effacer le message de Bob");
    assert_eq!(r.nouveaux[0].texte, "confidentiel");
}

#[tokio::test]
async fn cles_falsifiees_par_le_serveur() {
    let m = demarrer().await;
    let (pa, pb) = (Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let (ida, idb) = (alice.moi().await.id, bob.moi().await.id);
    let appareil_bob = bob.appareil_id().await;
    // Premier échange : Alice retient les clés de Bob.
    alice.envoyer_mp(&idb, "premier").await.unwrap();
    bob.relever_mp().await.unwrap();
    let code_avant = alice.code_securite(&idb).await.unwrap();

    // 1) Le serveur remplace la clé d'identité de l'appareil de Bob par celle d'un intrus (signature non refaite).
    let intrus = vodozemac::olm::Account::new();
    m.sql(
        "UPDATE appareils SET cle_identite = ?1 WHERE utilisateur_id = ?2 AND appareil_id = ?3",
        &[&intrus.curve25519_key().to_base64(), &idb, &appareil_bob],
    );
    let err = alice.envoyer_mp(&idb, "ne doit pas partir").await.unwrap_err();
    assert!(err.to_string().contains("n'a pas encore activé") || err.to_string().to_lowercase().contains("clé"), "{err}");
    assert!(bob.relever_mp().await.unwrap().nouveaux.is_empty(), "rien ne doit avoir été envoyé");

    // 2) Le serveur met un appareil forgé AVEC une signature valide (faite par l'intrus) à la place :
    //    la signature est bonne mais ce ne sont plus les clés que connaît Alice → refus + alerte.
    let (ci, cs) = (intrus.curve25519_key().to_base64(), intrus.ed25519_key().to_base64());
    let sig = intrus.sign(texte_appareil(&appareil_bob, &ci, &cs)).to_base64();
    m.sql(
        "UPDATE appareils SET cle_identite = ?1, cle_signature = ?2, signature = ?3 WHERE utilisateur_id = ?4 AND appareil_id = ?5",
        &[&ci, &cs, &sig, &idb, &appareil_bob],
    );
    let err = alice.envoyer_mp(&idb, "ne doit pas partir non plus").await.unwrap_err();
    assert!(err.to_string().contains("n'a pas encore activé"), "aucun appareil de confiance : {err}");
    // Le code de sécurité affiché à Alice ne bouge pas : les clés connues sont conservées.
    assert_eq!(alice.code_securite(&idb).await.unwrap().code, code_avant.code);

    // 3) Le serveur AJOUTE un appareil de plus chez Bob (bien signé) : Alice est prévenue, et le code change.
    let faux_id = "appareil-intrus-0001";
    let sig2 = intrus.sign(texte_appareil(faux_id, &ci, &cs)).to_base64();
    m.sql(
        "INSERT INTO appareils (utilisateur_id, appareil_id, cle_identite, cle_signature, signature, cree_le) VALUES (?1,?2,?3,?4,?5,1)",
        &[&idb, &faux_id, &ci, &cs, &sig2],
    );
    // Cette fois la clé « à usage unique » de l'intrus doit être signée aussi, sinon refus à l'envoi.
    let uid_otk = "k1";
    let mut compte = vodozemac::olm::Account::new();
    let otk = {
        compte.generate_one_time_keys(1);
        compte.one_time_keys().values().next().copied().unwrap().to_base64()
    };
    let sig_otk = intrus.sign(texte_cle(faux_id, uid_otk, &otk, false)).to_base64();
    m.sql(
        "INSERT INTO cles_uniques (utilisateur_id, appareil_id, cle_id, cle, signature) VALUES (?1,?2,?3,?4,?5)",
        &[&idb, &faux_id, &uid_otk, &otk, &sig_otk],
    );
    let (_, avert) = alice.envoyer_mp(&idb, "message avec un appareil de plus").await.unwrap_or_else(|e| panic!("{e}"));
    assert!(
        avert.iter().any(|a| matches!(a, Avertissement::NouvelAppareil { appareil_id, .. } if appareil_id == faux_id)),
        "Alice doit être prévenue : {avert:?}"
    );
    assert!(avert.iter().any(|a| matches!(a, Avertissement::ClesChangees { .. })), "{avert:?}");
    let code_apres = alice.code_securite(&idb).await.unwrap();
    assert_ne!(code_apres.code, code_avant.code, "un appareil de plus change le code de sécurité");
    assert!(!code_apres.verifie);
    let _ = ida;
}

#[tokio::test]
async fn fausse_signature_d_appareil_rejetee() {
    let m = demarrer().await;
    let (pa, pb) = (Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let idb = bob.moi().await.id;
    // Avant tout contact, le serveur falsifie la signature de l'appareil de Bob.
    m.sql("UPDATE appareils SET signature = ?1 WHERE utilisateur_id = ?2", &[&"A".repeat(86), &idb]);
    let err = alice.envoyer_mp(&idb, "x").await.unwrap_err();
    assert!(err.to_string().contains("n'a pas encore activé"), "{err}");
}

#[tokio::test]
async fn rejeu_alteration_et_usurpation_par_le_serveur() {
    let m = demarrer().await;
    let (pa, pb, pc) = (Poste::nouveau(), Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    let carol = m.inscrire("carole", &pc).await;
    m.rapprocher(&alice, &[&bob, &carol]).await;
    let (ida, idb) = (alice.moi().await.id, bob.moi().await.id);
    let dev_bob = bob.appareil_id().await;

    // — Altération : le serveur change un octet du message avant de le livrer.
    alice.envoyer_mp(&idb, "message 1").await.unwrap();
    let lignes_avant = m.toute_la_base().len();
    let _ = lignes_avant;
    let corps: String = m.e.db.avec(|c| Ok(c.query_row("SELECT corps FROM mp_boite WHERE a_utilisateur = ?1", [&idb], |r| r.get::<_, String>(0))?)).unwrap();
    let mut b = corps.clone().into_bytes();
    let i = b.len() / 2;
    b[i] = if b[i] == b'A' { b'B' } else { b'A' };
    m.sql("UPDATE mp_boite SET corps = ?1 WHERE a_utilisateur = ?2", &[&String::from_utf8(b).unwrap(), &idb]);
    let r = bob.relever_mp().await.unwrap();
    assert!(r.nouveaux.is_empty());
    assert!(r.avertissements.iter().any(|a| matches!(a, Avertissement::MessageIllisible { .. })), "{:?}", r.avertissements);
    // La boîte n'est pas bloquée : le message suivant passe.
    alice.envoyer_mp(&idb, "message 2").await.unwrap();
    let r = bob.relever_mp().await.unwrap();
    assert_eq!(r.nouveaux.len(), 1, "{:?}", r.avertissements);
    assert_eq!(r.nouveaux[0].texte, "message 2");

    // — Rejeu : le serveur remet le même message dans la boîte, sous le même identifiant, puis sous un autre.
    alice.envoyer_mp(&idb, "message 3").await.unwrap();
    let ligne: (String, String, String, String, String, i64, String, i64) = m
        .e
        .db
        .avec(|c| {
            Ok(c.query_row(
                "SELECT id, de_utilisateur, de_appareil, a_utilisateur, a_appareil, genre, corps, cree_le FROM mp_boite WHERE a_utilisateur = ?1",
                [&idb],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
            )?)
        })
        .unwrap();
    let r = bob.relever_mp().await.unwrap();
    assert_eq!(r.nouveaux.len(), 1);
    // Même identifiant : ignoré silencieusement.
    m.sql(
        "INSERT INTO mp_boite (id, de_utilisateur, de_appareil, a_utilisateur, a_appareil, genre, corps, cree_le) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        &[&ligne.0, &ligne.1, &ligne.2, &ligne.3, &ligne.4, &ligne.5, &ligne.6, &ligne.7],
    );
    let r = bob.relever_mp().await.unwrap();
    assert!(r.nouveaux.is_empty() && r.avertissements.is_empty(), "{:?}", r.avertissements);
    // Autre identifiant : le déchiffrement échoue (la clé du message est déjà consommée) → pas de doublon.
    m.sql(
        "INSERT INTO mp_boite (id, de_utilisateur, de_appareil, a_utilisateur, a_appareil, genre, corps, cree_le) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        &[&"f".repeat(32), &ligne.1, &ligne.2, &ligne.3, &ligne.4, &ligne.5, &ligne.6, &ligne.7],
    );
    let r = bob.relever_mp().await.unwrap();
    assert!(r.nouveaux.is_empty());
    assert!(r.avertissements.iter().any(|a| matches!(a, Avertissement::MessageIllisible { .. })));
    assert_eq!(bob.conversation(&ida, 50).unwrap().iter().filter(|x| x.texte == "message 3").count(), 1);

    // — Usurpation : le serveur prétend qu'un message d'Alice vient de Carole.
    alice.envoyer_mp(&idb, "message 4").await.unwrap();
    let idc = carol.moi().await.id;
    m.sql("UPDATE mp_boite SET de_utilisateur = ?1 WHERE a_utilisateur = ?2", &[&idc, &idb]);
    let r = bob.relever_mp().await.unwrap();
    assert!(r.nouveaux.is_empty(), "un message ne doit pas changer d'expéditeur");
    assert!(r.avertissements.iter().any(|a| matches!(a, Avertissement::MessageIllisible { .. })), "{:?}", r.avertissements);
    let _ = dev_bob;
}

#[tokio::test]
async fn code_de_securite() {
    let m = demarrer().await;
    let (pa, pb, pb2) = (Poste::nouveau(), Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let (ida, idb) = (alice.moi().await.id, bob.moi().await.id);
    let ca = alice.code_securite(&idb).await.unwrap();
    let cb = bob.code_securite(&ida).await.unwrap();
    assert_eq!(ca.code, cb.code, "Alice et Bob voient le même code");
    assert!(!ca.verifie);
    assert!(alice.marquer_verifie(&idb, "00000 00000 00000 00000 00000 00000 00000 00000 00000 00000 00000 00000").await.is_err());
    alice.marquer_verifie(&idb, &ca.code).await.unwrap();
    assert!(alice.code_securite(&idb).await.unwrap().verifie);
    assert!(!bob.code_securite(&ida).await.unwrap().verifie, "la vérification est personnelle");
    // Bob ajoute un appareil : le code change et la vérification d'Alice tombe.
    let _bob2 = m.connecter("bobby", &pb2).await;
    let apres = alice.code_securite(&idb).await.unwrap();
    assert_ne!(apres.code, ca.code);
    assert!(!apres.verifie);
    assert_eq!(apres.nb_appareils_lui, 2);
    // Un code périmé n'est pas accepté.
    assert!(alice.marquer_verifie(&idb, &ca.code).await.is_err());
}

#[tokio::test]
async fn limites_et_validations() {
    let m = demarrer().await;
    let (pa, pb, pe) = (Poste::nouveau(), Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    let eve = m.inscrire("eveline", &pe).await;
    m.rapprocher(&alice, &[&bob]).await;
    let (ida, idb) = (alice.moi().await.id, bob.moi().await.id);
    for mauvais in ["", "   ", "a\u{202E}b", "a\u{0}b", &"x".repeat(4001)] {
        assert!(alice.envoyer_mp(&idb, mauvais).await.is_err(), "{:?}", mauvais.chars().take(10).collect::<String>());
    }
    assert!(alice.envoyer_mp(&ida, "à moi").await.is_err());
    for id in ["", "../x", "a/b", "a?x=1"] {
        assert!(alice.envoyer_mp(id, "x").await.is_err(), "{id}");
    }
    // Message maximal : 4000 caractères de 4 octets chacun.
    let gros = "😀".repeat(4000);
    alice.envoyer_mp(&idb, &gros).await.unwrap();
    assert_eq!(bob.relever_mp().await.unwrap().nouveaux[0].texte, gros);
    // Retours à la ligne et tabulations conservés.
    alice.envoyer_mp(&idb, "ligne 1\nligne 2\n\tindentée").await.unwrap();
    assert_eq!(bob.relever_mp().await.unwrap().nouveaux[0].texte, "ligne 1\nligne 2\n\tindentée");
    // Écrire à quelqu'un qu'on ne « connaît » pas (aucune communauté en commun) : refusé par le serveur.
    let ide = eve.moi().await.id;
    assert!(alice.envoyer_mp(&ide, "bonjour").await.is_err());
    // Après un blocage, plus de message.
    bob.api().appeler(reqwest::Method::PUT, &format!("/bloques/{ida}"), None).await.unwrap();
    assert!(alice.envoyer_mp(&idb, "toujours là ?").await.is_err());
}

#[tokio::test]
async fn reprise_de_session_et_cles_conservees() {
    let m = demarrer().await;
    let (pa, pb) = (Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let (ida, idb) = (alice.moi().await.id, bob.moi().await.id);
    alice.envoyer_mp(&idb, "avant").await.unwrap();
    bob.relever_mp().await.unwrap();
    let appareil_bob = bob.appareil_id().await;
    drop(bob);
    // Bob « relance l'application » : même appareil, même historique, même jeton.
    let bob = concord_coeur::client::Client::reprendre(&m.url, &pb.dossier, &pb.coffre, &idb).await.unwrap();
    assert_eq!(bob.appareil_id().await, appareil_bob);
    assert_eq!(bob.conversation(&ida, 10).unwrap().len(), 1);
    // La conversation continue sans renégocier.
    bob.envoyer_mp(&ida, "après").await.unwrap();
    assert_eq!(alice.relever_mp().await.unwrap().nouveaux[0].texte, "après");
    alice.envoyer_mp(&idb, "encore").await.unwrap();
    assert_eq!(bob.relever_mp().await.unwrap().nouveaux[0].texte, "encore");
    // Après déconnexion, plus de reprise automatique.
    bob.deconnecter().await.unwrap();
    drop(bob);
    assert!(concord_coeur::client::Client::reprendre(&m.url, &pb.dossier, &pb.coffre, &idb).await.is_err());
    // Mauvais compte : refusé.
    assert!(concord_coeur::client::Client::reprendre(&m.url, &pb.dossier, &pb.coffre, &ida).await.is_err());
    // Une autre clé de trousseau ne rouvre pas les données.
    let autre = concord_coeur::stockage::CoffreMemoire::default();
    assert!(concord_coeur::client::Client::reprendre(&m.url, &pb.dossier, &autre, &idb).await.is_err());
}

#[tokio::test]
async fn les_cles_a_usage_unique_sont_renouvelees() {
    let m = demarrer().await;
    let (pa, pb) = (Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let idb = bob.moi().await.id;
    let compter = || m.sql("DELETE FROM cles_uniques WHERE 0", &[]);
    let _ = compter;
    let restantes = |m: &Monde, uid: &str| -> i64 {
        use concord_serveur::erreur::Res;
        let r: Res<i64> = m.e.db.avec(|c| Ok(c.query_row("SELECT COUNT(*) FROM cles_uniques WHERE utilisateur_id = ?1", [uid], |r| r.get(0))?));
        r.unwrap()
    };
    assert_eq!(restantes(&m, &idb), 50);
    // 30 inconnus « réclament » une clé de Bob (jeu d'un serveur qui épuise les clés, ou de nombreux nouveaux contacts).
    let app = bob.appareil_id().await;
    for _ in 0..30 {
        alice
            .api()
            .reclamer_cle(&concord_protocole::ReclamerCle { utilisateur_id: idb.clone(), appareil_id: app.clone() })
            .await
            .unwrap();
    }
    assert_eq!(restantes(&m, &idb), 20);
    bob.assurer_cles().await.unwrap();
    assert_eq!(restantes(&m, &idb), 50, "Bob a regarni son stock");
    // Même vide, la clé de secours permet encore de démarrer une conversation.
    m.sql("DELETE FROM cles_uniques", &[]);
    alice.envoyer_mp(&idb, "avec la clé de secours").await.unwrap();
    assert_eq!(bob.relever_mp().await.unwrap().nouveaux[0].texte, "avec la clé de secours");
}

#[tokio::test]
async fn fausse_cle_a_usage_unique_refusee() {
    let m = demarrer().await;
    let (pa, pb) = (Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let idb = bob.moi().await.id;
    // Le serveur remplace TOUTES les clés de Bob par une clé qu'il contrôle (signature d'un autre).
    let mut intrus = vodozemac::olm::Account::new();
    intrus.generate_one_time_keys(1);
    let sa_cle = intrus.one_time_keys().values().next().copied().unwrap().to_base64();
    let fausse_sig = intrus.sign("n'importe quoi").to_base64();
    m.sql("UPDATE cles_uniques SET cle = ?1, signature = ?2 WHERE utilisateur_id = ?3", &[&sa_cle, &fausse_sig, &idb]);
    m.sql("UPDATE appareils SET cle_secours = ?1, cle_secours_signature = ?2 WHERE utilisateur_id = ?3", &[&sa_cle, &fausse_sig, &idb]);
    let err = alice.envoyer_mp(&idb, "ne doit pas partir").await.unwrap_err();
    assert!(matches!(err, concord_coeur::Erreur::Securite(_)), "{err}");
    assert!(bob.relever_mp().await.unwrap().nouveaux.is_empty());
}

#[tokio::test]
async fn enveloppes_truquees_refusees() {
    use concord_coeur::e2e::Enveloppe;
    let m = demarrer().await;
    let (pa, pb, pc, pm) = (Poste::nouveau(), Poste::nouveau(), Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    let carol = m.inscrire("carole", &pc).await;
    let mallory = m.inscrire("mallory", &pm).await;
    m.rapprocher(&alice, &[&bob, &carol, &mallory]).await;
    let (ida, idb, idc, idm) = (alice.moi().await.id, bob.moi().await.id, carol.moi().await.id, mallory.moi().await.id);
    let env = |de: &str, a: &str, id: &str| Enveloppe { v: 1, id: id.into(), de: de.into(), a: a.into(), texte: "contenu".into(), t: 1, piece: None, sup: None, ttl: None };

    // Mallory écrit à Bob en se faisant passer pour Alice.
    mallory.envoyer_enveloppe_truquee(&idb, &env(&ida, &idb, "usurpe-00000001")).await.unwrap();
    let r = bob.relever_mp().await.unwrap();
    assert!(r.nouveaux.is_empty(), "usurpation d'Alice acceptée !");
    assert!(r.avertissements.iter().any(|a| matches!(a, Avertissement::MessageIllisible { .. })), "{:?}", r.avertissements);

    // Mallory fait passer pour un message destiné à Carole un message livré à Bob.
    mallory.envoyer_enveloppe_truquee(&idb, &env(&idm, &idc, "detourne-0000001")).await.unwrap();
    let r = bob.relever_mp().await.unwrap();
    assert!(r.nouveaux.is_empty(), "message destiné à un autre accepté !");
    assert!(r.avertissements.iter().any(|a| matches!(a, Avertissement::MessageIllisible { .. })));

    // Mallory se fait passer pour Bob lui-même auprès de Bob (fausse « copie de ses autres appareils »).
    mallory.envoyer_enveloppe_truquee(&idb, &env(&idb, &ida, "copie-fausse-0001")).await.unwrap();
    let r = bob.relever_mp().await.unwrap();
    assert!(r.nouveaux.is_empty());

    // Témoin : l'enveloppe honnête passe.
    mallory.envoyer_enveloppe_truquee(&idb, &env(&idm, &idb, "honnete-00000001")).await.unwrap();
    let r = bob.relever_mp().await.unwrap();
    assert_eq!(r.nouveaux.len(), 1, "{:?}", r.avertissements);
    assert_eq!(r.nouveaux[0].conversation, idm);
    // Et rien ne s'est glissé dans les conversations d'Alice ou de Carole.
    assert!(bob.conversation(&ida, 10).unwrap().is_empty());
    assert!(bob.conversation(&idc, 10).unwrap().is_empty());
}

#[tokio::test]
async fn retirer_un_appareil_perdu() {
    let m = demarrer().await;
    let (pa, pb1, pb2, pe) = (Poste::nouveau(), Poste::nouveau(), Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob1 = m.inscrire("bobby", &pb1).await;
    let eve = m.inscrire("eveline", &pe).await;
    m.rapprocher(&alice, &[&bob1, &eve]).await;
    let bob2 = m.connecter("bobby", &pb2).await;
    let idb = bob1.moi().await.id;
    let (d1, d2) = (bob1.appareil_id().await, bob2.appareil_id().await);
    assert_eq!(bob1.mes_appareils().await.unwrap().len(), 2);

    alice.envoyer_mp(&idb, "avant").await.unwrap();
    // Ève ne peut pas retirer l'appareil de Bob (introuvable pour elle, comme s'il n'existait pas).
    let err = eve.retirer_appareil(&d2).await.unwrap_err();
    assert_eq!(err.statut(), Some(404));
    assert_eq!(bob1.mes_appareils().await.unwrap().len(), 2);
    // Bob retire son 2e appareil (perdu) : ses messages en attente disparaissent, il n'est plus listé.
    bob1.retirer_appareil(&d2).await.unwrap();
    let liste = bob1.mes_appareils().await.unwrap();
    assert_eq!(liste.len(), 1);
    assert_eq!(liste[0].appareil_id, d1);
    assert_eq!(bob1.retirer_appareil(&d2).await.unwrap_err().statut(), Some(404), "déjà retiré");
    assert!(m.sql("DELETE FROM mp_boite WHERE a_appareil = ?1", &[&d2]) == 0, "rien ne doit rester pour l'appareil retiré");
    // Les messages suivants ne partent plus que vers l'appareil restant.
    alice.envoyer_mp(&idb, "après").await.unwrap();
    let textes: Vec<String> = bob1.relever_mp().await.unwrap().nouveaux.into_iter().map(|x| x.texte).collect();
    assert_eq!(textes, ["avant", "après"]);
    // Et le code de sécurité ne compte plus que l'appareil restant.
    assert_eq!(alice.code_securite(&idb).await.unwrap().nb_appareils_lui, 1);
}

// ───────────────────────────── Fichiers, messages vocaux, suppression, recherche ─────────────────────────────

use concord_coeur::client::FichierAJoindre;

fn fichier(nom: &str, genre: &str, octets: Vec<u8>) -> FichierAJoindre {
    FichierAJoindre { nom: nom.into(), genre: genre.into(), octets, duree_ms: None }
}

fn nb_fichiers(m: &Monde) -> i64 {
    m.e.db.avec(|c| Ok(c.query_row("SELECT COUNT(*) FROM mp_fichiers", [], |r| r.get::<_, i64>(0))?)).unwrap()
}

/// Une image PNG minimale (1×1) : les premiers octets sont ceux d'un vrai PNG.
fn png() -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend((0..400u32).map(|i| (i * 7 % 256) as u8));
    v
}

#[tokio::test]
async fn un_fichier_voyage_chiffre_et_se_relit() {
    let m = demarrer().await;
    let (pa, pb) = (Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let (ida, idb) = (alice.moi().await.id, bob.moi().await.id);
    let secret = png();

    let (env, avert) = alice
        .envoyer_mp_fichier(&idb, "regarde ça", fichier("photo secrète.png", "image/png", secret.clone()))
        .await
        .unwrap();
    assert!(avert.is_empty(), "{avert:?}");
    let p = env.piece.clone().expect("le message porte le fichier");
    assert_eq!((p.nom.as_str(), p.genre.as_str(), p.taille), ("photo secrète.png", "image/png", secret.len() as u64));
    // La page ne voit jamais la clé : elle n'est pas dans ce qui lui est envoyé.
    let json = serde_json::to_string(&env).unwrap();
    assert!(!json.contains("\"cle\"") && !json.contains("nonce"), "la clé ne doit pas aller vers la page : {json}");

    // Chez le serveur : des octets illisibles (ni le contenu, ni le nom, ni le type).
    let base = m.toute_la_base();
    assert!(!base.iter().any(|d| d.windows(8).any(|w| w == b"\x89PNG\r\n\x1a\n")), "le serveur voit une image en clair !");
    assert!(!contient_le_secret(&base, "photo secrète"), "le serveur voit le nom du fichier !");

    // Bob reçoit le message, puis relit le fichier : identique, avec un type sûr.
    let r = bob.relever_mp().await.unwrap();
    assert!(r.avertissements.is_empty(), "{:?}", r.avertissements);
    assert_eq!(r.nouveaux.len(), 1);
    assert_eq!(r.nouveaux[0].texte, "regarde ça");
    assert_eq!(r.nouveaux[0].piece.as_ref().unwrap().nom, "photo secrète.png");
    let (genre, nom, octets) = bob.lire_piece(&ida, &env.id).await.unwrap();
    assert_eq!((genre.as_str(), nom.as_str()), ("image/png", "photo secrète.png"));
    assert_eq!(octets, secret);
    // Alice (l'expéditrice) le relit aussi, sans rien retélécharger.
    assert_eq!(alice.lire_piece(&idb, &env.id).await.unwrap().2, secret);

    // Un fichier sans texte est permis ; un message sans texte ni fichier ne l'est pas.
    let (vocal, _) = alice
        .envoyer_mp_fichier(&idb, "", FichierAJoindre { nom: "vocal.m4a".into(), genre: "audio/mp4; codecs=mp4a.40.2".into(), octets: vec![5; 3000], duree_ms: Some(4200) })
        .await
        .unwrap();
    assert_eq!(vocal.piece.as_ref().unwrap().genre, "audio/mp4");
    assert_eq!(vocal.piece.as_ref().unwrap().duree_ms, Some(4200));
    assert!(alice.envoyer_mp(&idb, "   ").await.is_err());
    assert!(alice.envoyer_mp_fichier(&idb, "", fichier("vide.txt", "text/plain", vec![])).await.is_err());
    let r = bob.relever_mp().await.unwrap();
    assert_eq!(r.nouveaux.len(), 1);
    assert_eq!(bob.lire_piece(&ida, &vocal.id).await.unwrap().2, vec![5; 3000]);
}

#[tokio::test]
async fn un_faux_type_d_image_n_est_pas_cru() {
    let m = demarrer().await;
    let (pa, pb) = (Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let (ida, idb) = (alice.moi().await.id, bob.moi().await.id);
    // Un « PNG » qui est en réalité une page web : Bob la reçoit comme un fichier quelconque à enregistrer.
    let (env, _) = alice.envoyer_mp_fichier(&idb, "", fichier("../../etc/image.png", "image/png", b"<html><script>alert(1)</script></html>".to_vec())).await.unwrap();
    assert_eq!(env.piece.as_ref().unwrap().nom, "image.png", "le chemin est retiré du nom");
    bob.relever_mp().await.unwrap();
    let (genre, _, _) = bob.lire_piece(&ida, &env.id).await.unwrap();
    assert_eq!(genre, "application/octet-stream");
    // Un type exotique annoncé est ramené à « fichier quelconque ».
    let (env2, _) = alice.envoyer_mp_fichier(&idb, "", fichier("a.svg", "image/svg+xml", b"<svg/>".to_vec())).await.unwrap();
    assert_eq!(env2.piece.as_ref().unwrap().genre, "application/octet-stream");
}

#[tokio::test]
async fn supprimer_un_message_des_deux_cotes() {
    let m = demarrer().await;
    let (pa, pb) = (Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let (ida, idb) = (alice.moi().await.id, bob.moi().await.id);

    let (a1, _) = alice.envoyer_mp(&idb, "oups, mauvaise personne").await.unwrap();
    let (a2, _) = alice.envoyer_mp_fichier(&idb, "", fichier("secret.bin", "application/octet-stream", vec![9; 2000])).await.unwrap();
    let (a3, _) = alice.envoyer_mp(&idb, "celui-là reste").await.unwrap();
    let r = bob.relever_mp().await.unwrap();
    assert_eq!(r.nouveaux.len(), 3);
    assert_eq!(nb_fichiers(&m), 1, "le fichier chiffré est chez le serveur");

    // Bob ne peut pas effacer le message d'Alice (ni l'inverse).
    assert!(bob.supprimer_mp(&ida, &a1.id).await.is_err(), "on n'efface que ses propres messages");
    assert_eq!(bob.conversation(&ida, 50).unwrap().len(), 3);

    // Alice efface deux messages : ils disparaissent chez elle ET chez Bob, fichier du serveur compris.
    alice.supprimer_mp(&idb, &a1.id).await.unwrap();
    alice.supprimer_mp(&idb, &a2.id).await.unwrap();
    assert_eq!(nb_fichiers(&m), 0, "le fichier est effacé du serveur");
    let r = bob.relever_mp().await.unwrap();
    assert!(r.nouveaux.is_empty());
    assert_eq!(r.supprimes.len(), 2, "{:?}", r.supprimes);
    assert!(r.supprimes.iter().all(|s| s.conversation == ida));
    for c in [bob.conversation(&ida, 50).unwrap(), alice.conversation(&idb, 50).unwrap()] {
        assert_eq!(c.iter().map(|x| x.texte.as_str()).collect::<Vec<_>>(), vec!["celui-là reste"]);
    }
    assert!(bob.lire_piece(&ida, &a2.id).await.is_err(), "le fichier d'un message effacé n'est plus lisible");
    // Déjà effacé : on ne peut plus le supprimer.
    assert!(alice.supprimer_mp(&idb, &a1.id).await.is_err());
    // Le message qui restait est intact.
    assert_eq!(a3.texte, "celui-là reste");
    // Et le texte effacé n'est plus nulle part dans la base locale de Bob.
    assert!(!contient_le_secret(&[std::fs::read(pb.dossier.join("concord.db")).unwrap_or_default()], "mauvaise personne"));
}

#[tokio::test]
async fn l_effacement_qui_arrive_avant_le_message_l_ecarte() {
    // Deux appareils d'Alice : l'ordre de livraison n'est pas garanti. Ici on simule le cas extrême côté Bob :
    // il connaît la demande d'effacement avant le message lui-même.
    use concord_coeur::stockage::{MessagePrive, Stockage, Suppression};
    let st = Stockage::ouvrir(None, [3u8; 32]).unwrap();
    st.avec(|o| {
        assert_eq!(o.supprimer_message("alice", "m-en-retard-1", false, 10)?, Suppression::EnAttente);
        // Le message de l'AUTRE sens (le mien) avec le même identifiant n'est pas concerné par cette demande.
        assert!(o.ajouter_message(&MessagePrive::texte_seul("m-en-retard-1", "alice", true, "a", 1, "à moi"))?);
        // Le message de la bonne personne est écarté.
        assert!(!o.ajouter_message(&MessagePrive::texte_seul("m-en-retard-1", "alice", false, "a", 1, "d'alice"))?);
        assert_eq!(o.conversation("alice", 10)?.len(), 1);
        Ok(())
    })
    .unwrap();
}

#[tokio::test]
async fn chercher_dans_les_messages_prives() {
    let m = demarrer().await;
    let (pa, pb) = (Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let (ida, idb) = (alice.moi().await.id, bob.moi().await.id);
    alice.envoyer_mp(&idb, "On se retrouve à l'Éléphant bleu ?").await.unwrap();
    alice.envoyer_mp(&idb, "Apporte les billets").await.unwrap();
    alice.envoyer_mp_fichier(&idb, "", fichier("Facture Éléphant.pdf", "application/pdf", vec![1; 100])).await.unwrap();
    bob.relever_mp().await.unwrap();
    bob.envoyer_mp(&ida, "Ok pour l'ELEPHANT, 20h").await.unwrap();
    alice.relever_mp().await.unwrap();

    // Sans accents ni majuscules, dans les deux sens de la conversation, et dans les noms de fichiers.
    let r = alice.chercher_mp("elephant", None, 0, 50).unwrap();
    assert_eq!(r.len(), 3, "{:?}", r.iter().map(|x| x.texte.clone()).collect::<Vec<_>>());
    assert!(r.windows(2).all(|w| w[0].cree_le >= w[1].cree_le), "du plus récent au plus ancien");
    // Plusieurs mots : tous doivent y être.
    assert_eq!(alice.chercher_mp("elephant bleu", None, 0, 50).unwrap().len(), 1);
    assert_eq!(alice.chercher_mp("elephant bleu fusée", None, 0, 50).unwrap().len(), 0);
    // Restreindre à une conversation, à une date, à un nombre de résultats.
    assert_eq!(alice.chercher_mp("elephant", Some(&idb), 0, 50).unwrap().len(), 3);
    assert_eq!(alice.chercher_mp("elephant", Some(&ida), 0, 50).unwrap().len(), 0);
    assert_eq!(alice.chercher_mp("elephant", None, i64::MAX, 50).unwrap().len(), 0);
    assert_eq!(alice.chercher_mp("elephant", None, 0, 1).unwrap().len(), 1);
    assert!(alice.chercher_mp("   ", None, 0, 50).unwrap().is_empty());
    // Rien d'une autre personne : Bob ne voit que ses propres conversations.
    assert_eq!(bob.chercher_mp("billets", None, 0, 50).unwrap().len(), 1);
}

// ───────────────────────────── Messages éphémères ─────────────────────────────

#[tokio::test]
async fn messages_ephemeres_effaces_des_deux_cotes() {
    let m = demarrer().await;
    let (pa, pb) = (Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let (ida, idb) = (alice.moi().await.id, bob.moi().await.id);
    let maintenant = concord_coeur::client::maintenant_ms();

    // Durées refusées : trop court, trop long.
    for ttl in [0u32, 59, 30 * 86_400 + 1] {
        let e = alice.envoyer_mp_ttl(&idb, "non", Some(ttl)).await.unwrap_err();
        assert!(e.to_string().contains("1 minute"), "{ttl}");
    }

    // Un message normal, un éphémère de 1 h, un éphémère avec fichier de 2 min.
    alice.envoyer_mp(&idb, "reste pour toujours").await.unwrap();
    let (court, _) = alice.envoyer_mp_ttl(&idb, "disparaît dans une heure", Some(3600)).await.unwrap();
    assert!(court.expire_le.is_some_and(|e| e >= maintenant + 3_599_000 && e <= maintenant + 3_700_000));
    let (avec_fichier, _) = alice
        .envoyer_mp_fichier_ttl(&idb, "", fichier("secret.png", "image/png", png()), Some(120))
        .await
        .unwrap();
    assert!(avec_fichier.expire_le.is_some());
    assert_eq!(nb_fichiers(&m), 1);

    // Bob reçoit tout, avec la même échéance : elle voyage dans le message chiffré.
    let r = bob.relever_mp().await.unwrap();
    assert!(r.avertissements.is_empty(), "{:?}", r.avertissements);
    assert_eq!(r.nouveaux.len(), 3);
    let recu = |t: &str| r.nouveaux.iter().find(|x| x.texte == t).unwrap().clone();
    assert!(recu("reste pour toujours").expire_le.is_none());
    let heure = recu("disparaît dans une heure").expire_le.unwrap();
    assert!((heure - court.expire_le.unwrap()).abs() < 5_000, "même échéance des deux côtés");
    assert_eq!(bob.conversation(&ida, 50).unwrap().len(), 3);
    // La page voit l'échéance mais jamais la clé du fichier.
    let json = serde_json::to_string(&bob.conversation(&ida, 50).unwrap()).unwrap();
    assert!(json.contains("expire_le") && !json.contains("\"cle\""));

    // Rien n'est échu tout de suite.
    assert!(alice.purger_ephemeres().await.unwrap().is_empty());
    assert!(bob.purger_ephemeres().await.unwrap().is_empty());

    // Trois minutes plus tard : le fichier de 2 min part chez les deux (et du serveur) ; l'éphémère d'une heure reste.
    let plus_tard = maintenant + 3 * 60_000;
    let efface_a = alice.purger_ephemeres_a(plus_tard).await.unwrap();
    let efface_b = bob.purger_ephemeres_a(plus_tard).await.unwrap();
    assert_eq!(efface_a.len(), 1);
    assert_eq!(efface_b.len(), 1);
    assert_eq!(efface_a[0].id, avec_fichier.id);
    assert_eq!(nb_fichiers(&m), 0, "le fichier chiffré est retiré du serveur");
    assert_eq!(bob.conversation(&ida, 50).unwrap().len(), 2);
    assert_eq!(alice.conversation(&idb, 50).unwrap().len(), 2);

    // Une heure et demie plus tard : tout ce qui est éphémère est parti ; le message normal reste.
    let tard = maintenant + 90 * 60_000;
    assert_eq!(alice.purger_ephemeres_a(tard).await.unwrap().len(), 1);
    assert_eq!(bob.purger_ephemeres_a(tard).await.unwrap().len(), 1);
    for (c, autre) in [(&alice, &idb), (&bob, &ida)] {
        let h = c.conversation(autre, 50).unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].texte, "reste pour toujours");
        assert!(c.chercher_mp("heure", None, 0, 20).unwrap().is_empty(), "plus rien à chercher");
    }
    // Idempotent.
    assert!(alice.purger_ephemeres_a(tard).await.unwrap().is_empty());
}

#[tokio::test]
async fn un_message_deja_echu_a_l_arrivee_n_est_pas_garde() {
    let m = demarrer().await;
    let (pa, pb) = (Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let (ida, idb) = (alice.moi().await.id, bob.moi().await.id);
    // Une enveloppe « envoyée » il y a 2 jours avec 1 h de vie : bob ne doit rien en garder.
    let ancien = concord_coeur::client::maintenant_ms() - 2 * 86_400_000;
    let env = concord_coeur::e2e::Enveloppe { v: 1, id: "ancien-0001-abcd".into(), de: ida.clone(), a: idb.clone(), texte: "trop tard".into(), t: ancien, piece: None, sup: None, ttl: Some(3600) };
    alice.envoyer_enveloppe_truquee(&idb, &env).await.unwrap();
    let r = bob.relever_mp().await.unwrap();
    assert!(r.nouveaux.is_empty(), "{:?}", r.nouveaux);
    assert!(bob.conversation(&ida, 50).unwrap().is_empty());
    // Une suppression ne peut pas porter de durée de vie ; une durée hors limites est refusée.
    let mauvaise = concord_coeur::e2e::Enveloppe { sup: Some("autre-0001-abcd".into()), texte: String::new(), ttl: Some(3600), ..env.clone() };
    assert!(mauvaise.verifier().is_err());
    assert!(concord_coeur::e2e::Enveloppe { ttl: Some(5), ..env.clone() }.verifier().is_err());
    assert!(concord_coeur::e2e::Enveloppe { ttl: Some(3600), ..env }.verifier().is_ok());
}
