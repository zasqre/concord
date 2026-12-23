# Concord (version Tauri)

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

### Limites à connaître

- **Pas de certificat Apple** (il coûte 99 $/an) : sur le Mac d'un ami, le premier lancement depuis un `.dmg` téléchargé est bloqué par macOS. Il faut ouvrir *Réglages Système → Confidentialité et sécurité* et cliquer « Ouvrir quand même » (ou faire un clic droit sur l'appli → *Ouvrir*). Si macOS dit que l'app est « endommagée », lance `xattr -cr /Applications/Concord.app` dans le terminal. Les mises à jour suivantes, téléchargées par l'appli elle-même, ne devraient pas déclencher ce blocage (à vérifier sur ton Mac, je n'ai pas pu le tester).
- Les versions Windows/Linux ne sont pas dans `publier.yml` : pour les ajouter, il faut ajouter des lignes à `matrix` dans `.github/workflows/publier.yml` (voir la documentation de `tauri-action`).
- Les messages sont pour l'instant **enregistrés sur ton Mac seulement** : le serveur (Raspberry Pi) viendra plus tard.

### Dépannage

| Symptôme | Cause probable |
|---|---|
| Réglages : « Impossible de vérifier… » | L'`endpoint` est faux, le dépôt est privé, ou aucune release n'est encore publiée |
| La carte affiche « La mise à jour a échoué » (signature) | `pubkey` de l'appli ≠ clé privée utilisée par GitHub : régénère et recommence l'étape a à d, puis réinstalle à la main |
| GitHub Actions : « étiquette ≠ Cargo.toml » | Utilise `./publier.sh` au lieu de créer l'étiquette à la main |
| GitHub Actions : erreur 403 à la création de la release | Dépôt → *Settings* → *Actions* → *General* → *Workflow permissions* → « Read and write permissions » |
| `./publier.sh` s'arrête sur `git push` | Corrige le problème de connexion, puis `git push && git push origin v0.2.0` |
