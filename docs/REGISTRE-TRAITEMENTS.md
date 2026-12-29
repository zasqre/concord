# Registre des activités de traitement de Concord

> Modèle à **copier, remplir et garder à jour**. L'article 30 du RGPD demande à tout responsable de
> traitement de tenir un registre écrit ; la CNIL précise qu'il concerne les organismes de toute
> taille dès qu'ils traitent des données personnelles de façon régulière, et qu'un service de
> messagerie permanent n'est pas un traitement « occasionnel ».
> La CNIL propose aussi un modèle à télécharger (cnil.fr, « Le registre des activités de traitement »).
> Ce registre est un document **interne** : tu ne le publies pas, mais tu dois pouvoir le montrer
> à la CNIL si elle le demande.
>
> Ce n'est pas un avis juridique. Remplace tout ce qui est entre [crochets].

## Partie 1 : le responsable

| | |
|---|---|
| Nom (personne ou organisme) | [ton nom ou celui de ton association] |
| Adresse postale | [ton adresse] |
| Contact pour les demandes | [l'adresse e‑mail mise dans `CONCORD_CONTACT`] |
| Délégué à la protection des données (DPO) | [aucun : non obligatoire pour ce type de service à petite échelle] |
| Logiciel | Concord (serveur), version [numéro : `concord-serveur version`] |
| Hébergement | [chez toi / nom de l'hébergeur et pays] |
| Date de création du registre | [JJ/MM/AAAA] |
| Dernière mise à jour | [JJ/MM/AAAA] |

## Partie 2 : les traitements

### Traitement 1 : Comptes et messagerie

| Rubrique | Contenu |
|---|---|
| **Finalité** | Permettre à des personnes de créer un compte et d'échanger par messages, fichiers et appels dans des communautés, et par messages privés |
| **Base légale** | Exécution du service demandé par la personne (RGPD art. 6.1.b) |
| **Personnes concernées** | Les personnes qui créent un compte (de 15 ans et plus) |
| **Données** | Pseudo ; empreinte Argon2id du mot de passe ; empreinte du code de secours ; date de création ; statut, texte de statut et « à propos » (facultatifs) ; photo de profil, bannière et couleur (facultatives, chiffrées sur le disque) ; surnom par communauté ; rôles ; contacts, demandes de contact et invitations adressées ; bots créés dans une communauté (nom, description) et demandes d'import de bots (empreinte du manifeste, risque, qui a demandé et décidé) ; votes aux sondages ; messages de salon programmés en attente ; réponses « j'y vais » aux événements ; rappels demandés au bot « Rappels » ; emojis personnalisés envoyés par les membres ; messages de salons, réactions, fichiers ; clés **publiques** des appareils ; messages privés **chiffrés** en attente de livraison et fichiers / messages vocaux privés **chiffrés de bout en bout** (illisibles pour le serveur, gardés au plus la durée de conservation des messages privés) ; sessions (nom d'appareil, dates, empreinte du jeton) |
| **Caractère obligatoire** | Le pseudo et le mot de passe sont nécessaires pour avoir un compte. Tout le reste est facultatif ou produit par l'usage |
| **Données sensibles (art. 9)** | Aucune n'est demandée. Les personnes peuvent en écrire dans leurs messages : c'est pourquoi les salons sont chiffrés sur le disque et les MP de bout en bout |
| **Destinataires** | Les membres des communautés (pseudo, statut, photo, bannière, messages de la communauté) ; les contacts (profil complet) ; [ton hébergeur, s'il y en a un : sous‑traitant]. Personne d'autre |
| **Transferts hors UE** | Aucun côté serveur |
| **Durées de conservation** | Compte : jusqu'à suppression par la personne. MP non livrés : au plus [90] jours (`CONCORD_CONSERVATION_MP_JOURS`). Sessions : [30] jours sans usage. Fichiers non attachés : 1 heure. Demandes de contact et invitations non traitées : 30 jours. Événements : 90 jours après leur fin. Demandes d'import de bots : 180 jours après la décision. Messages programmés : effacés dès qu'ils sont partis. Sondages : tant que le message du sondage existe. Photos et bannières : jusqu'à ce que la personne les retire |
| **Sécurité** | Voir SECURITE.md : Argon2id, chiffrement XChaCha20‑Poly1305 des salons et fichiers sur le disque, MP de bout en bout (Olm), TLS en ligne, limites anti‑abus, requêtes SQL paramétrées, droits 0600 sur la base et la clé, `secure_delete` |
| **Droits** | Accès et portabilité (export), rectification, effacement : dans l'application. Opposition : par e‑mail. Voir RGPD.md §5 |

### Traitement 2 : Sécurité et modération

| Rubrique | Contenu |
|---|---|
| **Finalité** | Empêcher les abus (essais de mots de passe, envois en rafale, harcèlement), traiter les signalements, garder une trace des décisions de modération |
| **Base légale** | Intérêt légitime du responsable et des communautés (art. 6.1.f) |
| **Personnes concernées** | Les membres, les personnes signalées, les modérateurs |
| **Données** | Adresse IP (**en mémoire seulement**, au plus 1 h) ; journal de modération (qui a fait quoi, sur qui, quand) ; signalements (message signalé, motif, détails écrits par la personne qui signale) ; bannissements et sourdines |
| **Destinataires** | Les administrateurs et modérateurs de la communauté concernée |
| **Durées** | Journal : [365] jours (`CONCORD_CONSERVATION_JOURNAL_JOURS`). Signalements : 90 jours après leur traitement |
| **Sécurité** | Comme le traitement 1 ; visibilité réservée aux rôles qui ont le droit « gérer les messages » ou « administrateur » |
| **Droits** | Comme le traitement 1. À la suppression d'un compte, les lignes du journal qui le visent et les signalements qu'il a faits sont rendus anonymes |

### Traitement 3 : Preuve de l'information et de l'âge

| Rubrique | Contenu |
|---|---|
| **Finalité** | Pouvoir démontrer que la personne a été informée (politique) et a confirmé avoir l'âge requis |
| **Base légale** | Obligation de pouvoir démontrer l'information et le respect des conditions (art. 6.1.c, art. 7.1) |
| **Données** | Version de la politique acceptée ; date d'acceptation ; date de confirmation de l'âge (aucune date de naissance) |
| **Durée** | Jusqu'à la suppression du compte |

### Traitement 4 : Sauvegardes

| Rubrique | Contenu |
|---|---|
| **Finalité** | Pouvoir remettre le service en marche après une panne ou une erreur |
| **Base légale** | Intérêt légitime (art. 6.1.f) ; sécurité des données (art. 32) |
| **Données** | Une copie de la base du serveur (mêmes catégories que les traitements 1 à 3). La clé de chiffrement n'y figure pas |
| **Destinataires** | Toi seul [et ton hébergeur si les sauvegardes sont chez lui] |
| **Durée** | [14] sauvegardes quotidiennes (`--garder 14`), les plus anciennes détruites. Après une restauration, les suppressions de comptes demandées entre‑temps sont refaites (`reappliquer-suppressions`) |
| **Sécurité** | Dossier en 0700, fichiers en 0600 ; copie hors site chiffrée si tu en fais une ; la clé est gardée à part |

### Traitement 5 : Mises à jour de l'application (côté utilisateur)

| Rubrique | Contenu |
|---|---|
| **Finalité** | Informer l'application qu'une nouvelle version existe |
| **Base légale** | Intérêt légitime (sécurité des utilisateurs) |
| **Particularité** | C'est l'**application sur l'appareil de la personne** qui interroge GitHub, pas ton serveur. GitHub voit l'adresse IP, comme pour toute visite. Rien d'autre n'est envoyé. La politique l'indique |
| **Transfert hors UE** | Oui, États‑Unis (GitHub) |

### Traitement 6 : Données qui restent sur l'appareil (jamais envoyées au serveur)

| Rubrique | Contenu |
|---|---|
| **Finalité** | Confort d'usage et sécurité locale : brouillons, messages privés programmés, messages en attente d'envoi (sans réseau), conversations et messages épinglés, durée des messages éphémères, préférences, verrou de l'appli |
| **Base légale** | Exécution du service demandé (art. 6.1.b) ; ce sont des fonctions que la personne active elle-même |
| **Données** | Texte des brouillons et des messages en attente ; réglages ; empreinte PBKDF2 du code de verrou (jamais le code) ; fichiers que la personne **choisit** de produire : export d'une conversation privée (.txt, **non chiffré**) et enregistrement d'un appel (audio, **avec l'accord de l'autre personne**) |
| **Où** | Stockage local de l'application, **scellé** avec une clé gardée dans le Trousseau de l'appareil (sauf les deux fichiers ci-dessus, rangés dans Téléchargements, à la charge de la personne) |
| **Destinataires** | Aucun : rien n'est envoyé. Le responsable du serveur n'y a pas accès |
| **Durée** | Jusqu'à ce que la personne les efface ou désinstalle l'application. Un message en attente d'envoi de plus de 24 h ne part plus tout seul |
| **Droits** | La personne est la seule à y accéder et peut tout effacer : déconnexion, suppression du compte, désinstallation |
| **À noter** | Un enregistrement d'appel est un traitement de la voix **d'une autre personne** par celle qui enregistre : c'est pourquoi Concord exige son accord avant, affiche un bandeau rouge des deux côtés pendant, et ne l'envoie nulle part. L'usage qui en est fait ensuite est de la responsabilité de celle qui l'a fait |

## Partie 3 : sous‑traitants et destinataires

| Qui | Pour quoi | Contrat | Pays |
|---|---|---|---|
| [hébergeur, ou « aucun : serveur chez moi »] | [hébergement] | [contrat de sous‑traitance accepté le JJ/MM/AAAA] | [pays] |
| [fournisseur du relais d'appel TURN, ou « aucun »] | Aide à la connexion des appels (voit l'adresse IP pendant l'appel) | [lien] | [pays] |
| GitHub | Distribution des mises à jour (côté application) | Conditions de GitHub | États‑Unis |

## Partie 4 : mesures de sécurité en place

* Mots de passe en Argon2id, jamais journalisés ni renvoyés.
* Salons et fichiers chiffrés sur le disque ; clé hors de la base.
* Messages privés chiffrés de bout en bout.
* Connexion en TLS [oui / Tailscale / non : à corriger].
* Accès au serveur réservé à [moi seul].
* Sauvegardes quotidiennes, [14] conservées, testées le [JJ/MM/AAAA].
* Mises à jour de sécurité du système et du serveur : [fréquence].
* Procédure en cas de fuite : VIOLATION-DE-DONNEES.md.

## Partie 5 : suivi

| Date | Ce qui a changé (nouvelle fonction, nouveau prestataire, nouvelle durée…) |
|---|---|
| [JJ/MM/AAAA] | Création du registre |
