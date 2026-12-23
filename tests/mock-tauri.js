// Simulateur de Tauri pour tester l'interface dans un navigateur ordinaire.
// (Ce fichier n'est PAS dans l'application : il sert seulement aux essais.)
(() => {
  const dormir = (ms) => new Promise((r) => setTimeout(r, ms));
  const cle = (n) => `mockfs.${n}`;
  window.__MAJ = null; // les tests y mettent { echec: true } ou { version: "0.2.0" }
  window.__RELANCE = false;

  const majDisponible = () => {
    const cfg = window.__MAJ;
    if (!cfg) return null;
    return {
      version: cfg.version ?? "0.2.0",
      currentVersion: "0.1.0",
      body: "• Nouveau thème « Encre »\n• Messages plus fluides\n• Corrections diverses",
      async downloadAndInstall(rappel) {
        rappel({ event: "Started", data: { contentLength: 2000 } });
        for (let i = 0; i < 10; i++) {
          await dormir(cfg.pas ?? 200);
          if (cfg.echec && i === 5) throw new Error("Signature invalide : le fichier a été modifié");
          rappel({ event: "Progress", data: { chunkLength: 200 } });
        }
        rappel({ event: "Finished" });
        await dormir(cfg.pas ?? 200);
      },
    };
  };

  window.__TAURI__ = {
    core: {
      async invoke(commande, args) {
        if (commande === "charger") return localStorage.getItem(cle(args.nom));
        if (commande === "sauvegarder") { localStorage.setItem(cle(args.nom), args.contenu); return null; }
        if (commande === "dossier_donnees") return "/Users/arka/Library/Application Support/com.concord.messagerie";
        throw new Error("commande inconnue : " + commande);
      },
    },
    app: { getVersion: async () => "0.1.0" },
    updater: {
      async check() {
        await dormir(300);
        if (window.__MAJ?.erreurReseau) throw new Error("error sending request for url (https://github.com/…/latest.json)");
        return majDisponible();
      },
    },
    process: { relaunch: async () => { window.__RELANCE = true; } },
  };
})();
