"""Concord sur téléphone : un iPhone 17 Pro (402 × 874, écran tactile, Safari mobile) devant un vrai serveur.
On vérifie la navigation (liste → conversation → retour), les zones sûres (encoche et barre d'accueil simulées),
la taille des zones à toucher, les fenêtres qui montent du bas, l'absence de défilement de côté, la reconnaissance de l'iPhone
(pas pris pour un Mac, pas de partage d'écran) et le retour à la mise en page d'ordinateur sur grand écran."""
import sys, os
sys.path.insert(0, os.path.dirname(__file__))
from harnais import *

SA_HAUT, SA_BAS = 47, 34  # encoche et barre d'accueil de l'iPhone 17 Pro, simulées (Chrome ne les connaît pas)
b = Bilan()


def deborde(page):
    return page.evaluate("document.documentElement.scrollWidth > window.innerWidth + 1 || document.body.scrollWidth > window.innerWidth + 1")


def boite(page, sel):
    return page.eval_on_selector(sel, "e => { const r = e.getBoundingClientRect(); return {x: r.x, y: r.y, w: r.width, h: r.height, b: r.bottom, r: r.right}; }")


def panneau(page):
    return page.get_attribute("#ecran-chat", "data-panneau")


def touche(page, x, y):
    """Un doigt posé en (x, y) puis levé en (x2, y2) : voir glisser()."""
    page.touchscreen.tap(x, y)


def glisser(page, x1, y1, x2, y2):
    """Un geste du doigt (événements tactiles réels), comme un balayage depuis le bord de l'écran."""
    page.evaluate("""([x1, y1, x2, y2]) => {
      const t = (x, y) => new Touch({ identifier: 1, target: document.body, clientX: x, clientY: y });
      const ev = (type, x, y) => document.dispatchEvent(new TouchEvent(type, { bubbles: true, cancelable: true,
        touches: type === 'touchend' ? [] : [t(x, y)], changedTouches: [t(x, y)] }));
      ev('touchstart', x1, y1); ev('touchmove', (x1 + x2) / 2, (y1 + y2) / 2); ev('touchend', x2, y2);
    }""", [x1, y1, x2, y2])
    page.wait_for_timeout(450)


with Monde(["alice", "bob"]) as m:
    pa, pb = m.ouvrir("alice", telephone=True), m.ouvrir("bob")
    attendre_connexion(pa)
    pa.add_style_tag(content=f":root{{--sa-haut:{SA_HAUT}px!important;--sa-bas:{SA_BAS}px!important}}")

    print("— Reconnaissance de l'iPhone")
    b.verifier(pa.evaluate("document.documentElement.classList.contains('ios')"), "l'iPhone est reconnu (classe « ios »)")
    b.verifier(not pa.evaluate("document.documentElement.classList.contains('mac')"), "un iPhone n'est pas pris pour un Mac (« like Mac OS X »)")
    b.verifier(pa.evaluate("document.documentElement.classList.contains('telephone')"), "la mise en page téléphone est active")
    b.verifier(pa.evaluate("document.documentElement.classList.contains('tactile')"), "écran tactile reconnu (pas de survol)")
    b.verifier("viewport-fit=cover" in pa.get_attribute("meta[name=viewport]", "content"), "la page occupe tout l'écran (viewport-fit=cover)")

    print("— Écran de connexion")
    b.verifier(not deborde(pa), "connexion : rien ne dépasse sur les côtés")
    taille = pa.eval_on_selector("#adresse", "e => parseFloat(getComputedStyle(e).fontSize)")
    b.verifier(taille >= 16, "connexion : champs à 16 px au moins (sinon Safari zoome)", f"{taille}px")

    s_inscrire(m, "alice", "alice", m.code_premier); s_inscrire(m, "bob", "bob")
    pa.add_style_tag(content=f":root{{--sa-haut:{SA_HAUT}px!important;--sa-bas:{SA_BAS}px!important}}")

    print("— Arrivée dans l'appli : la liste, pas une conversation")
    b.verifier(panneau(pa) == "liste", "on arrive sur la liste")
    b.verifier(not pa.is_visible("#bouton-retour"), "pas de bouton retour sur la liste")
    b.verifier(not pa.is_visible("#form-message"), "la zone d'écriture est cachée tant qu'on est sur la liste")
    b.verifier(pa.is_visible("#rail-mp") and pa.is_visible("#rail-ajout"), "messages privés et « + » sont accessibles")
    b.verifier(boite(pa, ".marque strong")["y"] >= SA_HAUT, "le logo est sous l'encoche", f"y={boite(pa, '.marque strong')['y']}")
    b.verifier(boite(pa, "#bouton-profil")["b"] <= 874 - SA_BAS, "le profil est au-dessus de la barre d'accueil", f"bas={boite(pa, '#bouton-profil')['b']}")
    b.verifier(not deborde(pa), "liste : rien ne dépasse sur les côtés")

    print("— Créer une communauté, inviter Bob")
    creer_communaute(pa, "Atelier")
    b.verifier(panneau(pa) == "conversation", "après la création, on est dans #général")
    code = inviter(pa)  # revient à la liste tout seul
    rejoindre(pb, code)
    pb.wait_for_selector("#liste-salons .salon")
    ecrire(pb, "Bonjour tout le monde, voici un message assez long pour vérifier que le texte revient bien à la ligne dans la bulle sans rien déborder.")
    pa.wait_for_selector("#liste-salons .salon-apercu:has-text('Bonjour')", timeout=8000)
    b.verifier(panneau(pa) == "liste", "un message reçu ne fait pas quitter la liste")

    print("— Zones à toucher")
    for sel, nom in [("#rail-liste .rail-bouton", "bouton de communauté"), ("#rail-mp", "bouton messages privés"), ("#liste-salons .salon >> nth=0", "ligne de salon"), ("#bouton-profil", "bouton de profil"), ("#bouton-reglages", "bouton de réglages")]:
        bx = boite(pa, sel) if ">>" not in sel else pa.locator(sel).bounding_box()
        h = bx["h"] if "h" in bx else bx["height"]; w = bx["w"] if "w" in bx else bx["width"]
        b.verifier(h >= 40 and w >= 40, f"{nom} : au moins 40 × 40 px", f"{w:.0f}×{h:.0f}")

    print("— Ouvrir une conversation")
    pa.click("#liste-salons .salon >> nth=0")
    pa.wait_for_selector("#bouton-retour", state="visible")
    b.verifier(panneau(pa) == "conversation", "toucher un salon ouvre la conversation")
    pa.wait_for_selector("#messages .bulle >> text=Bonjour")
    b.verifier(not pa.evaluate("document.activeElement && document.activeElement.id === 'texte-message'"), "le clavier ne s'ouvre pas tout seul")
    b.verifier(boite(pa, ".entete")["y"] == 0 and boite(pa, "#titre-salon")["y"] >= SA_HAUT, "le titre est sous l'encoche")
    sai = boite(pa, "#form-message")
    b.verifier(sai["b"] <= 874 - SA_BAS, "la zone d'écriture est au-dessus de la barre d'accueil", f"bas={sai['b']}")
    b.verifier(sai["h"] >= 44, "la zone d'écriture est assez haute pour un doigt", f"{sai['h']:.0f}px")
    taille = pa.eval_on_selector("#texte-message", "e => parseFloat(getComputedStyle(e).fontSize)")
    b.verifier(taille >= 16, "champ de message à 16 px au moins", f"{taille}px")
    b.verifier(not deborde(pa), "conversation : rien ne dépasse sur les côtés")
    pa.wait_for_timeout(700)  # l'animation d'arrivée du message (glissement) doit être finie
    bulle = boite(pa, "#messages .msg.autre .bulle")
    b.verifier(bulle["r"] <= 402 - 8 and bulle["w"] > 220, "les messages des autres prennent la largeur de l'écran", f"largeur {bulle['w']:.0f}px, bord droit {bulle['r']:.0f}")
    pa.fill("#texte-message", "Salut !"); pa.click("#bouton-envoyer")
    pa.wait_for_selector("#messages .msg.moi .bulle >> text=Salut")
    b.verifier(True, "envoyer un message depuis le téléphone")

    print("— Barre d'actions d'un message (toucher)")
    actions = "#messages .msg.autre .msg-actions"
    b.verifier(pa.eval_on_selector(actions, "e => getComputedStyle(e).opacity") == "0", "les boutons du message sont cachés au repos")
    pa.tap("#messages .msg.autre .bulle")
    pa.wait_for_timeout(300)
    b.verifier(pa.eval_on_selector(actions, "e => getComputedStyle(e).opacity") == "1", "toucher un message montre ses boutons")
    bt = pa.locator(f"{actions} .bouton-rond >> nth=0").bounding_box()
    b.verifier(bt["width"] >= 38 and bt["height"] >= 38, "boutons d'action assez grands", f"{bt['width']:.0f}×{bt['height']:.0f}")
    b.verifier(boite(pa, actions)["y"] >= SA_HAUT, "la barre d'actions reste sous l'encoche")
    pa.click(f"{actions} [aria-label='Répondre à ce message']")
    pa.wait_for_selector("#citation:not([hidden])")
    pa.wait_for_timeout(350)
    b.verifier(pa.eval_on_selector(actions, "e => getComputedStyle(e).opacity") == "0", "la barre se referme après une action")
    pa.click("#citation-annuler")

    print("— Membres, carte d'une personne")
    pa.click("#bouton-membres")
    pa.wait_for_selector("#popover-membres:not([hidden])")
    pop = boite(pa, "#popover-membres")
    b.verifier(pop["x"] >= 0 and pop["r"] <= 402 and pop["y"] >= SA_HAUT, "la liste des membres tient dans l'écran", f"{pop}")
    pa.click('#liste-membres .membre:has-text("bob")')
    pa.wait_for_selector(".carte-membre")
    carte = boite(pa, ".carte-membre")
    b.verifier(carte["x"] >= 0 and carte["r"] <= 402 and carte["b"] <= 874 - SA_BAS + 12, "la carte d'une personne est collée en bas de l'écran", f"{carte}")
    pa.keyboard.press("Escape"); pa.keyboard.press("Escape")

    print("— Glisser depuis le bord pour revenir")
    glisser(pa, 6, 400, 200, 410)
    b.verifier(panneau(pa) == "liste", "un balayage depuis le bord gauche revient à la liste")
    pa.click("#liste-salons .salon >> nth=0"); pa.wait_for_selector("#bouton-retour", state="visible")
    glisser(pa, 150, 400, 330, 410)
    b.verifier(panneau(pa) == "conversation", "un balayage ailleurs que sur le bord ne fait rien")
    pa.click("#bouton-retour")
    pa.wait_for_function("document.querySelector('#ecran-chat').dataset.panneau === 'liste'")
    pa.wait_for_selector("#form-message", state="hidden", timeout=2000)  # la conversation finit de glisser hors de l'écran
    b.verifier(not pa.is_visible("#form-message"), "après « retour », la conversation n'est plus à l'écran")

    print("— Changer de communauté depuis la liste")
    pa.click("#rail-mp")
    pa.wait_for_selector("#bouton-nouvelle-conversation", state="visible")
    b.verifier(panneau(pa) == "liste", "« messages privés » montre la liste des conversations (pas une conversation)")
    pa.click("#bouton-nouvelle-conversation"); pa.wait_for_selector(".voile-modale .modale"); pa.wait_for_timeout(450)
    fen = boite(pa, ".voile-modale .modale")
    b.verifier(fen["x"] == 0 and fen["w"] == 402 and abs(fen["b"] - 874) <= 1, "la fenêtre « Nouvelle conversation » monte du bas, pleine largeur", f"{fen}")
    b.verifier(fen["y"] >= SA_HAUT, "la fenêtre ne passe pas sous l'encoche", f"y={fen['y']}")
    fermer_modale(pa)
    pa.click("#rail-liste .rail-bouton >> nth=0")
    pa.wait_for_selector("#comm-entete", state="visible")
    b.verifier(panneau(pa) == "liste", "choisir une communauté montre ses salons (pas son premier salon)")

    print("— Réglages et profil")
    pa.click("#bouton-profil"); pa.wait_for_selector(".carte-profil")
    cp = boite(pa, ".carte-profil")
    b.verifier(cp["x"] >= 0 and cp["r"] <= 402 and cp["b"] <= 874, "la carte de profil tient dans l'écran", f"{cp}")
    pa.keyboard.press("Escape")
    pa.click("#bouton-reglages"); pa.wait_for_selector("#voile:not([hidden])"); pa.wait_for_timeout(450)
    r = boite(pa, ".modale.reglages")
    b.verifier(r["w"] == 402 and abs(r["b"] - 874) <= 1 and r["y"] >= SA_HAUT, "les réglages occupent l'écran sous l'encoche", f"{r}")
    b.verifier(not deborde(pa), "réglages : rien ne dépasse sur les côtés")
    pa.click("#onglet-maj"); pa.wait_for_timeout(300)
    b.verifier(not deborde(pa), "page « Mises à jour » : rien ne dépasse")
    pa.keyboard.press("Escape"); pa.wait_for_selector("#voile", state="hidden")
    ouvrir_admin(pa, "roles"); pa.wait_for_timeout(450)
    ad = boite(pa, ".voile-modale .modale")
    b.verifier(ad["w"] == 402 and abs(ad["b"] - 874) <= 1, "les paramètres de la communauté occupent l'écran", f"{ad}")
    menu = boite(pa, ".admin-menu"); contenu = boite(pa, ".admin-contenu")
    b.verifier(menu["w"] <= 402 and contenu["y"] >= menu["b"] - 1 and contenu["h"] > 300, "le menu est en bandeau, le contenu dessous", f"menu {menu}, contenu {contenu}")
    fermer_modale(pa)

    print("— Recherche")
    pa.click("#bouton-recherche"); pa.wait_for_selector("#voile-recherche:not([hidden])")
    rc = boite(pa, ".recherche")
    b.verifier(rc["x"] >= 0 and rc["r"] <= 402 and rc["y"] >= SA_HAUT, "la recherche tient dans l'écran", f"{rc}")
    pa.keyboard.press("Escape")

    print("— Appel vocal")
    pa.click("#liste-salons .salon.vocal"); pa.wait_for_selector("#barre-vocale:not([hidden])", timeout=8000)
    b.verifier(panneau(pa) == "conversation", "rejoindre un vocal affiche l'écran d'appel")
    b.verifier(pa.is_visible("#appel-ecran"), "le bouton « partager l'écran » reste visible sur téléphone")
    # Sur un vrai iPhone il n'y a pas de getDisplayMedia : on le retire ici pour voir ce que la personne verrait.
    pa.evaluate("delete navigator.mediaDevices.getDisplayMedia; Object.defineProperty(navigator.mediaDevices, 'getDisplayMedia', {value: undefined, configurable: true})")
    pa.click("#appel-micro"); pa.click("#appel-micro")  # force un rafraîchissement des boutons
    pa.click("#appel-ecran")
    pa.wait_for_selector(".toast >> text=pas possible", timeout=4000)
    b.verifier(pa.evaluate("document.querySelector('#appel-ecran').classList.contains('indisponible')"), "le bouton est grisé et un message explique pourquoi")
    pa.screenshot(path="/tmp/ph-appel-ecran.png")
    ctl = boite(pa, "#appel-raccrocher")
    b.verifier(ctl["b"] <= 874 - SA_BAS, "les boutons d'appel sont au-dessus de la barre d'accueil", f"bas={ctl['b']}")
    b.verifier(pa.is_visible("#appel-micro") and pa.is_visible("#appel-raccrocher"), "micro et raccrocher visibles")
    pa.click("#appel-reduire"); pa.click("#bouton-retour")
    pa.wait_for_selector("#barre-vocale-info", state="visible")
    pa.click("#barre-vocale-info"); pa.wait_for_selector("#appel:not([hidden])")
    b.verifier(panneau(pa) == "conversation", "« Revenir à l'appel » rouvre l'écran d'appel")
    pa.click("#appel-raccrocher"); pa.wait_for_selector("#barre-vocale", state="hidden", timeout=8000)

    print("— Déconnexion puis reconnexion")
    pa.click("#appel-reduire") if pa.is_visible("#appel-reduire") else None
    vers_liste(pa)
    se_deconnecter(pa)
    pa.wait_for_selector("#ecran-connexion:not([hidden])", timeout=10000)
    b.verifier(pa.is_visible("#ecran-connexion"), "retour à l'écran de connexion")
    se_connecter(m, "alice", "alice")
    b.verifier(panneau(pa) == "liste", "on se reconnecte sur la liste")

    print("— Grand écran : retour à la disposition d'ordinateur")
    pa.set_viewport_size({"width": 1280, "height": 800}); pa.wait_for_timeout(600)
    b.verifier(not pa.evaluate("document.documentElement.classList.contains('telephone')"), "la classe « telephone » disparaît")
    b.verifier(pa.is_visible(".principal") and pa.is_visible(".rail") and pa.is_visible("#liste-salons"), "colonnes visibles ensemble")
    b.verifier(not pa.is_visible("#bouton-retour"), "pas de bouton retour sur grand écran")
    b.verifier(not pa.evaluate("[...document.querySelectorAll('.rail, .barre, .principal')].some(e => e.hasAttribute('inert'))"), "plus rien n'est désactivé (inert)")
    pa.set_viewport_size({"width": 402, "height": 874}); pa.wait_for_timeout(600)
    b.verifier(pa.evaluate("document.documentElement.classList.contains('telephone')"), "…et revient en rétrécissant la fenêtre")

    erreurs = [e for n in ("alice", "bob") for e in m.erreurs[n]]
    b.verifier(not erreurs, "aucune erreur dans la console", "; ".join(erreurs[:3]))

sys.exit(b.fin())
