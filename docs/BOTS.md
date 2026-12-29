# Bots Concord

Un bot est un **compte automatique rattaché à une seule communauté**. Il se comporte comme un membre : il lit et écrit dans les salons, réagit aux messages, et ce qu'il peut faire dépend de ses **rôles**, salon par salon. Il utilise exactement les mêmes routes que l'application — il n'y a pas d'API « spéciale bot », donc rien de plus à apprendre ni à protéger.

## Ce qu'un bot ne peut pas faire

- écrire en privé, appeler, ou entrer dans un salon vocal ;
- créer une communauté ou en rejoindre une autre que la sienne ;
- se connecter avec un mot de passe (il n'en a pas : seul son jeton fonctionne) ;
- agir dans un salon dont les droits ne le laissent pas entrer.

Il ne peut pas non plus se donner des droits à lui-même : un rôle ne se modifie que par une personne qui gère les rôles, et seulement en dessous de son propre rang.

## Créer un bot

Réglages de la communauté → **Bots** → *Nouveau bot* (il faut le droit « Gérer les bots »).

1. Donne-lui un nom. C'est un pseudo : 3 à 32 caractères, lettres sans accent, chiffres, `_`, `-` et `.`.
2. Concord affiche son **jeton une seule fois**. Copie-le tout de suite.
3. Le bot arrive avec les droits du rôle « tout le monde ». Pour lui en donner d'autres, ajoute-lui un rôle (bouton « Rôles » sur sa ligne).

Un jeton perdu ne se retrouve pas : crée-en un nouveau (bouton « Nouveau jeton »). L'ancien cesse de fonctionner immédiatement et la connexion en direct du bot est coupée. Supprimer le bot invalide aussi son jeton ; ses anciens messages restent.

À la différence d'une session de personne, le jeton d'un bot **n'expire pas** (il tourne sur une machine sans personne devant). Traite-le comme un mot de passe : jamais dans un dépôt public, jamais dans un message, de préférence dans une variable d'environnement.

## Parler à l'API

Toutes les routes sont sous `/api/v1`. Le jeton va dans l'en-tête :

```
Authorization: Bearer <jeton>
```

Envoyer un message dans un salon :

```bash
curl -X POST "https://mon-serveur/api/v1/salons/<id-du-salon>/messages" \
  -H "Authorization: Bearer $JETON" \
  -H "Content-Type: application/json" \
  -d '{"texte": "Bonjour, je suis un bot."}'
```

Les identifiants de salons s'obtiennent avec `GET /api/v1/communautes/<id>` (le détail contient les salons). Les corps de requête sont stricts : un champ inconnu est refusé. Quelques routes utiles :

| Action | Route |
| --- | --- |
| Lire l'historique d'un salon | `GET /salons/{id}/messages` |
| Envoyer un message | `POST /salons/{id}/messages` (`texte`, `reponse_a`, `fil_de`…) |
| Répondre dans un fil | `POST /salons/{id}/messages` avec `fil_de` |
| Modifier / supprimer son message | `PATCH` / `DELETE /messages/{id}` |
| Réagir / retirer sa réaction | `PUT` / `DELETE /messages/{id}/reactions/{emoji}` |
| Joindre un fichier | `POST /salons/{id}/fichiers`, puis son `id` dans `fichiers` du message |

Les messages font 4000 caractères au plus, avec 4 fichiers par message. Les limites de débit sont les mêmes que pour une personne : au-delà, le serveur répond `429` (`trop_de_requetes`) en indiquant dans combien de secondes réessayer — le bot doit patienter, pas insister.

## Recevoir les événements en direct

Ouvre un WebSocket sur `/api/v1/ws`. Le jeton ne se met **jamais dans l'adresse** : envoie-le dans le tout premier message, dans les 10 secondes :

```json
{"t": "auth", "d": {"jeton": "<jeton>"}}
```

Le serveur répond `{"t": "pret", ...}`, puis envoie les événements des salons que le bot peut voir (`message_cree`, `message_modifie`, `message_supprime`, `reaction_maj`…). Envoie un `{"t": "ping"}` régulièrement (le délai est dans `battement_s`) et reconnecte-toi avec une attente croissante si la connexion tombe.

Un bot reçoit aussi ses propres messages : ignore ceux dont `auteur_id` est le sien, sinon il se répond à l'infini.

## Bonnes pratiques

- **Droits minimaux** : un bot de météo n'a besoin que de « Envoyer des messages » dans un salon. Retire-lui tout le reste.
- **Un bot par usage**, pour pouvoir couper l'un sans toucher aux autres.
- **Ne jamais exécuter** ce qu'un message demande sans le valider : n'importe quel membre peut écrire à un bot.
- **Journal** : la création, la suppression et le changement de jeton d'un bot sont inscrits dans le journal de la communauté.
- **Données personnelles** : si le bot garde des messages ou des pseudos, c'est un traitement de données. La personne qui l'installe en est responsable ; voir `docs/RGPD.md`.

## Importer un bot (avec vérification)

Un bot qu'on n'a pas écrit soi-même s'**importe** : on ne lui fait jamais confiance sur parole. Le chemin est toujours le même.

1. **Un manifeste** : un petit fichier JSON (8 Ko au plus) qui décrit le bot. Rien n'est téléchargé ni exécuté par le serveur : un manifeste n'est que du texte, qu'il analyse.
2. **Une analyse automatique** du serveur, qui donne un niveau de risque (*faible*, *moyen*, *élevé* ou *refusé*) et une liste de remarques (*info*, *attention*, *danger*, *bloquant*).
3. **Une personne** lit le rapport et approuve, en choisissant les droits qu'elle accepte. Elle peut refuser.
4. Le bot n'a **jamais plus que ce plafond de droits**, et ne peut écrire de liens que vers les sites qu'il a déclarés. La personne peut le **suspendre** à tout moment (sa connexion est coupée aussitôt) puis le réactiver.

Réglages de la communauté → **Bots** → *Importer un bot* : coller le manifeste, ou donner un lien `https://…` (Concord le télécharge **depuis ton ordinateur**, pas depuis le serveur, avec les mêmes garde-fous que l'analyse : https seulement, nom de domaine véritable, pas de réseau privé, 3 redirections et 10 secondes au plus).

### Le manifeste

```json
{
  "schema": "concord-bot/1",
  "nom": "meteo",
  "description": "Donne la météo à la demande.",
  "auteur": "Camille",
  "version": "1.2.0",
  "page": "https://exemple.fr/meteo",
  "confidentialite": "https://exemple.fr/meteo/vie-privee",
  "droits": ["VOIR_SALON", "LIRE_HISTORIQUE", "ENVOYER_MESSAGES"],
  "hotes": ["api.meteo-exemple.fr"],
  "commandes": [{ "nom": "meteo", "description": "La météo d'une ville" }]
}
```

Les champs inconnus sont refusés. `schema`, `nom`, `auteur` et `version` sont obligatoires. Au plus 5 `hotes` (les sites que le bot contacte ou vers lesquels il écrit des liens) et 20 `commandes`. Une `confidentialite` est demandée dès que le bot parle à un site extérieur.

### Ce que l'analyse refuse ou signale

- **Refusé (bloquant)** : format inconnu ; nom invalide, déjà pris, ou qui imite l'équipe (« Admin », « Support », « 4dm1n »… même écrit avec des chiffres à la place des lettres) ; adresse qui n'est pas en `https`, qui contient un identifiant, une adresse IP, un réseau privé (`.local`, `.lan`, `localhost`…), un nom en `xn--` (lettres qui en imitent d'autres), ou un **raccourcisseur** (`bit.ly`…) qui cache la vraie destination ; manifeste interdit par la personne qui gère le serveur.
- **Danger** : droits de modération (supprimer des messages, exclure, bannir, mettre en sourdine : seul un administrateur peut les accorder à un bot) ; mots d'hameçonnage dans le nom ou la description (« mot de passe », « carte bancaire », « giveaway »…).
- **Jamais accordés à un bot importé**, quoi que dise le manifeste : administrateur, gérer les rôles, la communauté, les bots, les salons, voir le journal, créer des invitations.
- **Ignorés** (sans sens pour un programme) : voix, vidéo, partage d'écran, surnom.
- Un bot qui écrit est limité à 30 messages par minute, et ses liens ne peuvent mener qu'aux sites qu'il a déclarés.

### Les listes de la personne qui gère le serveur

Le propriétaire du serveur (le premier compte) tient deux listes, par **empreinte** du manifeste (un calcul qui change si une seule lettre change) :

- **Vérifiés** : un manifeste lu et approuvé ; l'analyse le signale comme tel. Changer le moindre caractère annule la vérification.
- **Interdits** : le manifeste ne peut plus être importé, et les bots déjà créés avec lui sont **suspendus partout**.

### Bots intégrés : « Bienvenue » et « Rappels »

Deux bots n'ont rien à importer : ils sont écrits dans le serveur lui-même, n'ont pas de jeton et ne peuvent faire que ce qu'ils font.

- **Bienvenue** : écrit un petit message dans un salon quand quelqu'un rejoint (`{pseudo}` est remplacé par son nom).
- **Rappels** : `/rappel 10m boire de l'eau` dans un salon ; le bot confirme, puis rappelle au bon moment (de 1 minute à 30 jours, 20 rappels par personne).

## Ce qui n'existe pas (encore)

Pas de commandes à barre oblique ni de boutons de messages (`/commande`), pas de webhooks entrants, pas de bibliothèque officielle. Le bot lit les événements et appelle l'API ; c'est volontairement simple. Ces idées sont dans `docs/IDEES.md`.
