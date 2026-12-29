"""0.5.0 — communautés : événements (réponses, rappel), rôles automatiques, accueil guidé, tableau de bord, émojis."""
import sys, os, json, struct, zlib, tempfile, urllib.request
sys.path.insert(0, os.path.dirname(__file__))
from harnais import *

GERER_MESSAGES = 1 << 4  # fabrique un rôle « sensible » : le serveur doit le refuser comme rôle automatique


def png(r, g, v, cote=32):
    ligne = b"\x00" + bytes([r, g, v, 255]) * cote
    brut = ligne * cote
    def bloc(t, d):
        c = struct.pack(">I", len(d)) + t + d
        return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + bloc(b"IHDR", struct.pack(">IIBBBBB", cote, cote, 8, 6, 0, 0, 0)) + bloc(b"IDAT", zlib.compress(brut)) + bloc(b"IEND", b"")


def http(m, jeton, methode, chemin, corps=None):
    donnees = json.dumps(corps).encode() if corps is not None else None
    rq = urllib.request.Request(m.adresse + "/api/v1" + chemin, data=donnees, method=methode,
                                headers={"Content-Type": "application/json", **({"Authorization": f"Bearer {jeton}"} if jeton else {})})
    try:
        with urllib.request.urlopen(rq, timeout=10) as r:
            t = r.read()
            return r.status, (json.loads(t) if t else None)
    except urllib.error.HTTPError as e:
        t = e.read()
        try: return e.code, json.loads(t)
        except Exception: return e.code, t


def connexion(m, pseudo):
    s, r = http(m, None, "POST", "/connexion", {"pseudo": pseudo, "mot_de_passe": MDP})
    assert s == 200, (s, r)
    return r["jeton"]


def onglets(page):
    return page.eval_on_selector_all(".admin-menu [data-page]", "els => els.map(e => e.innerText.trim())")


def ouvrir_parametres(page, onglet):
    fermer_modales(page)
    ouvrir_admin(page, onglet)
    page.wait_for_timeout(450)


def fermer_modales(page):
    while page.locator(".voile-modale").count():
        page.keyboard.press("Escape")
        page.wait_for_timeout(300)


b = Bilan()
with Monde(["alice", "bob", "carol"], extra_env={"CONCORD_RAPPEL_EVENEMENT_MS": "60000"}) as m:
    pa = m.ouvrir("alice", 1280, 900)
    pb = m.ouvrir("bob", 1280, 900)
    pc = m.ouvrir("carol", 1280, 900)
    s_inscrire(m, "alice", "alice", m.code_premier)
    s_inscrire(m, "bob", "bob")
    s_inscrire(m, "carol", "carol")
    creer_communaute(pa, "Labo")
    code = inviter(pa)
    rejoindre(pb, code)
    pa.wait_for_selector("#liste-salons .salon")
    pb.wait_for_selector("#liste-salons .salon")
    ja = connexion(m, "alice")
    comm_id = http(m, ja, "GET", "/communautes")[1][0]["id"]

    print("— les onglets d'administration, selon les droits")
    ouvrir_parametres(pa, "general")
    noms = onglets(pa)
    for attendu in ("Tableau de bord", "Rôles automatiques", "Accueil", "Événements", "Émojis"):
        b.verifier(attendu in noms, f"alice voit l'onglet « {attendu} »", str(noms))
    fermer_modales(pa)
    pb.click("#comm-entete")
    pb.wait_for_selector("#comm-menu .menu-item")
    menu_bob = pb.inner_text("#comm-menu")
    b.verifier("Événements" in menu_bob and "Paramètres de la communauté" not in menu_bob,
               "bob (simple membre) a « Événements » mais pas les paramètres", menu_bob.replace("\n", " | "))
    pb.keyboard.press("Escape")

    print("— événements")
    pa.click("#comm-entete")
    pa.click("#comm-menu >> text=Événements")
    pa.wait_for_selector(".modale-evenements")
    pa.wait_for_timeout(450)
    pa.wait_for_selector("#ev-nouveau")
    b.verifier("Aucun événement prévu" in pa.inner_text(".liste-evenements"), "liste vide au départ, avec une invitation à créer")
    pa.click("#ev-nouveau")
    pa.fill("#ev-titre", "Soirée jeux")
    pa.fill("#ev-description", "Apportez vos jeux de société.")
    pa.fill("#ev-debut", "2020-01-01T10:00")
    pa.click("#ev-creer")
    pa.wait_for_selector(".evenement-form .erreur:not([hidden])")
    b.verifier("futur" in pa.inner_text(".evenement-form .erreur"), "un début dans le passé est refusé")
    import datetime
    dans_2h = (datetime.datetime.now() + datetime.timedelta(hours=2)).strftime("%Y-%m-%dT%H:%M")
    pa.fill("#ev-debut", dans_2h)
    pa.click("#ev-creer")
    pa.wait_for_selector(".evenement[data-evenement]", timeout=8000)
    b.verifier("Soirée jeux" in pa.inner_text(".evenement") and "Apportez" in pa.inner_text(".evenement"), "l'événement apparaît")
    b.verifier(pa.locator('.evenement [data-reponse="oui"].choisie').count() == 1, "le créateur y va par défaut")
    pa.screenshot(path="/tmp/v05-evenement.png")

    # Bob : voit l'événement en direct, ne peut ni créer ni supprimer, répond.
    pb.click("#comm-entete")
    pb.click("#comm-menu >> text=Événements")
    pb.wait_for_selector(".evenement[data-evenement]", timeout=8000)
    pb.wait_for_timeout(450)
    b.verifier(pb.locator("#ev-nouveau").count() == 0, "bob ne voit pas « Nouvel événement »")
    b.verifier(pb.locator('.evenement [title="Supprimer l\'événement"]').count() == 0, "bob ne peut pas supprimer l'événement")
    pb.click('.evenement [data-reponse="peut-etre"]')
    pb.wait_for_selector('.evenement [data-reponse="peut-etre"].choisie', timeout=6000)
    pa.wait_for_selector('.evenement [data-reponse="peut-etre"] .evenement-nb:text-is("1")', timeout=8000)
    b.verifier(True, "la réponse de bob arrive chez alice en direct")
    pb.click('.evenement [data-reponse="non"]')
    pb.wait_for_selector('.evenement [data-reponse="non"].choisie', timeout=6000)
    pb.wait_for_selector('.evenement [data-reponse="peut-etre"]:not(.choisie)')
    b.verifier(True, "bob change d'avis : une seule réponse à la fois")
    pb.click('.evenement [data-reponse="oui"]')
    pb.wait_for_selector('.evenement [data-reponse="oui"].choisie', timeout=6000)
    # Rappel : le serveur est réglé pour prévenir 60 s à l'avance. Un 2e événement commence dans 75 s,
    # bob répond « oui » tout de suite (par l'API, pour que ce soit sans course) et doit voir le rappel.
    import time
    jb = connexion(m, "bob")
    fermer_modales(pb)
    s_ev, ev2 = http(m, ja, "POST", f"/communautes/{comm_id}/evenements", {"titre": "Apéro éclair", "debut": int(time.time() * 1000) + 75_000})
    b.verifier(s_ev in (200, 201), "un 2e événement commence dans 75 secondes", f"{s_ev} {ev2}")
    s_r, _ = http(m, jb, "PUT", f"/evenements/{ev2['id']}/reponse", {"reponse": "oui"})
    b.verifier(s_r in (200, 204), "bob répond « oui »", str(s_r))
    pb.wait_for_selector(".toast:has-text('commence dans')", timeout=45000)
    b.verifier("Apéro éclair" in pb.inner_text(".toast"), "bob reçoit le rappel de l'événement", pb.inner_text(".toast"))
    pa.wait_for_timeout(300)
    # Alice supprime « Soirée jeux » (et seulement celui-là).
    carte_soiree = pa.locator(".evenement", has_text="Soirée jeux")
    carte_soiree.locator('[title="Supprimer l\'événement"]').click()
    pa.click(".voile-modale:last-child button:has-text('Supprimer')")
    pa.wait_for_function("!document.querySelector('.liste-evenements').innerText.includes('Soirée jeux')", timeout=6000)
    b.verifier("Apéro éclair" in pa.inner_text(".liste-evenements"), "alice supprime « Soirée jeux », l'autre événement reste")
    fermer_modales(pa)

    print("— rôles automatiques")
    s_, ancien = http(m, ja, "POST", f"/communautes/{comm_id}/roles", {"nom": "Ancien", "permissions": 0})
    s2_, modo = http(m, ja, "POST", f"/communautes/{comm_id}/roles", {"nom": "Modo", "permissions": GERER_MESSAGES})
    b.verifier(s_ in (200, 201) and s2_ in (200, 201), "deux rôles de test créés", f"{s_} {s2_}")
    ouvrir_parametres(pa, "automatiques")
    pa.wait_for_selector("#regle-role")
    pa.select_option("#regle-role", label="Modo")
    pa.select_option("#regle-genre", value="nouveau_jours")
    pa.click("#regle-ajouter")
    pa.wait_for_selector(".regle-form .erreur:not([hidden])", timeout=6000)
    b.verifier("modération" in pa.inner_text(".regle-form .erreur"), "un rôle de modération ne peut pas être automatique", pa.inner_text(".regle-form .erreur"))
    pa.select_option("#regle-role", label="Ancien")
    pa.click("#regle-ajouter")
    pa.wait_for_selector(".regle[data-regle]", timeout=6000)
    b.verifier("Ancien" in pa.inner_text(".regle") and "7 premiers jours" in pa.inner_text(".regle"), "la règle est listée en français clair", pa.inner_text(".regle"))
    pa.click("#regles-appliquer")
    pa.wait_for_selector(".toast:has-text('Règles appliquées')", timeout=6000)
    membres = http(m, ja, "GET", f"/communautes/{comm_id}/membres")[1]
    bob = next(x for x in membres if x["utilisateur"]["pseudo"] == "bob")
    b.verifier(ancien["id"] in bob["roles"], "bob (nouveau) a reçu le rôle « Ancien »", str(bob))
    fermer_modales(pa)

    print("— accueil guidé")
    ouvrir_parametres(pa, "accueil")
    pa.wait_for_selector("#accueil-question")
    pa.fill("#accueil-question", "Que viens-tu faire ici ?")
    lignes = pa.locator(".accueil-ligne")
    lignes.nth(0).locator("[data-libelle]").fill("Jouer")
    lignes.nth(0).locator("select").select_option(label="Ancien")
    lignes.nth(1).locator("[data-libelle]").fill("Discuter")
    pa.click("#accueil-enregistrer")
    pa.wait_for_selector(".toast:has-text('Accueil enregistré')", timeout=6000)
    b.verifier(True, "l'accueil est enregistré")
    fermer_modales(pa)
    pc.click("#rail-ajout")
    pc.click("#choix-rejoindre")
    pc.fill("#code-communaute", code)
    pc.wait_for_selector(".voile-modale .info-serveur[data-ton=ok]", timeout=8000)
    pc.click(".modale-form button[type=submit]")
    pc.wait_for_selector(".modale-accueil", timeout=10000)
    pc.wait_for_timeout(450)
    b.verifier("Que viens-tu faire ici ?" in pc.inner_text(".modale-accueil"), "carol, qui arrive, voit la question")
    b.verifier(pc.locator(".accueil-boutons button").count() == 2 and pc.is_visible("#accueil-passer"), "deux choix et « Passer »")
    pc.screenshot(path="/tmp/v05-accueil.png")
    pc.click('.accueil-boutons button:has-text("Jouer")')
    pc.wait_for_selector(".modale-accueil", state="detached", timeout=6000)
    membres = http(m, ja, "GET", f"/communautes/{comm_id}/membres")[1]
    carol = next(x for x in membres if x["utilisateur"]["pseudo"] == "carol")
    b.verifier(ancien["id"] in carol["roles"], "son choix lui donne le rôle", str(carol))
    # Bob (déjà membre quand l'accueil a été activé) n'est pas interrogé ; carol ne l'est pas deux fois.
    pb.reload(); pb.wait_for_selector("#ecran-chat:not([hidden])", timeout=20000); pb.wait_for_timeout(1500)
    b.verifier(pb.locator(".modale-accueil").count() == 0, "bob, déjà là avant, n'est pas interrogé")
    pc.reload(); pc.wait_for_selector("#ecran-chat:not([hidden])", timeout=20000); pc.wait_for_timeout(1500)
    b.verifier(pc.locator(".modale-accueil").count() == 0, "carol n'est pas interrogée une seconde fois")

    print("— émojis personnalisés")
    ouvrir_parametres(pa, "emojis")
    pa.wait_for_selector("#emoji-choisir")
    chemin = os.path.join(tempfile.mkdtemp(), "Chat Ravi.png")
    open(chemin, "wb").write(png(220, 90, 60))
    pa.set_input_files("#emoji-fichier", chemin)
    pa.wait_for_function("document.querySelector('#emoji-choisi').innerText.includes('prêt')", timeout=6000)
    b.verifier(pa.input_value("#emoji-nom") == "chat_ravi", "le nom est proposé à partir du fichier", pa.input_value("#emoji-nom"))
    pa.fill("#emoji-nom", "Mauvais Nom!")
    pa.click("#emoji-ajouter")
    pa.wait_for_selector(".emoji-form .erreur:not([hidden])")
    b.verifier("minuscules" in pa.inner_text(".emoji-form .erreur"), "un nom invalide est refusé avec une explication")
    pa.fill("#emoji-nom", "chat_ravi")
    pa.click("#emoji-ajouter")
    pa.wait_for_selector('.emoji-carte[data-emoji="chat_ravi"] img.emoji-perso[src^="blob:"]', timeout=8000)
    b.verifier(True, "l'émoji apparaît dans la liste, avec son image")
    pa.screenshot(path="/tmp/v05-emojis.png")
    fermer_modales(pa)
    pa.fill("#texte-message", "bonjour :chat_ravi: et :inconnu: !")
    pa.click("#bouton-envoyer")
    try:
        pa.wait_for_selector('#messages img.emoji-perso[alt=":chat_ravi:"]', timeout=8000)
    except Exception:
        print("DEBUG html:", pa.inner_html("#messages")[-900:])
        print("DEBUG erreurs:", m.erreurs["alice"][-5:])
        print("DEBUG etat:", pa.evaluate("() => ({ vue: document.documentElement.className })"))
        raise
    b.verifier("bonjour" in pa.inner_text("#messages") and ":inconnu:" in pa.inner_text("#messages"), "le texte reste, un émoji inconnu reste en texte")
    pb.click("#rail-liste [title='Labo']")
    try:
        pb.wait_for_selector('#messages img.emoji-perso[alt=":chat_ravi:"]', timeout=10000)
    except Exception:
        print("DEBUG bob texte:", pb.inner_text("#messages")[-300:].replace("\n", " | "))
        print("DEBUG bob erreurs:", m.erreurs["bob"][-6:])
        print("DEBUG bob etat:", pb.evaluate("""async () => {
          const D = await import('/js/donnees.js'); const E = await import('/js/emojis.js');
          const id = D.etat.commId; const avant = [...E.emojisDe(id).keys()];
          let apres = null, err = null;
          try { apres = (await E.chargerEmojis(id, {force: true})).map(e => e.nom); } catch (e) { err = String(e); }
          return { vue: D.etat.vue, id, avant, apres, err };
        }"""))
        raise
    b.verifier(True, "bob voit l'image aussi")
    pb.wait_for_function("document.querySelector('#messages img.emoji-perso').naturalWidth > 0", timeout=8000)
    b.verifier(True, "l'image est réellement chargée")
    # Choisir l'émoji en écrivant.
    pb.click("#bouton-plus"); pb.wait_for_selector("#plus-emojis"); pb.click("#plus-emojis")
    pb.wait_for_selector("button.emoji-carte.choix")
    pb.click("button.emoji-carte.choix")
    pb.wait_for_function("document.querySelector('#texte-message').value.includes(':chat_ravi:')", timeout=4000)
    b.verifier(True, "le menu « + » insère :chat_ravi: dans le message")
    pb.fill("#texte-message", "")

    print("— tableau de bord")
    ouvrir_parametres(pa, "tableau")
    pa.wait_for_selector(".stats-cartes")
    pa.wait_for_timeout(700)
    textes = pa.inner_text(".stats-cartes")
    b.verifier("Membres" in textes and "3" in textes, "3 membres comptés", textes.replace("\n", " "))
    b.verifier(pa.locator(".graphique-col").count() == 7, "une colonne par jour sur 7 jours")
    b.verifier(pa.locator(".classement-ligne").count() >= 1, "un classement des salons actifs")
    b.verifier("aucun contenu de message" in pa.inner_text(".admin-contenu"), "la page dit qu'aucun contenu n'est lu")
    pa.screenshot(path="/tmp/v05-tableau.png")
    fermer_modales(pa)

    print("— aucune erreur de script")
    for nom in ("alice", "bob", "carol"):
        graves = [e for e in m.erreurs[nom] if "favicon" not in e]
        b.verifier(not graves, f"{nom} : aucune erreur dans la console", str(graves[:3]))

sys.exit(b.fin())
