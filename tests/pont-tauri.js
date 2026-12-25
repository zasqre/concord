// Fait croire à la page qu'elle tourne dans Tauri, en la reliant au « pont » de test (coeur/examples/pont.rs).
// (Ce fichier n'est PAS dans l'application : il sert seulement aux essais.)
(() => {
  const cle = (n) => `mockfs.${n}`;
  const ecouteurs = new Map(); // nom → Set de fonctions
  const source = new EventSource("/evt");
  source.onmessage = (m) => {
    const { nom, valeur } = JSON.parse(m.data);
    for (const f of ecouteurs.get(nom) ?? []) f({ event: nom, payload: valeur });
  };
  window.__PONT_PRET = new Promise((ok) => { source.onopen = () => ok(true); });
  window.__TAURI__ = {
    core: {
      async invoke(commande, args) {
        if (commande === "concord") {
          const r = await fetch(`/cmd/${encodeURIComponent(args.commande)}`, {
            method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(args.args ?? null),
          });
          const j = await r.json();
          if (!r.ok) throw j;
          return j;
        }
        if (commande === "charger") return localStorage.getItem(cle(args.nom));
        if (commande === "sauvegarder") { localStorage.setItem(cle(args.nom), args.contenu); return null; }
        if (commande === "dossier_donnees") return "/Users/test/Library/Application Support/com.concord.messagerie";
        throw new Error("commande inconnue : " + commande);
      },
    },
    event: {
      async listen(nom, f) {
        if (!ecouteurs.has(nom)) ecouteurs.set(nom, new Set());
        ecouteurs.get(nom).add(f);
        return () => ecouteurs.get(nom)?.delete(f);
      },
    },
    // Le plugin de notifications : on garde les bulles dans window.__NOTIFS pour que les essais les lisent.
    notification: {
      isPermissionGranted: async () => true,
      requestPermission: async () => "granted",
      sendNotification: (o) => { (window.__NOTIFS ??= []).push(typeof o === "string" ? { title: o } : o); },
    },
    app: { getVersion: async () => "0.2.0" },
    updater: { check: async () => null },
    process: { relaunch: async () => {} },
  };
})();
