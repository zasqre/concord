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
    let env = |de: &str, a: &str, id: &str| Enveloppe { v: 1, id: id.into(), de: de.into(), a: a.into(), texte: "contenu".into(), t: 1 };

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
