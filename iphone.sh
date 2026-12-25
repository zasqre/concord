#!/usr/bin/env bash
# Prépare Concord pour ton iPhone et le lance, pas à pas :
#     bash iphone.sh
#
# Ce que ça fait, tout seul :
#   1. vérifie tout ce qu'il faut sur ton Mac (Xcode, Rust, Node, CocoaPods…) et te dit quoi faire s'il manque quelque chose ;
#   2. installe ce qu'on peut installer sans danger (les « cibles » iPhone de Rust, les paquets npm, les icônes) ;
#   3. crée le projet Xcode de l'appli (une seule fois) ;
#   4. te propose : essayer l'appli en direct, ou l'installer pour de bon sur ton iPhone.
#
# Tu peux le relancer autant de fois que tu veux : ce qui est déjà fait est simplement sauté.
# Rien n'est supprimé : « Recommencer le projet Xcode » met l'ancien de côté au lieu de l'effacer.
set -uo pipefail
cd "$(dirname "$0")"

# ───────────── Petits outils d'affichage ─────────────
vert()  { printf '  \033[32m✓\033[0m %s\n' "$*"; }
rouge() { printf '  \033[31m✗\033[0m %s\n' "$*"; }
note()  { printf '  \033[33m→\033[0m %s\n' "$*"; }
titre() { printf '\n\033[1m%s\033[0m\n' "$*"; }
arreter() { echo; echo "On s'arrête ici. Fais ce qui est indiqué au-dessus, puis relance : bash iphone.sh"; exit 1; }
oui() { # oui "Question ?" → vrai si tu réponds o / oui / y
  local r; read -r -p "  $1 (o/n) " r
  [[ "$r" =~ ^([oO]|[oO][uU][iI]|[yY]|[yY][eE][sS])$ ]]
}

echo
echo "  Concord sur iPhone"
echo "  ──────────────────"

# ───────────── 1. Les vérifications ─────────────
titre "1. Vérification de ton Mac"

if [[ "$(uname -s)" != "Darwin" ]]; then
  rouge "Ce script ne marche que sur un Mac (Apple n'autorise la fabrication d'applis iPhone que sur Mac)."
  exit 1
fi
vert "Mac détecté ($(sw_vers -productVersion 2>/dev/null || echo '?'))"

# Homebrew n'est pas toujours dans le chemin des commandes sur un Mac récent.
if ! command -v brew >/dev/null 2>&1; then
  for b in /opt/homebrew/bin/brew /usr/local/bin/brew; do
    [[ -x "$b" ]] && eval "$("$b" shellenv)" && break
  done
fi
# Rust s'installe dans ~/.cargo/bin.
[[ -f "$HOME/.cargo/env" ]] && . "$HOME/.cargo/env"

# — Xcode (le vrai, pas seulement les « outils en ligne de commande »)
dossier_xcode="$(xcode-select -p 2>/dev/null || true)"
if [[ "$dossier_xcode" != *".app/Contents/Developer"* ]]; then
  rouge "Xcode n'est pas sélectionné (le Mac utilise : ${dossier_xcode:-rien})."
  if ls -d /Applications/Xcode*.app >/dev/null 2>&1; then
    appli="$(ls -d /Applications/Xcode*.app | head -1)"
    note "Xcode est bien installé. Dis au Mac de l'utiliser (il demandera ton mot de passe Mac) :"
    echo "      sudo xcode-select -s \"$appli/Contents/Developer\""
  else
    note "Installe Xcode depuis l'App Store (gratuit, environ 10 Go), ouvre-le une fois, accepte la licence."
  fi
  arreter
fi
sortie_xcode="$(xcodebuild -version 2>&1)"
if [[ $? -ne 0 ]]; then
  rouge "Xcode ne répond pas :"
  echo "$sortie_xcode" | sed 's/^/      /' | head -6
  if grep -qi "license" <<<"$sortie_xcode"; then
    note "Accepte la licence (mot de passe Mac demandé) :  sudo xcodebuild -license accept"
  fi
  note "Si c'est la première fois : ouvre l'appli Xcode une fois, laisse-la finir « Installing components », puis relance."
  arreter
fi
vert "$(head -1 <<<"$sortie_xcode") ($(tail -1 <<<"$sortie_xcode" | sed 's/^Build version /build /'))"

if ! xcrun --sdk iphoneos --show-sdk-path >/dev/null 2>&1; then
  rouge "Xcode n'a pas les outils iPhone (SDK iOS)."
  note "Ouvre Xcode → Xcode (menu) → Settings → Components, et installe « iOS »."
  note "Si le téléchargement ne se lance pas :  sudo xcodebuild -runFirstLaunch"
  arreter
fi
vert "Outils iPhone (SDK iOS) présents"

# — Rust
if ! command -v rustup >/dev/null 2>&1 || ! command -v cargo >/dev/null 2>&1; then
  rouge "Rust n'est pas installé."
  note "Installe-le avec cette commande (réponds 1 si on te demande), puis rouvre le terminal :"
  echo "      curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
  arreter
fi
vert "Rust $(rustc --version | awk '{print $2}')"

manquantes=()
installees="$(rustup target list --installed 2>/dev/null || true)"
for cible in aarch64-apple-ios x86_64-apple-ios aarch64-apple-ios-sim; do
  grep -qx "$cible" <<<"$installees" || manquantes+=("$cible")
done
if [[ ${#manquantes[@]} -gt 0 ]]; then
  note "J'ajoute les cibles iPhone de Rust : ${manquantes[*]}"
  if ! rustup target add "${manquantes[@]}"; then
    rouge "Impossible d'ajouter les cibles Rust (vérifie ta connexion Internet)."
    arreter
  fi
fi
vert "Cibles iPhone de Rust installées"

# — Node
if ! command -v node >/dev/null 2>&1 || ! command -v npm >/dev/null 2>&1; then
  rouge "Node.js n'est pas installé."
  note "Télécharge la version « LTS » sur https://nodejs.org puis rouvre le terminal."
  arreter
fi
vert "Node $(node -v)"

# — CocoaPods (outil d'Apple que Tauri utilise pour assembler le projet)
if ! command -v pod >/dev/null 2>&1; then
  rouge "CocoaPods n'est pas installé (Tauri en a besoin pour iPhone)."
  if command -v brew >/dev/null 2>&1; then
    if oui "Je l'installe avec Homebrew (brew install cocoapods) ?"; then
      brew install cocoapods || { rouge "L'installation a échoué : copie l'erreur et envoie-la moi."; arreter; }
    else
      arreter
    fi
  else
    note "Il faut d'abord Homebrew (https://brew.sh), puis :  brew install cocoapods"
    arreter
  fi
fi
vert "CocoaPods $(pod --version 2>/dev/null)"

# ───────────── 2. Les installations du projet ─────────────
titre "2. Préparation du projet"

if [[ ! -d node_modules/@tauri-apps/cli ]]; then
  note "npm install (les outils Tauri du projet)…"
  npm install || { rouge "npm install a échoué."; arreter; }
fi
vert "Outils Tauri du projet installés"

if [[ ! -d src-tauri/icons/ios ]]; then
  note "Je fabrique les icônes iPhone à partir de app-icon.png…"
  tmp_icones="$(mktemp -d "${TMPDIR:-/tmp}/concord-icones.XXXXXX")"
  if npx tauri icon app-icon.png -o "$tmp_icones" >/dev/null 2>&1 && [[ -d "$tmp_icones/ios" ]]; then
    cp -R "$tmp_icones/ios" src-tauri/icons/ios
  else
    note "Les icônes n'ont pas pu être créées : l'appli aura l'icône par défaut (ce n'est pas grave)."
  fi
  rm -rf "$tmp_icones"
fi
[[ -d src-tauri/icons/ios ]] && vert "Icônes iPhone prêtes"

creer_projet_xcode() {
  note "Je crée le projet Xcode (ça prend une ou deux minutes)…"
  if ! npx tauri ios init; then
    rouge "La création du projet Xcode a échoué. Copie les dernières lignes ci-dessus et envoie-les moi."
    return 1
  fi
  # Les icônes : si Tauri n'a pas rempli le dossier d'icônes d'Xcode, on le fait.
  jeu="src-tauri/gen/apple/Assets.xcassets/AppIcon.appiconset"
  if [[ -d "$jeu" && -d src-tauri/icons/ios ]] && ! ls "$jeu"/*.png >/dev/null 2>&1; then
    cp src-tauri/icons/ios/*.png "$jeu"/ 2>/dev/null && note "Icônes copiées dans Xcode."
  fi
  return 0
}

if [[ ! -d src-tauri/gen/apple ]]; then
  creer_projet_xcode || arreter
fi
vert "Projet Xcode prêt (src-tauri/gen/apple)"

# ───────────── 3. Que veux-tu faire ? ─────────────
menu() {
  titre "3. Que veux-tu faire ?"
  echo "   1) Essayer en direct sur mon iPhone      (je modifie, ça se met à jour ; le Mac doit rester allumé et sur le même Wi-Fi)"
  echo "   2) Installer l'appli sur mon iPhone      (elle marche seule ensuite, sans le Mac ; 7 jours avec un compte Apple gratuit)"
  echo "   3) Ouvrir seulement Xcode                (pour régler la signature ; ne compile pas tout seul)"
  echo "   4) Recommencer le projet Xcode           (si quelque chose est cassé ; l'ancien est mis de côté, pas effacé)"
  echo "   5) Quitter"
  read -r -p "  Ton choix (1-5) : " choix
}

avant_xcode() {
  echo
  echo "  Avant de continuer, vérifie :"
  echo "    • ton iPhone est branché au Mac par câble, déverrouillé, et tu as touché « Se fier à cet ordinateur » ;"
  echo "    • le « Mode développeur » est activé sur l'iPhone (Réglages → Confidentialité et sécurité → Mode développeur) ;"
  echo "    • dans Xcode (menu Xcode → Settings → Accounts), ton identifiant Apple est ajouté."
  echo "  Tout est expliqué pas à pas dans docs/IPHONE.md."
  echo
  echo "  Quand Xcode s'ouvre :"
  echo "    1. dans la colonne de gauche, clique sur la ligne bleue tout en haut (le nom du projet), puis sur la cible qui finit par « _iOS »,
       puis sur l'onglet « Signing & Capabilities » ;"
  echo "    2. dans « Team », choisis ton nom suivi de (Personal Team) ;"
  echo "    3. en haut au milieu, choisis ton iPhone (pas un « Simulator »), puis clique sur ▶."
  echo "    4. la première fois, sur l'iPhone : Réglages → Général → VPN et gestion de l'appareil → ton identifiant → Se fier."
  echo
  read -r -p "  Appuie sur Entrée pour lancer… " _
}

while true; do
  menu
  case "$choix" in
    1)
      avant_xcode
      echo "  ───────────────────────────────────────────────────────────────"
      echo "  IMPORTANT : laisse cette fenêtre ouverte tant que l'appli se lance."
      echo "  Xcode a besoin que ce programme tourne pendant qu'il compile."
      echo "  Quand l'appli est ouverte sur l'iPhone : Ctrl+C ici pour arrêter."
      echo "  ───────────────────────────────────────────────────────────────"
      echo "  Lancement du mode direct…"
      npx tauri ios dev --open --host
      ;;
    2)
      avant_xcode
      echo "  ───────────────────────────────────────────────────────────────"
      echo "  IMPORTANT : laisse cette fenêtre ouverte et ne la ferme pas."
      echo "  Xcode va s'ouvrir. Clique sur ▶ dans Xcode : c'est ce programme, qui"
      echo "  reste ici « en attente », qui fabrique l'appli (5 à 15 minutes)."
      echo "  Quand l'appli est sur l'iPhone : Ctrl+C ici pour arrêter l'attente."
      echo "  ───────────────────────────────────────────────────────────────"
      if ! npx tauri ios build --debug --open; then
        rouge "La préparation a échoué. Copie les dernières lignes ci-dessus et envoie-les moi."
      fi
      ;;
    3)
      note "Attention : si tu compiles depuis ce Xcode, il faut que l'option 1 ou 2 tourne en même temps (sinon : « failed to connect to the Tauri CLI »)."
      open src-tauri/gen/apple/*.xcodeproj 2>/dev/null || open src-tauri/gen/apple
      ;;
    4)
      if oui "Je mets le projet Xcode actuel de côté et j'en refais un neuf ?"; then
        ancien="src-tauri/gen/apple.ancien-$(date +%Y%m%d-%H%M%S)"
        mv src-tauri/gen/apple "$ancien" && note "Ancien projet gardé dans $ancien"
        creer_projet_xcode && vert "Nouveau projet Xcode prêt"
      fi
      ;;
    5|q|Q|"")
      echo "  À bientôt."
      exit 0
      ;;
    *)
      echo "  Tape un chiffre de 1 à 5."
      ;;
  esac
done
