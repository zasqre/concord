# Architecture de Concord

Vocabulaire : dans l'application, un « serveur Discord » s'appelle une **communauté**.
Le « serveur » (backend Rust) est le programme qui héberge tout.

```
        ┌────────────── Application Concord (Mac, Windows) ──────────────┐
        │  Interface HTML / CSS / JS (src/)    thèmes Ivoire et Encre     │
        │        │  invoke("concord", …)  +  événements « concord-* »     │
        │  ┌─────▼──────────────────────────────────────────────────┐    │
        │  │ Colle Tauri (src-tauri/)                               │    │
        │  │  └ Cœur Rust (coeur/) : réseau, chiffrement des MP,    │    │
        │  │    stockage local chiffré, trousseau du système        │    │
        │  └────────────────────────────────────────────────────────┘    │
        └────────────────────────────────────────────────────────────────┘
              │ HTTPS + WebSocket                       ▲  voix / vidéo (WebRTC)
              ▼                                         │  directement entre applis
   ┌─────── Serveur Concord (serveur/) ───────┐         ▼
   │  API REST + temps réel (axum)            │   Autre application Concord
   │  SQLite (concord.db) + cle-serveur.key   │
   │  Comptes, communautés, rôles, salons,    │
   │  messages (chiffrés au repos), appels    │
   └──────────────────────────────────────────┘
        protocole/ : les types partagés (requêtes, événements, permissions)
```

## Les cinq morceaux

| Dossier | Rôle | Tests |
|---|---|---|
| `protocole/` | **Le contrat** : les mêmes types Rust sont utilisés par le serveur et le cœur. Si l'un change, l'autre ne compile plus : pas de décalage silencieux. Contient aussi les limites (pseudo 3–24, mot de passe 10–128, message 4000 caractères…) et les droits (un bit par permission). | 5 |
| `serveur/` | Le serveur : axum, SQLite, Argon2id, XChaCha20‑Poly1305. Comptes, communautés, messages, fichiers, signalements, RGPD (politique, export, suppression), code de secours, sauvegardes, contacts, invitations adressées, images, bots, communauté officielle, sondages, événements, import de bots. | 165 |
| `coeur/` | Le client sans interface : parle au serveur, chiffre les MP (Olm), garde clés et historique dans un stockage chiffré. Se comporte pareil sous Tauri et dans les tests. | 76 |
| `src-tauri/` | La fine couche qui branche le cœur sur la fenêtre (une commande `concord` + des événements) et les mises à jour signées. | compile + clippy |
| `src/` | L'interface. Elle ne voit **jamais** le jeton de session : le cœur le garde. | 32 (données, notifications) + 20 scénarios de bout en bout |

Il n'y a pas de « workspace » Cargo : chaque dossier est un projet indépendant (le serveur doit
pouvoir se compiler seul sur le Raspberry Pi, sans Tauri).

## Ce qui voyage

* **REST** (`/api/v1/…`) : comptes, communautés, salons, messages, rôles, invitations, modération.
* **WebSocket** (`/api/v1/ws`) : le premier message envoie le jeton ; ensuite le serveur pousse les
  événements (nouveau message, présence, frappe, état des salons vocaux, appels) et le client
  envoie les commandes temps réel (rejoindre un salon vocal, signaux WebRTC…). Reconnexion
  automatique côté cœur.
* **Messages privés** : le client chiffre pour chaque appareil du destinataire (et pour ses
  propres autres appareils), le serveur garde le texte chiffré dans une boîte aux lettres jusqu'à ce
  que l'appareil le récupère, puis l'efface.
* **Personnes, contacts et invitations** : `GET /personnes?q=` (recherche), `PUT/DELETE /contacts/{id}`, `GET /contacts`,
  `POST /communautes/{id}/inviter` (invitation adressée), `GET /invitations-recues` et son acceptation / refus. Le
  serveur pousse `contacts_maj`, `invitations_maj` et `profil_maj` : le client recharge ce qui a changé.
* **Photos, bannières, icônes** : `PUT/DELETE /moi/avatar`, `/moi/banniere`, `/communautes/{id}/icone` ; lecture par
  `GET /utilisateurs/{id}/avatar|banniere` et `GET /communautes/{id}/icone` (octets bruts, mis en cache par numéro de version). Le cœur a des commandes dédiées (`image_envoyer`, `image_lire`,
  `image_retirer`) car ces routes ne sont pas du JSON.
* **Bots** : `GET/POST /communautes/{id}/bots`, `DELETE …/bots/{bot}`, `POST …/bots/{bot}/jeton` (voir [BOTS.md](BOTS.md)).
* **Communauté officielle** : créée par `officielle.rs` (rôles « tout le monde », « Concordien » et « Équipe », salons d'accueil) ;
  l'application montre l'animation de bienvenue une fois par compte et par appareil (`bienvenue.js`).
* **Fichiers et images** : envoyés en octets bruts (`POST /salons/{id}/fichiers`), chiffrés sur le disque du
  serveur, attachés ensuite à un message. L'interface retire les métadonnées des photos avant l'envoi ; le
  cœur enregistre les fichiers reçus dans « Téléchargements » sans jamais les ouvrir.
* **RGPD** : la politique est écrite par le serveur d'après ses vrais réglages (`GET /confidentialite`) ;
  l'export (`GET /moi/export`) est complété côté appareil par les MP, qui n'existent que là
  (module `export.rs` du cœur) ; la suppression de compte efface tout en une transaction (`rgpd.rs`).
* **Notifications de bureau** : fabriquées sur l'appareil (module `notifications.js` + plugin officiel
  Tauri) à partir de messages déjà reçus. Rien ne passe par un serveur de notifications tiers (pas d'Apple
  Push ni de Google : donc pas de notification quand l'application est fermée, voir IDEES.md).
* **Appels** : le serveur ne transporte que la **mise en relation** (offre / réponse / candidats ICE,
  16 Kio max par message). La voix et la vidéo vont d'une application à l'autre.

## Permissions

Un membre a des **rôles**. Chaque rôle est un entier de 64 bits (un bit = un droit : voir le
salon, envoyer, lire l'historique, réagir, gérer les messages, se connecter en vocal, parler,
vidéo, partage d'écran, couper les autres, inviter, exclure, bannir, mettre en sourdine, gérer
salons, rôles, la communauté, joindre des fichiers, changer de surnom, gérer les bots, administrateur…). Un **salon** peut ajouter, pour un rôle ou une
personne, des droits accordés ou refusés. Les droits d'un rôle **s'additionnent** : un rôle ne peut qu'en ajouter (la restriction se fait par
les droits d'un salon). Les rôles se créent à volonté, à partir de modèles (Modérateur, Animateur…). Règles :

1. Le propriétaire a tous les droits ; le droit « Administrateur » donne tous les autres droits.
2. On ne peut agir que sur quelqu'un de **moins haut placé** que soi dans la hiérarchie des rôles.
3. On ne peut pas donner un droit qu'on n'a pas soi‑même.
4. Un changement de droits est **poussé en direct** : les salons apparaissent / disparaissent, les
   boutons changent, et quelqu'un qui perd l'accès à un salon vocal en est retiré aussitôt.
5. Chaque action de modération (exclusion, bannissement, sourdine, rôles, suppression d'un salon…) est
   écrite dans le **journal** de la communauté, visible des personnes qui ont le droit de le lire.

## Appels (maillage WebRTC)

* Chaque paire de participants a sa propre connexion. Dans un salon vocal de N personnes, chacun
  maintient N‑1 liens (limite par défaut 8, réglable).
* « Négociation parfaite » : pour chaque paire, **la personne dont l'identifiant est le plus grand**
  crée les pistes audio et vidéo et envoie la première offre ; l'autre répond et adopte les pistes de
  l'offre. Les signaux d'une même paire sont traités l'un après l'autre. Cette règle vient d'un
  bug réel (son à sens unique une fois sur huit) trouvé par les tests de bout en bout.
* La barre d'appel n'affiche « Connecté » que lorsqu'aucun lien n'est encore en cours d'établissement,
  et passe en « échec » après 25 s.
* **Partage d'écran** : sur Mac, la fenêtre de l'application utilise WKWebView, qui ne fournit pas
  de façon fiable `getDisplayMedia`. L'application le dit honnêtement (message) au lieu de
  faire semblant. La vraie solution (capture native avec ScreenCaptureKit côté Rust) est dans
  IDEES.md. Les tests de bout en bout le vérifient sous Chrome, pas sous WKWebView.

## Ajouts de la 0.5.0 : où est quoi

| Fonction | Où | Comment ça marche |
|---|---|---|
| Importer un bot | `serveur/src/bots_import.rs`, `coeur/src/lien_bot.rs`, `src/js/bots.js` | Manifeste JSON (`concord-bot/1`, 8 Ko) → analyse du serveur (rien n'est exécuté) → approbation d'une personne → plafond de droits. Le lien est téléchargé **par le cœur sur l'ordinateur de la personne**, avec garde-fous réseau. Voir `docs/BOTS.md`. |
| Bots intégrés | `serveur/src/bots_integres.rs` | « Bienvenue » et « Rappels » vivent dans le serveur (pas de jeton), exécutés par la tâche de fond `taches::passage` (toutes les 5 s). |
| Sondages, événements, messages programmés, emojis, rôles automatiques, accueil, statistiques | `serveur/src/{sondages,evenements,programmes,emojis,regles_roles,stats}.rs`, `src/js/{sondages,evenements,emojis,communaute-plus,admin}.js` | Schéma de base **v5** (migration automatique au démarrage). Événements WebSocket : `sondage_maj`, `evenements_maj`, `evenement_rappel`, `bots_maj`. `CONCORD_RAPPEL_EVENEMENT_MS` règle l'avance du rappel d'événement (15 min par défaut). |
| Petites données locales | `src/js/local.js`, `perso.js`, commandes `ui_lire` / `ui_ecrire` du cœur | Brouillons, messages privés programmés, épingles, durées éphémères, verrou, file d'envoi : un seul magasin **scellé** par compte (clé dans le Trousseau). On les garde en mémoire et on écrit 0,6 s plus tard. |
| Messages privés éphémères | `coeur/src/{stockage,commandes}.rs`, `src/js/{mp,messages-plus}.js` | L'échéance est rangée avec le message ; une tâche du cœur efface ce qui est échu toutes les 15 s, des deux côtés. |
| Verrou de l'appli | `src/js/verrou.js` | PBKDF2‑SHA256 (WebCrypto), voile `#verrou` qui rend `#app` inerte, drapeau non secret dans `localStorage` pour couvrir l'écran avant la relecture des données. |
| Appel enregistré | `src/js/{appel,enregistrement}.js`, commande `enregistrer_local` du cœur | Demande/accord/refus/arrêt dans le **signal** de l'appel (`enreg`) ; `MediaRecorder` sur le micro + le son reçu mélangés ; le cœur écrit le fichier dans Téléchargements sans écraser (200 Mo au plus). |
| Écrire sans réseau | `src/js/sortie.js` | `envoyerOuGarder` attrape l'erreur de **genre « reseau »**, range le texte dans `ui_file_envoi`, et `envoyerLaFile` l'envoie dans l'ordre au retour de la connexion (événements `connexion` et `online`, plus un essai toutes les 15 s). Pour un salon, le `nonce` du message est conservé : le serveur ignore un doublon (`messages_doublon`). |
| Export d'une conversation | `src/js/messages-plus.js` (`texteExport`), commande `mp_toutes` du cœur | Texte brut, écrit dans Téléchargements. |
| Statut « Joue à… » | `src/js/profil.js` | Simple phrase toute faite écrite dans `statut_texte` (60 caractères) ; Concord ne détecte jamais à quoi on joue. |

La couche réseau du cœur distingue les erreurs de connexion (`genre: "reseau"`) des refus du serveur (`genre: "serveur"`, avec statut et code) : c'est ce qui permet de garder un message **seulement** quand la connexion est vraiment coupée.

## Sur téléphone (iPhone)

* **Même moteur** : le cœur Rust (`coeur/`) est partagé ; sur iOS, la clé locale va dans le **Trousseau** (`keyring`, `apple-native`)
  comme sur Mac. Les modules de mise à jour et de redémarrage (`tauri-plugin-updater`, `tauri-plugin-process`) ne sont compilés
  que pour ordinateur, et leurs droits sont dans `capabilities/default.json` (plateformes `macOS`, `windows`, `linux`) ;
  `capabilities/mobile.json` donne seulement le nécessaire à iOS et Android.
* **Réglages propres à iOS** : `tauri.ios.conf.json` (identifiant `com.zasqre.concord`, pas d'artefacts de mise à jour) et
  `Info.ios.plist` (réseau local, partage de fichiers). Tauri les fusionne avec `tauri.conf.json` et `Info.plist`.
* **Interface** : sous 700 px de large, `telephone.js` ajoute la classe `telephone` sur `<html>` et montre un seul panneau à la
  fois : la liste (rail, salons, profil) ou la conversation (`#ecran-chat[data-panneau]`). Le panneau caché est `inert`.
  `telephone.css` s'occupe des marges de l'encoche et de la barre d'accueil (`env(safe-area-inset-*)`), du clavier
  (`visualViewport`), des fenêtres qui montent du bas, des zones à toucher (44 px) et du balayage depuis le bord gauche.
  `plateforme.js` reconnaît iPhone/Mac/tactile (l'agent d'un iPhone contient « like Mac OS X »).
* **Pas de partage d'écran** sur iPhone (`getDisplayMedia` n'existe pas dans WKWebView) : le bouton reste visible, grisé, et dit pourquoi.
* **Vérification** : `tests/e2e/essai_telephone.py` (64 contrôles) joue le scénario à 402 × 874 avec un écran tactile et des
  marges d'encoche simulées. **Pas essayé sur un vrai iPhone** : voir `docs/IPHONE.md`.

## Comment on a vérifié

* **Tests Rust** : serveur (165), cœur (76), protocole (5). `cargo clippy -D warnings` sur les quatre projets.
* **`cargo audit`** : aucune vulnérabilité connue dans les quatre projets au moment de la livraison.
* **Tests de bout en bout** (`tests/e2e/`, Python + Playwright) : un **vrai serveur compilé**, le **vrai cœur Rust**
  derrière un petit pont HTTP, et un **vrai Chrome** par personne avec micro et caméra factices.
  Vingt scénarios (dont six pour la 0.5.0 : bots importés, messages, communautés, appels, sécurité, hors ligne), dont trois en format iPhone (`essai_telephone`, `essai_telephone_admin`, `essai_mp_telephone`) : démarrage, communauté, modération, messages privés, fichiers et vocaux, compte, appels (dont appels vers quelqu'un de hors ligne), RGPD, notifications, social
  (2 et 3 personnes, son dans les deux sens vérifié sur chaque lien, caméra décodée), puis RGPD (export, code de secours, politique, règles, signalements, fichiers) et notifications. Chaque
  scénario vérifie aussi qu'aucune erreur n'apparaît dans la console et qu'aucun « null » ou
  « undefined » n'est affiché à l'écran.
* Pour les relancer : voir `tests/e2e/harnais.py` (prérequis : `cargo build --release` dans `serveur/`,
  `cargo build --example pont` dans `coeur/`, `pip install playwright`).

## Ce qui n'a PAS pu être testé

Il n'y avait pas de Mac dans l'environnement de test. À vérifier toi‑même au premier lancement :

1. La **demande d'autorisation du micro et de la caméra** dans la fenêtre Tauri sur macOS
   (`Info.plist` et `Entitlements.plist` sont en place ; macOS 14 et plus peut demander deux fois).
2. La compilation de `embed_plist` en mode développement (`npm run dev`). Si elle échoue, enlève la
   ligne `embed_plist` de `src-tauri/Cargo.toml` et le bloc `embed_info_plist!` de `src-tauri/src/main.rs` :
   seul l'affichage de la demande de micro en mode développement sera touché, pas l'application finale.
3. Le **Trousseau** macOS (la clé du stockage local) : testé uniquement via le repli fichier sous Linux.
4. La **notarisation** Apple (sans compte développeur payant, macOS affiche « Concord est endommagé » :
   `xattr -cr /Applications/Concord.app`, comme tu l'as déjà fait).
5. Le **partage d'écran** sous WKWebView (voir plus haut).
6. La **version Windows** : le cœur et l'application **compilent** pour Windows (vérifié par compilation croisée),
   mais rien n'a tourné sur une vraie machine Windows : installateur, WebView2, demande d'autorisation du micro,
   notifications, Gestionnaire d'identifiants. Le premier lancement sur Windows est à regarder de près.
7. Les **bulles de notification du système** : le test navigateur vérifie *quand* l'application en demande une et
   *ce qu'elle dit*, pas l'affichage par macOS / Windows (et en mode `npm run dev` sur Mac, la bulle peut apparaître
   au nom du terminal, c'est normal : dans l'application installée, elle porte le nom Concord).
8. Les **sauvegardes planifiées** (`launchd`, `systemd`) : les commandes sont testées, pas le planificateur du système.
