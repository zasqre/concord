# Que faire en cas de fuite ou de vol de données

> Ce n'est pas un avis juridique. Source officielle : la page « Notifier une violation de données
> personnelles » de la CNIL (cnil.fr/fr/notifier-une-violation-de-donnees-personnelles).
> **Lis ce document avant d'en avoir besoin.** En cas d'incident on est stressé : autant avoir déjà les étapes.

## 0. Ce que dit la loi, en cinq lignes

Une **violation de données**, c'est une perte de **confidentialité** (quelqu'un a lu ce qu'il ne
devait pas), d'**intégrité** (des données ont été modifiées) ou de **disponibilité** (tout est perdu),
accidentelle ou malveillante.

1. Tu **notes** toute violation dans ton registre interne (§6), même minime.
2. Si elle présente **un risque pour les personnes**, tu **préviens la CNIL dans les 72 heures**
   après l'avoir constatée (téléservice de notification de la CNIL). Au‑delà, explique le retard.
   Tu peux envoyer une première notification incomplète, puis la compléter.
3. Si le risque est **élevé**, tu **préviens aussi les personnes** concernées, sans attendre.
4. En cas de doute, **notifie** : la CNIL te dira s'il faut informer les personnes.
5. Les 72 heures comptent **à partir du moment où tu sais**, week‑end compris.

## 1. Les premières heures

| # | Quoi | Comment |
|---|---|---|
| 1 | **Note l'heure** à laquelle tu l'as appris, et comment | Un fichier texte suffit : c'est le début de ton registre des violations |
| 2 | **Coupe l'accès de l'attaquant** | Arrête le serveur (`sudo systemctl stop concord` ou Ctrl+C) ; ferme le port sur le pare‑feu ; change les mots de passe et clés SSH de la machine |
| 3 | **Garde les preuves** | Copie le dossier `donnees/`, les journaux (`journalctl -u concord`, ceux de ton relais web) dans un dossier à part, **avant** de réparer. Ne supprime rien |
| 4 | **Déconnecte tout le monde** | `concord-serveur deconnecter-tous` : toutes les sessions sont fermées, il faudra retaper le mot de passe |
| 5 | **Comprends ce qui est parti** | Voir §2 |
| 6 | **Corrige la faille**, puis redémarre | Mise à jour du serveur, nouvelle clé si besoin (§2, cas B) |
| 7 | **Évalue le risque** et décide qui prévenir | §3 et §4 |

## 2. Qu'est‑ce qui est exposé, selon le cas ?

### Cas A : le fichier `concord.db` a été copié (mais **pas** `cle-serveur.key`)

| Donnée | Lisible par le voleur ? |
|---|---|
| Messages et fichiers des salons | **Non** (chiffrés, il manque la clé) |
| Messages privés | **Non** (chiffrés de bout en bout) |
| Mots de passe | **Non**, mais des empreintes Argon2id : un mot de passe faible pourrait être deviné hors ligne. Le risque est donc réel pour les mots de passe courts |
| Jetons de session | Non (empreintes) : on ne peut pas se connecter avec |
| Codes de secours | Non (empreinte d'un code de 100 bits : impossible à deviner) |
| **Pseudos, qui est dans quelle communauté, qui écrit à qui et quand, dates, noms des communautés et salons, règles, noms des fichiers, détails des signalements, textes du journal de modération** | **Oui, en clair** |

Conséquence : la fuite d'une base seule expose des **métadonnées** et des textes de modération. Le risque pour les personnes est en général **faible à moyen** : à toi de l'évaluer (voir §3). Demande à tout le monde de **changer de mot de passe**.

### Cas B : la base **et** `cle-serveur.key` ont été copiées

Tout ce qui est en cas A, **plus** tous les messages et fichiers des salons, en clair. Les MP restent illisibles.
C'est une violation **à risque élevé** : notifie la CNIL **et** les personnes.

1. Arrête le serveur.
2. Demande à chacun de changer de mot de passe ; fais `deconnecter-tous`.
3. **Les copies déjà prises resteront lisibles pour toujours** par celui qui a la clé : rien ne peut le défaire. Dis‑le franchement aux personnes (§4).
4. Pour protéger les **futurs** messages, il faut une **nouvelle clé**. Concord n'a pas (encore) de commande qui change la clé en gardant l'historique (voir IDEES.md). Aujourd'hui, ça veut dire : mettre l'ancien dossier `donnees/` de côté (preuve), démarrer un serveur neuf (nouvelle clé), puis recréer les comptes et communautés. Les anciens salons ne pourront plus être lus par le serveur neuf. Si c'est trop lourd, tu peux continuer avec la même clé **seulement** une fois sûr que l'attaquant n'a plus aucun accès à la machine, en acceptant qu'il puisse relire tout nouvel accès qu'il obtiendrait.

### Cas C : un compte a été piraté (mot de passe deviné ou réutilisé)

Le serveur n'est pas en cause ; c'est la violation d'un compte. L'attaquant voit ce que la personne voit.
1. La personne change son mot de passe (cela déconnecte les autres appareils) et refait son code de secours.
2. Elle regarde ses appareils (*Réglages → Mon compte → Appareils et chiffrement*) et retire ceux qu'elle ne connaît pas. Un appareil inconnu pouvait lire les nouveaux MP.
3. Si l'attaquant a lu des données **d'autres** personnes (un modérateur piraté, par exemple), c'est une violation chez toi aussi : suis ce document.

### Cas D : une sauvegarde a été perdue ou volée

Même chose que le cas A (ou B si la clé était avec). Une sauvegarde contient aussi des comptes **déjà supprimés** depuis sa date : tiens‑en compte pour la liste des personnes concernées.

### Cas E : tout a été perdu ou effacé (panne, rançongiciel)

Violation de **disponibilité** : restaure la dernière sauvegarde avec **sa** clé, puis `concord-serveur reappliquer-suppressions`. Les messages écrits depuis la sauvegarde sont perdus : préviens les personnes. Si rien n'a été copié par un tiers, c'est rarement notifiable à la CNIL, mais **note‑le** dans ton registre.

### Cas F : erreur humaine (mauvaise personne ajoutée à une communauté privée, capture d'écran partagée par erreur…)

Corrige (retire la personne, supprime le message), note l'incident, et évalue le risque comme ci‑dessous.

## 3. Faut‑il prévenir la CNIL ? Les personnes ?

Pose‑toi ces questions, et **écris ta réponse** dans le registre : c'est cette réflexion que la CNIL regarde.

1. Des données personnelles ont‑elles été **lues, modifiées ou perdues** par quelqu'un qui n'aurait pas dû ?
2. **Lesquelles** (pseudos seuls ? messages ? tout ?) et pour **combien** de personnes ?
3. Quelles **conséquences** possibles pour elles (usurpation, harcèlement, chantage, humiliation si des messages intimes sortent, discrimination…) ?
4. Les données étaient‑elles **protégées** (chiffrées avec une clé que l'attaquant n'a pas ? Alors le risque baisse beaucoup) ?
5. Les personnes sont‑elles **vulnérables** (mineurs, personnes qui parlent de santé, d'orientation, de religion…) ?

* Si la réponse à 1 est **non**, ou si tout était chiffré et la clé n'a pas fuité : pas de notification, mais **tu notes** pourquoi.
* Si des données lisibles sont sorties et qu'un tort est **possible** : **notifie la CNIL**.
* Si un tort **sérieux** est probable (messages lisibles, personnes vulnérables, beaucoup de monde) : **préviens aussi les personnes**.

## 4. Notifier

### À la CNIL

Sur le téléservice de notification de violations de la CNIL (cherche « notifier une violation de données » sur cnil.fr). Prépare :

* ton nom et ton contact ; le nom du service (Concord, hébergé [où]) ;
* **quand** c'est arrivé et quand tu l'as appris ;
* **ce qui s'est passé**, en quelques lignes, sans jargon ;
* les **catégories** de données et le **nombre** approximatif de personnes (le nombre de comptes de `concord.db` ou de la sauvegarde : `sqlite3 concord.db "select count(*) from utilisateurs"`) ;
* les **conséquences probables** ;
* ce que tu as **fait** pour arrêter et réparer, et ce que tu vas faire.

Si tu n'as pas tout, envoie ce que tu as dans les 72 heures et complète ensuite.

### Aux personnes

Dans l'application, passe par les messages de ta communauté et par l'adresse de contact. Un message clair, sans panique, qui dit :

> **Objet : incident de sécurité sur le serveur Concord**
>
> Le [date], j'ai découvert que [ce qui s'est passé, en une phrase].
> **Ce qui a pu être vu :** [pseudos, messages de salons, etc.]. **Ce qui n'a pas pu l'être :** [mots de passe en clair, messages privés…].
> **Ce que j'ai fait :** [arrêt du serveur, déconnexion de tout le monde, correction].
> **Ce que tu dois faire :** change ton mot de passe (Réglages → Mon compte) et, si tu le réutilises ailleurs, change‑le là aussi ; sois attentif aux messages suspects qui parleraient de ce que tu as écrit ici.
> **Pour toute question :** [ton contact]. Tu peux aussi saisir la CNIL (cnil.fr).

Dis la vérité sur ce que tu ne sais pas encore.

## 5. Après

* Répare la cause (mise à jour, mot de passe, droit mal réglé…).
* Ajoute une ligne au **registre des traitements** si une mesure change (REGISTRE-TRAITEMENTS.md, partie 5).
* Relis ton plan avec un peu de recul : qu'est‑ce qui aurait permis de le voir plus tôt ?

## 6. Registre interne des violations (obligatoire, même si tu ne notifies pas)

Copie ce tableau dans un fichier à toi :

| Date de découverte | Heure | Ce qui s'est passé | Données et personnes concernées | Conséquences probables | Ce que j'ai fait | CNIL notifiée ? (date, ou pourquoi non) | Personnes prévenues ? (date, ou pourquoi non) |
|---|---|---|---|---|---|---|---|
| | | | | | | | |

## 7. À faire dès maintenant, pour ne pas être surpris

- [ ] Connaître l'emplacement de `cle-serveur.key` et de **sa copie séparée**.
- [ ] Avoir une sauvegarde récente **testée** (restauration sur une autre machine).
- [ ] Savoir où sont les journaux de ton serveur et de ton relais web.
- [ ] Avoir une adresse e‑mail de contact que tu lis tous les jours.
- [ ] Avoir essayé `concord-serveur deconnecter-tous` sur un serveur de test.
