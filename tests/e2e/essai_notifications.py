"""Notifications de bureau, dans un vrai navigateur contre le vrai serveur (le plugin du système est simulé : les bulles
sont rangées dans window.__NOTIFS). Quand en montrer, ce qu'elles disent, et quand les taire."""
import sys, os
sys.path.insert(0, os.path.dirname(__file__))
from harnais import *

b = Bilan()


def bulles(page):
    return page.evaluate("window.__NOTIFS ?? []")


def vider(page):
    page.evaluate("window.__NOTIFS = []")


def attendre_bulles(page, n, delai=6000):
    try:
        page.wait_for_function(f"(window.__NOTIFS ?? []).length >= {n}", timeout=delai)
    except Exception:
        pass
    return bulles(page)


def rien_pendant(page, ms=1800):
    page.wait_for_timeout(ms)
    return bulles(page)


def reglage(page, selecteur, valeur=None):
    """Un interrupteur est invisible : on clique sa piste. Un champ texte : on le remplit."""
    if valeur is None:
        page.click(f"{selecteur} + .piste-inter")
    else:
        page.fill(selecteur, valeur)
        page.dispatch_event(selecteur, "change")


def ouvrir_reglages_notifs(page):
    page.click("#bouton-reglages"); page.wait_for_selector("#voile:not([hidden])")
    page.click("#onglet-notifications"); page.wait_for_selector("#page-notifications:not([hidden])")


def fermer_reglages(page):
    page.keyboard.press("Escape")
    page.wait_for_selector("#voile", state="hidden", timeout=4000)


with Monde(["alice", "bob"]) as m:
    pa, pb = m.ouvrir("alice"), m.ouvrir("bob")
    s_inscrire(m, "alice", "alice", m.code_premier)
    s_inscrire(m, "bob", "bob")
    creer_communaute(pa, "La bande")
    rejoindre(pb, inviter(pa))
    pb.wait_for_selector("#liste-salons .salon")
    pa.wait_for_selector("#liste-salons .salon")

    # Alice est « ailleurs » : Concord n'est pas devant elle.
    pa.evaluate("document.hasFocus = () => false")
    vider(pa)

    print("— par défaut : seulement les mentions")
    ecrire(pb, "salut tout le monde")
    pa.wait_for_timeout(300)
    b.verifier(len(rien_pendant(pa)) == 0, "un message ordinaire ne fait pas de bulle")
    ecrire(pb, "@alice tu es là ?")
    n = attendre_bulles(pa, 1)
    b.verifier(len(n) == 1, "une mention fait une bulle", str(n))
    if n:
        b.verifier("bob" in n[0]["title"] and "La bande" in n[0]["title"], "le titre dit qui et où", n[0]["title"])
        b.verifier(n[0]["body"] == "@alice tu es là ?", "le corps montre le message", n[0]["body"])

    print("— plusieurs messages d'un coup : une seule bulle")
    vider(pa)
    for i in range(3):
        ecrire(pb, f"@alice urgent {i}")
    n = attendre_bulles(pa, 1)
    pa.wait_for_timeout(1500)
    n = bulles(pa)
    b.verifier(len(n) == 1 and "3 nouveaux messages" in n[0]["body"], "trois mentions rapprochées → « 3 nouveaux messages »", str(n))

    print("— la fenêtre est devant : la pastille suffit")
    vider(pa)
    pa.evaluate("document.hasFocus = () => true")
    ecrire(pb, "@alice et là ?")
    b.verifier(len(rien_pendant(pa)) == 0, "aucune bulle quand Concord est devant")
    pa.evaluate("document.hasFocus = () => false")

    print("— réglages : texte masqué, tous les messages")
    ouvrir_reglages_notifs(pa)
    b.verifier(pa.is_checked("#notif-apercu"), "le texte dans la bulle est activé par défaut")
    reglage(pa, "#notif-apercu")
    b.verifier(not pa.is_checked("#notif-apercu"), "on peut le couper")
    fermer_reglages(pa)
    vider(pa)
    ecrire(pb, "@alice mon code est 1234")
    n = attendre_bulles(pa, 1)
    b.verifier(len(n) == 1 and n[0]["body"] == "T'a mentionné", "sans aperçu : « T'a mentionné »", str(n))
    b.verifier("1234" not in str(n), "le texte du message n'est nulle part dans la bulle")

    ouvrir_reglages_notifs(pa)
    pa.click('input[name="prevenir"][value="tous"] + .choix-rond')
    reglage(pa, "#notif-apercu")  # on remet l'aperçu
    fermer_reglages(pa)
    vider(pa)
    ecrire(pb, "message sans mention")
    n = attendre_bulles(pa, 1)
    b.verifier(len(n) == 1 and n[0]["body"] == "message sans mention", "« Tous les messages » : une bulle même sans mention", str(n))

    print("— mode nuit")
    ouvrir_reglages_notifs(pa)
    reglage(pa, "#notif-nuit")
    reglage(pa, "#nuit-de", "00:00")
    reglage(pa, "#nuit-a", "23:58")
    fermer_reglages(pa)
    vider(pa)
    ecrire(pb, "@alice il est tard")
    b.verifier(len(rien_pendant(pa)) == 0, "pendant les heures de nuit, aucune bulle")
    ouvrir_reglages_notifs(pa)
    reglage(pa, "#notif-nuit")
    fermer_reglages(pa)

    print("— bulles coupées")
    ouvrir_reglages_notifs(pa)
    reglage(pa, "#notif-bureau")
    b.verifier(not pa.is_checked("#notif-bureau"), "l'interrupteur « Notifications sur le bureau » s'éteint")
    fermer_reglages(pa)
    vider(pa)
    ecrire(pb, "@alice dernier essai")
    b.verifier(len(rien_pendant(pa)) == 0, "interrupteur éteint : aucune bulle, même pour une mention")
    ouvrir_reglages_notifs(pa)
    reglage(pa, "#notif-bureau")
    fermer_reglages(pa)

    print("— message privé")
    vider(pa)
    carte_de(pb, "alice")
    pb.click(".carte-membre >> text=Envoyer un message privé")
    pb.wait_for_selector("#panneau-mp:not([hidden])")
    ecrire(pb, "psst, en privé")
    n = attendre_bulles(pa, 1, 12000)
    b.verifier(len(n) == 1 and n[0]["title"] == "bob" and n[0]["body"] == "psst, en privé", "un message privé fait une bulle (titre = la personne)", str(n))

    print("— appel entrant")
    vider(pa)
    pb.click('#rail-liste [title="La bande"]')  # retour dans la communauté pour ouvrir la carte d'alice
    pb.wait_for_selector("#liste-salons .salon")
    carte_de(pb, "alice")
    pb.click(".carte-membre >> text=Appeler")
    n = attendre_bulles(pa, 1, 12000)
    b.verifier(len(n) == 1 and n[0]["title"] == "bob" and "appelle" in n[0]["body"], "un appel fait une bulle", str(n))
    pa.wait_for_selector("#refuser-appel", timeout=8000)
    pa.click("#refuser-appel")

    print("— sortie propre")
    b.verifier(not m.erreurs["alice"] and not m.erreurs["bob"], "aucune erreur dans la console", str(m.erreurs))

sys.exit(b.fin())
