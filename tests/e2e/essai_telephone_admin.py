"""Téléphone : le bouton « Paramètres » de la communauté est visible, et plus aucune pastille ne reste coincée
quand on revient sur l'appli après un écran verrouillé."""
import sys, os
sys.path.insert(0, os.path.dirname(__file__))
from harnais import *

def cacher(page, cache):
    """Simule l'écran verrouillé (cache=True) ou l'appli qui revient devant (cache=False)."""
    page.evaluate("""c => {
      Object.defineProperty(document, 'hidden', { configurable: true, get: () => c });
      Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => c ? 'hidden' : 'visible' });
      document.dispatchEvent(new Event('visibilitychange'));
    }""", cache)

b = Bilan()
with Monde(["alice", "bob"]) as m:
    pa = m.ouvrir("alice", telephone=True)
    pb = m.ouvrir("bob", telephone=True)
    s_inscrire(m, "alice", "alice", m.code_premier)
    s_inscrire(m, "bob", "bob")
    creer_communaute(pa, "Duo")
    rejoindre(pb, inviter(pa))
    vers_liste(pa); vers_liste(pb)

    print("— le bouton Paramètres est visible sur téléphone")
    b.verifier(pa.is_visible("#comm-parametres"), "alice (propriétaire) voit l'engrenage à côté du nom de la communauté")
    box = pa.locator("#comm-parametres").bounding_box()
    b.verifier(box and box["width"] >= 44 and box["height"] >= 44 and box["x"] + box["width"] <= 402, "il est assez grand pour le doigt et reste dans l'écran", str(box))
    b.verifier(not pb.is_visible("#comm-parametres"), "bob (simple membre) ne le voit pas")
    pa.screenshot(path="/tmp/ph-liste-admin.png")
    pa.click("#comm-parametres")
    pa.wait_for_selector(".voile-modale .admin-menu", timeout=6000)
    b.verifier(True, "un seul appui ouvre le panneau d'administration")
    pa.screenshot(path="/tmp/ph-admin.png")
    fermer_modale(pa)

    print("— pastille coincée après un écran verrouillé")
    pb.click("#liste-salons .salon >> nth=0")
    pb.wait_for_selector("#bouton-retour", state="visible")
    cacher(pb, True)
    pa.click("#liste-salons .salon >> nth=0"); pa.wait_for_selector("#texte-message", state="visible")
    ecrire(pa, "salut @bob, tu es là ?")
    pb.wait_for_function("document.querySelectorAll('#messages .bulle').length >= 1", timeout=8000)
    pb.wait_for_timeout(300)
    nl = pb.evaluate("document.querySelector('#rail-liste .rail-pastille, #rail-liste .rail-point') ? 1 : 0")
    b.verifier(nl == 1, "pendant le verrouillage, le message compte comme non lu")
    cacher(pb, False)
    pb.wait_for_timeout(400)
    nl = pb.evaluate("document.querySelector('#rail-liste .rail-pastille, #rail-liste .rail-point') ? 1 : 0")
    b.verifier(nl == 0, "au retour sur l'appli, la pastille disparaît toute seule")

    print("— sur la liste, un message reste « non lu » jusqu'à ce qu'on ouvre le salon")
    pb.click("#bouton-retour")
    pb.wait_for_selector("#comm-entete", state="visible")
    ecrire(pa, "deuxième message")
    pb.wait_for_function("document.querySelector('#liste-salons .salon.non-lu')", timeout=8000)
    b.verifier(True, "le salon est marqué non lu dans la liste")
    pb.click("#liste-salons .salon >> nth=0")
    pb.wait_for_selector("#bouton-retour", state="visible")
    pb.wait_for_timeout(300)
    b.verifier(pb.evaluate("!document.querySelector('#liste-salons .salon.non-lu')"), "ouvrir le salon le marque lu")

    print("— erreurs")
    for nom in ("alice", "bob"):
        b.verifier(not m.erreurs[nom], f"aucune erreur console chez {nom}", str(m.erreurs[nom][:3]))
    m.arreter()
sys.exit(b.fin())
