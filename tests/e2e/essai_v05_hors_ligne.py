"""0.5.0 — hors ligne : les messages écrits sans réseau attendent, puis partent seuls ; et les phrases rapides du statut."""
import sys, os
sys.path.insert(0, os.path.dirname(__file__))
from harnais import *

b = Bilan()


def texte_bandeau(page):
    return page.inner_text("#bandeau-sortie-texte")


with Monde(["alice", "bob"]) as m:
    pa = m.ouvrir("alice", 1280, 900)
    pb = m.ouvrir("bob", 1280, 900)
    s_inscrire(m, "alice", "alice", m.code_premier)
    s_inscrire(m, "bob", "bob")
    creer_communaute(pa, "Metro")
    rejoindre(pb, inviter(pa))
    pa.wait_for_selector("#liste-salons .salon")
    pb.wait_for_selector("#liste-salons .salon")

    print("— une conversation privée existe déjà (tant que le réseau marche)")
    carte_de(pa, "bob")
    pa.click(".carte-membre >> text=Envoyer un message privé")
    pa.wait_for_selector("#panneau-mp:not([hidden])")
    ecrire(pa, "salut bob")
    pa.wait_for_selector("#messages .msg >> text=salut bob", timeout=8000)
    pa.click("#rail-liste [title='Metro']")
    pa.wait_for_selector("#panneau-communaute:not([hidden])")
    pa.wait_for_timeout(400)
    b.verifier(pa.is_hidden("#bandeau-sortie"), "rien n'attend quand tout marche")

    print("— le serveur ne répond plus")
    m.couper_serveur()
    ecrire(pa, "A premier hors ligne")
    pa.wait_for_selector("#bandeau-sortie:not([hidden])", timeout=15000)
    b.verifier("1 message en attente" in texte_bandeau(pa), "le bandeau annonce 1 message en attente", texte_bandeau(pa))
    b.verifier(pa.input_value("#texte-message") == "", "la zone d'écriture est vidée (le message est bien gardé)")
    pa.wait_for_selector(".toast:has-text('partira dès qu')", timeout=5000)
    b.verifier(pa.locator(".toast:has-text('Impossible')").count() == 0, "pas de message d'erreur effrayant")
    ecrire(pa, "B à supprimer")
    ecrire(pa, "C troisième hors ligne")
    pa.wait_for_function("document.querySelector('#bandeau-sortie-texte').innerText.includes('3 messages')", timeout=8000)
    b.verifier(True, "le bandeau compte 3 messages")

    pa.click("#rail-mp")
    pa.wait_for_selector("#liste-mp .mp-ligne")
    pa.click("#liste-mp .mp-ligne")
    pa.wait_for_selector("#panneau-mp:not([hidden])")
    ecrire(pa, "D privé hors ligne")
    pa.wait_for_function("document.querySelector('#bandeau-sortie-texte').innerText.includes('4 messages')", timeout=8000)
    b.verifier(True, "un message privé attend aussi (4 en tout)")

    print("— la liste de ce qui attend")
    pa.click("#bandeau-sortie-bouton")
    pa.wait_for_selector(".programme")
    pa.wait_for_timeout(450)
    b.verifier(pa.locator(".programme").count() == 4, "la liste montre les 4 messages", str(pa.locator(".programme").count()))
    liste = pa.inner_text(".liste-programmes")
    b.verifier("Message privé · bob" in liste, "le message privé dit pour qui il est", liste[:200])
    b.verifier("#" in liste, "les autres disent dans quel salon")
    pa.screenshot(path="/tmp/v05-hors-ligne-liste.png")
    ligne_b = pa.locator(".programme", has_text="B à supprimer")
    ligne_b.locator("button:has-text('Supprimer')").click()
    pa.wait_for_selector(".voile-modale >> nth=1")
    pa.wait_for_timeout(450)
    pa.locator(".voile-modale").last.locator("button:has-text('Supprimer')").click()
    pa.wait_for_function("document.querySelectorAll('.programme').length === 3", timeout=5000)
    b.verifier(pa.locator(".programme", has_text="B à supprimer").count() == 0, "le message supprimé n'est plus dans la liste")
    pa.click(".voile-modale button:has-text('Fermer')")
    pa.wait_for_selector(".voile-modale", state="detached", timeout=5000)
    pa.screenshot(path="/tmp/v05-hors-ligne-bandeau.png")

    print("— le serveur revient")
    m.rallumer_serveur()
    pa.wait_for_selector("#bandeau-sortie", state="hidden", timeout=60000)
    b.verifier(True, "le bandeau disparaît tout seul : tout est parti")
    pb.wait_for_selector("#messages .msg >> text=C troisième hors ligne", timeout=15000)
    t = textes_messages(pb)
    b.verifier(t.count("A premier hors ligne") == 1 and t.count("C troisième hors ligne") == 1, "bob reçoit chaque message une seule fois", str(t))
    b.verifier(t.index("A premier hors ligne") < t.index("C troisième hors ligne"), "dans l'ordre où ils ont été écrits")
    b.verifier("B à supprimer" not in t, "celui qui a été supprimé n'est jamais parti")
    pb.click("#rail-mp")
    pb.wait_for_selector("#liste-mp .mp-ligne")
    pb.click("#liste-mp .mp-ligne")
    pb.wait_for_selector("#messages .msg >> text=D privé hors ligne", timeout=15000)
    b.verifier(textes_messages(pb).count("D privé hors ligne") == 1, "le message privé est arrivé, une seule fois")
    pb.click("#rail-liste [title='Metro']")
    pb.wait_for_selector("#panneau-communaute:not([hidden])")
    pa.click("#rail-liste [title='Metro']")
    pa.wait_for_selector("#panneau-communaute:not([hidden])")
    pa.wait_for_timeout(400)
    ta = textes_messages(pa)
    b.verifier(ta.count("A premier hors ligne") == 1, "chez alice aussi, une seule fois", str(ta))

    print("— le message gardé survit à un redémarrage de l'appli")
    m.couper_serveur()
    ecrire(pa, "E survit au redémarrage")
    pa.wait_for_selector("#bandeau-sortie:not([hidden])", timeout=15000)
    pa.wait_for_timeout(1500)  # l'écriture locale est différée d'une fraction de seconde
    pa.reload()
    etat_page = None
    for _ in range(40):
        if pa.is_visible("#ecran-chat") or pa.is_visible("#ecran-connexion"):
            etat_page = "chat" if pa.is_visible("#ecran-chat") else "connexion"
            break
        pa.wait_for_timeout(500)
    print("   (après rechargement sans serveur :", etat_page, ")")
    m.rallumer_serveur()
    if etat_page == "connexion":
        se_connecter(m, "alice", "alice")
    pb.wait_for_selector("#messages .msg >> text=E survit au redémarrage", timeout=60000)
    b.verifier(textes_messages(pb).count("E survit au redémarrage") == 1, "le message écrit hors ligne est parti après le redémarrage, une fois")

    print("— trop ancien, ou refusé : la personne décide")
    pa.wait_for_selector("#ecran-chat:not([hidden])", timeout=20000)
    pa.wait_for_timeout(1500)
    pa.evaluate("""async () => {
      const L = await import('/js/local.js'); const D = await import('/js/donnees.js'); const S = await import('/js/sortie.js');
      L.ecrireLocal('ui_file_envoi', [
        { id: 'vieux', genre: 'salon', cible: D.etat.salonId, texte: 'F écrit avant-hier', nonce: 'a'.repeat(24), cree_le: Date.now() - 2 * 86400000 },
        { id: 'faux', genre: 'salon', cible: 'salon-qui-nexiste-pas', texte: 'G vers nulle part', nonce: 'b'.repeat(24), cree_le: Date.now() },
      ]);
      await S.envoyerLaFile();
    }""")
    pa.wait_for_selector("#bandeau-sortie:not([hidden])")
    pa.wait_for_function("document.querySelector('#bandeau-sortie-texte').innerText.includes('à vérifier')", timeout=8000)
    b.verifier("2 messages à vérifier" in texte_bandeau(pa), "le bandeau demande de vérifier les 2 messages", texte_bandeau(pa))
    pa.wait_for_timeout(1500)
    b.verifier("F écrit avant-hier" not in textes_messages(pb), "le message de plus d'un jour n'est pas parti tout seul")
    pa.click("#bandeau-sortie-bouton")
    pa.wait_for_selector(".programme")
    pa.wait_for_timeout(450)
    b.verifier("Refusé" in pa.inner_text(".programme >> nth=1"), "le message refusé dit pourquoi", pa.inner_text(".liste-programmes"))
    b.verifier("plus d'un jour" in pa.inner_text(".programme >> nth=0"), "le vieux message dit pourquoi il attend")
    pa.screenshot(path="/tmp/v05-hors-ligne-verifier.png")
    pa.locator(".programme", has_text="F écrit avant-hier").locator("button:has-text('Envoyer maintenant')").click()
    pb.wait_for_selector("#messages .msg >> text=F écrit avant-hier", timeout=10000)
    b.verifier(True, "« Envoyer maintenant » envoie le vieux message")
    pa.wait_for_function("document.querySelectorAll('.programme').length === 1", timeout=5000)
    pa.locator(".programme", has_text="G vers nulle part").locator("button:has-text('Supprimer')").click()
    pa.wait_for_selector(".voile-modale >> nth=1")
    pa.wait_for_timeout(450)
    pa.locator(".voile-modale").last.locator("button:has-text('Supprimer')").click()
    pa.wait_for_selector("text=Rien n'attend", timeout=5000)
    pa.click(".voile-modale button:has-text('Fermer')")
    pa.wait_for_selector("#bandeau-sortie", state="hidden", timeout=5000)
    b.verifier(True, "tout est réglé : le bandeau disparaît")

    print("— phrases rapides du statut, dont « Joue à… »")
    pa.click("#bouton-profil")
    pa.wait_for_selector("#popover-profil:not([hidden]) .puce-phrase")
    b.verifier(pa.locator(".puce-phrase").count() == 5, "5 phrases toutes faites", str(pa.locator(".puce-phrase").count()))
    pa.click(".puce-phrase[data-rapide='jeu']")
    b.verifier(pa.input_value("#profil-texte") == "🎮 Joue à ", "« Joue à… » écrit le début et attend le nom du jeu", repr(pa.input_value("#profil-texte")))
    b.verifier(pa.evaluate("document.activeElement.id") == "profil-texte", "le curseur est dans le champ")
    b.verifier(pa.input_value("#profil-expire") == "240", "elle s'efface au bout de 4 h par défaut", pa.input_value("#profil-expire"))
    pa.keyboard.type("Rust Quest")
    pa.screenshot(path="/tmp/v05-statut-jeu.png")
    pa.click("#profil-enregistrer")
    pa.wait_for_selector(".toast:has-text('Profil enregistré')", timeout=6000)
    pb.click("#bouton-membres") if not pb.is_visible("#popover-membres") else None
    pb.wait_for_selector("#liste-membres .membre:has-text('🎮 Joue à Rust Quest')", timeout=10000)
    b.verifier(True, "bob voit « 🎮 Joue à Rust Quest » sous le nom d'alice")
    b.verifier("Joue à Rust Quest" in pa.inner_text("#profil-statut-texte"), "alice le voit sous son propre nom")

    print("— aucune erreur de script")
    for nom in ("alice", "bob"):
        graves = [e for e in m.erreurs[nom] if "favicon" not in e]
        b.verifier(not graves, f"{nom} : aucune erreur dans la console", str(graves[:3]))

sys.exit(b.fin())
