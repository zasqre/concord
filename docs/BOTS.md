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

## Ce qui n'existe pas (encore)

Pas de commandes à barre oblique ni de boutons de messages (`/commande`), pas de webhooks entrants, pas de bibliothèque officielle. Le bot lit les événements et appelle l'API ; c'est volontairement simple. Ces idées sont dans `docs/IDEES.md`.
