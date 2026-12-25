// La porte vers le cœur Rust : l'interface ne parle JAMAIS au serveur directement.
// Elle demande au Rust (« concord » + une commande), et le Rust s'occupe du réseau, des clés et du chiffrement.
// Le jeton de connexion et les clés secrètes restent côté Rust : la page ne les voit jamais.

const tauri = window.__TAURI__;
export const reseauDisponible = Boolean(tauri?.core?.invoke);

/** Une erreur venue du cœur : un message lisible, plus de quoi réagir (statut HTTP, code, délai). */
export class ErreurConcord extends Error {
  constructor(e) {
    super(typeof e?.message === "string" && e.message ? e.message : "Une erreur est survenue.");
    this.genre = e?.genre ?? "interne";
    this.statut = e?.statut ?? null;
    this.code = e?.code ?? null;
    this.reessayerDans = e?.reessayer_dans ?? null;
  }
}

export async function cmd(commande, args = null) {
  if (!reseauDisponible) throw new ErreurConcord({ message: "Ouvre Concord depuis l'application pour te connecter.", genre: "interne" });
  try {
    return await tauri.core.invoke("concord", { commande, args });
  } catch (e) {
    throw new ErreurConcord(typeof e === "object" && e !== null ? e : { message: String(e) });
  }
}

export const api = (methode, chemin, corps = null) => cmd("api", { methode, chemin, corps });

/** Encode un morceau de chemin (un emoji, un nom…) pour l'URL. */
export const seg = (texte) => encodeURIComponent(texte);

/** Suit un événement du cœur (« concord-evt », « concord-mp »). Renvoie la fonction qui arrête d'écouter. */
export async function ecouter(nom, fonction) {
  if (!tauri?.event?.listen) return () => {};
  return tauri.event.listen(nom, (e) => fonction(e.payload));
}

/** Phrase à montrer à la personne pour une erreur. */
export function phrase(e) {
  if (e instanceof ErreurConcord) {
    if (e.code === "trop_de_requetes" && e.reessayerDans) return `Doucement ! Réessaie dans ${e.reessayerDans} s.`;
    if (e.genre === "reseau") return "Impossible de joindre le serveur. Vérifie ta connexion.";
    return e.message;
  }
  return e?.message || "Une erreur est survenue.";
}
