# Concord et le RGPD : le guide du responsable

> **Ce document n'est pas un avis juridique.** C'est un guide pratique, écrit d'après les
> textes et les pages de la CNIL. En cas de doute (surtout si tu fais payer, si tu héberges
> pour une association ou une entreprise, ou si tu as des mineurs de moins de 15 ans), demande
> à la CNIL (cnil.fr) ou à un juriste.

## 1. Es‑tu concerné ?

Dès que **d'autres personnes** créent un compte sur **ton** serveur, tu enregistres des données
sur elles (pseudo, messages…). Tu décides pourquoi et comment : le RGPD t'appelle le
**responsable de traitement**. Concord (le logiciel) et ses auteurs n'ont accès à rien : c'est
toi qui as les données sur ton disque, donc c'est toi qui réponds.

* **Quelques proches, pour des échanges purement personnels** : le RGPD prévoit une exception
  pour les activités « strictement personnelles ou domestiques ». Elle peut s'appliquer, mais
  elle devient fragile dès que des inconnus s'inscrivent, que l'appli est publique ou que tu
  animes une communauté ouverte.
* **Tout le reste** : fais comme si le RGPD s'appliquait. Concord est construit pour que ce soit simple.

Ce que Concord ne collecte **pas** : e‑mail, numéro de téléphone, vrai nom, date de naissance,
localisation, contacts, publicité, pisteurs, cookies, statistiques d'usage.

## 2. Avant d'inviter du monde : la liste à cocher

- [ ] **Dis qui tu es.** Au démarrage du serveur :
      `CONCORD_RESPONSABLE="Ton nom ou celui de ton association"` et
      `CONCORD_CONTACT="une adresse e‑mail que tu lis vraiment"`.
      Sans ça, le serveur affiche un avertissement et la politique dit « demande‑le à la personne
      qui gère ce serveur », ce qui n'est pas acceptable.
- [ ] **Lis la politique de confidentialité** que verront tes utilisateurs
      (*Réglages → Mes données → Lire la politique*, ou [POLITIQUE-EXEMPLE.md](POLITIQUE-EXEMPLE.md)).
      Elle est écrite d'après **tes vrais réglages** (durées, serveurs d'appel). Si elle dit
      quelque chose de faux pour ton installation, ne l'utilise pas : c'est toi qui es engagé.
- [ ] **Adresse en https** (ou Tailscale) : voir GUIDE-SERVEUR.md §3. Sans chiffrement de la connexion, les
      pseudos et les messages passent en clair sur le réseau.
- [ ] **Garde `CONCORD_INSCRIPTION=invitation`** (le défaut) tant que tu ne surveilles pas ton serveur.
- [ ] **Sauvegardes automatiques** (GUIDE-SERVEUR.md §6), avec la clé `cle-serveur.key` gardée **ailleurs**.
- [ ] **Remplis le registre** : [REGISTRE-TRAITEMENTS.md](REGISTRE-TRAITEMENTS.md) (20 minutes).
- [ ] **Lis la procédure en cas de fuite** : [VIOLATION-DE-DONNEES.md](VIOLATION-DE-DONNEES.md), avant d'en avoir besoin.
- [ ] **Surveille la boîte e‑mail de contact** : tu as **un mois** pour répondre à une demande de droit.
- [ ] **Mets à jour** le serveur de temps en temps (`cargo audit`, GUIDE-SERVEUR.md §8).

## 3. Ce que Concord fait pour toi

| Ce que demande le RGPD | Ce que fait Concord | Où le voir |
|---|---|---|
| **Informer** clairement (art. 13) | La politique s'affiche à l'inscription, se relit dans les réglages, et se montre de nouveau si elle change de version | *Mes données*, `GET /confidentialite` |
| **Preuve** de l'information et de l'âge (art. 7, 8) | Case « J'ai au moins 15 ans » et case « J'ai lu la politique » obligatoires ; la date des deux est gardée | table `utilisateurs` |
| **Minimiser** (art. 5.1.c) | Pseudo + empreinte du mot de passe. Pas d'e‑mail, pas de téléphone. L'adresse IP reste en mémoire (au plus 1 h), jamais sur disque | SECURITE.md §1 |
| **Limiter la durée** (art. 5.1.e) | MP non récupérés : 90 jours (réglable). Journal de modération : 365 jours (réglable). Sessions : 30 jours sans usage. Signalements : 90 jours après traitement. Fichiers non attachés : 1 heure | variables `CONCORD_CONSERVATION_*` |
| **Droit d'accès et portabilité** (art. 15, 20) | *Réglages → Mes données → Télécharger mes données* : un dossier JSON lisible, y compris les MP gardés sur l'appareil. Limité à 3 demandes par heure | `GET /moi/export` |
| **Rectification** (art. 16) | *Réglages → Mon compte → Modifier mon profil* | |
| **Effacement** (art. 17) | *Réglages → Mes données → Supprimer mon compte* : immédiat, définitif, **sans trace** (vérifié table par table par un test). La personne choisit d'effacer ou d'anonymiser ses messages | test `api_rgpd` |
| **Sécurité** (art. 32) | Argon2id, chiffrement des salons au repos, MP de bout en bout, TLS, limites anti‑abus, base protégée contre les injections SQL | SECURITE.md |
| **Violation** (art. 33‑34) | Commande pour couper toutes les sessions, procédure écrite | VIOLATION-DE-DONNEES.md |
| **Mineurs** (art. 8) | Âge minimum 15 ans (âge du consentement numérique en France) | |
| **Signalement d'abus et modération** | Bouton « Signaler », règles de communauté à accepter, journal de modération limité dans le temps | |

## 4. Ce qui reste à ta charge

Aucun logiciel ne peut le faire à ta place :

1. **Répondre aux demandes** (§5). Une demande qui ne passe pas par l'application (la personne a perdu son accès) arrive dans ta boîte e‑mail.
2. **Les sauvegardes.** Une sauvegarde garde ce qui a été supprimé après sa date, jusqu'à son remplacement (14 jours avec les réglages du guide). C'est accepté par la CNIL à condition que :
   * la durée soit courte et écrite dans la politique (c'est fait : « jusqu'à leur remplacement ») ;
   * **si tu restaures une sauvegarde**, tu relances les suppressions déjà demandées : `concord-serveur reappliquer-suppressions`. Sans ça, un compte supprimé *reviendrait*, et ce serait une faute.
3. **Le registre** et la **procédure de fuite** : à remplir et à garder à jour.
4. **Les prestataires.** Si tu héberges chez quelqu'un (VPS, Raspberry chez un ami…), cette personne ou cette entreprise est ton **sous‑traitant**. Pour un hébergeur commercial, accepte son contrat de sous‑traitance (il en propose toujours un) et note‑le au registre.
5. **Les transferts hors Union européenne.** Concord n'en fait qu'un : la vérification des mises à jour auprès de GitHub (États‑Unis) envoie l'adresse IP de la personne. C'est écrit dans la politique. Si tu utilises un relais d'appel (TURN), vérifie où il se trouve.
6. **Les contenus illicites.** Tu n'es pas obligé de surveiller, mais si on te signale un contenu manifestement illégal (appel à la haine, images d'enfants…), tu dois le retirer rapidement : supprime le message, garde la preuve si la police la demande, et signale sur internet-signalement.gouv.fr (plateforme officielle française). Les signalements arrivent dans l'onglet « Signalements » de la communauté.
7. **Une analyse d'impact (AIPD)** n'est en principe pas obligatoire pour une petite messagerie sans données sensibles ni surveillance à grande échelle. Mais si tu ouvres à des milliers de personnes ou que tu gardes des données de santé, cherche « analyse d'impact (AIPD) » sur cnil.fr.

## 5. Répondre à une demande, étape par étape

**Règle d'or : ne donne jamais accès à un compte, ni aucune donnée d'un compte, sur la simple demande d'une personne qui dit en être propriétaire.** Tu ne peux pas vérifier. Quelqu'un qui connaît le pseudo n'est pas forcément la personne.

| Demande | Ce que tu fais | Délai |
|---|---|---|
| **« Qu'avez‑vous sur moi ? »** | Renvoie la personne vers *Mes données → Télécharger mes données* (elle est connectée : l'identité est prouvée). | Un mois |
| **« Corrigez ça »** | *Modifier mon profil*. Pour un pseudo : la personne le change elle‑même. | Un mois |
| **« Supprimez mon compte »** (elle a accès) | *Supprimer mon compte*, tout de suite. | Un mois |
| **« Supprimez mon compte »** (elle a tout perdu : mot de passe et code de secours) | Demande‑lui de te prouver qui elle est **par un autre canal** (par exemple un message depuis le compte e‑mail ou le téléphone que tu connais déjà, ou en personne). Quand tu es sûr : `concord-serveur supprimer-compte son_pseudo --oui` (ajoute `--garder-messages` si elle veut garder ses messages sans son nom). Réponds‑lui par écrit que c'est fait. | Un mois |
| **« Je m'oppose / je retire mon accord »** | Retirer son accord revient à supprimer le compte. | Un mois |
| **Un parent écrit : « mon enfant a moins de 15 ans »** | Demande le pseudo, vérifie par un autre canal que c'est bien le parent, puis supprime le compte comme ci‑dessus. | Sans attendre |
| **« Je pense que quelqu'un d'autre utilise mon compte »** | Si la personne a encore son mot de passe : *Réglages → Mon compte → Mot de passe* (changer le mot de passe déconnecte tous les autres appareils), puis un nouveau code de secours dans *Réglages → Mes données*. | Tout de suite |
| **Demande d'une autorité (police, justice)** | N'envoie rien sans une réquisition écrite. Tu ne peux de toute façon donner que ce qui est lisible côté serveur : jamais les MP, jamais les mots de passe. Note la demande dans le registre des demandes. | Selon la demande |

Garde une trace courte de chaque demande (date, nature, réponse, date de réponse) : un simple tableau suffit. **Ne garde pas** plus de données qu'il n'en faut pour prouver que tu as répondu.

La CNIL peut te demander de prouver que tu réponds dans le mois. Si tu as besoin d'un mois de plus (demande très complexe), tu dois le dire à la personne **dans le premier mois**.

## 6. Limites honnêtes

* Les messages de **salon** sont lisibles par toi (le serveur doit les lire pour fonctionner). La politique le dit. Les MP, non.
* **Le code de secours** rend l'accès au *serveur*, pas l'historique des MP : celui‑ci n'existe que sur les appareils. Un nouvel appareil ne verra pas les anciens MP.
* Un administrateur qui copie le dossier `donnees/` **et** `cle-serveur.key` peut tout lire dans les salons. Garde la clé hors de portée et ne donne pas l'accès au serveur à n'importe qui.
* Les sauvegardes et le journal du système d'exploitation (par exemple les journaux de ton relais web) sont **en dehors** de Concord : c'est à toi de les limiter.
* Windows : la version Windows n'a pas été testée sur une vraie machine Windows (elle compile et passe les tests de logique, mais pas les tests de fenêtre).

## 7. Ressources officielles

* CNIL, « Notifier une violation de données personnelles » : https://www.cnil.fr/fr/notifier-une-violation-de-donnees-personnelles
* CNIL, « Le registre des activités de traitement » (avec un modèle à télécharger) : https://www.cnil.fr/fr/RGPD-le-registre-des-activites-de-traitement
* CNIL : cnil.fr, rubrique « Plaintes » (là où tes utilisateurs peuvent se plaindre de toi s'ils estiment que leurs droits ne sont pas respectés)
