"""0.5.0 — appels : main levée en salon vocal, réduction du bruit, enregistrement d'un appel direct avec accord."""
import sys, os, re, glob
sys.path.insert(0, os.path.dirname(__file__))
from harnais import *

b = Bilan()


def rejoindre_vocal(page):
    page.click("#liste-salons .salon.vocal")
    page.wait_for_selector("#barre-vocale:not([hidden])", timeout=8000)


def appeler(page, pseudo):
    carte_de(page, pseudo)
    page.click(".carte-membre >> text=Appeler")


def chemin_dans_toast(page, sauf=None):
    """Le chemin annoncé par le message « Enregistrement gardé » (en ignorant celui d'un message plus ancien encore affiché)."""
    page.wait_for_function(
        "(sauf) => [...document.querySelectorAll('.toast')].some(t => t.innerText.includes('Enregistrement gardé') && (!sauf || !t.innerText.includes(sauf)))",
        arg=sauf, timeout=15000)
    for t in page.locator(".toast").all_inner_texts():
        if "Enregistrement gardé" in t and (not sauf or sauf not in t):
            return t.split("gardé :", 1)[1].strip()


with Monde(["alice", "bob"]) as m:
    pa, pb = m.ouvrir("alice", 1280, 900), m.ouvrir("bob", 1280, 900)
    s_inscrire(m, "alice", "alice", m.code_premier)
    s_inscrire(m, "bob", "bob")
    creer_communaute(pa, "Studio")
    code = inviter(pa)
    rejoindre(pb, code)
    for p in (pa, pb):
        p.wait_for_selector("#liste-salons .salon.vocal")

    print("— main levée dans un salon vocal")
    rejoindre_vocal(pa)
    rejoindre_vocal(pb)
    pa.wait_for_function("document.querySelectorAll('#appel .tuile').length === 2", timeout=10000)
    pb.wait_for_function("document.querySelectorAll('#appel .tuile').length === 2", timeout=10000)
    b.verifier(pa.locator("#appel-main").count() == 1 and pb.locator("#appel-main").count() == 1, "le bouton « main levée » est dans les contrôles du salon vocal")
    pa.click("#appel-main")
    pb.wait_for_selector("#appel .tuile.main-levee", timeout=8000)
    b.verifier(pb.locator("#appel .tuile.main-levee").count() == 1, "bob voit la main d'alice sur sa tuile")
    pb.wait_for_selector(".toast:has-text('lève la main')", timeout=8000)
    b.verifier("alice" in pb.inner_text(".toast:has-text('lève la main')"), "bob est prévenu : « alice lève la main »")
    pb.wait_for_selector('.vocal-participant .ico[title="Main levée"]', timeout=8000)
    b.verifier(True, "l'icône apparaît aussi dans la liste du salon")
    b.verifier(pa.get_attribute("#appel-main", "aria-pressed") == "true", "chez alice le bouton est enfoncé")
    pb.screenshot(path="/tmp/v05-main-levee.png")
    pa.click("#appel-main")
    pb.wait_for_function("document.querySelectorAll('#appel .tuile.main-levee').length === 0", timeout=8000)
    b.verifier(True, "main baissée : l'icône disparaît chez bob")

    print("— réduction du bruit pendant l'appel")
    avant = pa.get_attribute("#appel-bruit", "aria-pressed")
    pa.click("#appel-bruit")
    pa.wait_for_function(f"document.querySelector('#appel-bruit').getAttribute('aria-pressed') !== '{avant}'", timeout=4000)
    b.verifier(pa.get_attribute("#appel-bruit", "aria-pressed") != avant, "le bouton change d'état")
    pa.click("#appel-bruit")
    pa.wait_for_function(f"document.querySelector('#appel-bruit').getAttribute('aria-pressed') === '{avant}'", timeout=4000)
    b.verifier(True, "et revient à l'état de départ")
    pa.click("#appel-raccrocher")
    pb.click("#appel-raccrocher")
    pa.wait_for_selector("#barre-vocale", state="hidden", timeout=8000)
    pb.wait_for_selector("#barre-vocale", state="hidden", timeout=8000)

    print("— enregistrement d'un appel direct")
    appeler(pa, "bob")
    pb.wait_for_selector("#accepter-appel", timeout=15000)
    pb.click("#accepter-appel")
    pa.wait_for_selector('#barre-vocale[data-etat="ok"]', timeout=20000)
    pb.wait_for_selector('#barre-vocale[data-etat="ok"]', timeout=20000)
    attendre_lien(pa, 1); attendre_lien(pb, 1)
    b.verifier(pa.locator("#appel-enreg").count() == 1 and pa.locator("#appel-main").count() == 0, "le bouton d'enregistrement est dans les appels directs (pas la main levée)")

    # 1) refus
    pa.click("#appel-enreg")
    pa.click('.voile-modale:last-child button:has-text("Demander")')
    pb.wait_for_selector("#enreg-accepter", timeout=8000)
    b.verifier("alice" in pb.inner_text(".modale-accueil") and "enregistrer" in pb.inner_text(".modale-accueil"), "bob voit la demande d'alice")
    b.verifier(pb.locator("#appel-enreg-bandeau:not([hidden])").count() == 0, "rien n'est enregistré tant qu'il n'a pas répondu")
    pb.screenshot(path="/tmp/v05-enreg-demande.png")
    pb.click("#enreg-refuser")
    pa.wait_for_selector(".toast:has-text('refusé')", timeout=8000)
    b.verifier(pa.locator("#appel-enreg-bandeau:not([hidden])").count() == 0 and pb.locator("#appel-enreg-bandeau:not([hidden])").count() == 0,
               "après un refus, aucun bandeau : rien n'est enregistré")
    b.verifier(len(glob.glob(os.path.join(m.dossier, "alice", "telechargements", "*"))) == 0, "aucun fichier n'a été créé")

    # 2) accord, puis bob retire son accord
    pa.click("#appel-enreg")
    pa.click('.voile-modale:last-child button:has-text("Demander")')
    pb.wait_for_selector("#enreg-accepter", timeout=8000)
    pb.click("#enreg-accepter")
    pa.wait_for_selector("#appel-enreg-bandeau:not([hidden])", timeout=8000)
    pb.wait_for_selector("#appel-enreg-bandeau:not([hidden])", timeout=8000)
    b.verifier("Tu enregistres" in pa.inner_text("#appel-enreg-bandeau"), "alice voit « Tu enregistres cet appel »", pa.inner_text("#appel-enreg-bandeau"))
    b.verifier("alice enregistre" in pb.inner_text("#appel-enreg-bandeau"), "bob voit « alice enregistre cet appel »", pb.inner_text("#appel-enreg-bandeau"))
    b.verifier(pa.locator("#barre-vocale.enregistre").count() == 1 and pb.locator("#barre-vocale.enregistre").count() == 1, "la barre d'appel est marquée en rouge des deux côtés")
    pa.screenshot(path="/tmp/v05-enreg-alice.png")
    pb.screenshot(path="/tmp/v05-enreg-bob.png")
    pa.wait_for_timeout(4500)
    pb.click("#appel-enreg-stop")
    chemin1 = chemin_dans_toast(pa)
    b.verifier(os.path.isfile(chemin1) and os.path.getsize(chemin1) > 4000, f"le fichier existe et contient du son ({os.path.getsize(chemin1) if os.path.isfile(chemin1) else 0} octets)", chemin1)
    entete = open(chemin1, "rb").read(4)
    b.verifier(entete == b"\x1a\x45\xdf\xa3", "c'est un vrai fichier audio WebM", str(entete))
    b.verifier(chemin1.startswith(os.path.join(m.dossier, "alice", "telechargements")), "il est dans Téléchargements, sur l'appareil d'alice")
    b.verifier(not glob.glob(os.path.join(m.dossier, "bob", "telechargements", "*")), "rien n'est gardé chez bob")
    pa.wait_for_function("document.querySelector('#appel-enreg-bandeau').hidden", timeout=4000)
    pb.wait_for_function("document.querySelector('#appel-enreg-bandeau').hidden", timeout=4000)
    b.verifier(True, "les deux bandeaux ont disparu quand bob a retiré son accord")

    # 3) accord, puis alice raccroche : le fichier est gardé quand même
    pa.click("#appel-enreg")
    pa.click('.voile-modale:last-child button:has-text("Demander")')
    pb.wait_for_selector("#enreg-accepter", timeout=8000)
    pb.click("#enreg-accepter")
    pa.wait_for_selector("#appel-enreg-bandeau:not([hidden])", timeout=8000)
    pa.wait_for_timeout(3500)
    pa.click("#appel-raccrocher")
    chemin2 = chemin_dans_toast(pa, sauf=chemin1)
    b.verifier(chemin2 != chemin1 and os.path.isfile(chemin2) and os.path.getsize(chemin2) > 3000, "en raccrochant, alice garde l'enregistrement (second fichier, le premier n'est pas écrasé)", chemin2)
    pb.wait_for_function("!document.querySelector('#appel-enreg-bandeau') || document.querySelector('#appel-enreg-bandeau').hidden", timeout=8000)
    b.verifier(True, "le bandeau disparaît aussi chez bob")

    print("— aucune erreur de script")
    for nom in ("alice", "bob"):
        graves = [e for e in m.erreurs[nom] if "favicon" not in e]
        b.verifier(not graves, f"{nom} : aucune erreur dans la console", str(graves[:3]))

sys.exit(b.fin())
