#!/usr/bin/env bash
# Lance ton serveur Concord sur ce Mac, depuis la racine du projet (aucun « cd » à taper) :
#     ./serveur.sh
#
# Il se compile tout seul s'il manque ou s'il est plus ancien que son code (quelques minutes la première fois).
# Au tout premier démarrage, il affiche un code : garde-le pour créer ton compte.
# Dans Concord, l'adresse du serveur est :  http://127.0.0.1:8443
# Pour qu'un ami ou ton iPhone s'y connecte depuis un autre réseau : ./partager.sh
# Ctrl+C arrête le serveur. Tes données restent dans serveur/donnees.
set -uo pipefail
cd "$(dirname "$0")"

SERVEUR="serveur/target/release/concord-serveur"

plus_ancien=""
if [[ -x "$SERVEUR" ]] && [[ -n "$(find serveur/src serveur/Cargo.toml protocole/src protocole/Cargo.toml -newer "$SERVEUR" -type f 2>/dev/null | head -n 1)" ]]; then
  plus_ancien=1
fi
if [[ ! -x "$SERVEUR" || -n "$plus_ancien" ]]; then
  echo "Je compile le serveur (quelques minutes la première fois, puis c'est rapide)…"
  if ! cargo build --release --manifest-path serveur/Cargo.toml; then
    echo "La compilation du serveur a échoué : copie les dernières lignes ci-dessus et envoie-les moi."
    exit 1
  fi
fi

# Le serveur lit et écrit son dossier « donnees » à côté de lui : on le lance donc depuis serveur/.
cd serveur && exec "./target/release/concord-serveur" "$@"
