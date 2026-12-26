# Sécurité de Concord

Ce document dit **ce qui est protégé, comment, contre quoi**, et surtout **ce qui ne l'est pas**.
Il a été écrit après avoir regardé les attaques classiques sur les bases de données et les
recommandations OWASP (Password Storage, Session Management, Authentication, SQL Injection,
Authorization / ASVS). Chaque règle ci‑dessous est vérifiée par un test automatique du dépôt
(noms des tests entre parenthèses) ou signalée comme « non testable ici ».

## 1. Qui voit quoi

| Information | Le serveur la voit ? | Quelqu'un qui vole le fichier `concord.db` la voit ? |
|---|---|---|
| Mot de passe | Seulement pendant la connexion (jamais gardé) | Non : seulement une empreinte Argon2id |
| Jeton de session | Pendant la requête | Non : seulement son empreinte SHA‑256 |
| Messages d'un salon | Oui (il doit les distribuer et les modérer) | **Non** si elle n'a pas aussi `cle-serveur.key` (chiffrés XChaCha20‑Poly1305) |
| Messages privés (MP) | **Non**, jamais : texte chiffré de bout en bout | Non (le serveur n'a pas les clés) |
| Qui parle à qui, et quand | Oui (il faut bien livrer le message) | Oui |
| Pseudos, noms de communautés et de salons, **noms des fichiers**, détails des signalements, textes du journal de modération | Oui | **Oui, en clair** (seuls le contenu des messages et des fichiers est chiffré) |
| Voix et vidéo des appels | **Non** : elles passent directement d'une app à l'autre, chiffrées par WebRTC | — |

Les salons sont donc « chiffrés sur le serveur » (protège contre le vol de la base ou d'une
sauvegarde), pas « de bout en bout » : le propriétaire du serveur **peut** lire les salons.
C'est le choix annoncé : confidentialité maximale pour les MP, modération possible pour les salons.

## 2. Attaques sur la base de données

| Attaque | Défense | Preuve |
|---|---|---|
| **Injection SQL** | Aucune requête n'est construite en collant du texte : toutes sont des textes fixes avec `?1`, `?2`. Un test lit le code source et échoue si quelqu'un écrit un `format!` autour de SQL (sauf 4 cas listés et justifiés). | `securite_sql` (3 tests), `api_securite` |
| **Vol du fichier de base** | Messages chiffrés ; mots de passe en Argon2id ; jetons et codes d'invitation d'instance stockés sous forme d'empreintes ; clé maître **hors** de la base (`cle-serveur.key`, droits 0600). | tests de `securite.rs`, `api_securite` |
| **Données « effacées » qui restent sur le disque** | `secure_delete = ON` (les pages supprimées sont écrasées). Attention : le journal WAL et les sauvegardes déjà faites gardent d'anciennes données (voir §10 et §9). | `db.rs` |
| **Falsification de la base** (changer le propriétaire d'un message, déplacer un message chiffré) | Chaque message est chiffré avec des « données associées » (identifiant du message + salon) : recopier un texte chiffré dans une autre ligne ou un autre salon le rend illisible. (L'auteur n'en fait pas partie : quelqu'un qui peut écrire dans la base pourrait changer l'auteur affiché d'un message, mais pas son texte. Ça demande déjà d'avoir pris le contrôle du serveur.) | tests de `securite.rs` (`sceller`/`ouvrir`) |
| **Fichiers SQLite piégés / schéma malveillant** | `trusted_schema = OFF`, `cell_size_check = ON`, clés étrangères actives. | `db.rs` |
| **Énumération de comptes** | Même réponse et même durée de calcul (on hache une fausse empreinte) pour « pseudo inconnu » et « mauvais mot de passe ». | `api_comptes` |
| **Attaque par force brute / credential stuffing** | Argon2id 46 Mio, 2 passes (≈ 50 ms par essai sur la machine de test, plus sur un Raspberry Pi : c’est voulu) + limites : 6 échecs / 15 min par couple (compte, adresse IP), 40 échecs / h par compte, 30 essais / 10 min par IP ; au plus 4 hachages en même temps (pas de saturation mémoire). | `api_securite`, `charge` |
| **Déni de service par grosses requêtes** | Corps de requête limités (global, 32 Kio pour les MP), 16 Kio par message de signalisation, 4000 caractères par message, 5 connexions temps réel par personne, limites de création (communautés, salons, rôles, invitations…). | `api_securite`, `charge` |
| **Session volée** | Jeton de 256 bits tiré du générateur du système, valable 30 jours (90 max), révocable (déconnexion, changement de mot de passe, liste des appareils). Le WebSocket s'authentifie par son premier message (le jeton n'est jamais dans l'URL ni dans les journaux). | `api_comptes`, `api_temps_reel` |
| **Accès à des données d'un autre (IDOR)** | Chaque route revérifie : appartenance à la communauté, droit de voir le salon, hiérarchie des rôles. Les identifiants sont aléatoires, mais ce n'est **pas** la défense : c'est la vérification. | `api_securite`, `api_messages` |

## 3. Comptes et premières installations

* **Le premier compte** (celui du propriétaire de l'instance) exige un **code affiché une seule
  fois dans la console du serveur** au premier démarrage (valable 24 h). Sans lui, personne ne peut
  s'emparer d'un serveur fraîchement exposé sur Internet.
* `CONCORD_INSCRIPTION=invitation` (défaut) : il faut un code d'invitation pour créer un compte.
  `ouverte` : tout le monde peut s'inscrire (déconseillé sans anti‑spam, voir §10).
* Pseudos : ASCII seulement (pas de « а » cyrillique qui imite un « a »).
* Mots de passe : 10 caractères minimum (128 maximum), jamais renvoyés, jamais journalisés.

## 4. Messages privés (de bout en bout)

* Protocole **Olm** (celui de Matrix) via la bibliothèque `vodozemac`, en Rust.
  Chaque appareil a ses propres clés ; le serveur ne stocke que des **clés publiques** et des
  **boîtes aux lettres de texte chiffré** que l'application vide dès réception.
* Premier contact : « confiance à la première rencontre » (TOFU). Si le serveur était
  malveillant à cet instant précis, il pourrait glisser une fausse clé. **La parade est le code de
  sécurité** (12 groupes de 5 chiffres, identiques des deux côtés) à comparer de vive voix, puis
  « Marquer comme vérifié ». Si les clés d'un contact changent plus tard, l'app prévient.
* Stockage local : base SQLite dont **chaque valeur est chiffrée** ; la clé est dans le
  Trousseau (Keychain) du Mac ou le Gestionnaire d'identifiants de Windows, jamais à côté du fichier.
  Sous Linux, repli : fichier de clé en 0600 (moins robuste, une appli du même compte peut le lire).
* Supprimer son compte efface aussi, sur l'appareil, le dossier chiffré **et** la clé du coffre
  (test `supprimer_son_compte_efface_aussi_les_donnees_de_cet_appareil`).
* L'adresse du serveur doit être en `https://`. Seules exceptions : cet ordinateur
  (`127.0.0.1`, `localhost`) et le réseau privé Tailscale (déjà chiffré). Une adresse `http://`
  publique est refusée.

## 5. Appels voix et vidéo

* Maillage WebRTC : chaque personne envoie sa voix à chaque autre (limite par défaut 8 par salon,
  réglable de 2 à 25 avec `CONCORD_MAX_VOIX` ; au‑delà de ~6 la qualité dépend de ta connexion).
* Le serveur ne fait que mettre en relation (offre, réponse, candidats ICE) et vérifie les droits.
* Chiffrement : DTLS‑SRTP de WebRTC, négocié de pair à pair.
* **Adresses IP** : pour traverser les box, l'app doit connaître l'adresse publique de chacun, et
  chaque participant voit l'adresse IP des autres (propre à WebRTC en maillage). `CONCORD_STUN` est
  vide par défaut : c'est toi qui choisis qui voit les adresses. Un serveur TURN (coturn) fait
  passer l'appel par ta machine quand le direct est impossible (identifiants éphémères
  fabriqués avec `CONCORD_TURN_SECRET`).
* « Rendre muet » un participant côté serveur est **consultatif** : l'application d'un participant
  modifié ou malveillante pourrait continuer à envoyer du son à ceux qui acceptent de l'entendre.
  Pour exclure vraiment quelqu'un, on le retire du salon (ce que le serveur fait aussitôt s'il
  perd le droit de s'y connecter, test `un_changement_de_droits_agit_tout_de_suite_sur_le_salon_vocal`).

## 6. Fichiers et images

* **Chiffrés au repos** avec la clé du serveur, comme les messages d'un salon. Le serveur les lit, donc le propriétaire du serveur aussi (c'est écrit dans la politique de confidentialité).
* **Le type n'est jamais cru sur parole.** Le serveur regarde les premiers octets : seuls PNG, JPEG, GIF et WebP sont des images et peuvent s'afficher dans l'application. Tout le reste (dont **SVG et HTML**, qui peuvent contenir du code) est servi comme un téléchargement opaque, avec `X-Content-Type-Options: nosniff`. Test `api_fichiers` ; test navigateur : un `.html` envoyé n'est jamais interprété.
* **Les métadonnées des photos sont retirées avant l'envoi** (position GPS, appareil, date) : l'application réencode les JPEG, PNG et WebP avant de les envoyer (test navigateur : l'EXIF disparaît).
* Droits de lecture : les mêmes que le message qui porte le fichier. Un fichier dans un salon privé n'est lisible que par ceux qui voient le salon.
* Limites : 8 Mio par fichier par défaut (`CONCORD_FICHIER_MAX_MIO`, jusqu'à 50), 100 Mio par personne, 4 pièces jointes par message, au plus 20 fichiers en attente par personne. Un fichier envoyé mais jamais attaché disparaît au bout d'une heure.
* **Fichiers, images et messages vocaux dans les messages privés : chiffrés de bout en bout.** L'appli chiffre le fichier *sur ton appareil* (XChaCha20‑Poly1305, clé et nonce tirés au hasard pour chaque fichier) avant de l'envoyer ; le serveur ne reçoit que du charabia (`POST /mp/fichiers`) qu'il ne sait pas lire. La clé voyage **à l'intérieur** du message chiffré de bout en bout (Olm), jamais vers la page ni vers le serveur. Le serveur ne connaît ni le nom, ni le type, ni le contenu ; il voit seulement une taille approximative et qui l'envoie à qui. Seule la personne qui a envoyé le message peut le supprimer ; la suppression part comme un message de contrôle chiffré vers l'autre personne et vers tes autres appareils, et le fichier chiffré est effacé du serveur. Un message de suppression qui arrive avant le message est mémorisé (pierre tombale) et l'écarte. Le type d'image n'est jamais cru sur parole (les premiers octets décident), le nom est nettoyé, la taille est vérifiée après déchiffrement. Gardé au plus `CONCORD_CONSERVATION_MP_JOURS` jours, effacé avec le compte, compté dans l'export RGPD. Tests : `api_mp_fichiers` (serveur), `mp_e2e` (cœur, 5 tests), `essai_mp_fichiers` (navigateur : le contenu et le nom du fichier n'apparaissent nulle part dans la base du serveur).
* **Pas d'antivirus.** Concord ne regarde pas ce que contient un fichier non‑image. Un fichier téléchargé est enregistré dans « Téléchargements » sans jamais l'ouvrir ni l'exécuter, sous un nom qui n'écrase rien.
* Limite connue : le **nom** du fichier est stocké en clair dans la base.

## 6 bis. Contacts, invitations, images de profil, bots et communauté officielle

* **Trouver quelqu'un.** Une personne qu'on ne connaît pas ne se trouve que par son pseudo **exact** (3 lettres au moins) ; on ne voit alors que son pseudo, jamais sa photo ni son « à propos ». Les listes vides ne révèlent que les gens qu'on connaît déjà (contacts, communautés en commun), 200 au plus. Recherches limitées en fréquence.
* **Qui peut écrire à qui.** Messages privés et appels demandent d'être **contacts** (demande acceptée) ou de partager une communauté **non officielle**. Être tous dans la communauté officielle ne suffit pas : sinon, n'importe quelle personne inscrite pourrait écrire à toutes les autres. Contrôle fait **côté serveur** (tests `api_social`, `api_officielle`).
* **Bloquer** : la personne bloquée ne peut plus trouver, inviter ni contacter celle qui l'a bloquée, et reçoit « introuvable » (on ne révèle pas le blocage).
* **Invitations adressées** : la personne choisit d'accepter ou de refuser ; une invitation non traitée disparaît au bout de 30 jours ; il faut le droit « Créer des invitations » pour en envoyer. Pas d'invitations dans la communauté officielle (elle accueille tout le monde d'office).
* **Images de profil, bannières, icônes** : même prudence que les fichiers (§6) en plus strict : type reconnu d'après les premiers octets (PNG, JPEG, GIF, WebP seulement, **jamais SVG**), dimensions lues dans l'en‑tête et plafonnées, 1 Mio (photo, icône) ou 2 Mio (bannière) au plus, chiffrées dans la base. L'application les recadre, les réduit et retire leurs métadonnées avant l'envoi. On ne voit l'image de quelqu'un que si on peut voir son profil. Un GIF animé devient une image fixe.
* **Bots** : comptes sans mot de passe, rattachés à **une** communauté, qui passent par les mêmes routes que les personnes (donc soumis aux rôles et aux droits de salon). Ils ne peuvent ni écrire en privé, ni appeler, ni entrer dans un salon vocal, ni participer aux contacts et invitations. Leur jeton est montré **une seule fois**, stocké **haché** côté serveur, et n'expire pas : se révoque en le renouvelant ou en supprimant le bot (la connexion en direct est coupée aussitôt). Voir [BOTS.md](BOTS.md).
* **Communauté officielle** : on peut la quitter, on ne peut pas la supprimer ; `CONCORD_COMMUNAUTE_OFFICIELLE=non` la désactive. Le rôle « Concordien » donné à l'arrivée n'a que les droits de base.
* **Tout ce qui précède est dans l'export et l'effacement RGPD** (politique v2) : photo, bannière, contacts, demandes, invitations, bots créés.

## 7. Récupération de compte (code de secours)

* À l'inscription, l'application montre **une seule fois** un code de 24 caractères (100 bits d'aléa) et oblige à cocher « je l'ai noté » avant de continuer. Le serveur n'en garde qu'une **empreinte** SHA‑256 (un code aussi aléatoire ne peut pas être deviné hors ligne).
* « Mot de passe oublié ? » : pseudo + code + nouveau mot de passe. Le code est **à usage unique** : un nouveau code est donné aussitôt, et toutes les anciennes sessions sont fermées.
* Même message d'erreur pour « pseudo inconnu », « mauvais code » et « compte sans code » ; essais comptés **par compte et par adresse IP** (test `api_secours`).
* **Limites honnêtes** : le code rend l'accès au *serveur* (compte, communautés, messages de salons). Il ne rend **pas** l'historique des messages privés, qui n'existe que sur les appareils, ni les clés de chiffrement de l'ancien appareil. Après une récupération sur un nouvel appareil, les MP repartent à zéro. Qui perd mot de passe **et** code doit passer par l'administrateur (suppression du compte seulement : `concord-serveur supprimer-compte`).

## 8. Signalements et règles de communauté

* Bouton « Signaler » sur le message d'un autre : un motif, des détails facultatifs. Un signalement par personne et par message, limité en nombre.
* Il ne contient **pas de copie** du message (minimisation) : si le message est supprimé, le signalement disparaît avec lui. Il n'est visible que par ceux qui ont le droit « gérer les messages » (ou administrateur).
* Les règles d'une communauté (texte, version) doivent être **acceptées** avant d'écrire ; changer les règles les fait réaccepter. Le serveur refuse les messages tant que ce n'est pas fait, même si l'interface est contournée (test `api_regles_signalements`).
* Les décisions (traité, classé sans suite) vont au journal de modération et sont purgées au bout de la durée de conservation.

## 9. Sauvegardes et suppression

* `concord-serveur sauvegarde-auto <dossier> --garder 14` : copie cohérente de la base (`VACUUM INTO`), fichier en 0600 dans un dossier en 0700, ménage des plus anciennes. **La clé n'y est pas** : garde `cle-serveur.key` à part.
* Une sauvegarde garde ce qui a été supprimé *après* sa date, jusqu'à son remplacement. Pour qu'une restauration ne **ressuscite** pas un compte supprimé, le serveur note à chaque suppression une **empreinte irréversible** de l'identifiant (fichier `suppressions.log`, 0600, hors de la base et des sauvegardes), et `concord-serveur reappliquer-suppressions` les rejoue après une restauration. Le fichier ne contient ni pseudo ni identifiant lisible.
* Le journal de transactions de SQLite (WAL) est réécrit juste après une suppression de compte, pour qu'aucune ancienne page ne garde les données.
* Une suppression de compte efface **tout** : profil, sessions, appareils, réactions, MP en attente, fichiers non attachés. Les signalements qu'elle a faits perdent son nom (le dossier de modération reste, anonyme), et les lignes du journal qui la visent perdent son identifiant et le motif. Un test (`api_rgpd`) cherche l'identifiant, le pseudo et le surnom dans **toutes** les tables après la suppression.
* Outils d'urgence : `concord-serveur supprimer-compte <pseudo> --oui` et `concord-serveur deconnecter-tous`.

## 10. Compromis assumés et limites connues

1. **Les salons sont lisibles par l'administrateur du serveur** (pas de bout en bout, voulu).
2. **Codes d'invitation de communauté** : conservés chiffrés (pas hachés), pour pouvoir les
   réafficher aux administrateurs. Un voleur qui a base **et** clé maître les lirait.
3. **Sauvegardes** : pour être utiles elles ont besoin de `cle-serveur.key`, mais la mettre au
   même endroit que la base annule le chiffrement. Garde‑la à part (voir GUIDE-SERVEUR.md §6).
   `sauvegarde-auto` ne la copie jamais.
4. **Historique des MP non synchronisé** : un nouvel appareil ne voit pas les anciens messages
   (il n'existe que sur l'appareil qui les a reçus). C'est le prix du bout en bout simple.
5. **Récupération de compte limitée** : le code de secours (§7) rend l'accès au serveur, pas l'historique
   des MP. Sans mot de passe **ni** code, le compte est perdu (pas d'e‑mail collecté) : l'administrateur peut
   seulement le supprimer.
6. **Pas de verrouillage de compte** après N échecs (on limite le débit à la place) : un
   verrouillage permettrait à n'importe qui de bloquer n'importe quel compte.
7. **Olm V1** : le code d'authentification des messages est tronqué à 8 octets (norme du protocole).
   Si l'état d'une conversation est perdu, il faut rétablir la session (le message en échec est
   signalé, pas perdu silencieusement).
8. **Appareils oubliés** : un vieil appareil reste dans la liste de clés jusqu'à ce que tu le
   retires (Réglages → Appareils). Il peut recevoir les nouveaux MP tant qu'il est listé.
9. **Appartenance d'une personne à un salon vocal** : après un changement de droits, la sortie est
   immédiate côté serveur, mais ceux qui ont déjà un lien WebRTC établi avec elle le coupent à
   réception de l'événement (quelques centaines de millisecondes), pas avant.
10. **Anti‑spam** : en mode `ouverte`, rien n'empêche un robot de s'inscrire (limites par IP
    seulement). Garde `invitation`.
11. **Partage d'écran sur Mac** : non garanti, voir ARCHITECTURE.md.
12. **Noms de fichiers et détails de signalement** : stockés en clair dans la base (§1, §6).
13. **Pas d'antivirus ni de détection de contenu** sur les fichiers (§6).
14. **Windows** : même niveau de protection (Argon2id, chiffrement, Gestionnaire d'identifiants pour la clé locale), mais les droits de fichiers `0600/0700` n'existent pas : les dossiers héritent des droits du profil Windows de la personne. Version non testée sur une vraie machine Windows.

15. **Le jeton d'un bot n'expire pas** : c'est voulu (il tourne sans personne devant), mais s'il fuit, il vaut un mot de passe jusqu'à ce qu'on le renouvelle. À mettre dans une variable d'environnement, jamais dans un dépôt.
16. **Retrouver une personne par son pseudo exact** est possible pour tout le monde (c'est ce qui permet d'ajouter un ami). On limite le débit, on ne montre que le pseudo, et on peut bloquer ; on ne peut pas l'empêcher tout à fait sans empêcher d'ajouter des amis.
17. **Une photo ou une bannière** est visible par toutes les personnes qui peuvent voir le profil, y compris les membres de la communauté officielle : à dire aux gens (la politique de confidentialité le dit).

## 11. Dépendances

`cargo audit` est exécuté sur les quatre projets (serveur, cœur, protocole, application Tauri) :
0 vulnérabilité connue au moment de la livraison. En décembre 2026, deux avis visaient
`vodozemac` 0.10 (effacement des secrets en mémoire, plantage sur clé mal formée) : le cœur utilise
désormais la 0.12. **À refaire régulièrement :** `cargo install cargo-audit` puis `cargo audit` dans
chaque dossier (`serveur/`, `coeur/`, `protocole/`, `src-tauri/`).

## 12. Signaler une faille

Pour l'instant le serveur est le tien : si tu vois quelque chose d'anormal, ferme le port, fais
une copie du dossier `donnees/` pour l'analyse, et corrige avant de rouvrir.
