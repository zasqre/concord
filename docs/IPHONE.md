# Concord sur iPhone

Concord tourne sur iPhone avec **le même moteur Rust et la même interface** que sur Mac. Sur un écran étroit
(moins de 700 px), l'interface change de forme : une **liste** (communautés, salons, messages privés) et, quand
on touche un salon, la **conversation** qui glisse par-dessus, avec un bouton retour (ou un balayage depuis le
bord gauche de l'écran).

> **Honnêteté avant tout.** La mise en page téléphone a été essayée dans un navigateur à la taille d'un iPhone 17 Pro
> (402 × 874, écran tactile, encoche et barre d'accueil simulées), avec 64 vérifications automatiques.
> **Rien n'a été compilé ni essayé sur un vrai iPhone** : je n'avais ni Mac ni iPhone. La première
> installation peut donc demander un ou deux petits ajustements. Si une erreur s'affiche, envoie-la (copie du texte
> ou capture d'écran) et on la corrige.

## Ce qu'il te faut

| Quoi | Comment |
|---|---|
| Un Mac avec **Xcode** (le vrai, depuis l'App Store) | Tu l'as déjà. Ouvre-le une fois et laisse-le finir « Installing components ». |
| Ton **identifiant Apple** | Le même que sur ton iPhone. Un compte gratuit suffit pour essayer. |
| Un **câble** USB (ou USB-C) entre le Mac et l'iPhone | Pour la première installation. |
| Rust, Node, CocoaPods | Le script `iphone.sh` vérifie tout et te dit quoi faire. |

## Étape 1 : copier les nouveautés, puis lancer le script

Dans le terminal (dans RustRover : onglet *Terminal*), à la racine du projet Tauri :

```bash
cd ~/RustroverProjects/Concord-tauri
bash iphone.sh
```

Le script :

1. vérifie Xcode, Rust, Node, CocoaPods, et t'explique quoi faire s'il manque quelque chose ;
2. ajoute à Rust les trois « cibles » iPhone (`aarch64-apple-ios`, `x86_64-apple-ios`, `aarch64-apple-ios-sim`) ;
3. lance `npm install` si besoin ;
4. crée le projet Xcode (`src-tauri/gen/apple`, une seule fois) ;
5. te propose un menu.

Tu peux le relancer autant de fois que tu veux. Ce qui est déjà fait est sauté.

Si tu préfères tout faire à la main, voici les commandes que le script lance :

```bash
rustup target add aarch64-apple-ios x86_64-apple-ios aarch64-apple-ios-sim
brew install cocoapods
npm install
npx tauri ios init
```

## Étape 2 : préparer l'iPhone (une seule fois)

1. **Branche** l'iPhone au Mac, **déverrouille-le**, et touche **« Se fier à cet ordinateur »**.
2. Active le **Mode développeur** : *Réglages → Confidentialité et sécurité → Mode développeur* (tout en bas).
   L'iPhone redémarre, puis demande de confirmer. Si tu ne vois pas cette ligne, passe d'abord à l'étape 3 :
   elle apparaît après la première tentative d'installation depuis Xcode.
3. Dans Xcode : menu **Xcode → Settings → Accounts**, bouton **+**, *Apple ID*, connecte-toi.
   Une ligne « *ton nom* (Personal Team) » apparaît.

## Étape 3 : choisir la signature dans Xcode (une seule fois)

Quand le script ouvre Xcode :

1. Dans la colonne de gauche, clique sur la ligne bleue tout en haut (le nom du projet), puis sur la cible dont le
   nom finit par **_iOS**.
2. Onglet **Signing & Capabilities**.
3. **Team** : choisis *ton nom (Personal Team)*.
4. **Bundle Identifier** : `com.zasqre.concord`. Si Xcode répond que l'identifiant n'est pas disponible, ajoute
   deux chiffres au bout (par exemple `com.zasqre.concord42`) : un identifiant doit être unique au monde, et c'est
   la seule exigence du compte gratuit.
5. En haut au milieu, choisis **ton iPhone** dans la liste (pas un *Simulator*).

## Étape 4 : l'installer

Au menu du script, deux façons :

**1) Essayer en direct** (`npx tauri ios dev --open --host`) : tu modifies le code, l'appli sur l'iPhone se met à
jour. Le Mac doit rester allumé et sur le **même Wi-Fi** que l'iPhone, et le terminal doit rester ouvert.
Clique sur ▶ dans Xcode. La première fois, l'iPhone demande l'autorisation « Réseau local » : accepte.

**2) Installer l'appli autonome** (`npx tauri ios build --debug --open`) : l'appli marche toute seule, sans le Mac.
La première fabrication est longue (5 à 15 minutes, c'est normal). Clique sur ▶ dans Xcode.

> **Laisse la fenêtre du terminal ouverte** pendant que tu cliques sur ▶ : c'est elle qui fabrique la partie Rust de l'appli,
> Xcode ne fait que lui demander. Si tu la fermes (ou si tu ouvres Xcode tout seul, sans le script), Xcode répond
> « failed to connect to the Tauri CLI … Connection refused ». Quand l'appli est sur l'iPhone, tu peux l'arrêter avec Ctrl+C.

**La première fois**, l'iPhone peut refuser d'ouvrir l'appli (« Développeur non approuvé ») :
*Réglages → Général → VPN et gestion de l'appareil → ton identifiant Apple → Se fier*. Puis rouvre Concord.

## Se connecter à ton serveur depuis l'iPhone

L'iPhone n'est pas sur le même réseau que ton Mac une fois dehors. Le plus simple :

1. Sur le Mac, dans le dossier du projet : `./partager.sh` (voir `docs/GUIDE-SERVEUR.md`, voie 0). Il affiche une adresse **https** et un code.
2. Sur l'iPhone, dans Concord : colle cette adresse à l'écran de connexion.

Si ton serveur est sur ton Wi-Fi (adresse du type `http://192.168.1.20:8443`), l'iPhone te demande
l'autorisation « Réseau local » la première fois : accepte-la (*Réglages → Concord → Réseau local* pour la changer).

## Ce qui est différent sur iPhone

| Sujet | Sur iPhone |
|---|---|
| Navigation | Liste → conversation. Retour : bouton ‹ en haut à gauche ou balayage depuis le bord gauche. |
| Actions sur un message | Touche le message : la barre (répondre, réagir, fil, modifier…) apparaît. |
| Fenêtres (réglages, profil, nouvelle conversation…) | Elles montent du bas de l'écran. |
| Mises à jour | **Pas de bouton de mise à jour dans l'appli** : sur iPhone, les nouvelles versions s'installent depuis Xcode (ou TestFlight, ou l'App Store). Tu relances l'installation (étape 4). |
| Compte Apple gratuit | L'appli **expire au bout de 7 jours** : relance l'installation (étape 4) pour 7 jours de plus. Aucune donnée n'est perdue. |
| Compte Apple payant (99 $/an) | L'appli installée par Xcode dure un an au lieu de 7 jours, **TestFlight** permet de la donner à des amis, et l'App Store devient possible. |
| Fichiers reçus | Rangés dans l'appli **Fichiers → Sur mon iPhone → Concord**. |
| Partage d'écran | **Non disponible** pour **partager** le tien : iOS ne le permet pas dans une vue web. Le bouton reste visible, grisé, et explique pourquoi. Regarder celui des autres devrait marcher, mais n'a pas été essayé. Pour le rendre possible il faut une extension native « Broadcast » (ReplayKit) : voir IDEES.md. |
| Notifications | Seulement quand l'appli est ouverte. Les notifications appli fermée demandent le compte payant et un service d'envoi : voir « Ce que la 0.5.0 ne fait pas sur iPhone » plus bas. |
| Verrou de l'appli | **Par code** (Réglages → Sécurité), pas par Face ID : le code est demandé quand tu reviens dans l'appli, selon le délai choisi. C'est un rideau contre un regard ou une main indiscrète, pas un chiffrement : le vrai rempart reste le code de ton iPhone. |
| Écrire sans réseau | Si la connexion saute (métro, ascenseur), tes messages texte attendent dans un bandeau « en attente d'envoi » et partent seuls au retour du réseau. Les fichiers et messages vocaux, non. L'appli a toujours besoin d'internet pour **démarrer**. |
| Enregistrer un appel | Disponible pour un appel **à deux**, avec l'accord de l'autre. Non testé sur iPhone (voir plus bas). Le fichier est rangé dans **Fichiers → Sur mon iPhone → Concord**. |
| Appels, vidéo | Micro et caméra : l'iPhone demande l'autorisation à la première utilisation. |
| iPhone en mode paysage | Au-delà de 700 px de large, l'interface reprend la disposition à deux colonnes du Mac. |

## Ce qui n'a PAS pu être testé

À vérifier toi-même à la première installation, et à me signaler si ça se passe mal :

1. **La compilation pour iOS** et l'installation sur un vrai iPhone. Je n'avais pas de Mac : le code Rust a été compilé
   et testé pour ordinateur (tous les tests passent), mais les parties propres à iOS (Trousseau, point d'entrée mobile,
   réglages Xcode) suivent la documentation de Tauri sans avoir été compilées pour iOS.
2. Le **Trousseau** de l'iPhone (là où est rangée la clé de ton stockage local).
3. **Micro, caméra et appels** dans la vue web de l'iPhone (WKWebView) : l'autorisation et le son.
4. Le **clavier** : l'appli suit la zone visible pour garder la zone d'écriture au-dessus du clavier. Testé
   avec un clavier simulé, pas avec le vrai.
5. L'**encoche** et la **barre d'accueil** : marges simulées dans le navigateur, pas mesurées sur l'iPhone 17 Pro.
6. Le **mode direct** (`ios dev`) : demande l'accès au réseau local.
7. **Nouveautés 0.5.0 dans la vue web de l'iPhone** : l'enregistrement d'un appel (`MediaRecorder` en WebM n'est pas
   garanti sur toutes les versions d'iOS : si ça ne marche pas, l'appli le dit et l'appel continue normalement), la
   réduction de bruit du micro, le voile du verrou au retour dans l'appli, et le rideau « en attente d'envoi ».

## Ce que la 0.5.0 ne fait pas sur iPhone (et ce qu'il faudrait)

Ces trois idées demandent des choses que je ne peux ni obtenir ni tester d'ici. Voici la marche à suivre si tu les veux.

**Notifications quand l'appli est fermée (et appels qui sonnent)**
1. Un compte **Apple Developer payant** (99 $/an) : les notifications push (APNs) n'existent pas avec le compte gratuit.
2. Activer la capacité *Push Notifications* (et *Background Modes → Remote notifications*) dans Xcode, onglet *Signing & Capabilities*.
3. Un petit service qui parle à APNs avec une clé `.p8` du compte Apple. Pour garder le secret des messages, il ne doit
   envoyer **qu'un réveil** (« tu as quelque chose de nouveau », sans texte) ; l'appli se réveille et lit le message
   elle-même. Sinon, Apple voit le contenu.
4. Pour les appels qui sonnent comme un vrai appel : *PushKit* + *CallKit* (extension native en Swift).
Rien de cela n'est dans le code : je ne veux pas livrer une moitié de système qui enverrait des métadonnées sans que tu l'aies décidé.

**Face ID pour le verrou** : demande un plugin natif (`LocalAuthentication`) et un vrai iPhone pour l'essayer. Aujourd'hui, le verrou est un code.

**Partager une photo ou une page vers Concord** (feuille de partage d'iOS) : demande une *Share Extension* dans Xcode
(nouvelle cible), qui dépose le fichier dans un dossier partagé (*App Group*) que l'appli lit au retour. Faisable, non testable ici.

## Si ça ne marche pas

| Message | Quoi faire |
|---|---|
| `xcode-select: error` / « Xcode n'est pas sélectionné » | `sudo xcode-select -s /Applications/Xcode.app/Contents/Developer` |
| « You have not agreed to the Xcode license » | `sudo xcodebuild -license accept` |
| « No signing certificate » / « Signing requires a development team » | Étape 3 : choisis *Personal Team* dans Signing & Capabilities. |
| « Failed to register bundle identifier » | Change l'identifiant (étape 3, point 4). |
| « Developer Mode disabled » | Étape 2, point 2. |
| L'iPhone n'apparaît pas dans la liste | Câble branché, iPhone déverrouillé, « Se fier » touché. Essaie un autre câble. |
| « Untrusted Developer » sur l'iPhone | *Réglages → Général → VPN et gestion de l'appareil → Se fier*. |
| L'appli s'ouvre puis se ferme au bout de 7 jours | Normal avec un compte gratuit : relance l'installation. |
| Écran blanc en mode direct | Le Mac et l'iPhone ne sont pas sur le même Wi-Fi, ou « Réseau local » a été refusé. |
| `failed to connect to the Tauri CLI … Connection refused` | Le script (option 1 ou 2) ne tourne pas. Lance `bash iphone.sh`, choisis 2, **laisse le terminal ouvert**, puis clique sur ▶ dans Xcode. |
| Tout est cassé après des essais | Menu du script, option 4 (recommencer le projet Xcode : l'ancien est gardé de côté). |

## Où est quoi (pour la curiosité)

| Fichier | Rôle |
|---|---|
| `iphone.sh` | Vérifie, installe, crée le projet Xcode, lance. |
| `src-tauri/tauri.ios.conf.json` | Réglages propres à l'iPhone (identifiant `com.zasqre.concord`, pas de mise à jour automatique). Tauri le fusionne tout seul avec `tauri.conf.json`. |
| `src-tauri/Info.ios.plist` | Textes d'autorisation iPhone (réseau local), partage de fichiers. |
| `src-tauri/capabilities/mobile.json` | Droits donnés à l'interface sur iPhone (pas de mise à jour ni de redémarrage). |
| `src-tauri/icons/ios/` | Icônes de l'appli, en plein cadre (iOS arrondit les coins lui-même). |
| `src/js/telephone.js`, `src/css/telephone.css` | La disposition téléphone (liste/conversation, clavier, zones sûres, gestes). |
| `src/js/plateforme.js` | Reconnaît iPhone, Mac et écran tactile. |
