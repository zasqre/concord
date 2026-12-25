"""Le « social » : trouver une personne et l'ajouter en contact, inviter une personne précise, photo et bannière,
rôles à volonté (modèles), bots, listes déroulantes à la charte, thèmes, sons, et la communauté officielle avec sa bienvenue."""
import sys, os, struct, zlib, tempfile
sys.path.insert(0, os.path.dirname(__file__))
from harnais import *


def ecrire_png(chemin, largeur, hauteur, teinte):
    """Un petit PNG en dégradé (sans bibliothèque d'images) : de quoi tester l'envoi d'une photo."""
    lignes = bytearray()
    for y in range(hauteur):
        lignes.append(0)
        for x in range(largeur):
            lignes += bytes(((teinte[0] + x) % 256, (teinte[1] + y) % 256, teinte[2]))

    def bloc(nom, data):
        c = struct.pack(">I", len(data)) + nom + data
        return c + struct.pack(">I", zlib.crc32(nom + data) & 0xFFFFFFFF)

    with open(chemin, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + bloc(b"IHDR", struct.pack(">IIBBBBB", largeur, hauteur, 8, 2, 0, 0, 0))
                + bloc(b"IDAT", zlib.compress(bytes(lignes))) + bloc(b"IEND", b""))


def accepter_regles(page):
    """Après la bienvenue, les règles de la communauté s'affichent : on les accepte comme le ferait une personne."""
    try:
        page.wait_for_selector("text=J'accepte les règles", timeout=4000)
    except Exception:
        return False  # l'équipe (qui gère la communauté) n'a pas à les accepter
    page.click("text=J'accepte les règles")
    page.wait_for_selector(".voile-modale", state="detached", timeout=6000)
    return True


b = Bilan()
dossier_img = tempfile.mkdtemp(prefix="concord-img-")
photo = os.path.join(dossier_img, "photo.png")
fond = os.path.join(dossier_img, "banniere.png")
ecrire_png(photo, 160, 160, (200, 80, 40))
ecrire_png(fond, 600, 200, (30, 120, 200))


def pas_derreur(monde, noms):
    for n in noms:
        e = monde.erreurs[n]
        b.verifier(not e, f"aucune erreur dans la console de {n}", str(e[:3]))
        b.verifier(not texte_suspect(monde.page(n)), f"aucun « null » ni « undefined » affiché chez {n}")


with Monde(["alice", "bob", "carol"], port_serveur=18460) as m:
    pa, pb, pc = m.ouvrir("alice"), m.ouvrir("bob"), m.ouvrir("carol")
    s_inscrire(m, "alice", "alice", m.code_premier)
    s_inscrire(m, "bob", "bob")
    s_inscrire(m, "carol", "carol")

    print("— messages privés : trouver une personne et l'ajouter en contact")
    pa.click("#rail-mp")
    pa.click("#bouton-nouvelle-conversation")
    pa.wait_for_selector("#recherche-personnes")
    pa.fill("#recherche-personnes", "bo")
    pa.wait_for_selector("#personnes-resultats >> text=3 lettres", timeout=6000)
    b.verifier(True, "moins de 3 lettres : on demande d'en écrire plus")
    pa.fill("#recherche-personnes", "bob")
    pa.wait_for_selector('#personnes-resultats .personne:has-text("bob")', timeout=8000)
    b.verifier(True, "alice trouve bob avec son pseudo exact, sans partager de communauté")
    pa.screenshot(path="/tmp/e2e-nouvelle-conversation.png")
    pa.click('#personnes-resultats .personne:has-text("bob") >> text=Ajouter en contact')
    pa.wait_for_selector(".toast >> text=Demande envoyée", timeout=6000)
    b.verifier(True, "la demande part avec une confirmation")
    pa.wait_for_selector('#personnes-resultats .personne:has-text("bob") >> text=Annuler la demande', timeout=6000)
    fermer_modale(pa)

    pb.wait_for_selector("#rail-mp-pastille:not([hidden])", timeout=12000)
    b.verifier(pb.inner_text("#rail-mp-pastille").strip() == "1", "bob voit une pastille « 1 » sur les messages privés")
    pb.click("#rail-mp")
    pb.click("#bouton-nouvelle-conversation")
    pb.wait_for_selector('.personne:has-text("alice") >> text=Accepter', timeout=8000)
    b.verifier(True, "bob voit la demande d'alice, avec Accepter / Refuser")
    pb.click('.personne:has-text("alice") >> text=Accepter')
    pb.wait_for_selector(".toast >> text=dans tes contacts", timeout=6000)
    fermer_modale(pb)

    pa.click("#bouton-nouvelle-conversation")
    pa.wait_for_selector('#personnes-resultats .personne:has-text("bob") >> text=Écrire', timeout=8000)
    pa.click('#personnes-resultats .personne:has-text("bob") >> text=Écrire')
    pa.wait_for_selector("#panneau-mp:not([hidden])")
    ecrire(pa, "Premier message après l'ajout")
    pb.wait_for_selector('#liste-mp .mp-ligne.non-lu:has-text("alice")', timeout=12000)
    b.verifier(True, "la conversation d'alice apparaît chez bob, marquée comme non lue")
    pb.click('#liste-mp .mp-ligne:has-text("alice")')
    pb.wait_for_selector("#messages .bulle >> text=Premier message après l'ajout", timeout=12000)
    b.verifier(True, "une fois contacts, alice et bob s'écrivent")

    print("— invitation d'une personne précise (plus de durées ni d'usages)")
    creer_communaute(pa, "Atelier")
    pa.wait_for_function("document.querySelector('#bouton-joindre').title.includes(' Mo au maximum')", timeout=8000)
    b.verifier(True, "la limite de taille des fichiers est écrite près du trombone", pa.get_attribute("#bouton-joindre", "title"))
    pa.click("#comm-entete")
    pa.click("#comm-menu >> text=Inviter des personnes")
    pa.wait_for_selector("#inviter-recherche")
    texte_modale = pa.inner_text(".voile-modale:last-child")
    for interdit in ("7 jours", "1 jour", "Illimité", "utilisations", "Expire"):
        b.verifier(interdit not in texte_modale, f"la fenêtre d'invitation ne montre plus « {interdit} »")
    pa.fill("#inviter-recherche", "carol")
    pa.wait_for_selector('#inviter-resultats .personne:has-text("carol")', timeout=8000)
    pa.screenshot(path="/tmp/e2e-inviter.png")
    pa.click('#inviter-resultats .personne:has-text("carol") >> text=Inviter')
    pa.wait_for_selector('#inviter-resultats .personne:has-text("carol") >> text=Invitation envoyée', timeout=6000)
    code = pa.inner_text("#code-genere").strip()
    b.verifier(len(code) >= 6, "un code à partager est tout de même proposé", code)
    pa.click("text=Terminé")
    pa.wait_for_selector(".voile-modale", state="detached", timeout=5000)

    pc.wait_for_selector("#rail-mp-pastille:not([hidden])", timeout=12000)
    b.verifier(True, "carol voit une pastille pour l'invitation")
    pc.click("#rail-mp")
    pc.click("#bouton-nouvelle-conversation")
    pc.wait_for_selector('.personne[data-invitation]:has-text("Atelier")', timeout=8000)
    b.verifier(True, "carol voit l'invitation de « Atelier » avec le nom de celle qui invite")
    pc.screenshot(path="/tmp/e2e-invitation-recue.png")
    pc.click('.personne[data-invitation]:has-text("Atelier") >> text=Rejoindre')
    pc.wait_for_selector('#rail-liste [title="Atelier"]', timeout=10000)
    b.verifier(True, "carol rejoint en un clic")
    pa.click("#comm-entete")
    pa.click("#comm-menu >> text=Paramètres de la communauté")
    pa.wait_for_selector(".voile-modale .admin-menu")
    fermer_modale(pa)
    rejoindre(pb, code)
    pb.wait_for_selector("#liste-salons .salon")
    b.verifier(True, "bob rejoint par le code")

    print("— photo de profil et bannière")
    pa.click("#bouton-profil")
    pa.click("#bouton-photo-banniere")
    pa.wait_for_selector("#pe-photo")
    with pa.expect_file_chooser() as fc:
        pa.click("#pe-photo")
    fc.value.set_files(photo)
    pa.wait_for_selector("#pe-message >> text=photo est à jour", timeout=10000)
    with pa.expect_file_chooser() as fc:
        pa.click("#pe-banniere")
    fc.value.set_files(fond)
    pa.wait_for_selector("#pe-message >> text=bannière est à jour", timeout=10000)
    b.verifier(pa.locator("#pe-photo-retirer").count() == 1 and pa.locator("#pe-banniere-retirer").count() == 1,
               "les boutons « Retirer » apparaissent")
    pa.screenshot(path="/tmp/e2e-profil-edition.png")
    fermer_modale(pa)

    pb.click("#bouton-membres") if not pb.is_visible("#popover-membres") else None
    pb.wait_for_selector('#liste-membres .membre:has-text("alice") .avatar.avec-photo', timeout=12000)
    b.verifier(True, "bob voit la photo d'alice dans la liste des membres, sans recharger")
    pb.click('#liste-membres .membre:has-text("alice")')
    pb.wait_for_selector(".carte-membre .banniere.avec-photo", timeout=12000)
    b.verifier(True, "bob voit la bannière d'alice sur sa carte")
    pb.screenshot(path="/tmp/e2e-carte-banniere.png")
    pb.keyboard.press("Escape")
    pa.click("#bouton-profil")
    pa.click("#bouton-photo-banniere")
    pa.click("#pe-photo-retirer")
    pa.wait_for_selector("#pe-message >> text=Photo retirée", timeout=8000)
    fermer_modale(pa)
    pb.wait_for_function(
        "!document.querySelector('#liste-membres .membre .avatar[data-uid].avec-photo')", timeout=12000)
    b.verifier(True, "retirer la photo la fait disparaître chez bob")

    print("— rôles à volonté, avec modèles")
    ouvrir_admin(pa, "roles")
    pa.click("#nouveau-role")
    pa.wait_for_selector('.modele-role[data-modele="moderateur"]')
    nb_modeles = pa.locator(".modele-role").count()
    b.verifier(nb_modeles >= 4, "des modèles de rôles sont proposés", str(nb_modeles))
    pa.click('.modele-role[data-modele="moderateur"]')
    b.verifier(pa.input_value("#nouveau-role-nom") == "Modérateur", "le modèle remplit le nom")
    pa.screenshot(path="/tmp/e2e-nouveau-role.png")
    pa.click("#nouveau-role-creer")
    pa.wait_for_selector(".voile-modale:last-child #role-nom", timeout=8000) if False else pa.wait_for_timeout(600)
    pa.wait_for_selector('.admin-contenu >> text=Modérateur', timeout=8000)
    b.verifier(True, "le rôle « Modérateur » est créé")
    groupes = pa.locator(".perm-groupe").count()
    b.verifier(groupes >= 3, "les droits sont rangés par groupes", str(groupes))
    b.verifier(pa.locator('.admin-contenu >> text=Gérer les bots').count() >= 1, "le nouveau droit « Gérer les bots » existe")
    pa.screenshot(path="/tmp/e2e-roles.png")

    print("— bots")
    pa.click('.admin-menu [data-page="bots"]')
    pa.wait_for_selector("#nouveau-bot")
    pa.click("#nouveau-bot")
    pa.wait_for_function("document.activeElement && document.activeElement.id === 'bot-nom'")  # la fenêtre met le curseur dans le premier champ
    pa.fill("#bot-nom", "meteo-bot")
    pa.fill("#bot-description", "Donne la météo du jour")
    pa.click("#bot-creer")
    try:
        pa.wait_for_selector("#jeton-bot", timeout=8000)
    except Exception:
        print("   toasts :", pa.eval_on_selector_all(".toast", "e => e.map(x => x.innerText)"), m.refus["alice"][-3:])
        pa.screenshot(path="/tmp/e2e-echec-bot.png")
        raise
    jeton = pa.inner_text("#jeton-bot").strip()
    b.verifier(len(jeton) >= 24, "le jeton du bot est montré une fois", f"{len(jeton)} caractères")
    pa.screenshot(path="/tmp/e2e-jeton.png")
    pa.click("#jeton-ok")
    pa.wait_for_selector('.admin-contenu >> text=meteo-bot', timeout=6000)
    b.verifier(True, "le bot apparaît dans la liste")
    pb.wait_for_selector('#liste-membres .membre:has-text("meteo-bot")', timeout=10000)
    b.verifier(True, "bob voit le bot parmi les membres")
    b.verifier(jeton not in pb.content(), "le jeton n'apparaît pas chez bob")
    fermer_modale(pa)

    print("— liste déroulante à la charte (mode lent)")
    ouvrir_admin(pa, "salons")
    pa.click('[aria-label="Réglages de général"]')
    pa.wait_for_selector('.sel-bouton[data-pour="salon-lent"]')
    b.verifier(pa.evaluate("getComputedStyle(document.querySelector('#salon-lent')).opacity") == "0"
               and pa.is_visible('.sel-bouton[data-pour="salon-lent"]'), "la liste native du système est cachée, remplacée par un bouton à la charte")
    pa.click('.sel-bouton[data-pour="salon-lent"]')
    pa.wait_for_selector(".sel-liste .sel-option")
    pa.wait_for_timeout(500)
    pa.screenshot(path="/tmp/e2e-select.png")
    pa.click('.sel-liste .sel-option:has-text("30 secondes")')
    b.verifier(pa.input_value("#salon-lent") == "30", "choisir une option change bien la valeur")
    b.verifier("30 secondes" in pa.inner_text('.sel-bouton[data-pour="salon-lent"]'), "le bouton affiche le choix")
    pa.click(".voile-modale:last-child button[type=submit]")
    pa.wait_for_selector(".toast >> text=Salon enregistré", timeout=6000)
    b.verifier(True, "le mode lent s'enregistre")
    pa.wait_for_selector(".voile-modale:last-child .sel-bouton", state="detached", timeout=5000)
    fermer_modale(pa)

    print("— thèmes et réglages")
    pa.click("#bouton-reglages")
    pa.wait_for_selector("#voile:not([hidden])")
    texte_reglages = pa.inner_text("#voile")
    b.verifier("Tu es connecté à" not in texte_reglages, "plus de bloc « connexion serveur » dans les réglages")
    pa.click("#onglet-apparence")
    pa.wait_for_selector("#themes .theme")
    nb_themes = pa.locator("#themes .theme").count()
    b.verifier(nb_themes >= 13, "13 thèmes ou plus sont proposés", str(nb_themes))
    vus = set()
    for i in range(nb_themes):
        pa.locator("#themes .theme").nth(i).click()
        pa.wait_for_timeout(120)
        vus.add(pa.evaluate("document.documentElement.dataset.theme"))
    b.verifier(len(vus) == nb_themes, "chaque thème s'applique", f"{len(vus)} sur {nb_themes}")
    pa.locator("#themes .theme").nth(0).click()
    pa.fill("#taille-messages", "19")
    pa.wait_for_timeout(150)
    taille = pa.evaluate("getComputedStyle(document.documentElement).getPropertyValue('--taille-messages')")
    b.verifier("19" in taille, "la taille du texte des messages change", taille)
    pa.click("#option-heure12 + .piste-inter")
    pa.screenshot(path="/tmp/e2e-apparence.png")
    pa.click("#onglet-notifications")
    pa.wait_for_selector("#son-volume")
    for ident in ("son-appels", "son-vocal", "son-messages"):
        pa.click(f"#{ident} + .piste-inter")
    pa.click("#son-test-appel")
    pa.click("#son-test-message")
    pa.fill("#son-volume", "40")
    pa.wait_for_timeout(300)
    b.verifier(pa.input_value("#son-volume") == "40", "le volume des sons se règle")
    pa.screenshot(path="/tmp/e2e-sons.png")
    pa.click("#fermer-reglages")

    pas_derreur(m, ["alice", "bob", "carol"])

print()
print("— communauté officielle et bienvenue")
with Monde(["dora", "eli"], port_serveur=18461, extra_env={"CONCORD_COMMUNAUTE_OFFICIELLE": "oui"}) as m:
    pd, pe = m.ouvrir("dora"), m.ouvrir("eli")
    s_inscrire(m, "dora", "dora", m.code_premier)
    pd.wait_for_selector(".bienvenue", timeout=15000)
    b.verifier("Bienvenue dans" in pd.inner_text(".bienvenue"), "l'animation de bienvenue s'affiche à la première arrivée")
    pd.wait_for_timeout(1200)
    pd.screenshot(path="/tmp/e2e-bienvenue.png")
    pd.click("#bienvenue-entrer")
    pd.wait_for_selector(".bienvenue", state="detached", timeout=6000)
    accepter_regles(pd)
    b.verifier(pd.locator("#rail-liste .rail-bouton.officielle").count() == 1, "la communauté officielle est dans la barre, marquée comme telle")

    s_inscrire(m, "eli", "eli")
    pe.wait_for_selector(".bienvenue", timeout=15000)
    b.verifier("Concordien" in pe.inner_text(".bienvenue"), "eli apprend qu'il arrive avec le rôle « Concordien »")
    pe.click("#bienvenue-entrer")
    pe.wait_for_selector("#liste-salons .salon", timeout=8000)
    accepter_regles(pe)
    b.verifier(pe.locator("#liste-salons .salon:has-text('bienvenue')").count() >= 1, "les salons de la communauté sont là")

    print("— on ne peut pas écrire à n'importe qui depuis la communauté officielle")
    carte_de(pe, "dora")
    carte = pe.inner_text(".carte-membre")
    b.verifier("Envoyer un message privé" not in carte, "pas de message privé direct à un inconnu de la communauté officielle")
    b.verifier("Ajouter en contact" in carte, "mais on peut lui envoyer une demande de contact")
    pe.keyboard.press("Escape")

    print("— la bienvenue ne revient pas")
    pe.reload()
    se_connecter(m, "eli", "eli") if pe.locator("#ecran-connexion:not([hidden])").count() else pe.wait_for_selector("#ecran-chat:not([hidden])")
    pe.wait_for_timeout(1500)
    b.verifier(pe.locator(".bienvenue").count() == 0, "après un rechargement, plus d'animation")

    print("— la communauté officielle ne s'invite pas à coups de codes")
    ouvrir_admin(pd, "general")
    menus = pd.inner_text(".admin-menu")
    b.verifier("Invitations" not in menus, "pas d'onglet « Invitations » dans la communauté officielle")
    pas_derreur(m, ["dora", "eli"])

sys.exit(b.fin())
