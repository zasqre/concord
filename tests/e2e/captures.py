"""Prend des captures d'écran des écrans principaux (grand et petit écran) pour les regarder à l'œil."""
import sys, os
sys.path.insert(0, os.path.dirname(__file__))
from harnais import *

with Monde(["alice", "bob"]) as m:
    pa, pb = m.ouvrir("alice"), m.ouvrir("bob")
    s_inscrire(m, "alice", "alice", m.code_premier); s_inscrire(m, "bob", "bob")
    creer_communaute(pa, "Atelier"); code = inviter(pa); rejoindre(pb, code)
    pb.wait_for_selector("#liste-salons .salon")
    ecrire(pb, "Bonjour tout le monde, voici un message un peu plus long pour voir comment le texte revient à la ligne dans la bulle.")
    ecrire(pa, "Salut @bob !")
    pa.wait_for_selector("#messages .bulle >> text=Salut")
    def cap(page, nom):
        page.wait_for_timeout(700)
        page.screenshot(path=f"/tmp/cap-{nom}.png")
        bizarre = texte_suspect(page)
        print(("  ✗ texte suspect dans " + nom + " : " + repr(bizarre)) if bizarre else f"  ✓ {nom}")
    pa.click("#bouton-reglages"); pa.wait_for_selector("#voile:not([hidden])"); cap(pa, "reglages-compte")
    pa.click("#onglet-audio"); cap(pa, "reglages-audio")
    pa.keyboard.press("Escape"); pa.wait_for_selector("#voile", state="hidden")
    ouvrir_admin(pa, "general"); cap(pa, "admin-general")
    pa.click('.admin-menu [data-page="salons"]'); cap(pa, "admin-salons")
    pa.click('.admin-menu [data-page="membres"]'); cap(pa, "admin-membres")
    pa.click('.admin-menu [data-page="invitations"]'); cap(pa, "admin-invitations")
    fermer_modale(pa)
    carte_de(pa, "bob"); cap(pa, "carte-membre")
    pa.keyboard.press("Escape"); pa.keyboard.press("Escape")
    # petit écran
    pa.set_viewport_size({"width": 420, "height": 820}); pa.wait_for_timeout(500); cap(pa, "mobile-chat")
    pa.set_viewport_size({"width": 700, "height": 820}); pa.wait_for_timeout(500); cap(pa, "tablette-chat")
    pa.set_viewport_size({"width": 1280, "height": 800})
    pa.click("#bouton-reglages"); pa.wait_for_selector("#voile:not([hidden])")
    pa.set_viewport_size({"width": 420, "height": 820}); cap(pa, "mobile-reglages")
    # thème sombre
    pa.set_viewport_size({"width": 1280, "height": 800})
    pa.click("#onglet-apparence"); pa.wait_for_timeout(300); cap(pa, "reglages-apparence")
print("ok")
