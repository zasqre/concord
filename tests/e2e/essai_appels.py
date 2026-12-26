"""Appels : salon vocal à 2 puis 3 (maillage WebRTC), micro/casque/caméra, départ, appel direct
(accepter, refuser, raccrocher avant réponse). Les vrais flux audio/vidéo sont mesurés avec les
statistiques WebRTC de Chrome (micro et caméra factices)."""
import sys, os
sys.path.insert(0, os.path.dirname(__file__))
from harnais import *

b = Bilan()


def tuiles(page):
    return page.locator("#appel .tuile").count()


def rejoindre_vocal(page):
    page.click("#liste-salons .salon.vocal")
    page.wait_for_selector("#barre-vocale:not([hidden])", timeout=8000)


def nb_connectees(page):
    return stats_media(page)["connectees"]


with Monde(["alice", "bob", "carol"]) as m:
    pa, pb, pc = m.ouvrir("alice"), m.ouvrir("bob"), m.ouvrir("carol")
    s_inscrire(m, "alice", "alice", m.code_premier)
    s_inscrire(m, "bob", "bob")
    s_inscrire(m, "carol", "carol")
    creer_communaute(pa, "Studio")
    code = inviter(pa)
    rejoindre(pb, code)
    rejoindre(pc, code)
    for p in (pa, pb, pc):
        p.wait_for_selector("#liste-salons .salon.vocal")

    print("— salon vocal à deux")
    rejoindre_vocal(pa)
    b.verifier(pa.locator("#appel").is_visible(), "alice voit l'écran d'appel en rejoignant")
    pa.wait_for_function("document.querySelectorAll('#liste-salons .vocal-participant').length === 1", timeout=8000)
    rejoindre_vocal(pb)
    pa.wait_for_function("document.querySelectorAll('#appel .tuile').length === 2", timeout=10000)
    pb.wait_for_function("document.querySelectorAll('#appel .tuile').length === 2", timeout=10000)
    b.verifier(True, "deux tuiles de chaque côté")
    pa.wait_for_selector('#barre-vocale[data-etat="ok"]', timeout=20000)
    pb.wait_for_selector('#barre-vocale[data-etat="ok"]', timeout=20000)
    b.verifier(True, "les deux barres affichent « connecté »")
    sa = attendre_lien(pa, 1)
    sb = attendre_lien(pb, 1)
    b.verifier(sa["liens_audio_ok"] == 1 and sb["liens_audio_ok"] == 1, "le son circule dans les deux sens sur la liaison", f"alice={sa} bob={sb}")
    b.verifier(sa["connectees"] == 1 and sb["connectees"] == 1, "une connexion WebRTC établie par personne", f"{sa['connectees']}/{sb['connectees']}")
    pa.screenshot(path="/tmp/e2e-appel2.png")
    b.verifier(pb.locator('#liste-salons .vocal-participant').count() == 2, "la liste des salons montre les deux connectés")

    print("— micro et casque")
    pa.click("#appel-micro")
    pb.wait_for_function("[...document.querySelectorAll('#appel .tuile')].some(t => /micro coupé/.test(t.getAttribute('aria-label')||''))", timeout=8000)
    b.verifier(True, "bob voit que le micro d'alice est coupé")
    b.verifier(pa.get_attribute("#appel-micro", "aria-pressed") == "true", "le bouton micro d'alice est enfoncé")
    pa.click("#appel-micro")
    pb.wait_for_function("![...document.querySelectorAll('#appel .tuile')].some(t => /micro coupé/.test(t.getAttribute('aria-label')||''))", timeout=8000)
    b.verifier(True, "le micro est réactivé chez bob")
    pb.click("#appel-casque")
    pa.wait_for_function("document.querySelectorAll('#liste-salons .vocal-participant [data-icone=casque_barre], #liste-salons .vocal-participant svg').length > 0", timeout=8000)
    pb.click("#appel-casque")
    b.verifier(pb.get_attribute("#appel-casque", "aria-pressed") == "false", "le casque se réactive")

    print("— caméra")
    pa.click("#appel-camera")
    st = attendre_media(pb, "video_recu", mini=3000)
    b.verifier(st["video_recu"] > 3000 and st["images_video"] > 0, "bob reçoit la vidéo d'alice (octets et images décodées)", str(st))
    pb.wait_for_function("[...document.querySelectorAll('#appel .tuile')].some(t => /caméra active/.test(t.getAttribute('aria-label')||''))", timeout=8000)
    b.verifier(True, "la tuile d'alice annonce « caméra active »")
    pb.screenshot(path="/tmp/e2e-appel-camera.png")
    pa.click("#appel-camera")
    pb.wait_for_function("![...document.querySelectorAll('#appel .tuile')].some(t => /caméra active/.test(t.getAttribute('aria-label')||''))", timeout=8000)
    b.verifier(True, "la caméra éteinte est vue par bob")

    print("— un troisième arrive (maillage)")
    rejoindre_vocal(pc)
    for p in (pa, pb, pc):
        p.wait_for_function("document.querySelectorAll('#appel .tuile').length === 3", timeout=10000)
    b.verifier(True, "trois tuiles partout")
    for p in (pa, pb, pc):
        p.wait_for_function("(async () => (await Promise.all(window.__pcs.filter(x => x.connectionState !== 'closed').map(async x => x.connectionState))).filter(s => s === 'connected').length === 2)()", timeout=25000)
    b.verifier(True, "chacun a deux connexions établies")
    st = {n: attendre_lien(p, 2) for n, p in (("alice", pa), ("bob", pb), ("carol", pc))}
    b.verifier(all(v["liens_audio_ok"] == 2 for v in st.values()), "chacune des deux liaisons de chacun porte du son dans les deux sens", str({k: v["liens_audio_ok"] for k, v in st.items()}))
    pc.screenshot(path="/tmp/e2e-appel3.png")

    print("— départ")
    pa.click("#appel-raccrocher")
    pa.wait_for_selector("#barre-vocale", state="hidden", timeout=6000)
    for p in (pb, pc):
        p.wait_for_function("document.querySelectorAll('#appel .tuile').length === 2", timeout=10000)
    b.verifier(True, "alice quitte : il reste deux tuiles chez bob et carol")
    pb.wait_for_function("document.querySelectorAll('#liste-salons .vocal-participant').length === 2", timeout=8000)
    pb.click("#appel-raccrocher"); pc.click("#appel-raccrocher")
    pa.wait_for_function("document.querySelectorAll('#liste-salons .vocal-participant').length === 0", timeout=8000)
    b.verifier(True, "le salon se vide pour tout le monde")
    b.verifier(pa.evaluate("window.__pcs.every(p => p.connectionState === 'closed')"), "alice a fermé toutes ses connexions WebRTC")
    b.verifier(pb.evaluate("window.__pcs.every(p => p.connectionState === 'closed')"), "bob aussi")

    print("— appel direct : accepter")
    carte_de(pa, "bob")
    pa.click(".carte-membre >> text=Appeler")
    pb.wait_for_selector("#accepter-appel", timeout=10000)
    b.verifier("alice" in pb.inner_text(".appel-entrant"), "bob voit « alice » dans la carte d'appel entrant", pb.inner_text(".appel-entrant"))
    pb.screenshot(path="/tmp/e2e-appel-entrant.png")
    pb.click("#accepter-appel")
    pa.wait_for_selector('#barre-vocale[data-etat="ok"]', timeout=20000)
    pb.wait_for_selector('#barre-vocale[data-etat="ok"]', timeout=20000)
    b.verifier(attendre_lien(pa, 1)["liens_audio_ok"] == 1 and attendre_lien(pb, 1)["liens_audio_ok"] == 1, "le son circule dans les deux sens dans l'appel direct")
    pb.click("#appel-raccrocher")
    pb.wait_for_selector("#barre-vocale", state="hidden", timeout=10000)
    # Quitter n'interrompt PAS l'appel de l'autre personne : alice reste dans l'appel, seule, avec un compte à rebours.
    pa.wait_for_function("document.querySelector('#appel-attente-texte')?.innerText.includes('a quitté')", timeout=10000)
    b.verifier(pa.locator("#barre-vocale:not([hidden])").count() == 1, "quand bob quitte, l'appel reste ouvert chez alice")
    pa.wait_for_function("/se ferme dans [0-4]:\\d\\d/.test(document.querySelector('#appel-compte')?.innerText || '')", timeout=10000)
    b.verifier(True, "alice voit le compte à rebours avant la fermeture")
    pa.click("#appel-raccrocher")
    pa.wait_for_selector("#barre-vocale", state="hidden", timeout=10000)
    b.verifier(True, "quand alice quitte aussi, plus personne : l'appel est terminé")

    print("— appel direct : refuser")
    pa.evaluate("document.querySelector('#appel')?.hidden || 0")
    carte_de(pa, "bob")
    pa.click(".carte-membre >> text=Appeler")
    pb.wait_for_selector("#refuser-appel", timeout=10000)
    pb.click("#refuser-appel")
    pa.wait_for_selector("#barre-vocale", state="hidden", timeout=10000)
    b.verifier(True, "bob refuse : l'appel s'arrête chez alice")
    pb.wait_for_selector("#refuser-appel", state="detached", timeout=5000)

    print("— appel direct : raccrocher avant la réponse")
    carte_de(pa, "bob")
    pa.click(".carte-membre >> text=Appeler")
    pb.wait_for_selector("#accepter-appel", timeout=10000)
    pa.click("#appel-raccrocher")
    pb.wait_for_selector("#accepter-appel", state="detached", timeout=10000)
    b.verifier(True, "alice raccroche avant la réponse : la carte d'appel disparaît chez bob")

    print("— partage d'écran (selon ce que Chrome sans écran permet)")
    rejoindre_vocal(pa); rejoindre_vocal(pb)
    pb.wait_for_selector('#barre-vocale[data-etat="ok"]', timeout=20000)
    pa.click("#appel-ecran")
    pa.wait_for_timeout(2500)
    toast = pa.inner_text(".toast") if pa.locator(".toast").count() else ""
    actif = pa.get_attribute("#appel-ecran", "aria-pressed")
    print(f"   (info) partage d'écran : aria-pressed={actif!r} toast={toast!r}")
    b.verifier(actif == "true" or toast.strip() != "", "le partage démarre, ou la personne reçoit une explication claire", toast)
    pa.click("#appel-raccrocher"); pb.click("#appel-raccrocher")

    for n in ("alice", "bob", "carol"):
        b.verifier(not m.erreurs[n], f"aucune erreur console chez {n}", str(m.erreurs[n][:3]))
    for n in list(m.pages):
        if m.pages[n].locator("#ecran-chat:not([hidden])").count():
            b.verifier(texte_suspect(m.pages[n]) is None, f"aucun « null » ni « undefined » affiché chez {n}", str(texte_suspect(m.pages[n])))
sys.exit(b.fin())
