# Concord (version Tauri)

> **Concord complet : serveur, comptes, communautés, messages privés chiffrés, appels.**
> Lis d'abord `docs/` : [GUIDE-SERVEUR.md](docs/GUIDE-SERVEUR.md) (lancer le serveur),
> [ARCHITECTURE.md](docs/ARCHITECTURE.md) (comment c'est fait, ce qui a été testé),
> [SECURITE.md](docs/SECURITE.md) (ce qui est protégé, ce qui ne l'est pas),
> [IDEES.md](docs/IDEES.md) (la suite possible), [BOTS.md](docs/BOTS.md) (écrire un bot).
>
> **Avant d'inviter du monde, lis [RGPD.md](docs/RGPD.md)** : tu deviens responsable des données des gens.
> Il y a aussi un [registre à remplir](docs/REGISTRE-TRAITEMENTS.md), une
> [procédure en cas de fuite](docs/VIOLATION-DE-DONNEES.md) et un
> [exemple de la politique](docs/POLITIQUE-EXEMPLE.md) que verront tes utilisateurs.
>
> | Dossier | Contenu |
> |---|---|
> | `serveur/` | Le serveur (Rust, axum, SQLite) |
> | `coeur/` | Le client sans interface : réseau, chiffrement des messages privés, stockage chiffré |
> | `protocole/` | Les types partagés par le serveur et le cœur |
> | `src-tauri/` | L'application (colle entre la fenêtre et le cœur, mises à jour) |
> | `src/` | L'interface HTML / CSS / JS |
> | `tests/` | Tests de l'interface et tests de bout en bout |

Messagerie de salons : **moteur en Rust**, **interface en HTML / CSS / JavaScript**, le tout dans une vraie application Mac grâce à [Tauri 2](https://v2.tauri.app).

```
┌──────────── Fenêtre Concord ────────────┐
│  Interface (dossier src/)               │   HTML + CSS + JS : tout ce qu'on voit
│        │  invoke("sauvegarder", …)      │
│        ▼                                │
│  Moteur Rust (dossier src-tauri/)       │   fichiers, mises à jour, fenêtre
└─────────────────────────────────────────┘
```

## 1. Lancer l'application

Il faut : Rust à jour (`rustup update`), Node.js (`node -v`) et les outils Xcode (`xcode-select --install`).

```bash
cd ~/RustroverProjects/Concord-tauri
npm install          # une seule fois : installe l'outil « tauri »
npm run dev          # ouvre Concord ; chaque changement dans src/ se recharge tout seul
npm run build        # crée l'application finale : src-tauri/target/release/bundle/
```

`npm run build` te donne `Concord.app` (dossier `macos/`) et un `.dmg` (dossier `dmg/`).
Pour tester les calculs Rust sans ouvrir de fenêtre : `cd src-tauri && cargo test`.

### Les commandes, toutes depuis ce dossier (rien à faire dans les sous-dossiers)

| Tu veux | Tape |
|---|---|
| Ouvrir l'appli pour essayer | `npm run dev` |
| Lancer ton serveur sur ce Mac | `./serveur.sh` (ou `npm run serveur`) |
| Le partager avec un ami ou ton iPhone | `./partager.sh` (ou `npm run partager`) |
| Installer sur ton iPhone | `bash iphone.sh` (ou `npm run iphone`) |
| Publier une mise à jour | `./publier.sh 0.4.0` (ou `npm run publier -- 0.4.0`) |
| Lancer tous les tests | `npm run tester` |

## 2. Où est quoi

| Fichier / dossier | Rôle |
|---|---|
| `src/index.html` | La structure des écrans (connexion, chat, réglages, carte de mise à jour) |
| `src/css/themes.css` | Les 2 thèmes (Ivoire, Encre). **Pour en créer un : copie un bloc, change les couleurs, puis ajoute-le dans la liste de `src/js/themes.js`.** |
| `src/css/app.css` | La mise en page et le style de chaque élément |
| `src/css/animations.css` | Toutes les animations (logo, rideau, bulles, anneau de mise à jour…) |
| `src/js/main.js` | Le démarrage et la navigation entre écrans |
| `src/js/chat.js` | Salons, messages, envoi, suppression |
| `src/js/miseajour.js` | L'affichage de la mise à jour (carte avec le logo et son anneau de progression) |
| `src/js/themes.js` | Le changement de thème (l'onde qui part du logo) |
| `src/assets/` | Logo et police Bricolage Grotesque (licence libre OFL) |
| `src-tauri/src/lib.rs` | Le moteur Rust : commandes `charger`, `sauvegarder`, `dossier_donnees` |
| `src-tauri/src/stockage.rs` | Lecture/écriture sécurisée des fichiers (avec ses tests) |
| `src-tauri/tauri.conf.json` | Réglages de l'app : fenêtre, sécurité, mises à jour |
| `src-tauri/capabilities/default.json` | Les droits donnés à l'interface (rien de plus que le nécessaire) |
| `NOTES.md` | Les notes de la prochaine version (affichées dans la fenêtre de mise à jour) |
| `configurer-maj.sh` | Le script de mise en place, à lancer une seule fois |
| `publier.sh` | Le script qui publie une nouvelle version |
| `partager.sh` | Lance ton serveur et ouvre un lien https pour qu'un ami l'essaie, sans compte à créer (voir `docs/GUIDE-SERVEUR.md`, voie 0) |
| `serveur.sh` | Compile (si besoin) et lance ton serveur sur ce Mac |
| `iphone.sh` | Prépare et lance Concord sur ton iPhone (vérifie Xcode, Rust, CocoaPods, crée le projet Xcode). Guide pas à pas : `docs/IPHONE.md` |

Tes données sont dans `~/Library/Application Support/com.concord.messagerie/` (`salons.json`, `reglages.json`).
Au tout premier lancement, si tu as des salons dans l'ancienne appli Rust (egui), ils sont repris automatiquement.

---

## 3. Le système de mise à jour

### Comment ça marche

1. Au lancement (après 6 secondes), puis toutes les 6 heures, Concord télécharge un petit fichier : **`latest.json`**. Il dit « la dernière version est 0.2.0, et voici où la télécharger ».
2. Si ce numéro est plus grand que celui de l'app, **la carte avec le logo** apparaît en haut à droite, avec tes notes de version.
3. Un clic sur **Installer maintenant** : l'anneau autour du logo se remplit pendant le téléchargement, puis l'app redémarre toute seule sur la nouvelle version.
4. **Sécurité** : chaque mise à jour est *signée* avec ta clé privée. Concord contient la clé publique correspondante et refuse tout fichier dont la signature ne colle pas. Même si quelqu'un piratait ton GitHub, il ne pourrait pas envoyer de fausse mise à jour sans ta clé privée.

GitHub joue le rôle de serveur : chaque version est une « release » GitHub, gratuite pour un dépôt public. Aucun serveur à louer.

### Mise en place (une seule fois)

**Le plus simple : un seul script.**

```bash
cd ~/RustroverProjects/Concord-tauri
bash configurer-maj.sh
```

Il fait à ta place les étapes a à f ci-dessous : connexion à GitHub, création de ta paire de clés (tu choisis juste un mot de passe), configuration de l'appli, création du dépôt public `concord`, enregistrement des secrets et envoi du projet. Il propose ensuite de publier la version 0.1.0. Tu peux le relancer sans risque : il saute ce qui est déjà fait.

Les étapes détaillées sont conservées ci-dessous, au cas où tu préfères tout faire à la main ou si le script s'arrête quelque part.

**a) Créer ta paire de clés.**

```bash
npx tauri signer generate -w ~/.tauri/concord.key
```

Choisis un mot de passe. Cela crée `~/.tauri/concord.key` (**privée**) et `~/.tauri/concord.key.pub` (publique).
Sauvegarde les deux **et le mot de passe** ailleurs (gestionnaire de mots de passe, clé USB). **Si tu perds la clé privée, plus aucune appli déjà installée ne pourra se mettre à jour** : il faudrait que chacun réinstalle à la main. Ne l'envoie jamais sur GitHub (le `.gitignore` bloque déjà les fichiers `*.key`).

**b) Créer le dépôt GitHub.** Sur github.com : « New repository », nom `concord`, **Public** (un dépôt privé empêcherait les applis de télécharger les mises à jour).

**c) Renseigner `src-tauri/tauri.conf.json`** (section `plugins` → `updater`) :
- `pubkey` : colle tout le contenu de `~/.tauri/concord.key.pub` (`cat ~/.tauri/concord.key.pub`) à la place de `COLLE_ICI_TA_CLE_PUBLIQUE` ;
- `endpoints` : remplace `TON_PSEUDO_GITHUB` par ton pseudo GitHub.

**d) Donner les clés à GitHub** (dépôt → *Settings* → *Secrets and variables* → *Actions* → *New repository secret*) :
- `TAURI_SIGNING_PRIVATE_KEY` : le contenu de `~/.tauri/concord.key` (`pbcopy < ~/.tauri/concord.key` le copie, puis colle) ;
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` : ton mot de passe.

**e) Activer la publication automatique.** Le fichier qui explique à GitHub comment compiler Concord se trouve dans `workflow-github/publier.yml`. GitHub ne le lit que dans `.github/workflows/` : déplace-le toi-même (cet outil n'a pas le droit d'écrire dans `.github/`).

```bash
mkdir -p .github/workflows
mv workflow-github/publier.yml .github/workflows/publier.yml
rmdir workflow-github
chmod +x publier.sh
```

**f) Envoyer le projet sur GitHub :**

```bash
cd ~/RustroverProjects/Concord-tauri
git init -b main
git add -A
git commit -m "Concord"
git remote add origin https://github.com/TON_PSEUDO_GITHUB/concord.git
git push -u origin main
```

Si git te demande un identifiant : `brew install gh`, puis `gh auth login`.

**g) Publier la version 0.1.0** (la première) : `./publier.sh 0.1.0`.
Dans l'onglet **Actions** du dépôt, tu vois GitHub compiler (10 à 20 min). Ensuite, la page **Releases** contient les `.dmg` : installe celui qui correspond à ton Mac (`aarch64` = puces M1/M2/M3…, `x64` = Mac Intel), dans *Applications*.

### À chaque modification que tu veux distribuer

1. Change ce que tu veux (interface, Rust, thèmes…) et teste avec `npm run dev`.
2. Écris ce qui change dans **`NOTES.md`** (une puce `•` par ligne). C'est ce que verront les utilisateurs.
3. Lance : `./publier.sh` : il propose tout seul le numéro suivant (`0.1.0` → `0.1.1`). Pour une nouveauté plus grosse, donne le numéro toi-même : `./publier.sh 0.2.0`.
   Le script met à jour le numéro, enregistre, envoie sur GitHub ; GitHub compile, signe et publie.
4. Quelques minutes plus tard, les applis installées voient la mise à jour. Pour la voir tout de suite : *Réglages → Rechercher une mise à jour*.

> **Tout changement passe par une nouvelle version**, même un simple changement de couleur : l'interface est *dans* l'application. Il n'y a rien à « envoyer » à part : la mise à jour remplace l'appli entière.
>
> Le **numéro de version** est dans `src-tauri/Cargo.toml` (ligne `version = "…"`). C'est la seule source : l'appli l'affiche à côté du logo et dans les réglages, et la mise à jour ne se déclenche que si le numéro publié est **plus grand**.

### Sur iPhone

Il n'y a **pas** de mise à jour dans l'appli sur iPhone : tape `bash iphone.sh` et suis `docs/IPHONE.md`. Les nouvelles versions s'y installent depuis Xcode.

### Limites à connaître

- **Pas de certificat Apple** (il coûte 99 $/an) : sur le Mac d'un ami, le premier lancement depuis un `.dmg` téléchargé est bloqué par macOS. Il faut ouvrir *Réglages Système → Confidentialité et sécurité* et cliquer « Ouvrir quand même » (ou faire un clic droit sur l'appli → *Ouvrir*). Si macOS dit que l'app est « endommagée », lance `xattr -cr /Applications/Concord.app` dans le terminal. Les mises à jour suivantes, téléchargées par l'appli elle-même, ne devraient pas déclencher ce blocage (à vérifier sur ton Mac, je n'ai pas pu le tester).
- **Windows** : le fichier de publication actuel ne compile que pour Mac. Pour ajouter Windows, tape **une fois** `./activer-windows.sh` (il remplace `.github/workflows/publier.yml` par la version Mac + Windows de `docs/modeles/`), puis `./publier.sh` comme d'habitude : GitHub produira aussi un installateur `.exe`. Si `git push` répond à propos de « workflow scope », tape d'abord `gh auth refresh -s workflow`. Sans certificat de signature, Windows affiche « Windows a protégé votre ordinateur » : cliquer *Informations complémentaires* puis *Exécuter quand même*. Cette version n'a **pas** été essayée sur un vrai Windows (voir `docs/ARCHITECTURE.md`).
- **Linux** n'est pas publié (il suffirait d'ajouter une ligne `ubuntu-22.04` à la matrice et d'installer les bibliothèques de WebKitGTK).

### Dépannage

| Symptôme | Cause probable |
|---|---|
| Réglages : « Impossible de vérifier… » | L'`endpoint` est faux, le dépôt est privé, ou aucune release n'est encore publiée |
| La carte affiche « La mise à jour a échoué » (signature) | `pubkey` de l'appli ≠ clé privée utilisée par GitHub : régénère et recommence l'étape a à d, puis réinstalle à la main |
| GitHub Actions : « étiquette ≠ Cargo.toml » | Utilise `./publier.sh` au lieu de créer l'étiquette à la main |
| GitHub Actions : erreur 403 à la création de la release | Dépôt → *Settings* → *Actions* → *General* → *Workflow permissions* → « Read and write permissions » |
| `./publier.sh` s'arrête sur `git push` | Corrige le problème de connexion, puis `git push && git push origin v0.2.0` |
