> **Exemple** : voici le texte que le serveur montre à tes utilisateurs (inscription, puis *Réglages → Mes données*), avec les réglages par défaut.
> Il est **généré par le serveur** d'après ta configuration (ton nom et ton contact viennent de `CONCORD_RESPONSABLE` et `CONCORD_CONTACT`, les durées de `CONCORD_CONSERVATION_*`, les serveurs d'appel de `CONCORD_STUN` / `CONCORD_TURN`).
> Ne le recopie pas ailleurs : relis‑le depuis ton propre serveur, c'est lui qui fait foi.

---

# Politique de confidentialité

Version 2.

## 1. Qui est responsable de tes données ?

Ce serveur est géré par **la personne qui gère ce serveur** (elle n'a pas encore indiqué son nom : demande-le-lui avant de t'inscrire), joignable via le moyen que cette personne t'a donné (aucun contact n'est encore renseigné sur le serveur). C'est cette personne qui décide pourquoi et comment tes données sont utilisées : le RGPD l'appelle le « responsable de traitement ». Concord est un logiciel : ses auteurs n'ont accès à aucune donnée de ce serveur.

## 2. Ce qui est enregistré, pourquoi, et combien de temps

| Donnée | Pourquoi | Combien de temps |
|---|---|---|
| Ton pseudo et la date de création du compte | Te reconnaître | Jusqu'à la suppression de ton compte |
| Ton mot de passe, **jamais en clair** : seulement une empreinte Argon2id | Te connecter | Jusqu'à la suppression de ton compte |
| Ton statut, ton texte de statut, ton « à propos » (facultatifs) | Que les autres te reconnaissent | Jusqu'à ce que tu les effaces |
| Ta photo de profil, ta bannière et ta couleur de profil (facultatives). Les images sont nettoyées de leurs métadonnées (position GPS, appareil…) dans l'application avant l'envoi, puis chiffrées sur le disque du serveur | Que les autres te reconnaissent | Jusqu'à ce que tu les retires ou que tu supprimes ton compte |
| Tes contacts, tes demandes de contact et les invitations à une communauté qu'on t'adresse | Te permettre d'écrire à des personnes et de rejoindre des communautés | Contacts : jusqu'à ce que l'un de vous les retire. Demandes et invitations non traitées : 30 jours |
| Les bots que tu crées ou importes dans une communauté (nom, description, date, empreinte de leur manifeste, qui a demandé et décidé) | Faire fonctionner ces comptes automatiques, et garder la trace de qui les a autorisés | Jusqu'à ce que tu ou un administrateur les supprimiez ; demandes d'import : 180 jours après la décision |
| Tes votes aux sondages, tes réponses « j'y vais » aux événements, les rappels que tu demandes, les messages de salon que tu programmes, les emojis que tu ajoutes à une communauté | Faire fonctionner ces fonctions | Votes : tant que le sondage existe. Événements : 90 jours après leur fin. Messages programmés : effacés une fois envoyés. Emojis : jusqu'à ce que tu ou un administrateur les retiriez |
| Tes messages dans les salons, tes réactions, tes fichiers | Faire fonctionner les discussions | Jusqu'à ce que toi ou un modérateur les supprimiez, ou que la communauté soit supprimée |
| Tes messages privés (y compris fichiers, images et messages vocaux), chiffrés de bout en bout : le serveur ne garde que des données illisibles | Les livrer à ton correspondant | Effacés du serveur dès que l'appareil destinataire les a reçus, et au plus tard après 90 jours |
| Les clés **publiques** de tes appareils | Permettre le chiffrement des messages privés | Tant que l'appareil est enregistré |
| Tes sessions : nom de l'appareil, dates, empreinte du jeton | Te garder connecté | Jusqu'à ta déconnexion, ou 30 jours sans t'en servir |
| Le journal de modération d'une communauté : qui a fait quoi (rôles, exclusions, suppressions de messages…) | Sécurité et modération | 365 jours |
| Les signalements de messages | Traiter les abus | Jusqu'à 90 jours après leur traitement |
| L'empreinte de ton code de secours | Récupérer ton compte si tu oublies ton mot de passe | Jusqu'à ce que tu en fasses un autre ou que tu supprimes ton compte |
| La date à laquelle tu as accepté cette politique et confirmé ton âge | Prouver que tu en as été informé | Jusqu'à la suppression de ton compte |
| Ton adresse IP | Freiner les abus (essais de mots de passe, envois en rafale) | Seulement dans la mémoire du serveur, au plus une heure. Elle n'est **jamais** écrite sur le disque ni dans les journaux de Concord |

Si le responsable met un relais web (proxy) devant le serveur, ce relais peut garder des journaux d'adresses IP selon ses propres réglages : demande-lui lesquels.

## 3. Sur quoi repose chaque usage

- Gérer ton compte et tes discussions : c'est le service que tu demandes (article 6.1.b du RGPD).
- Freiner les abus, modérer, sécuriser le serveur : c'est l'intérêt légitime du responsable et de la communauté (article 6.1.f).
- Garder la preuve de ton acceptation et de ton âge : obligation de pouvoir démontrer l'information donnée (article 6.1.c et 7.1).

Il n'y a **aucune publicité**, aucun pisteur, aucun cookie, aucune analyse de ton usage, aucune revente de données et aucune décision automatique qui te concerne.

## 4. Qui voit quoi

- Les membres d'une communauté voient ton pseudo, ton statut, ton surnom, ta photo de profil, ta bannière, ta couleur et tes messages dans cette communauté. Tes contacts voient ton profil même sans communauté en commun.
- **La communauté officielle** (si le responsable en a activé une) accueille automatiquement chaque nouveau compte : ses membres voient donc ton profil, mais **cela ne leur donne pas le droit de t'écrire en privé ni de t'appeler** : il faut pour cela être contacts, ou partager une autre communauté. Tu peux la quitter quand tu veux.
- N'importe qui connaissant ton pseudo **exact** (3 lettres au moins) peut te retrouver et t'envoyer une demande de contact ; il ne voit alors que ton pseudo, ni ta photo ni ton « à propos ». Tu peux refuser la demande ou bloquer la personne.
- Les **bots** d'une communauté sont des comptes automatiques créés par ses administrateurs : ils lisent et écrivent comme un membre, selon les droits qu'on leur donne, mais ne peuvent ni t'écrire en privé ni t'appeler.
- Les messages des salons sont chiffrés sur le disque du serveur, mais le serveur doit pouvoir les lire pour fonctionner (historique, recherche, modération) : **le responsable du serveur peut donc techniquement les lire**. Seuls les messages privés sont chiffrés de bout en bout : personne d'autre que toi et ton correspondant ne peut les lire, pas même le responsable.
- Les fichiers envoyés dans un salon sont soumis à la même règle que les messages du salon.
- Ce qui reste **sur ton appareil seulement** (brouillons, messages en attente d'envoi sans réseau, messages privés programmés, verrou de l'appli) n'est jamais envoyé au serveur. Si tu **enregistres un appel**, l'autre personne doit d'abord dire oui, un bandeau rouge reste affiché pendant ce temps chez vous deux, et le fichier reste sur l'appareil de celui qui enregistre. Si tu **exportes une conversation privée**, le fichier texte obtenu n'est pas chiffré : range-le avec soin.
- Personne d'autre n'a accès à tes données. Elles ne sont ni vendues ni transmises.

## 5. Ce qui sort de ce serveur

- **Mises à jour** : l'application demande à GitHub s'il existe une nouvelle version. GitHub (États-Unis) reçoit alors ton adresse IP, comme pour toute visite d'un site. Rien d'autre n'est envoyé.
- **Appels** : Aucun serveur d'aide à la connexion n'est configuré : les appels se font en direct entre les appareils, et peuvent ne pas aboutir derrière certaines box.
- Le serveur lui-même n'envoie aucune donnée à un tiers.

## 6. Tes droits et comment les exercer

- **Savoir ce que le serveur sait de toi, et l'emporter** : dans l'application, *Réglages → Mes données → Télécharger mes données*. Tu reçois un dossier lisible (format JSON) avec ton profil, tes communautés, tes messages, tes sessions, tes signalements… et tes messages privés gardés sur ton appareil.
- **Corriger** : *Réglages → Mon compte → Modifier mon profil* pour ton pseudo, ton statut et ton « à propos ».
- **Effacer** : *Réglages → Mes données → Supprimer mon compte*. C'est immédiat et définitif : ton compte, tes sessions, tes clés, tes réactions et tes messages privés en attente sont effacés. Tu choisis si tes messages de salon sont effacés ou gardés sans ton nom. Si tu possèdes une communauté, transfère-la ou supprime-la d'abord.
- **T'opposer ou limiter un usage, retirer ton accord** : écris à le moyen que cette personne t'a donné (aucun contact n'est encore renseigné sur le serveur). Retirer ton accord revient à supprimer ton compte.
- Une réponse t'est donnée sous un mois au plus.
- Si tu estimes que tes droits ne sont pas respectés, tu peux te plaindre auprès de la CNIL (cnil.fr), l'autorité de protection des données française.

Si le responsable fait des sauvegardes du serveur, les données que tu as supprimées restent dans ces copies jusqu'à leur remplacement (les plus anciennes sont détruites au fil du temps). Elles ne sont jamais remises en service sans réappliquer les suppressions demandées.

## 7. Sécurité

Mots de passe protégés par Argon2id, messages et fichiers des salons chiffrés sur le disque, messages privés chiffrés de bout en bout, connexions chiffrées (TLS) quand le serveur est publié, limites contre les essais répétés, base de données protégée contre les injections. En cas de violation de données susceptible de te nuire, le responsable te prévient et prévient la CNIL dans les 72 heures, comme la loi l'exige.

## 8. Mineurs

Il faut avoir au moins **15 ans** pour créer un compte, âge de consentement numérique en France. Si tu penses qu'un compte appartient à une personne plus jeune, écris à le moyen que cette personne t'a donné (aucun contact n'est encore renseigné sur le serveur) : il sera supprimé.

## 9. Changements

Quand cette politique change de façon importante, son numéro de version augmente et l'application te la montre de nouveau pour que tu l'acceptes avant de continuer.
