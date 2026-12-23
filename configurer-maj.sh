#!/usr/bin/env bash
# Met en place le système de mise à jour de Concord. À lancer UNE SEULE FOIS :
#
#     bash configurer-maj.sh
#
# Le script fait à ta place les étapes a à f du README :
#   - crée ta paire de clés de signature (la clé privée ne quitte jamais ton Mac,
#     sauf vers les « secrets » chiffrés de ton dépôt GitHub) ;
#   - écrit la clé publique et l'adresse de ton dépôt dans src-tauri/tauri.conf.json ;
#   - range le fichier de publication automatique au bon endroit (.github/workflows) ;
#   - crée le dépôt GitHub « concord » (PUBLIC : sinon les applis ne pourraient pas
#     télécharger les mises à jour), y enregistre les secrets et envoie le projet.
# Il peut être relancé sans danger : il saute ce qui est déjà fait.
set -euo pipefail
cd "$(dirname "$0")"

CLE="$HOME/.tauri/concord.key"
DEPOT="concord"

titre() { printf '\n\033[1m%s\033[0m\n' "$1"; }
oui() { [[ "${1:-}" =~ ^[oOyY]$ ]]; }

cat <<'TEXTE'
Ce script va :
  1. te connecter à GitHub (une page web s'ouvre si ce n'est pas déjà fait) ;
  2. créer ta clé de signature dans ~/.tauri/ (tu choisis un mot de passe) ;
  3. écrire la clé publique et l'adresse du dépôt dans la configuration ;
  4. créer le dépôt GitHub PUBLIC « concord » et y envoyer le code de Concord.
     (Tes messages ne sont PAS dans le code : ils restent sur ton Mac.)
TEXTE
read -r -p "Continuer ? (o/N) " rep
oui "$rep" || { echo "Annulé, rien n'a été changé."; exit 0; }

# ---------- 0. Les outils nécessaires ----------
titre "0/6  Vérification des outils"
for outil in git node npx perl; do
  command -v "$outil" >/dev/null 2>&1 || { echo "Il manque « $outil » : installe-le puis relance."; exit 1; }
done
if ! command -v gh >/dev/null 2>&1; then
  if command -v brew >/dev/null 2>&1; then
    echo "L'outil GitHub (« gh ») n'est pas installé."
    read -r -p "L'installer avec Homebrew ? (o/N) " rep
    oui "$rep" || { echo "Installe-le (brew install gh) puis relance."; exit 1; }
    brew install gh
  else
    echo "Installe l'outil GitHub « gh » (https://cli.github.com), puis relance ce script."
    exit 1
  fi
fi

# ---------- 1. Connexion à GitHub ----------
titre "1/6  Connexion à GitHub"
if ! gh auth status >/dev/null 2>&1; then
  # « workflow » : droit d'envoyer le fichier de publication automatique
  gh auth login --hostname github.com --git-protocol https --web --scopes workflow
elif ! gh auth status 2>&1 | grep -q "workflow"; then
  gh auth refresh --hostname github.com --scopes workflow
fi
gh auth setup-git >/dev/null 2>&1 || true
PSEUDO="$(gh api user --jq .login)"
echo "Connecté à GitHub en tant que : $PSEUDO"

# ---------- 2. Les clés de signature ----------
titre "2/6  Clés de signature"
if [[ -f "$CLE" && -f "$CLE.pub" ]]; then
  echo "Tes clés existent déjà (~/.tauri/concord.key) : on les garde."
  read -r -s -p "Entre le mot de passe de cette clé : " MDP; echo
else
  while true; do
    read -r -s -p "Choisis un mot de passe pour ta clé (note-le bien) : " MDP; echo
    read -r -s -p "Retape-le : " MDP2; echo
    if [[ -z "$MDP" ]]; then echo "Le mot de passe ne peut pas être vide."; continue; fi
    [[ "$MDP" == "$MDP2" ]] && break
    echo "Les deux mots de passe sont différents, on recommence."
  done
  npx --no-install tauri signer generate -w "$CLE" -p "$MDP" --ci >/dev/null
  chmod 600 "$CLE"
  echo "Clés créées :"
  echo "   $CLE      (PRIVÉE : ne la partage jamais)"
  echo "   $CLE.pub  (publique)"
  echo "⚠  Sauvegarde ces deux fichiers ET le mot de passe (clé USB, gestionnaire de mots de passe)."
  echo "   Sans eux, plus aucune appli déjà installée ne pourra se mettre à jour."
fi

# ---------- 3. Configuration de l'application ----------
titre "3/6  Configuration de l'application"
CONF="src-tauri/tauri.conf.json"
if grep -q "COLLE_ICI_TA_CLE_PUBLIQUE\|TON_PSEUDO_GITHUB" "$CONF"; then
  PUB="$(tr -d '\n' < "$CLE.pub")" PSEUDO="$PSEUDO" \
    perl -pi -e 's/COLLE_ICI_TA_CLE_PUBLIQUE/$ENV{PUB}/g; s/TON_PSEUDO_GITHUB/$ENV{PSEUDO}/g' "$CONF"
  echo "Clé publique et adresse écrites dans $CONF"
else
  echo "$CONF est déjà renseigné : on n'y touche pas."
  if ! grep -q "github.com/$PSEUDO/$DEPOT/" "$CONF"; then
    echo "⚠  L'adresse qui s'y trouve n'est pas celle de $PSEUDO/$DEPOT : vérifie « endpoints » dans $CONF."
  fi
fi

# ---------- 4. Publication automatique ----------
titre "4/6  Fichier de publication automatique"
if [[ -f workflow-github/publier.yml ]]; then
  mkdir -p .github/workflows
  mv workflow-github/publier.yml .github/workflows/publier.yml
  rmdir workflow-github 2>/dev/null || true
  echo "Rangé dans .github/workflows/publier.yml"
elif [[ -f .github/workflows/publier.yml ]]; then
  echo "Déjà en place."
else
  echo "Fichier introuvable (workflow-github/publier.yml) : voir le README, étape e."; exit 1
fi
chmod +x publier.sh

# ---------- 5. Dépôt GitHub et secrets ----------
titre "5/6  Dépôt GitHub « $PSEUDO/$DEPOT » (public) et secrets"
[[ -d .git ]] || git init -q -b main
git config user.name >/dev/null 2>&1 || git config user.name "$PSEUDO"
git config user.email >/dev/null 2>&1 || git config user.email "$(gh api user --jq '"\(.id)+\(.login)@users.noreply.github.com"')"
git add -A
if git diff --cached --quiet; then
  echo "(rien de nouveau à enregistrer)"
else
  git commit -q -m "Concord : mise en place de la mise à jour"
fi

if gh repo view "$PSEUDO/$DEPOT" >/dev/null 2>&1; then
  echo "Le dépôt existe déjà : on l'utilise."
  git remote get-url origin >/dev/null 2>&1 || git remote add origin "https://github.com/$PSEUDO/$DEPOT.git"
else
  gh repo create "$PSEUDO/$DEPOT" --public --source=. --remote=origin --description "Concord, messagerie entre amis"
fi

gh secret set TAURI_SIGNING_PRIVATE_KEY --repo "$PSEUDO/$DEPOT" < "$CLE"
printf '%s' "$MDP" | gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --repo "$PSEUDO/$DEPOT"
echo "Secrets enregistrés (chiffrés : personne ne peut les relire, pas même toi)."

# Sans ce réglage, la création de la release échoue avec une erreur 403.
if ! gh api -X PUT "repos/$PSEUDO/$DEPOT/actions/permissions/workflow" -f default_workflow_permissions=write >/dev/null 2>&1; then
  echo "⚠  Réglage à faire à la main : dépôt → Settings → Actions → General → Workflow permissions → « Read and write »."
fi

# ---------- 6. Envoi ----------
titre "6/6  Envoi du projet sur GitHub"
git push -u origin main

cat <<TEXTE

✓ Tout est en place !

À partir de maintenant, pour distribuer une modification :
   1. change ce que tu veux dans le code, teste avec « npm run dev » ;
   2. écris ce qui change dans NOTES.md ;
   3. lance « ./publier.sh »  (il propose le numéro suivant tout seul).
TEXTE

echo
read -r -p "Publier tout de suite la version 0.1.0 (la toute première) ? (o/N) " rep
if oui "$rep"; then
  ./publier.sh 0.1.0
else
  echo "D'accord. Quand tu veux : ./publier.sh 0.1.0"
fi
