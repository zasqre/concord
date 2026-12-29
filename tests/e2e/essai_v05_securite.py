"""0.5.0 — sécurité : verrou de l'appli par code, et export d'une conversation privée."""
import sys, os
sys.path.insert(0, os.path.dirname(__file__))
from harnais import *

b = Bilan()


def ouvrir_securite(page):
    page.click("#bouton-reglages")
    page.wait_for_selector("#voile:not([hidden])")
    page.click("#onglet-securite")
    page.wait_for_selector("#securite-contenu .bloc")
    page.wait_for_timeout(300)


def fermer_reglages(page):
    page.click("#fermer-reglages")
    page.wait_for_selector("#voile", state="hidden", timeout=5000)


def simuler_visibilite(page, etat):
    page.evaluate(f"""() => {{
      Object.defineProperty(document, 'visibilityState', {{ value: '{etat}', configurable: true }});
      Object.defineProperty(document, 'hidden', {{ value: {'true' if etat == 'hidden' else 'false'}, configurable: true }});
      document.dispatchEvent(new Event('visibilitychange'));
    }}""")


def activer_verrou(page, code="2580"):
    ouvrir_securite(page)
    page.click("#verrou-activer")
    page.wait_for_timeout(200)  # le champ prend le focus 30 ms après l'ouverture : on le laisse faire
    page.fill("#verrou-nouveau", code)
    page.fill("#verrou-confirmation", code)
    page.click("#verrou-valider")
    page.wait_for_selector("#verrou-retirer", timeout=6000)
    fermer_reglages(page)


with Monde(["alice", "bob"]) as m:
    pa = m.ouvrir("alice", 1280, 900)
    pb = m.ouvrir("bob", 1280, 900)
    s_inscrire(m, "alice", "alice", m.code_premier)
    s_inscrire(m, "bob", "bob")

    print("— choisir un code")
    ouvrir_securite(pa)
    texte = pa.inner_text("#securite-contenu")
    b.verifier("Pas de verrou" in texte and "pas du chiffrement" in texte, "la page dit que le verrou n'est pas activé, et ses limites", texte[:200].replace("\n", " "))
    b.verifier("Code de sécurité des conversations" in texte, "elle explique aussi le code de sécurité des conversations")
    pa.screenshot(path="/tmp/v05-securite.png")
    pa.click("#verrou-activer")
    pa.wait_for_timeout(200)  # le champ prend le focus 30 ms après l'ouverture : on le laisse faire
    pa.wait_for_selector("#verrou-nouveau")
    for mauvais, attendu in (("1234", "suite"), ("1111", "même chiffre"), ("12", "4 à 8")):
        pa.fill("#verrou-nouveau", mauvais)
        pa.fill("#verrou-confirmation", mauvais)
        pa.click("#verrou-valider")
        pa.wait_for_selector("#verrou-modale-erreur:not([hidden])")
        b.verifier(attendu in pa.inner_text("#verrou-modale-erreur"), f"le code « {mauvais} » est refusé", pa.inner_text("#verrou-modale-erreur"))
    pa.fill("#verrou-nouveau", "2580")
    pa.fill("#verrou-confirmation", "2581")
    pa.click("#verrou-valider")
    pa.wait_for_function("document.querySelector('#verrou-modale-erreur').innerText.includes('pas les mêmes')")
    b.verifier(True, "deux codes différents sont refusés")
    pa.fill("#verrou-confirmation", "2580")
    pa.click("#verrou-valider")
    pa.wait_for_selector("#verrou-retirer", timeout=6000)
    b.verifier("activé" in pa.inner_text("#securite-contenu"), "le verrou est activé")
    b.verifier(pa.evaluate("localStorage.getItem('concord-verrou')") is not None, "un drapeau sans secret permet de cacher l'appli dès l'ouverture")
    fermer_reglages(pa)

    print("— verrouillage à la sortie de l'appli")
    simuler_visibilite(pa, "hidden")
    pa.wait_for_selector("#verrou.couverture", timeout=3000)
    b.verifier(pa.locator("#verrou-form").is_hidden(), "quand l'appli est cachée, aucun champ n'est montré (juste une couverture)")
    b.verifier(pa.get_attribute("#app", "inert") is not None, "tout le reste de l'appli est inerte")
    simuler_visibilite(pa, "visible")
    pa.wait_for_selector('#verrou[data-mode="code"]', timeout=3000)
    b.verifier(pa.locator("#verrou-form").is_visible() and pa.locator("#verrou.couverture").count() == 0, "au retour, le code est demandé (délai « dès que je quitte »)")
    pa.screenshot(path="/tmp/v05-verrou.png")
    pa.fill("#verrou-code", "1111")
    pa.click("#verrou-ok")
    pa.wait_for_selector("#verrou-erreur:not([hidden])")
    b.verifier("incorrect" in pa.inner_text("#verrou-erreur"), "un mauvais code est refusé", pa.inner_text("#verrou-erreur"))
    b.verifier(pa.locator("#verrou").count() == 1, "l'appli reste cachée")
    pa.fill("#verrou-code", "2580")
    pa.click("#verrou-ok")
    pa.wait_for_selector("#verrou", state="detached", timeout=5000)
    b.verifier(pa.get_attribute("#app", "inert") is None, "le bon code rouvre l'appli")

    print("— pauses après des codes faux")
    simuler_visibilite(pa, "hidden"); simuler_visibilite(pa, "visible")
    pa.wait_for_selector('#verrou[data-mode="code"]')
    for _ in range(5):
        pa.wait_for_function("!document.querySelector('#verrou-code').disabled", timeout=4000)
        pa.fill("#verrou-code", "9999")
        pa.click("#verrou-ok")
        pa.wait_for_timeout(500)
    pa.wait_for_selector("#verrou-erreur:not([hidden])")
    b.verifier("Trop d'essais" in pa.inner_text("#verrou-erreur"), "après 5 codes faux, une pause est imposée", pa.inner_text("#verrou-erreur"))
    b.verifier(pa.is_disabled("#verrou-code") and pa.is_disabled("#verrou-ok"), "le champ est bloqué pendant la pause")

    print("— le verrou survit à un rechargement")
    pa.reload()
    pa.wait_for_selector("#verrou", timeout=3000)
    b.verifier(pa.locator("#ecran-chat").is_hidden() or pa.get_attribute("#app", "inert") is not None, "dès l'ouverture, l'appli est cachée avant même d'être reconnectée")
    pa.wait_for_selector('#verrou[data-mode="code"]', timeout=20000)
    b.verifier("Trop d'essais" in pa.inner_text("#verrou-erreur"), "la pause est retrouvée après le rechargement (pas de contournement en relançant)", pa.inner_text("#verrou-erreur"))

    print("— code oublié : se déconnecter retire le verrou")
    pa.click("#verrou-oublie")
    pa.click("#verrou-confirmer")
    pa.wait_for_selector("#ecran-connexion:not([hidden])", timeout=10000)
    b.verifier(pa.locator("#verrou").count() == 0, "l'écran de connexion est libre")
    b.verifier(pa.evaluate("localStorage.getItem('concord-verrou')") is None, "le drapeau est effacé")
    se_connecter(m, "alice", "alice")
    pa.wait_for_timeout(800)
    b.verifier(pa.locator("#verrou").count() == 0, "après reconnexion avec le mot de passe, plus de verrou")
    ouvrir_securite(pa)
    b.verifier("Pas de verrou" in pa.inner_text("#securite-contenu"), "les réglages montrent bien « pas de verrou »")
    fermer_reglages(pa)

    print("— changer le code, puis retirer le verrou")
    activer_verrou(pa, "2580")
    ouvrir_securite(pa)
    pa.click("#verrou-changer")
    pa.wait_for_timeout(200)  # le champ prend le focus 30 ms après l'ouverture : on le laisse faire
    pa.fill("#verrou-actuel", "0000")
    pa.fill("#verrou-nouveau", "1357")
    pa.fill("#verrou-confirmation", "1357")
    pa.click("#verrou-valider")
    pa.wait_for_selector("#verrou-modale-erreur:not([hidden])")
    b.verifier("actuel est incorrect" in pa.inner_text("#verrou-modale-erreur"), "changer le code demande l'ancien")
    pa.fill("#verrou-actuel", "2580")
    pa.click("#verrou-valider")
    pa.wait_for_selector(".toast:has-text('Code changé')", timeout=6000)
    b.verifier(True, "le code est changé")
    pa.click("#verrou-retirer")
    pa.wait_for_timeout(200)  # le champ prend le focus 30 ms après l'ouverture : on le laisse faire
    pa.fill("#verrou-actuel", "2580")
    pa.click("#verrou-valider")
    pa.wait_for_selector("#verrou-modale-erreur:not([hidden])")
    b.verifier("incorrect" in pa.inner_text("#verrou-modale-erreur"), "l'ancien code ne marche plus")
    pa.fill("#verrou-actuel", "1357")
    pa.click("#verrou-valider")
    pa.wait_for_selector("#verrou-activer", timeout=6000)
    b.verifier(True, "retirer le verrou demande le code, puis le retire")
    fermer_reglages(pa)

    print("— exporter une conversation privée")
    creer_communaute(pa, "Labo")
    rejoindre(pb, inviter(pa))
    pa.wait_for_selector("#liste-salons .salon")
    pb.wait_for_selector("#liste-salons .salon")
    carte_de(pa, "bob")
    pa.click(".carte-membre >> text=Envoyer un message privé")
    pa.wait_for_selector("#panneau-mp:not([hidden])")
    ecrire(pa, "salut bob")
    pa.wait_for_selector("#messages .msg >> text=salut bob", timeout=8000)
    carte_de(pb, "alice")
    pb.click(".carte-membre >> text=Envoyer un message privé")
    pb.wait_for_selector("#panneau-mp:not([hidden])")
    pb.wait_for_selector("#messages .msg >> text=salut bob", timeout=10000)
    ecrire(pb, "coucou alice")
    pa.wait_for_selector("#messages .msg >> text=coucou alice", timeout=10000)
    pa.click("#bouton-plus")
    pa.wait_for_selector("#plus-exporter")
    pa.click("#plus-exporter")
    pa.wait_for_selector(".toast:has-text('Conversation exportée')", timeout=8000)
    chemin = pa.inner_text(".toast:has-text('Conversation exportée')").split("exportée :", 1)[1].strip()
    b.verifier(os.path.isfile(chemin), "le fichier est créé", chemin)
    txt = open(chemin, encoding="utf-8").read()
    b.verifier(txt.startswith("Conversation Concord avec bob"), "il commence par un en-tête", txt[:60])
    b.verifier("alice : salut bob" in txt, "le message d'alice est là", txt)
    multi = pa.evaluate("""async () => { const m = await import('/js/messages-plus.js'); return m.texteExport([{ de_moi: true, texte: 'ligne 1\\nligne 2', cree_le: 1767225600000 }, { de_moi: false, texte: '', piece: { nom: 'plan.pdf', genre: 'application/pdf' }, cree_le: 1767225660000 }], { moi: 'alice', autre: 'bob', maintenant: 1767225700000 }); }""")
    b.verifier("alice : ligne 1\n    ligne 2\n" in multi, "un message sur plusieurs lignes garde ses lignes, décalées", multi)
    b.verifier("bob : (fichier : plan.pdf)" in multi, "un fichier est nommé mais pas inclus", multi)
    b.verifier("bob : coucou alice" in txt, "celui de bob aussi")
    b.verifier(txt.index("salut bob") < txt.index("coucou alice"), "dans l'ordre")
    b.verifier(chemin.startswith(os.path.join(m.dossier, "alice", "telechargements")), "dans Téléchargements, sur l'appareil d'alice")

    print("— aucune erreur de script")
    for nom in ("alice", "bob"):
        graves = [e for e in m.erreurs[nom] if "favicon" not in e]
        b.verifier(not graves, f"{nom} : aucune erreur dans la console", str(graves[:3]))

sys.exit(b.fin())
