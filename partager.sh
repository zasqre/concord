#!/usr/bin/env bash
# Partage ton serveur Concord avec quelqu'un d'autre (ami, famille…), sans compte à créer :
#     ./partager.sh
#
# Ce que ça fait, tout seul :
#   1. lance ton serveur (seulement sur ce Mac) ;
#   2. ouvre un lien public en https grâce à « cloudflared » (gratuit, sans compte Cloudflare) ;
#   3. te donne l'adresse à envoyer à ton ami + un code pour qu'il crée son compte ;
#   4. prévient l'appli qu'un serveur STUN public peut aider les appels à traverser les box.
#
# Le lien change à chaque fois et s'arrête quand tu fais Ctrl+C.
# Les données restent les mêmes (dossier serveur/donnees) : tes comptes et tes messages sont conservés.
set -uo pipefail
cd "$(dirname "$0")"

PORT="${CONCORD_PORT:-8443}"
SERVEUR="serveur/target/release/concord-serveur"

# ───────────── Vérifications ─────────────
# Le serveur se compile tout seul s'il manque ou s'il est plus ancien que son code (pas besoin d'aller dans serveur/).
source_plus_recente=""
if [[ -x "$SERVEUR" ]] && [[ -n "$(find serveur/src serveur/Cargo.toml protocole/src protocole/Cargo.toml -newer "$SERVEUR" -type f 2>/dev/null | head -n 1)" ]]; then
  source_plus_recente=1
fi
if [[ ! -x "$SERVEUR" || -n "$source_plus_recente" ]]; then
  echo "Je compile le serveur (quelques minutes la première fois, puis c'est rapide)…"
  if ! cargo build --release --manifest-path serveur/Cargo.toml; then
    echo "La compilation du serveur a échoué : copie les dernières lignes ci-dessus et envoie-les moi."
    exit 1
  fi
fi
if ! command -v cloudflared >/dev/null 2>&1; then
  echo "Il manque « cloudflared » (l'outil gratuit de Cloudflare qui ouvre le lien, sans compte)."
  echo "Installe-le avec :"
  echo "    brew install cloudflared"
  echo "(Si « brew » n'existe pas sur ton Mac : https://github.com/cloudflare/cloudflared/releases)"
  exit 1
fi
if command -v lsof >/dev/null 2>&1 && lsof -nP -iTCP:"$PORT" -sTCP:LISTEN >/dev/null 2>&1; then
  echo "Un serveur tourne déjà sur le port $PORT (peut-être dans un autre onglet du terminal)."
  echo "Arrête-le avec Ctrl+C dans cet onglet, puis relance ./partager.sh"
  exit 1
fi

tmp=$(mktemp -d "${TMPDIR:-/tmp}/concord-partage.XXXXXX")
pid_serveur=""
pid_tunnel=""
actif=""
arret() {
  trap - INT TERM EXIT
  # On n'arrête que ce que ce script a lancé.
  [[ -n "$pid_tunnel" ]] && kill "$pid_tunnel" 2>/dev/null
  [[ -n "$pid_serveur" ]] && kill "$pid_serveur" 2>/dev/null
  [[ -n "$pid_tunnel" ]] && wait "$pid_tunnel" 2>/dev/null
  [[ -n "$pid_serveur" ]] && wait "$pid_serveur" 2>/dev/null
  rm -rf "$tmp"
  if [[ -n "$actif" ]]; then
    echo
    echo "Partage arrêté : le lien ne marche plus."
  fi
}
trap 'arret; exit 0' INT TERM
trap arret EXIT

# ───────────── 1. Le serveur ─────────────
# CONCORD_PROXY=1 : le serveur n'écoute que sur ce Mac, seul le tunnel lui parle, donc l'adresse
# de chaque visiteur est lue dans l'en-tête que le tunnel ajoute (sinon tout le monde aurait « la même » adresse).
# CONCORD_STUN : serveur public de Cloudflare, utile pour les appels entre deux réseaux différents.
# Pour ne pas en utiliser : CONCORD_STUN="" ./partager.sh
(
  cd serveur &&
  CONCORD_ECOUTE="127.0.0.1:$PORT" \
  CONCORD_PROXY=1 \
  CONCORD_STUN="${CONCORD_STUN-stun:stun.cloudflare.com:3478}" \
  exec "./target/release/concord-serveur"
) >"$tmp/serveur.log" 2>&1 &
pid_serveur=$!

pret=""
for _ in $(seq 1 30); do
  if curl -fsS -o /dev/null "http://127.0.0.1:$PORT/api/v1/info" 2>/dev/null; then pret=1; break; fi
  kill -0 "$pid_serveur" 2>/dev/null || break
  sleep 0.5
done
if [[ -z "$pret" ]]; then
  echo "Le serveur n'a pas démarré. Voici ce qu'il dit :"
  echo "────────────────────────────────────────"
  tail -n 15 "$tmp/serveur.log"
  echo "────────────────────────────────────────"
  exit 1
fi

# ───────────── 2. Le lien public ─────────────
cloudflared tunnel --url "http://127.0.0.1:$PORT" >"$tmp/tunnel.log" 2>&1 &
pid_tunnel=$!

lien=""
for _ in $(seq 1 60); do
  lien=$(grep -o 'https://[-a-z0-9]*\.trycloudflare\.com' "$tmp/tunnel.log" 2>/dev/null | head -n 1)
  [[ -n "$lien" ]] && break
  kill -0 "$pid_tunnel" 2>/dev/null || break
  sleep 0.5
done
if [[ -z "$lien" ]]; then
  echo "Je n'ai pas réussi à ouvrir le lien public. Voici ce que dit cloudflared :"
  echo "────────────────────────────────────────"
  tail -n 15 "$tmp/tunnel.log"
  echo "────────────────────────────────────────"
  echo "(Vérifie ta connexion Internet. Si un fichier ~/.cloudflared/config.yml existe, renomme-le le temps de l'essai.)"
  exit 1
fi

# ───────────── 3. Un code pour ton ami ─────────────
code=$(cd serveur && "./target/release/concord-serveur" invitation 2>/dev/null | sed 's/.*: //')
premier=""
curl -fsS "http://127.0.0.1:$PORT/api/v1/info" 2>/dev/null | grep -q '"premier_demarrage":true' && premier=1

echo
echo "════════════════════════════════════════════════════════════════"
echo "  Concord est partagé."
echo
echo "  Adresse du serveur :   $lien"
if [[ -n "$premier" ]]; then
  echo "  Code d'invitation :    $code"
  echo
  echo "  Aucun compte n'existe encore : ce code est pour TOI."
  echo "  Crée d'abord ton compte (tu seras le propriétaire du serveur) avec"
  echo "  l'adresse http://127.0.0.1:$PORT ou celle ci-dessus."
  echo "  Pour ton ami, relance ensuite ./partager.sh : il donnera un nouveau code."
else
  echo "  Code pour ton ami :    $code     (il ne marche qu'une fois, pendant 24 h)"
  echo
  echo "  Ton ami : installe Concord, mets cette adresse, « Créer un compte »,"
  echo "  entre le code. Ensuite invite-le dans ta communauté (menu de la"
  echo "  communauté → « Inviter des personnes ») pour qu'il apparaisse dans la"
  echo "  liste des membres : clique sur son nom pour l'appeler."
fi
echo
echo "  Toi, tu peux continuer avec http://127.0.0.1:$PORT (ou avec le lien)."
echo "  Appels : un serveur STUN public aide à relier vos deux réseaux. Sur certains"
echo "  réseaux (4G, entreprise), il faudrait en plus un serveur TURN : l'appel peut échouer."
echo "  Ce lien est public : seules les personnes qui ont un code peuvent créer un compte,"
echo "  mais arrête le partage (Ctrl+C) dès que tu as fini."
if [[ -z "${CONCORD_RESPONSABLE:-}" || -z "${CONCORD_CONTACT:-}" ]]; then
  echo
  echo "  Astuce : pour que la politique de confidentialité montre ton nom, lance :"
  echo "    CONCORD_RESPONSABLE=\"Ton nom\" CONCORD_CONTACT=\"ton@email.fr\" ./partager.sh"
fi
echo
echo "  Laisse cette fenêtre ouverte. Ctrl+C pour arrêter le partage."
echo "════════════════════════════════════════════════════════════════"

# ───────────── 4. On attend ─────────────
actif=1
while kill -0 "$pid_serveur" 2>/dev/null && kill -0 "$pid_tunnel" 2>/dev/null; do
  sleep 2
done
echo
if ! kill -0 "$pid_serveur" 2>/dev/null; then
  echo "Le serveur s'est arrêté. Ses dernières lignes :"
  tail -n 10 "$tmp/serveur.log"
else
  echo "Le lien public s'est coupé. Dernières lignes de cloudflared :"
  tail -n 10 "$tmp/tunnel.log"
fi
echo "Relance ./partager.sh pour obtenir un nouveau lien."
exit 1
