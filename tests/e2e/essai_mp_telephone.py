"""Messages privés sur iPhone (402 × 874) : trombone, micro, lecteur vocal, fichiers, supprimer, rechercher."""
import sys, os, base64
sys.path.insert(0, os.path.dirname(__file__))
from harnais import *

PNG = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")

def boite(page, sel):
    return page.eval_on_selector(sel, "e => { const r = e.getBoundingClientRect(); return {x: r.x, y: r.y, w: r.width, h: r.height, b: r.bottom, r: r.right}; }")

def deborde(page):
    return page.evaluate("document.documentElement.scrollWidth > window.innerWidth + 1")

b = Bilan()
with Monde(["alice", "bob"]) as m:
    pa = m.ouvrir("alice", telephone=True)
    pb = m.ouvrir("bob")
    s_inscrire(m, "alice", "alice", m.code_premier)
    s_inscrire(m, "bob", "bob")
    creer_communaute(pa, "Duo")
    rejoindre(pb, inviter(pa))
    pb.wait_for_selector("#liste-salons .salon")
    carte_de(pb, "alice")
    pb.click(".carte-membre >> text=Envoyer un message privé")
    pb.wait_for_selector("#panneau-mp:not([hidden])")
    ecrire(pb, "Coucou Alice")
    pb.wait_for_selector("#messages .bulle >> text=Coucou Alice")

    print("— alice ouvre la conversation sur son téléphone")
    vers_liste(pa)
    pa.wait_for_selector("#rail-mp-pastille:not([hidden])", timeout=12000)
    pa.click("#rail-mp")
    pa.wait_for_selector('#liste-mp .mp-ligne:has-text("bob")')
    pa.click('#liste-mp .mp-ligne:has-text("bob")')
    pa.wait_for_selector("#bouton-retour", state="visible")
    pa.wait_for_selector("#messages .bulle >> text=Coucou Alice", timeout=8000)
    pa.wait_for_timeout(700)  # la conversation finit de glisser

    print("— barre d'écriture : trombone, texte, micro, envoyer")
    for sel, nom in (("#bouton-joindre", "le trombone"), ("#texte-message", "le champ de texte"), ("#bouton-vocal", "le micro"), ("#bouton-envoyer", "le bouton envoyer")):
        bx = boite(pa, sel)
        b.verifier(bx["x"] >= 0 and bx["r"] <= 402 and bx["b"] <= 874, f"{nom} est dans l'écran", str(bx))
    for sel, nom in (("#bouton-joindre", "le trombone"), ("#bouton-vocal", "le micro")):
        bx = boite(pa, sel)
        b.verifier(bx["w"] >= 40 and bx["h"] >= 40, f"{nom} est assez grand pour le doigt", f"{bx['w']}×{bx['h']}")
    pa.screenshot(path="/tmp/ph-mp-barre.png")

    print("— message vocal")
    pa.click("#bouton-vocal")
    pa.wait_for_selector("#vocal-barre:not([hidden])", timeout=6000)
    pa.wait_for_timeout(1700)
    vb = boite(pa, "#vocal-barre")
    b.verifier(vb["r"] <= 402 and vb["h"] >= 40, "la barre d'enregistrement tient et se voit", str(vb))
    for sel, nom in (("#vocal-annuler", "annuler"), ("#vocal-envoyer", "envoyer")):
        bx = boite(pa, sel)
        b.verifier(bx["w"] >= 40 and bx["h"] >= 40 and bx["r"] <= 402, f"« {nom} » est assez grand et dans l'écran", str(bx))
    pa.screenshot(path="/tmp/ph-mp-enregistre.png")
    pa.click("#vocal-envoyer")
    pa.wait_for_selector("#messages .lecteur.vocal", timeout=10000)
    lc = boite(pa, "#messages .lecteur.vocal")
    b.verifier(lc["r"] <= 402 and lc["h"] >= 40, "le lecteur vocal tient dans l'écran", str(lc))
    pb.wait_for_selector("#messages .lecteur.vocal", timeout=12000)
    b.verifier(True, "bob reçoit le message vocal")

    print("— fichier et image")
    pa.set_input_files("#fichier-a-joindre", [{"name": "un-nom-de-fichier-vraiment-tres-long-pour-voir-ce-que-ca-donne-sur-iphone.pdf", "mimeType": "application/pdf", "buffer": b"%PDF-1.4 test"},
                                              {"name": "point.png", "mimeType": "image/png", "buffer": PNG}])
    pa.wait_for_selector("#pieces-jointes .piece.pret >> text=point.png", timeout=8000)
    pb_ = boite(pa, "#pieces-jointes")
    b.verifier(pb_["r"] <= 402, "la barre des fichiers en attente tient dans l'écran", str(pb_))
    pa.screenshot(path="/tmp/ph-mp-attente.png")
    pa.fill("#texte-message", "deux fichiers")
    pa.click("#bouton-envoyer")
    pa.wait_for_selector("#messages img.piece-image", timeout=10000)
    pa.wait_for_selector("#messages .piece-fichier", timeout=10000)
    b.verifier(not deborde(pa), "rien ne dépasse sur les côtés")
    pa.wait_for_timeout(500)
    pa.screenshot(path="/tmp/ph-mp-messages.png")
    pb.wait_for_selector("#messages .piece-fichier >> text=un-nom-de-fichier", timeout=12000)
    b.verifier(True, "bob reçoit le PDF")

    print("— supprimer en touchant son message")
    msg = pa.locator("#messages .msg", has=pa.locator(".bulle", has_text="deux fichiers")).first
    msg.locator(".bulle").tap()
    pa.wait_for_selector("#messages .msg.touche .msg-actions .supprimer", timeout=4000)
    sup = pa.locator("#messages .msg.touche .msg-actions .supprimer").first
    bx = sup.bounding_box()
    b.verifier(bx and bx["width"] >= 40 and bx["x"] + bx["width"] <= 402, "le bouton supprimer est touchable et dans l'écran", str(bx))
    pa.screenshot(path="/tmp/ph-mp-supprimer.png")
    sup.tap()
    pa.wait_for_selector(".voile-modale >> text=Supprimer ce message")
    pa.wait_for_timeout(500)
    mb = boite(pa, ".voile-modale .modale")
    b.verifier(mb["x"] >= 0 and mb["r"] <= 402 and mb["b"] <= 874, "la confirmation tient dans l'écran", str(mb))
    pa.click(".voile-modale button:has-text('Supprimer')")
    pa.wait_for_function("![...document.querySelectorAll('#messages .bulle')].some(e => e.innerText.includes('deux fichiers'))", timeout=6000)
    pb.wait_for_function("![...document.querySelectorAll('#messages .bulle')].some(e => e.innerText.includes('deux fichiers'))", timeout=12000)
    b.verifier(True, "supprimé chez alice et chez bob")

    print("— recherche")
    pa.click("#bouton-retour")
    pa.wait_for_selector("#bouton-nouvelle-conversation", state="visible")
    pa.wait_for_selector("#bouton-recherche", state="visible")
    pa.click("#bouton-recherche")
    pa.wait_for_selector("#voile-recherche:not([hidden])", timeout=4000)
    pa.fill("#recherche-texte", "coucou")
    pa.wait_for_function("document.querySelector('#recherche-resultats')?.innerText.includes('Coucou Alice')", timeout=6000)
    rc = boite(pa, ".recherche")
    b.verifier(rc["x"] >= 0 and rc["r"] <= 402 and rc["y"] >= 0, "la recherche tient dans l'écran", str(rc))
    pa.screenshot(path="/tmp/ph-mp-recherche.png")
    pa.locator("#recherche-resultats .resultat").first.tap()
    pa.wait_for_selector("#voile-recherche", state="hidden", timeout=4000)
    pa.wait_for_selector("#bouton-retour", state="visible", timeout=4000)
    b.verifier(pa.evaluate("document.querySelector('#ecran-chat').dataset.panneau") == "conversation", "ouvrir un résultat montre la conversation")

    print("— erreurs")
    for nom in ("alice", "bob"):
        b.verifier(not m.erreurs[nom], f"aucune erreur console chez {nom}", str(m.erreurs[nom][:3]))
    m.arreter()
sys.exit(b.fin())
