#!/usr/bin/env bash
# Publie une nouvelle version de Concord :
#     ./publier.sh          (propose tout seul le numéro suivant : 0.1.0 → 0.1.1)
#     ./publier.sh 0.2.0    (ou choisis le numéro toi-même)
#
# Ce script fait, dans l'ordre :
#   1. met le nouveau numéro dans src-tauri/Cargo.toml (et Cargo.lock) ;
#   2. te montre les notes de version (fichier NOTES.md) et te demande confirmation ;
#   3. enregistre tout dans git (commit) et crée l'étiquette v0.2.0 ;
#   4. envoie le tout sur GitHub → GitHub compile, signe et publie la mise à jour.
set -euo pipefail
cd "$(dirname "$0")"

actuelle=$(grep -m1 '^version' src-tauri/Cargo.toml | sed -E 's/version *= *"([^"]+)"/\1/')
version="${1:-}"
if [[ -z "$version" ]]; then
  # Pas de numéro donné : on augmente le dernier chiffre (0.1.0 → 0.1.1).
  IFS=. read -r majeur mineur correctif <<< "$actuelle"
  version="$majeur.$mineur.$((correctif + 1))"
  echo "Pas de numéro donné : je propose $version (pour une nouveauté plus grosse : ./publier.sh 0.2.0)."
fi
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Usage : ./publier.sh [0.2.0]   (trois nombres séparés par des points)"
  exit 1
fi
etiquette="v$version"

if ! git rev-parse --git-dir >/dev/null 2>&1; then
  echo "Ce dossier n'est pas encore un dépôt git. Suis d'abord « Mise en place (une seule fois) » dans le README."
  exit 1
fi
if git rev-parse -q --verify "refs/tags/$etiquette" >/dev/null; then
  echo "La version $etiquette existe déjà. Choisis un numéro plus grand."
  exit 1
fi

echo "Version actuelle : $actuelle   →   nouvelle version : $version"
echo
echo "──────── Notes de version (NOTES.md) ────────"
cat NOTES.md
echo "─────────────────────────────────────────────"
echo
echo "Ces notes s'afficheront dans la fenêtre de mise à jour chez tes utilisateurs."
read -r -p "Publier la version $version ? (o/N) " reponse
[[ "$reponse" =~ ^[oOyY]$ ]] || { echo "Annulé, rien n'a été changé."; exit 0; }

# 1. Nouveau numéro de version (le premier « version = » du fichier = celui de [package]).
perl -0pi -e 's/^version\s*=\s*"[^"]*"/version = "'"$version"'"/m' src-tauri/Cargo.toml
cargo update --workspace --manifest-path src-tauri/Cargo.toml >/dev/null 2>&1 || true

# 2. Enregistrer et envoyer.
git add -A
if git diff --cached --quiet; then
  echo "(rien de nouveau à enregistrer : on crée seulement l'étiquette)"
else
  git commit -m "Concord $version"
fi
git tag -a "$etiquette" -m "Concord $version"
git push
git push origin "$etiquette"

echo
echo "✓ Envoyé ! GitHub compile maintenant la version $version (10 à 20 minutes)."
echo "  Suis l'avancement dans l'onglet « Actions » de ton dépôt GitHub."
