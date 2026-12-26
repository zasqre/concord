"""Appels directs, nouvelles règles :
  • on peut appeler quelqu'un de hors ligne (l'appel reste ouvert et sonne à sa connexion) ;
  • quitter un appel ne le coupe pas pour l'autre personne, qui peut le rejoindre depuis la conversation ;
  • quand une seule personne reste, l'appel se ferme tout seul au bout du délai (ici 9 s au lieu de 5 min) ;
  • un appel sans réponse devient « manqué » pour tout le monde ;
  • une carte « X t'appelle » ne reste jamais affichée si l'appel est fini (événement perdu).
"""
import sys, os
sys.path.insert(0, os.path.dirname(__file__))
from harnais import *

b = Bilan()


def appeler(page, pseudo):
    carte_de(page, pseudo)
    page.click(".carte-membre >> text=Appeler")


def ouvrir_mp(page, pseudo):
    carte_de(page, pseudo)
    page.click(".carte-membre >> text=Envoyer un message privé")
    page.wait_for_selector("#panneau-mp:not([hidden])")


with Monde(["alice", "bob", "carol"], extra_env={"CONCORD_DELAI_APPEL_SEUL_MS": "9000"}) as m:
    pa, pb, pc = m.ouvrir("alice"), m.ouvrir("bob"), m.ouvrir("carol")
    s_inscrire(m, "alice", "alice", m.code_premier)
    s_inscrire(m, "bob", "bob")
    s_inscrire(m, "carol", "carol")
    creer_communaute(pa, "Studio")
    code = inviter(pa)
    rejoindre(pb, code)
    rejoindre(pc, code)
    for p in (pa, pb, pc):
        p.wait_for_selector("#liste-salons .salon")

    print("— appeler quelqu'un de hors ligne")
    se_deconnecter(pb)
    pa.wait_for_timeout(1200)
    appeler(pa, "bob")
    pa.wait_for_selector("#appel-attente-texte", timeout=8000)
    texte = pa.inner_text("#appel-attente-texte")
    b.verifier("pas connectée" in texte, "alice est prévenue que bob n'est pas connecté, sans erreur", texte)
    b.verifier(pa.locator("#barre-vocale:not([hidden])").count() == 1, "l'appel reste ouvert (barre d'appel visible)")
    pa.wait_for_function("/se ferme dans [0-9]:\\d\\d/.test(document.querySelector('#appel-compte')?.innerText || '')", timeout=8000)
    b.verifier(True, "le compte à rebours est affiché")
    # Il revient dans les 9 secondes : ça sonne chez lui.
    se_connecter(m, "bob", "bob")
    pb.wait_for_selector("#accepter-appel", timeout=15000)
    b.verifier("alice" in pb.inner_text(".appel-entrant"), "à sa connexion, bob voit qu'alice l'appelle", pb.inner_text(".appel-entrant"))
    pb.screenshot(path="/tmp/e2e-appel-horsligne-entrant.png")
    pb.click("#accepter-appel")
    pa.wait_for_selector('#barre-vocale[data-etat="ok"]', timeout=20000)
    pb.wait_for_selector('#barre-vocale[data-etat="ok"]', timeout=20000)
    b.verifier(attendre_lien(pa, 1)["liens_audio_ok"] == 1 and attendre_lien(pb, 1)["liens_audio_ok"] == 1,
               "l'appel démarré hors ligne est bien établi : le son circule dans les deux sens")

    print("— quitter ne coupe pas l'appel de l'autre")
    pb.click("#appel-raccrocher")
    pb.wait_for_selector("#barre-vocale", state="hidden", timeout=8000)
    pa.wait_for_function("document.querySelector('#appel-attente-texte')?.innerText.includes('a quitté')", timeout=8000)
    b.verifier(pa.locator("#barre-vocale:not([hidden])").count() == 1, "alice est toujours dans l'appel")
    b.verifier(pa.locator("#appel-attente-texte").inner_text().startswith("bob"), "elle voit « bob a quitté l'appel »")
    ouvrir_mp(pb, "alice")
    pb.wait_for_selector("#bouton-rejoindre-appel:not([hidden])", timeout=8000)
    b.verifier("Rejoindre l'appel" in pb.inner_text("#bouton-rejoindre-appel"), "bob voit « Rejoindre l'appel » dans la conversation", pb.inner_text("#bouton-rejoindre-appel"))
    pb.screenshot(path="/tmp/e2e-appel-rejoindre.png")
    pb.click("#bouton-rejoindre-appel")
    pa.wait_for_function("document.querySelectorAll('#appel .tuile').length === 2", timeout=15000)
    pb.wait_for_selector('#barre-vocale[data-etat="ok"]', timeout=20000)
    pa.wait_for_selector('#barre-vocale[data-etat="ok"]', timeout=20000)
    b.verifier(attendre_lien(pa, 1)["liens_audio_ok"] == 1 and attendre_lien(pb, 1)["liens_audio_ok"] == 1,
               "bob est revenu dans l'appel : le son circule à nouveau")
    b.verifier(pa.locator("#appel-entrant:not([hidden])").count() == 0, "alice n'a pas été « rappelée » : c'est le même appel")
    b.verifier(pb.locator("#bouton-rejoindre-appel:not([hidden])").count() == 0, "le bouton disparaît une fois dans l'appel")

    print("— une seule personne reste : l'appel se ferme au bout du délai")
    pb.click("#appel-raccrocher")
    pb.wait_for_selector("#barre-vocale", state="hidden", timeout=8000)
    pa.wait_for_selector("#barre-vocale", state="hidden", timeout=20000)
    b.verifier(True, "alice, seule, voit l'appel se fermer tout seul")
    pb.wait_for_selector("#bouton-rejoindre-appel", state="hidden", timeout=8000)
    b.verifier(True, "le bouton « Rejoindre » disparaît chez bob : l'appel est terminé")

    print("— appel sans réponse : manqué pour les deux")
    appeler(pa, "carol")
    pc.wait_for_selector("#accepter-appel", timeout=10000)
    pa.wait_for_function("document.querySelector('#appel-attente-texte')?.innerText.includes('Ça sonne')", timeout=8000)
    b.verifier(True, "alice voit « Ça sonne… »")
    pc.wait_for_selector("#accepter-appel", state="detached", timeout=20000)
    pa.wait_for_selector("#barre-vocale", state="hidden", timeout=20000)
    b.verifier(True, "personne ne répond : la carte disparaît chez carol et l'appel se ferme chez alice")

    print("— appel annulé avant la fin de la sonnerie")
    appeler(pa, "carol")
    pc.wait_for_selector("#accepter-appel", timeout=10000)
    pa.click("#appel-raccrocher")
    pc.wait_for_selector("#accepter-appel", state="detached", timeout=10000)
    pa.wait_for_selector("#barre-vocale", state="hidden", timeout=10000)
    b.verifier(True, "alice raccroche : la carte d'appel disparaît chez carol")

    print("— plus d'appel « fantôme » si l'événement de fin est perdu")
    appeler(pa, "carol")
    pc.wait_for_selector("#accepter-appel", timeout=10000)
    m.contextes["carol"].set_offline(True)   # carol « perd le réseau » (application en arrière-plan)
    pc.wait_for_timeout(500)
    pa.click("#appel-raccrocher")            # pendant ce temps, l'appel est annulé
    pa.wait_for_selector("#barre-vocale", state="hidden", timeout=10000)
    pa.wait_for_timeout(500)
    m.contextes["carol"].set_offline(False)
    pc.wait_for_selector("#accepter-appel", state="detached", timeout=25000)
    b.verifier(True, "au retour du réseau, la carte « alice t'appelle » disparaît toute seule (aucun appel fantôme)")

    print("— on peut rappeler normalement après tout ça")
    appeler(pa, "bob")
    pb.wait_for_selector("#accepter-appel", timeout=10000)
    pb.click("#accepter-appel")
    pa.wait_for_selector('#barre-vocale[data-etat="ok"]', timeout=20000)
    pb.wait_for_selector('#barre-vocale[data-etat="ok"]', timeout=20000)
    b.verifier(True, "un nouvel appel s'établit sans souci")
    pa.click("#appel-raccrocher"); pb.click("#appel-raccrocher")
    pa.wait_for_selector("#barre-vocale", state="hidden", timeout=8000)

    for n in ("alice", "bob", "carol"):
        b.verifier(not m.erreurs[n], f"aucune erreur console chez {n}", str(m.erreurs[n][:3]))
    for n in list(m.pages):
        if m.pages[n].locator("#ecran-chat:not([hidden])").count():
            b.verifier(texte_suspect(m.pages[n]) is None, f"aucun « null » ni « undefined » affiché chez {n}", str(texte_suspect(m.pages[n])))
sys.exit(b.fin())
