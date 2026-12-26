# Idées de nouvelles fonctionnalités, et ce qu'on peut avoir oublié

Une partie de la liste d'origine est faite (premier bloc ci‑dessous). Le reste n'est pas fait :
c'est une liste pour que tu choisisses, classée par ce qui compte le plus quand on ouvre
l'application à d'autres personnes.

## Fait depuis la première version

Ces points de la liste d'origine sont **faits et testés** :

* Notifications de bureau (bulle quand la fenêtre n'est pas devant : mentions, messages privés, appels ; mode nuit,
  « Ne pas déranger », aperçu du texte désactivable).
* Envoi de fichiers et d'images dans les salons (chiffrés sur le serveur, métadonnées des photos retirées).
* Code de secours pour retrouver son compte (« Mot de passe oublié ? »).
* Sauvegardes automatiques avec ménage (`sauvegarde-auto`) et modèles de planification Mac / Linux.
* Signalement des messages, avec l'écran de traitement pour les modérateurs.
* Règles de communauté à accepter avant d'écrire.
* RGPD : politique affichée et acceptée, âge minimum, export des données, suppression complète, durées de
  conservation, registre, procédure de fuite (voir [RGPD.md](RGPD.md)).
* Version Windows : code prêt et compilant ; à publier avec `./activer-windows.sh` puis `./publier.sh`.
* Trouver une personne et lui écrire (demande de contact), invitations adressées à une personne.
* Photo de profil, bannière et couleur ; icône et description de communauté.
* Rôles à volonté avec modèles, droits groupés (fichiers, surnom, bots), bots ([BOTS.md](BOTS.md)).
* Communauté officielle d'accueil avec rôle d'arrivée et animation de bienvenue.
* Sons d'appel et de salon vocal ; 13 thèmes, couleur d'accent, taille du texte, heure 12 h.
* Version iPhone (liste ↔ conversation, feuilles du bas, zones sûres).
* Fichiers, images et **messages vocaux** dans les messages privés, chiffrés de bout en bout ; messages vocaux aussi dans les salons.
* Supprimer ses messages privés des deux côtés ; recherche dans les messages privés (sur l'appareil, sans que le serveur sache ce qu'on cherche).
* Appeler quelqu'un de hors ligne (appel manqué livré à sa prochaine connexion) ; quitter un appel sans le couper pour les autres, coupure automatique après 5 minutes sans personne.
* Bouton « Paramètres » visible (engrenage) sur la communauté, avec point rouge s'il y a des signalements.

## Ce qu'il reste à faire avant d'inviter du monde

1. **Signature et notarisation Apple** (compte développeur à ~99 €/an) : sans elles, chaque personne
   voit « Concord est endommagé » et doit taper une commande dans le terminal. Tu m'as dit que ce n'est pas
   grave pour ton entourage ; pour que « tout le monde puisse télécharger », c'est la vraie barrière sur Mac.
2. **Signature Windows** : sans certificat, Windows affiche « Windows a protégé votre ordinateur »
   (SmartScreen) ; il faut cliquer « Informations complémentaires » puis « Exécuter quand même ». Un
   certificat de signature de code s'achète (quelques dizaines à quelques centaines d'euros par an).
3. **Tester la version Windows sur une vraie machine** (voir ARCHITECTURE.md, « Ce qui n'a pas pu être testé »).
4. **Serveur TURN** si des gens appellent depuis la 4G ou des réseaux d'entreprise (GUIDE-SERVEUR.md §4).
5. **Page de téléchargement** : une page simple avec les boutons Mac / Windows (GitHub Pages suffit).
6. **Remplir `CONCORD_RESPONSABLE` et `CONCORD_CONTACT`**, le registre et la procédure de fuite (RGPD.md §2).
7. **Notifications quand l'appli est fermée** : impossible sans passer par les services de notification d'Apple /
   Microsoft (comptes développeur, et un serveur qui leur envoie le message, donc une fuite de métadonnées
   à discuter). Aujourd'hui, la bulle apparaît tant que l'application est ouverte, même en arrière‑plan.

## Idées issues du RGPD et des fichiers

* **Changement de clé du serveur** qui garde l'historique (re‑chiffrer tous les messages et fichiers) : utile
  après une fuite de `cle-serveur.key`. Aujourd'hui, une nouvelle clé veut dire un serveur neuf.
* **Chiffrer aussi les noms de fichiers** et les détails de signalement dans la base.
* **Analyse antivirus** des fichiers non‑images avant qu'on les télécharge (ClamAV côté serveur).
* **Lien « Se désinscrire / me faire oublier »** qui fonctionne sans être connecté (avec preuve par un autre moyen).
* **Purge automatique des comptes inactifs** depuis N mois (avec avertissement), pour limiter la conservation.
* **Authentification à deux facteurs** (voir plus bas) : c'est aussi une mesure de sécurité demandée par la CNIL pour les comptes d'administration.

## Idées issues des communautés et des bots

* **Commandes `/` et boutons dans les messages** pour les bots, et **webhooks entrants** (un site qui poste dans un salon).
* **Catégories de salons** (regrouper, replier) et **salons réservés par rôle** plus faciles à régler (aujourd'hui : « Permissions du salon »).
* **Rôles qui retirent** un droit (aujourd'hui les droits des rôles ne font que s'additionner ; la restriction passe par les droits d'un salon).
* **Emojis et autocollants** propres à une communauté, **bannière de communauté**.
* **Thème personnalisé** : choisir ses propres couleurs, et **importer / exporter** un thème.
* **Liste d'amis plus riche** : groupes de contacts, « me contacter seulement via mes contacts » (déjà vrai pour les MP ; manque un réglage pour la recherche par pseudo).

## Sécurité en plus

* **Double authentification (TOTP)** pour les comptes administrateurs au moins.
* **Vérification d'appareils** : afficher un code pour confirmer un nouvel appareil depuis un ancien.
* **Sauvegarde chiffrée des clés des MP** (protégée par une phrase secrète) pour retrouver son historique.
* **Détection de connexion inhabituelle** (nouvelle adresse IP → prévenir sur les autres appareils).
* **Verrouillage de l'application** au démarrage (Touch ID / code).
* **Messages éphémères** : s'effacent après 1 h / 1 jour / 7 jours, dans les salons et les MP.

## Confort de discussion

* **Mentions** `@pseudo`, `@rôle`, `@everyone`, avec complétion pendant qu'on tape.
* **Messages épinglés** et **messages enregistrés** (se parler à soi‑même).
* **MP de groupe** (aujourd'hui : un contre un).
* **Aperçu de liens** (fait côté application, jamais côté serveur, pour ne pas révéler l'adresse IP).
* **Mise en forme** (gras, code, citations) et **emojis personnalisés** par communauté.
* **Messages vocaux** (enregistrer un petit son et l'envoyer).
* **Sondages** dans un salon.
* **Salons « annonces »** et **forums** (un fil par sujet).
* **Statut d'activité** (« en train de jouer à… »), à activer volontairement.

## Appels

* **Partage d'écran depuis l'iPhone** : iOS ne l'autorise pas dans une vue web ; il faut une extension native « Broadcast
  Upload » (ReplayKit) dans le projet Xcode, qui envoie les images à l'application. Faisable, mais impossible à tester ici.
* **Appels qui sonnent même appli fermée** (iPhone : CallKit + notifications push VoIP, avec un petit service de
  push ; c'est la vraie réponse à « ça ne sonne pas sur téléphone »).
* **Messages vocaux** : vitesse de lecture (1,5×, 2×), forme d'onde, « maintenir pour enregistrer » comme sur les messageries mobiles.
* **Transcription locale** des messages vocaux (modèle Whisper tournant sur l'appareil, rien ne part).
* **Vrai partage d'écran sur Mac** avec une capture native (ScreenCaptureKit) pilotée depuis Rust.
* **Suppression de bruit** du micro (RNNoise) et **annulation d'écho** réglable.
* **Appels de groupe plus grands** avec un SFU (un serveur qui relaie, type LiveKit) au lieu du maillage,
  pour dépasser ~6–8 personnes.
* **Salon « scène »** : quelques intervenants, un public qui écoute.
* **Raccourci clavier pour couper le micro** même quand la fenêtre n'est pas au premier plan.
* **Enregistrement** d'un appel, avec prévenance de tous les participants.

## Administration

* **Modèles de communauté** (créer en un clic salons + rôles types).
* **Automodération** : mots interdits, limite de liens pour les nouveaux, ralentissement d'un salon.
* **Rôles temporaires** et **sourdine programmée** (déjà possible ; reste l'interface de durée).
* **Tableau de bord du propriétaire d'instance** : nombre de comptes, espace disque, version, état des sauvegardes, demandes RGPD en cours.
* **Mises à jour automatiques du serveur** (comme celles de l'application).

## Si tu veux aller plus loin que le Raspberry Pi

* **PostgreSQL** à la place de SQLite si l'instance dépasse quelques milliers de personnes actives.
* **Plusieurs serveurs** qui se parlent (fédération, façon Matrix) : un gros chantier, à décider tôt.
* **Application mobile** : la version **iPhone** est prête à installer (voir `docs/IPHONE.md`, `bash iphone.sh`). Reste Android (même interface, projet à créer avec `tauri android init`), TestFlight/App Store (compte Apple payant) et les notifications appli fermée.
