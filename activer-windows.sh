#!/usr/bin/env bash
# Ajoute Windows à la publication automatique (une seule fois) :
#     ./activer-windows.sh
#
# Ce que ça fait : remplace .github/workflows/publier.yml par la version « Mac + Windows »
# (docs/modeles/publier-mac-et-windows.yml). Ensuite, ./publier.sh publiera aussi l'installateur Windows.
set -euo pipefail
cd "$(dirname "$0")"

modele="docs/modeles/publier-mac-et-windows.yml"
cible=".github/workflows/publier.yml"
[[ -f "$modele" ]] || { echo "Je ne trouve pas $modele (tu es bien dans le dossier du projet ?)"; exit 1; }

if [[ -f "$cible" ]] && cmp -s "$modele" "$cible"; then
  echo "Windows est déjà activé : rien à faire."
  exit 0
fi
mkdir -p .github/workflows
cp "$modele" "$cible"
echo "✓ $cible mis à jour : la prochaine version sera aussi compilée pour Windows."
echo
echo "Il reste à publier : ./publier.sh"
echo "(Si GitHub refuse l'envoi en parlant de « workflow scope », tape d'abord : gh auth refresh -s workflow)"
