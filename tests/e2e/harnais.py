"""Harnais des essais « de bout en bout » : un vrai serveur Concord, un vrai cœur Rust par personne
(via le « pont » de test) et un vrai navigateur par personne, avec micro et caméra factices.

Lancer :  python3 tests/e2e/essai_xxx.py        (voir les fichiers essai_*.py)
Prérequis : `cargo build --release` dans serveur/, `cargo build --example pont` dans coeur/,
            Playwright pour Python et un Chrome (CHROME=/chemin si ce n'est pas /usr/bin/google-chrome).
"""
import os, re, shutil, signal, subprocess, sys, tempfile, time, urllib.request, json
from playwright.sync_api import sync_playwright, expect

RACINE = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SERVEUR = os.path.join(RACINE, "serveur", "target", "release", "concord-serveur")
PONT = os.path.join(RACINE, "coeur", "target", "debug", "examples", "pont")
SHIM = os.path.join(RACINE, "tests", "pont-tauri.js")
CHROME = os.environ.get("CHROME", "/usr/bin/google-chrome")
MDP = "un-mot-de-passe-solide-42"


def attendre_http(url, delai=20):
    fin = time.time() + delai
    while time.time() < fin:
        try:
            urllib.request.urlopen(url, timeout=1)
            return
        except Exception:
            time.sleep(0.2)
    raise RuntimeError(f"{url} ne répond pas")


class Monde:
    """Un serveur + N personnes (chacune : un pont Rust + un onglet de navigateur)."""

    def __init__(self, noms, inscription="ouverte", extra_env=None, port_serveur=18443):
        self.dossier = tempfile.mkdtemp(prefix="concord-e2e-")
        self.procs = []
        self.port_serveur = port_serveur
        self.adresse = f"http://127.0.0.1:{port_serveur}"
        env = dict(os.environ, CONCORD_ECOUTE=f"127.0.0.1:{port_serveur}", CONCORD_DONNEES=os.path.join(self.dossier, "serveur"),
                   CONCORD_INSCRIPTION=inscription)
        env["CONCORD_COMMUNAUTE_OFFICIELLE"] = "non"  # les essais partent d'un serveur vide ; extra_env peut la remettre à « oui »
        env.update(extra_env or {})
        self.env_serveur = env
        self.log_serveur = open(os.path.join(self.dossier, "serveur.log"), "w")
        self.srv = subprocess.Popen([SERVEUR], env=env, stdout=self.log_serveur, stderr=subprocess.STDOUT, text=True)
        self.procs.append(self.srv)
        attendre_http(self.adresse + "/api/v1/info")
        time.sleep(0.2)
        self.code_premier = self._lire_code()
        self.noms = noms
        self.ponts, self.pages = {}, {}
        for i, n in enumerate(noms):
            port = 19100 + i
            p = subprocess.Popen([PONT, "--port", str(port), "--donnees", os.path.join(self.dossier, n), "--statique", os.path.join(RACINE, "src")],
                                 stdout=open(os.path.join(self.dossier, f"pont-{n}.log"), "w"), stderr=subprocess.STDOUT)
            self.procs.append(p)
            self.ponts[n] = f"http://127.0.0.1:{port}"
        for n in noms:
            attendre_http(self.ponts[n] + "/index.html")
        self.pw = sync_playwright().start()
        self.nav = self.pw.chromium.launch(executable_path=CHROME, headless=True, args=[
            "--no-sandbox", "--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream",
            "--autoplay-policy=no-user-gesture-required", "--allow-loopback-in-peer-connection",
            "--enforce-webrtc-ip-permission-check=false", "--disable-features=WebRtcHideLocalIpsWithMdns"])
        self.erreurs = {n: [] for n in noms}
        self.refus = {n: [] for n in noms}  # réponses HTTP en erreur (voulues dans certains tests)
        self.contextes = {}

    def _lire_code(self):
        self.log_serveur.flush()
        txt = open(os.path.join(self.dossier, "serveur.log")).read()
        m = re.search(r"Code à saisir.*?\n\s*\n\s*(\S+)\s*\n", txt, re.S)
        return m.group(1) if m else None

    def ouvrir(self, nom, largeur=1280, hauteur=800, telephone=False):
        """telephone=True : un iPhone 17 Pro (402 × 874, écran tactile, 3 pixels par point, Safari mobile)."""
        extra = {}
        if telephone:
            largeur, hauteur = 402, 874
            extra = dict(is_mobile=True, has_touch=True, device_scale_factor=3,
                         user_agent="Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Mobile/15E148 Safari/604.1")
        ctx = self.nav.new_context(viewport={"width": largeur, "height": hauteur}, permissions=["microphone", "camera"], locale="fr-FR", **extra)
        ctx.add_init_script(path=SHIM)
        # On note chaque connexion WebRTC créée par la page, pour pouvoir lire ses statistiques.
        ctx.add_init_script("""(() => { window.__pcs = []; const O = window.RTCPeerConnection;
          if (!O) return;
          window.RTCPeerConnection = class extends O { constructor(...a) { super(...a); window.__pcs.push(this); } }; })();""")
        page = ctx.new_page()
        page.on("pageerror", lambda e, n=nom: self.erreurs[n].append(f"pageerror: {e}"))
        # « Failed to load resource » n'est que l'écho d'une réponse HTTP en erreur : on la note à part
        page.on("console", lambda m, n=nom: m.type == "error" and "Failed to load resource" not in m.text
                and self.erreurs[n].append(f"console: {m.text}"))
        page.on("response", lambda r, n=nom: r.status >= 400 and self.refus[n].append(
            f"{r.status} {r.request.method} {r.url.split('/cmd/')[-1][:40]} {(r.request.post_data or '')[:120]}"))
        page.goto(self.ponts[nom] + "/index.html")
        self.contextes[nom] = ctx
        self.pages[nom] = page
        return page

    def page(self, nom):
        return self.pages[nom]

    def couper_serveur(self):
        """Le serveur s'arrête (les personnes restent connectées dans leur appli, mais plus rien ne répond)."""
        self.srv.send_signal(signal.SIGTERM)
        self.srv.wait(timeout=15)

    def rallumer_serveur(self):
        """Le même serveur, avec les mêmes données et le même port."""
        self.srv = subprocess.Popen([SERVEUR], env=self.env_serveur, stdout=self.log_serveur, stderr=subprocess.STDOUT, text=True)
        self.procs.append(self.srv)
        attendre_http(self.adresse + "/api/v1/info")

    def arreter(self):
        try:
            self.nav.close()
            self.pw.stop()
        except Exception:
            pass
        for p in reversed(self.procs):
            try:
                p.send_signal(signal.SIGTERM)
                p.wait(timeout=5)
            except Exception:
                p.kill()
        shutil.rmtree(self.dossier, ignore_errors=True)

    def __enter__(self):
        return self

    def __exit__(self, *a):
        self.arreter()


# ───────────── Gestes d'une personne devant l'écran ─────────────

def attendre_connexion(page):
    page.wait_for_selector("#ecran-connexion:not([hidden]) #adresse", timeout=15000)
    page.wait_for_selector("#rideau[hidden]", state="attached", timeout=15000)


def s_inscrire(monde, nom, pseudo, code=None):
    page = monde.page(nom)
    attendre_connexion(page)
    page.fill("#adresse", monde.adresse)
    page.wait_for_function("document.querySelector('#info-serveur').innerText.includes('Serveur')", timeout=10000)
    page.click("#mode-inscription")
    page.fill("#pseudo", pseudo)
    page.fill("#mdp", MDP)
    if code:
        page.fill("#code-invitation", code)
    page.click("#case-age + .case-boite")
    page.click("#case-politique + .case-boite")
    page.click("#bouton-entrer")
    # Le code de secours est montré une seule fois, avant l'entrée dans l'appli : on le note, comme le ferait une personne.
    page.wait_for_selector("#code-secours", timeout=20000)
    monde.codes_secours = getattr(monde, "codes_secours", {})
    monde.codes_secours[pseudo] = page.inner_text("#code-secours").strip()
    page.click("#secours-note + .case-boite")
    page.click("#secours-continuer")
    page.wait_for_selector("#ecran-chat:not([hidden])", timeout=20000)
    page.wait_for_selector("#rideau[hidden]", state="attached", timeout=15000)
    return page


def se_connecter(monde, nom, pseudo):
    page = monde.page(nom)
    attendre_connexion(page)
    page.fill("#adresse", monde.adresse)
    page.wait_for_function("document.querySelector('#info-serveur').innerText.includes('Serveur')", timeout=10000)
    page.fill("#pseudo", pseudo)
    page.fill("#mdp", MDP)
    page.click("#bouton-entrer")
    page.wait_for_selector("#ecran-chat:not([hidden])", timeout=20000)
    page.wait_for_selector("#rideau[hidden]", state="attached", timeout=15000)
    return page


class Bilan:
    def __init__(self):
        self.ok, self.ko = 0, []

    def verifier(self, condition, nom, detail=""):
        if condition:
            self.ok += 1
            print(f"  ✓ {nom}")
        else:
            self.ko.append(f"{nom} {detail}")
            print(f"  ✗ {nom} {detail}")

    def fin(self):
        print(f"\n{self.ok} réussis, {len(self.ko)} échecs")
        for k in self.ko:
            print("   -", k)
        return 0 if not self.ko else 1


# ───────────── Gestes sur les communautés ─────────────

def creer_communaute(page, nom):
    page.click("#rail-ajout")
    page.click("#choix-creer")
    page.fill("#nom-communaute", nom)
    page.click(".modale-form button[type=submit]")
    page.wait_for_selector(f'#rail-liste [title="{nom}"].actif', timeout=10000)


def vers_liste(page):
    """Sur téléphone, revient de la conversation à la liste (le bouton « Retour » n'existe qu'alors) ; sans effet ailleurs."""
    if page.is_visible("#bouton-retour"):
        page.click("#bouton-retour")
        page.wait_for_selector("#comm-entete, #bouton-nouvelle-conversation", state="visible", timeout=5000)


def vers_conversation(page, selecteur="#liste-salons .salon"):
    """Sur téléphone, ouvre la conversation depuis la liste (un salon, ou une conversation privée)."""
    if page.is_visible("#bouton-retour"):
        return
    if page.is_visible(selecteur):
        page.click(selecteur)
        page.wait_for_selector("#bouton-retour", state="visible", timeout=5000)


def inviter(page):
    """Ouvre « Inviter des personnes » et relève le code partageable (créé tout seul, 30 jours)."""
    vers_liste(page)
    page.click("#comm-entete")
    page.click("#comm-menu >> text=Inviter des personnes")
    page.wait_for_selector("#code-genere", timeout=8000)
    code = page.inner_text("#code-genere").strip()
    page.click("text=Terminé")
    page.wait_for_selector(".voile-modale", state="detached", timeout=5000)
    return code


def rejoindre(page, code):
    page.click("#rail-ajout")
    page.click("#choix-rejoindre")
    page.fill("#code-communaute", code)
    page.wait_for_selector(".voile-modale .info-serveur[data-ton=ok]", timeout=8000)
    page.click(".modale-form button[type=submit]")
    page.wait_for_selector(".voile-modale", state="detached", timeout=8000)


def ecrire(page, texte):
    page.fill("#texte-message", texte)
    page.press("#texte-message", "Enter") if False else page.click("#bouton-envoyer")


def textes_messages(page):
    return page.eval_on_selector_all("#messages .msg .bulle", "els => els.map(e => e.innerText.trim())")


def message(page, extrait):
    return page.locator("#messages .msg", has=page.locator(".bulle", has_text=extrait)).first


def survoler(page, extrait):
    m = message(page, extrait)
    m.hover()
    return m


def ouvrir_admin(page, onglet="general"):
    vers_liste(page)
    page.click("#comm-entete")
    page.click("#comm-menu >> text=Paramètres de la communauté")
    page.wait_for_selector(".voile-modale .admin-menu")
    page.click(f'.admin-menu [data-page="{onglet}"]')
    page.wait_for_timeout(250)


def fermer_modale(page):
    """Ferme la fenêtre du dessus (Échap) et attend qu'elle ait disparu."""
    avant = page.locator(".voile-modale").count()
    page.keyboard.press("Escape")
    page.wait_for_function(f"document.querySelectorAll('.voile-modale').length < {avant}", timeout=5000)


def saisir_dans_modale(page, texte, bouton="Créer"):
    page.fill(".voile-modale:last-child input.champ", texte)
    page.click(f".voile-modale:last-child .modale-form button[type=submit]")
    page.wait_for_timeout(300)


def carte_de(page, pseudo):
    """Ouvre la fenêtre des membres (si besoin) puis la carte de cette personne."""
    if not page.is_visible("#popover-membres"):
        page.click("#bouton-membres")
    page.click(f'#liste-membres .membre:has-text("{pseudo}")')
    page.wait_for_selector(".carte-membre")


def se_deconnecter(page):
    page.click("#bouton-reglages")
    page.wait_for_selector("#voile:not([hidden])")
    page.click("#bouton-deconnexion")
    page.wait_for_selector("#ecran-connexion:not([hidden])", timeout=10000)


STATS_JS = """async () => {
  const res = { pcs: window.__pcs.length, connectees: 0, audio_recu: 0, video_recu: 0, audio_envoye: 0, video_envoye: 0, images_video: 0, liens_audio_ok: 0 };
  for (const pc of window.__pcs) {
    if (pc.connectionState === "connected") res.connectees++;
    if (pc.connectionState === "closed") { res.pcs--; continue; }
    const st = await pc.getStats();
    let entrant = 0, sortant = 0;
    st.forEach((r) => {
      if (r.type === "inbound-rtp" && r.kind === "audio") entrant += r.bytesReceived || 0;
      if (r.type === "outbound-rtp" && r.kind === "audio") sortant += r.bytesSent || 0;
    });
    if (entrant > 1000 && sortant > 1000) res.liens_audio_ok++; // cette liaison porte du son dans les DEUX sens
    st.forEach((r) => {
      if (r.type === "inbound-rtp" && r.kind === "audio") res.audio_recu += r.bytesReceived || 0;
      if (r.type === "inbound-rtp" && r.kind === "video") { res.video_recu += r.bytesReceived || 0; res.images_video += r.framesDecoded || 0; }
      if (r.type === "outbound-rtp" && r.kind === "audio") res.audio_envoye += r.bytesSent || 0;
      if (r.type === "outbound-rtp" && r.kind === "video") res.video_envoye += r.bytesSent || 0;
    });
  }
  return res;
}"""


def stats_media(page):
    return page.evaluate(STATS_JS)


def attendre_media(page, cle, delai=15, mini=2000):
    """Attend que la statistique `cle` (ex. 'audio_recu') dépasse `mini` octets ; renvoie les dernières stats."""
    fin = time.time() + delai
    st = stats_media(page)
    while st[cle] < mini and time.time() < fin:
        time.sleep(0.5)
        st = stats_media(page)
    return st


def attendre_lien(page, combien, delai=20):
    """Attend que `combien` liaisons WebRTC portent du son dans les DEUX sens."""
    fin = time.time() + delai
    st = stats_media(page)
    while st["liens_audio_ok"] < combien and time.time() < fin:
        time.sleep(0.5)
        st = stats_media(page)
    return st


def texte_suspect(page):
    """Cherche à l'écran les mots qui trahissent un bug d'affichage (« null », « undefined », « [object »)."""
    return page.evaluate("""() => {
      const t = document.body.innerText;
      const m = t.match(/(^|[^a-zA-Zéèàù])(null|undefined|NaN)([^a-zA-Zéèàù]|$)|\\[object /);
      return m ? t.slice(Math.max(0, m.index - 40), m.index + 60) : null;
    }""")
