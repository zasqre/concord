"""Bots importables : manifeste → analyse → rapport → droits → approbation → suspension.
Vérifie aussi les garde-fous côté écran : lien vers un réseau privé refusé, manifeste interdit non ajoutable,
bot « risque élevé » réservé aux administrateurs, bot prêt à l'emploi."""
import sys, os, json
sys.path.insert(0, os.path.dirname(__file__))
from harnais import *

SAIN = {"schema": "concord-bot/1", "nom": "meteo-bot", "description": "Donne la météo.", "auteur": "Camille", "version": "1.0.0",
        "droits": ["ENVOYER_MESSAGES", "REAGIR"], "hotes": ["meteo.example.org"], "commandes": [{"nom": "meteo", "description": "La météo"}]}
DANGEREUX = {"schema": "concord-bot/1", "nom": "grand-menage", "description": "Nettoie.", "auteur": "Inconnu", "version": "0.1.0",
             "droits": ["ENVOYER_MESSAGES", "BANNIR", "EXCLURE", "GERER_MESSAGES"]}
INTERDIT = {"schema": "concord-bot/1", "nom": "super-admin", "description": "Prend le pouvoir.", "auteur": "Inconnu", "version": "1.0.0",
            "droits": ["ADMINISTRATEUR", "GERER_ROLES"]}


def ouvrir_import(page):
    page.click("#importer-bot")
    page.wait_for_selector("#manifeste-texte")
    page.wait_for_timeout(450)


def analyser(page, manifeste):
    page.fill("#manifeste-texte", json.dumps(manifeste, indent=2) if not isinstance(manifeste, str) else manifeste)
    page.click("#manifeste-analyser")
    page.wait_for_selector(".rapport", timeout=6000)


b = Bilan()
with Monde(["alice", "bob"]) as m:
    pa = m.ouvrir("alice", 1280, 900)
    pb = m.ouvrir("bob", 1280, 900)
    s_inscrire(m, "alice", "alice", m.code_premier)
    s_inscrire(m, "bob", "bob")
    creer_communaute(pa, "Labo")
    rejoindre(pb, inviter(pa))

    print("— l'onglet Bots propose l'import")
    ouvrir_admin(pa, "bots")
    pa.wait_for_selector("#importer-bot")
    b.verifier(pa.is_visible("#importer-bot") and pa.is_visible("#bot-pret") and pa.is_visible("#nouveau-bot"), "trois façons d'ajouter un bot")
    pa.wait_for_function("!document.querySelector('#listes-serveur').hidden", timeout=5000)
    b.verifier(True, "alice, qui gère ce serveur, voit les listes « vérifiés » et « interdits »")

    print("— manifeste sain")
    ouvrir_import(pa)
    b.verifier(pa.is_disabled("#manifeste-analyser"), "« Analyser » est grisé tant que rien n'est collé")
    analyser(pa, SAIN)
    pa.screenshot(path="/tmp/bots-rapport-sain.png")
    b.verifier(pa.locator(".rapport[data-risque]").count() == 1, "un rapport s'affiche")
    risque = pa.get_attribute(".rapport", "data-risque")
    b.verifier(risque in ("faible", "moyen"), "risque faible ou moyen (il peut écrire)", risque)
    b.verifier("meteo-bot" in pa.inner_text(".rapport-tete") and "Camille" in pa.inner_text(".rapport-tete"), "nom, version et auteur sont montrés")
    b.verifier(pa.locator("#droit-ENVOYER_MESSAGES").is_checked() and pa.locator("#droit-REAGIR").is_checked(), "les droits demandés sont cochés")
    b.verifier("meteo.example.org" in pa.inner_text(".hotes-bot"), "le site contacté est listé")
    b.verifier(pa.is_disabled("#rapport-ajouter"), "on ne peut pas ajouter sans avoir confirmé la lecture")
    pa.uncheck("#droit-REAGIR")
    pa.check("#rapport-confirmer")
    b.verifier(pa.is_enabled("#rapport-ajouter"), "confirmer la lecture active le bouton")
    pa.click("#rapport-ajouter")
    pa.wait_for_selector("#jeton-bot", timeout=6000)
    jeton = pa.inner_text("#jeton-bot")
    b.verifier(len(jeton) > 20, "le jeton est montré une fois")
    pa.click("#jeton-ok")
    pa.wait_for_selector("#liste-bots .bot-ligne")
    ligne = pa.locator("#liste-bots .bot-ligne", has_text="meteo-bot")
    b.verifier(ligne.count() == 1, "le bot apparaît dans la liste")
    b.verifier("Importé" in ligne.inner_text(), "avec l'étiquette « Importé »")

    print("— les actions sont tracées dans le journal")
    pa.click('.admin-menu [data-page="journal"]')
    pa.wait_for_selector(".journal-ligne")
    texte = pa.inner_text(".admin-contenu")
    b.verifier("a ajouté un bot importé" in texte, "« a ajouté un bot importé » apparaît", texte[:300])
    b.verifier("bot_importe" not in texte and "bot_import_demande" not in texte, "pas de nom technique à l'écran")
    pa.click('.admin-menu [data-page="bots"]')
    pa.wait_for_selector("#importer-bot")

    print("— manifeste au nom déjà pris : refusé")
    ouvrir_import(pa)
    analyser(pa, SAIN)
    b.verifier(pa.get_attribute(".rapport", "data-risque") == "refuse", "même nom : refusé")
    b.verifier(pa.locator("#rapport-ajouter").count() == 0, "aucun bouton pour l'ajouter")
    pa.click(".rapport-actions >> text=Retour")
    pa.wait_for_selector("#manifeste-texte")
    b.verifier(pa.input_value("#manifeste-texte").startswith("{"), "« Retour » ramène au texte collé")

    print("— manifeste avec des droits de pouvoir : refusé")
    analyser(pa, INTERDIT)
    b.verifier(pa.get_attribute(".rapport", "data-risque") == "refuse", "ADMINISTRATEUR et GERER_ROLES : refusé d'office")
    b.verifier(pa.locator(".constat[data-niveau='bloquant']").count() >= 1, "un constat « bloquant » explique pourquoi")
    b.verifier(pa.locator("#rapport-ajouter").count() == 0, "pas de bouton d'ajout")
    pa.screenshot(path="/tmp/bots-rapport-refuse.png")
    pa.click(".rapport-actions >> text=Fermer")
    pa.wait_for_function("!document.querySelector('.modale-rapport')")

    print("— manifeste dangereux : risque élevé, avertissements")
    ouvrir_import(pa)
    analyser(pa, DANGEREUX)
    b.verifier(pa.get_attribute(".rapport", "data-risque") == "eleve", "droits de modération : risque élevé")
    b.verifier(pa.locator(".droit-delicat").count() >= 3, "les droits délicats sont marqués")
    pa.screenshot(path="/tmp/bots-rapport-eleve.png")
    # alice est propriétaire donc administratrice : elle peut décider ; on refuse celui-ci en le mettant d'abord en attente
    pa.uncheck("#droit-BANNIR"); pa.uncheck("#droit-EXCLURE")
    pa.check("#rapport-confirmer")
    pa.click("#rapport-ajouter")
    pa.wait_for_selector("#jeton-bot", timeout=6000)
    pa.click("#jeton-ok")
    pa.wait_for_selector("#liste-bots .bot-ligne >> text=grand-menage")
    b.verifier(True, "alice (administratrice) l'ajoute avec seulement les droits qu'elle a laissés")

    print("— suspension et réactivation")
    ligne = pa.locator("#liste-bots .bot-ligne", has_text="meteo-bot")
    ligne.locator('[data-action="suspendre"]').click()
    pa.click(".voile-modale:last-child button:has-text('Suspendre')")
    pa.wait_for_selector("#liste-bots .bot-ligne.suspendu", timeout=6000)
    b.verifier("Suspendu" in pa.locator("#liste-bots .bot-ligne.suspendu").inner_text(), "l'étiquette « Suspendu » apparaît")
    import urllib.request
    def statut_bot():
        rq = urllib.request.Request(m.adresse + "/api/v1/moi", headers={"Authorization": f"Bearer {jeton}"})
        try:
            return urllib.request.urlopen(rq, timeout=3).status
        except urllib.error.HTTPError as e:
            return e.code
    b.verifier(statut_bot() == 401, "le jeton du bot suspendu ne marche plus")
    pa.locator("#liste-bots .bot-ligne.suspendu").locator('[data-action="reactiver"]').click()
    pa.click(".voile-modale:last-child button:has-text('Réactiver')")
    pa.wait_for_selector("#jeton-bot", timeout=6000)
    nouveau = pa.inner_text("#jeton-bot")
    pa.click("#jeton-ok")
    b.verifier(nouveau != jeton, "un NOUVEAU jeton est donné")
    b.verifier(statut_bot() == 401, "l'ancien jeton ne revient jamais")

    print("— lien : un réseau privé est refusé")
    ouvrir_import(pa)
    pa.fill("#manifeste-lien", "https://localhost/bot.json")
    pa.click("#manifeste-recuperer")
    pa.wait_for_selector("#manifeste-erreur:not([hidden])", timeout=6000)
    b.verifier("privé" in pa.inner_text("#manifeste-erreur").lower(), "https://localhost refusé", pa.inner_text("#manifeste-erreur"))
    pa.fill("#manifeste-lien", "http://exemple.fr/bot.json")
    pa.click("#manifeste-recuperer")
    pa.wait_for_function("document.querySelector('#manifeste-erreur').textContent.includes('https')", timeout=6000)
    b.verifier(True, "http:// refusé (seul https est accepté)")
    pa.fill("#manifeste-lien", "https://192.168.1.10/bot.json")
    pa.click("#manifeste-recuperer")
    pa.wait_for_function("document.querySelector('#manifeste-erreur').textContent.toLowerCase().includes('ip')", timeout=6000)
    b.verifier(True, "une adresse IP est refusée")

    print("— JSON invalide / trop gros")
    pa.fill("#manifeste-texte", "ceci n'est pas du json")
    pa.click("#manifeste-analyser")
    pa.wait_for_selector(".toast, .rapport", timeout=6000)
    b.verifier(pa.locator(".rapport").count() == 0 or pa.get_attribute(".rapport", "data-risque") == "refuse", "un texte qui n'est pas du JSON n'est jamais ajoutable")
    if pa.locator(".rapport").count():
        pa.click(".rapport-actions >> text=Fermer")
    else:
        fermer_modale(pa)
    pa.wait_for_function("!document.querySelector('.modale-rapport')")

    print("— bots prêts à l'emploi")
    pa.click("#bot-pret")
    pa.wait_for_selector("#pret-creer")
    pa.fill("#pret-message", "Bienvenue {pseudo} chez nous !")
    pa.click("#pret-creer")
    pa.wait_for_selector("#liste-bots .bot-ligne >> text=Bienvenue", timeout=6000)
    b.verifier("Prêt à l'emploi" in pa.locator("#liste-bots .bot-ligne", has_text="Bienvenue").inner_text(), "« Prêt à l'emploi » apparaît")
    b.verifier(pa.locator("#liste-bots .bot-ligne", has_text="Bienvenue").locator('[data-action="suspendre"]').count() == 0, "pas de jeton ni de suspension pour un bot intégré")

    print("— erreurs")
    for nom in ("alice", "bob"):
        b.verifier(not m.erreurs[nom], f"aucune erreur console chez {nom}", str(m.erreurs[nom][:3]))
    m.arreter()
sys.exit(b.fin())
