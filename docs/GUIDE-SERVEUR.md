# Guide du serveur Concord

Le serveur est un seul programme (`concord-serveur`) et un dossier de données. Tu l'installes
d'abord sur ton Mac, puis sur un Raspberry Pi quand tu veux qu'il reste allumé tout le temps.

## 1. Sur ton Mac (pour tester)

```bash
cd ~/RustroverProjects/Concord-tauri
./serveur.sh                     # compile le serveur si besoin (quelques minutes la première fois), puis le démarre
```

(Toutes les commandes se tapent depuis ce dossier : il n'y a rien à faire dans `serveur/`, `coeur/` ou `protocole/`.)

Au tout premier démarrage, la console affiche un **code** (« Code à saisir à l'inscription »).
Garde cette fenêtre ouverte. Puis, dans un autre terminal :

```bash
cd ~/RustroverProjects/Concord-tauri
npm run dev
```

Dans l'écran de connexion de Concord :

1. Adresse du serveur : `http://127.0.0.1:8443`
2. Choisis « Créer un compte », ton pseudo, ton mot de passe, et le **code** de la console.
   Ce premier compte est le **propriétaire** du serveur.

Pour inviter quelqu'un d'autre (dans un autre terminal, dossier `serveur/`) :

```bash
./target/release/concord-serveur invitation --utilisations 1 --jours 7
```

Le serveur crée ses fichiers dans `serveur/donnees/` (base `concord.db` + clé `cle-serveur.key`).
**Ne mets jamais ce dossier sur GitHub** (il est ignoré par `.gitignore`).

> `http://` n'est accepté par l'application que pour cet ordinateur (`127.0.0.1`) et pour
> Tailscale. Pour tout le reste, il faut `https://` (voir §3).

## 2. Réglages (variables d'environnement)

| Variable | Rôle | Défaut |
|---|---|---|
| `CONCORD_ECOUTE` | adresse et port d'écoute | `127.0.0.1:8443` |
| `CONCORD_DONNEES` | dossier des données | `./donnees` |
| `CONCORD_INSCRIPTION` | `invitation` (il faut un code) ou `ouverte` | `invitation` |
| `CONCORD_PROXY` | `1` si un proxy (Caddy…) est devant : le serveur lit `X-Forwarded-For` | `0` |
| `CONCORD_MAX_VOIX` | participants max par salon vocal (2 à 25) | `8` |
| `CONCORD_STUN` | serveurs STUN, ex. `stun:stun.exemple.fr:3478` | vide |
| `CONCORD_TURN` | serveurs TURN, ex. `turn:turn.exemple.fr:3478` | vide |
| `CONCORD_TURN_SECRET` | secret partagé avec coturn (16 caractères minimum) | vide |
| `CONCORD_RESPONSABLE` | **ton nom** (ou celui de ton association) : il apparaît dans la politique de confidentialité que lisent les gens | vide (⚠ à remplir avant d'inviter du monde) |
| `CONCORD_CONTACT` | **l'adresse e‑mail** où écrire pour exercer ses droits | vide (⚠ idem) |
| `CONCORD_CONSERVATION_MP_JOURS` | durée maximale de garde des messages privés non récupérés (7 à 365) | `90` |
| `CONCORD_CONSERVATION_JOURNAL_JOURS` | durée de garde du journal de modération (30 à 1095) | `365` |
| `CONCORD_FICHIER_MAX_MIO` | taille maximale d'un fichier envoyé, en Mio (1 à 50). Les gens la voient près du trombone | `8` |
| `CONCORD_COMMUNAUTE_OFFICIELLE` | `oui` : une communauté d'accueil, où chaque nouveau compte entre avec le rôle « Concordien » et voit une animation de bienvenue. `non` : pas de communauté officielle | `oui` |
| `CONCORD_COMMUNAUTE_NOM` | le nom de cette communauté (32 caractères) | `Communauté Concord` |

Exemple : `CONCORD_MAX_VOIX=6 CONCORD_INSCRIPTION=invitation ./target/release/concord-serveur`

⚠ Active `CONCORD_PROXY=1` **seulement** si le serveur n'est joignable que par ton proxy
(sinon n'importe qui pourrait se faire passer pour une autre adresse IP et contourner les limites).

## 3. Rendre le serveur joignable depuis Internet

Il y a trois voies. **Pour un simple essai avec un ami, `./partager.sh`. Pour un petit groupe de
proches, Tailscale est la plus sûre.**

### Voie 0 — Essai rapide : `./partager.sh` (aucun compte à créer, rien à régler)

1. Une seule fois : `brew install cloudflared` (outil gratuit de Cloudflare ; il ouvre un lien
   `https://….trycloudflare.com` sans compte Cloudflare).
2. Arrête ton serveur s'il tourne dans un autre onglet, puis, dans le dossier du projet :
   `./partager.sh`
3. Le script lance le serveur, ouvre le lien, et affiche l'adresse et un code d'invitation
   à envoyer à ton ami. `Ctrl+C` arrête tout : le lien cesse de marcher.

Ce qu'il faut savoir :

* Le lien est **public** pendant que le script tourne (seules les personnes qui ont un code
  peuvent créer un compte). Les messages passent en https jusqu'à Cloudflare, qui relaie
  ensuite jusqu'à ton Mac : Cloudflare peut donc *techniquement* voir le trafic des salons.
  Les messages privés restent chiffrés de bout en bout, eux, et illisibles pour Cloudflare.
  C'est acceptable pour un essai, pas pour un usage durable : prends alors la voie A ou B.
* Les appels ont besoin d'aide pour relier deux réseaux : le script donne à l'appli le serveur
  STUN public de Cloudflare (`stun.cloudflare.com`), qui voit les adresses IP des participants
  pendant l'appel. Pour ne pas en utiliser : `CONCORD_STUN="" ./partager.sh`. Sans serveur TURN,
  l'appel peut échouer sur certains réseaux (4G, entreprises) : voir §4.
* Le lien change à chaque lancement ; les comptes et messages, eux, sont conservés.

### Voie A — Tailscale (aucun port ouvert sur ta box)

1. Installe Tailscale sur le serveur (Mac ou Pi) et sur les appareils de tes amis ; invite‑les
   dans ton réseau Tailscale.
2. Lance le serveur en l'écoutant sur le réseau Tailscale :
   `CONCORD_ECOUTE=0.0.0.0:8443 ./concord-serveur` (ou l'adresse `100.x.y.z` du serveur).
3. Dans Concord : `http://100.x.y.z:8443` (accepté : le trafic est déjà chiffré par Tailscale).

Avantage : personne d'autre que tes invités ne peut même voir le serveur.
Limite : chacun doit installer Tailscale.

### Voie B — Nom de domaine + HTTPS (« pour que tout le monde puisse le télécharger et s'inscrire »)

1. Un nom de domaine (ex. `concord.exemple.fr`) qui pointe vers ta box (ou DNS dynamique).
2. Sur la box : rediriger les ports **80 et 443** vers le Raspberry Pi.
3. Installer **Caddy** (il obtient et renouvelle le certificat HTTPS tout seul) :

```
# /etc/caddy/Caddyfile
concord.exemple.fr {
    reverse_proxy 127.0.0.1:8443
}
```

4. Lancer le serveur avec `CONCORD_PROXY=1` (et surtout **pas** `0.0.0.0` : il n'écoute que
   sur `127.0.0.1`, seul Caddy est exposé).
5. Dans Concord : `https://concord.exemple.fr`.

Les WebSocket (temps réel) passent par Caddy sans réglage particulier.

## 4. Les appels quand les gens sont sur des réseaux différents

Entre deux personnes sur le même réseau (ou avec Tailscale), les appels marchent sans rien faire.
Sur Internet, derrière des box, il faut des serveurs STUN, et parfois TURN :

* **STUN** : indique à chacun son adresse publique. Tu peux en nommer un dans `CONCORD_STUN`.
  Par défaut aucun n'est utilisé, pour ne pas envoyer d'adresses IP à une société sans que tu l'aies choisi.
* **TURN** (coturn) : relaie l'appel quand le direct est impossible (réseaux d'entreprise, 4G).
  Exemple de réglage coturn (`/etc/turnserver.conf`) :

```
listening-port=3478
use-auth-secret
static-auth-secret=<le même secret que CONCORD_TURN_SECRET>
realm=concord.exemple.fr
no-multicast-peers
no-cli
```

Puis `CONCORD_TURN=turn:concord.exemple.fr:3478 CONCORD_TURN_SECRET=<secret> …`.
Les identifiants TURN donnés aux gens expirent vite : un compte volé ne donne pas un relais gratuit à vie.

## 5. Raspberry Pi

1. Raspberry Pi OS 64 bits. Installer Rust (`curl https://sh.rustup.rs | sh`) puis, dans le
   dossier `serveur/` : `cargo build --release` (compte 20 à 40 minutes la première fois).
   Alternative : compiler sur le Mac pour `aarch64-unknown-linux-gnu` et copier le binaire.
2. Créer un service qui démarre tout seul — `/etc/systemd/system/concord.service` :

```
[Unit]
Description=Concord
After=network-online.target

[Service]
User=concord
WorkingDirectory=/var/lib/concord
Environment=CONCORD_DONNEES=/var/lib/concord/donnees
Environment=CONCORD_ECOUTE=127.0.0.1:8443
Environment=CONCORD_PROXY=1
ExecStart=/usr/local/bin/concord-serveur
Restart=on-failure
# durcissement
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=/var/lib/concord
ProtectHome=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
```

   Créer l'utilisateur sans droits : `sudo useradd --system --home /var/lib/concord --create-home concord`.
3. `sudo systemctl enable --now concord`. Le code du premier démarrage se lit avec
   `sudo journalctl -u concord | grep -A3 "Code à saisir"`.
4. Pare‑feu : n'ouvre que 80 et 443 (et 3478 si TURN). Le port 8443 reste interne.

Pour migrer du Mac au Pi : arrête le serveur, copie **tout** le dossier `donnees/` (base **et**
`cle-serveur.key`), redémarre sur le Pi. Les comptes et les messages suivent.

## 6. Sauvegardes

### À la main

```bash
./concord-serveur sauvegarde ~/Sauvegardes/concord-2026-12-24.db
```

### Automatiques (conseillé)

```bash
./concord-serveur sauvegarde-auto ~/Sauvegardes-Concord --garder 14
```

Crée `concord-AAAA-MM-JJ_HHMM.db` (heure UTC) dans ce dossier (créé en 0700, fichiers en 0600) puis
**efface les plus anciennes** pour n'en garder que 14. Ne touche jamais à un autre fichier du dossier.
Pour que ça se fasse tout seul chaque nuit :

* **Sur Mac** : `docs/modeles/fr.concord.sauvegarde.plist` (les 4 étapes sont écrites en haut du fichier).
* **Sur Raspberry Pi / Linux** : `docs/modeles/concord-sauvegarde.service` et `.timer`
  (`sudo systemctl enable --now concord-sauvegarde.timer`, puis `systemctl list-timers` pour vérifier).

### Ce qu'il faut savoir

Ces commandes font une copie **cohérente** de la base. Elles ne copient **pas** la clé : sans
`cle-serveur.key`, les messages de salon sont illisibles. Donc :

* garde `cle-serveur.key` **séparée** de la sauvegarde de la base (un voleur qui a les deux lit tout) ;
* mets une copie de tes sauvegardes **ailleurs que sur la même machine** (disque externe, autre
  ordinateur de confiance) : une panne ou un vol emporterait les deux ;
* teste de temps en temps une restauration sur une autre machine ;
* les MP n'y figurent pas en clair : ils vivent chiffrés sur les appareils des gens.

### Restaurer une sauvegarde (et ne pas ressusciter des comptes supprimés)

1. Arrête le serveur.
2. Remplace `donnees/concord.db` par la sauvegarde choisie (et supprime les fichiers `concord.db-wal` et `concord.db-shm` s'ils existent).
3. Remets la `cle-serveur.key` **qui allait avec**.
4. **Lance `concord-serveur reappliquer-suppressions`** : il refait les suppressions de comptes demandées depuis la date de la sauvegarde. Il le dit s'il refuse d'en refaire une (un compte qui possède une communauté dans la sauvegarde : à traiter à la main avec `supprimer-compte`).
5. Redémarre le serveur. Préviens les gens que les messages écrits depuis la sauvegarde sont perdus.

## 7. RGPD, suppression de compte et demandes des utilisateurs

Dès que d'autres personnes s'inscrivent, tu héberges leurs données : tu es **responsable de
traitement**. **Lis [RGPD.md](RGPD.md)** : la liste de ce qu'il faut faire avant d'ouvrir le serveur,
comment répondre à une demande, le [registre](REGISTRE-TRAITEMENTS.md) à remplir et la
[procédure en cas de fuite](VIOLATION-DE-DONNEES.md).

En pratique, Concord limite ce qu'il collecte : pseudo, empreinte du mot de passe, messages de salons
(chiffrés au repos), appareils et clés publiques. Pas d'e‑mail, pas de numéro de téléphone.

* **Avant d'inviter du monde**, renseigne `CONCORD_RESPONSABLE` et `CONCORD_CONTACT` (§2). Le serveur te le rappelle au démarrage s'ils sont vides.
* Chaque personne peut, **dans l'application** (*Réglages → Mes données*) : relire la politique,
  **télécharger toutes ses données**, **supprimer son compte** (en choisissant de garder ou d'effacer ses
  messages de salons) et refaire son **code de secours**.
* Si quelqu'un perd mot de passe **et** code de secours, c'est à toi de supprimer son compte, **après avoir vérifié** que la demande vient bien de lui :
  `./concord-serveur supprimer-compte son_pseudo --oui` (`--garder-messages` pour les laisser sans son nom).
* Après un incident de sécurité : `./concord-serveur deconnecter-tous` ferme toutes les sessions.
* Les MP non récupérés sont supprimés du serveur au bout de 90 jours (`CONCORD_CONSERVATION_MP_JOURS`).

## 8. Mises à jour du serveur

1. `git pull` (ou copie les nouveaux fichiers), puis `cargo build --release` dans `serveur/`.
2. Fais d'abord une sauvegarde, puis remplace le binaire et redémarre (`sudo systemctl restart concord`).
3. La base porte un numéro de version (`PRAGMA user_version`) pour les futures évolutions du schéma ;
   ne reviens pas à un ancien binaire après avoir lancé un plus récent.
4. **Passage à la 0.5.0** : le serveur passe tout seul la base au schéma **5** au premier démarrage (sondages, événements,
   messages programmés, emojis, rôles automatiques, import de bots…). **Fais la sauvegarde avant** : il n'y a pas de retour
   en arrière. Le serveur et les applications partagent le même « contrat » : mets à jour **le serveur d'abord, puis
   les applications** (la carte de mise à jour s'en charge), et préviens les gens. Je n'ai pas testé un ancien client
   contre le nouveau serveur. Le propriétaire du serveur (premier compte) peut tenir les listes de bots « vérifiés » et
   « interdits » (Réglages de la communauté → Bots).

## 9. En cas de problème

| Symptôme | Cause probable |
|---|---|
| « Adresse non chiffrée refusée » | tu utilises `http://` avec autre chose que `127.0.0.1` ou Tailscale : passe en `https://` |
| « Trop de tentatives » | les limites anti‑abus ; attends quelques minutes |
| Tout le monde est bloqué en même temps derrière Caddy | `CONCORD_PROXY=1` manquant : le serveur croit que tout le monde a l'adresse de Caddy |
| L'appel reste sur « Connexion… » puis échoue | les deux personnes sont sur des réseaux qui se bloquent : il faut un TURN |
| Le code du premier démarrage est perdu ou expiré | tant qu'aucun compte n'existe, relance simplement le serveur : il en affiche un nouveau à chaque démarrage |
