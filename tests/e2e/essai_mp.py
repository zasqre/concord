"""Messages privés chiffrés de bout en bout : envoi, réception, non-lus, hors ligne, code de sécurité,
et preuve que le serveur ne voit jamais le texte en clair."""
import sys, os, sqlite3, glob
sys.path.insert(0, os.path.dirname(__file__))
from harnais import *

b = Bilan()
with Monde(["alice", "bob"]) as m:
    pa, pb = m.ouvrir("alice"), m.ouvrir("bob")
    s_inscrire(m, "alice", "alice", m.code_premier)
    s_inscrire(m, "bob", "bob")
    creer_communaute(pa, "Duo")
    rejoindre(pb, inviter(pa))
    pb.wait_for_selector("#liste-salons .salon")

    print("— ouvrir une conversation depuis la carte d'un membre")
    carte_de(pa, "bob")
    pa.click(".carte-membre >> text=Envoyer un message privé")
    pa.wait_for_selector("#panneau-mp:not([hidden])")
    b.verifier("Chiffré de bout en bout" in pa.inner_text("#sous-titre-salon"), "l'en-tête annonce le chiffrement", pa.inner_text("#sous-titre-salon"))
    ecrire(pa, "Salut Bob, ceci est secret 🔒")
    pa.wait_for_selector("#messages .bulle >> text=ceci est secret")
    b.verifier(True, "alice voit son message envoyé")

    print("— réception chez bob")
    pb.wait_for_selector("#rail-mp-pastille:not([hidden])", timeout=12000)
    b.verifier(pb.inner_text("#rail-mp-pastille") == "1", "pastille « 1 » sur l'icône des messages privés")
    pb.click("#rail-mp")  # sans conversation choisie, la plus récente s'ouvre
    pb.wait_for_selector('#liste-mp .mp-ligne:has-text("alice")')
    pb.wait_for_selector("#messages .bulle >> text=ceci est secret", timeout=8000)
    b.verifier(True, "bob lit le message d'alice déchiffré")
    b.verifier(pb.locator("#rail-mp-pastille:not([hidden])").count() == 0, "la pastille disparaît à la lecture")
    ecrire(pb, "Reçu 5 sur 5")
    pa.wait_for_selector("#messages .bulle >> text=Reçu 5 sur 5", timeout=12000)
    b.verifier(True, "alice reçoit la réponse en direct")

    print("— le serveur ne voit pas le clair")
    dossier_srv = os.path.join(m.dossier, "serveur")
    fichiers = [f for f in glob.glob(os.path.join(dossier_srv, "*")) if os.path.isfile(f) and not f.endswith(".key")]
    b.verifier(len(fichiers) > 0, "on a bien des fichiers de base à examiner", str(os.listdir(dossier_srv)))
    for f in fichiers:
        data = open(f, "rb").read()
        b.verifier(b"ceci est secret" not in data and b"Re\xc3\xa7u 5 sur 5" not in data, f"le texte n'apparaît pas en clair dans {os.path.basename(f)}")

    print("— code de sécurité")
    pa.click("#bouton-securite")
    pa.wait_for_selector("#code-securite")
    code_a = pa.inner_text("#code-securite")
    pb.click("#bouton-securite")
    pb.wait_for_selector("#code-securite")
    code_b = pb.inner_text("#code-securite")
    b.verifier(code_a.strip() != "" and code_a == code_b, "alice et bob voient le même code de sécurité", f"{code_a!r} vs {code_b!r}")
    pa.screenshot(path="/tmp/e2e-securite.png")
    pa.click("#securite-ok")
    pa.wait_for_selector(".toast >> text=vérifié", timeout=6000)
    fermer_modale(pb) if pb.locator(".voile-modale").count() else None
    pa.wait_for_function("document.querySelector('#bouton-securite').classList.contains('verifie')", timeout=6000)
    b.verifier(True, "alice marque l'identité de bob comme vérifiée")

    print("— message à quelqu'un hors ligne")
    se_deconnecter(pb)
    ecrire(pa, "Tu es là ? (envoyé pendant ton absence)")
    pa.wait_for_selector("#messages .bulle >> text=pendant ton absence")
    se_connecter(m, "bob", "bob")
    pb.wait_for_selector("#rail-mp-pastille:not([hidden])", timeout=15000)
    pb.click("#rail-mp")
    pb.click('#liste-mp .mp-ligne:has-text("alice")')
    pb.wait_for_selector("#messages .bulle >> text=pendant ton absence", timeout=10000)
    b.verifier(True, "bob retrouve à sa reconnexion le message envoyé pendant son absence")
    b.verifier("ceci est secret" in pb.inner_text("#messages"), "et l'historique local de la conversation est conservé")

    print("— sans droit d'écrire à soi-même / bloquer")
    pb.click("#rail-mp")
    for n in ("alice", "bob"):
        b.verifier(not m.erreurs[n], f"aucune erreur console chez {n}", str(m.erreurs[n][:3]))
    for n in list(m.pages):
        if m.pages[n].locator("#ecran-chat:not([hidden])").count():
            b.verifier(texte_suspect(m.pages[n]) is None, f"aucun « null » ni « undefined » affiché chez {n}", str(texte_suspect(m.pages[n])))
sys.exit(b.fin())
