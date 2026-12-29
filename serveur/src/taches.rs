//! Les tâches du fond : tout ce qui doit se passer « à l'heure dite » sans que personne n'ait rien demandé.
//! Appelé toutes les 5 secondes par le serveur ; les tests l'appellent à la main.

use crate::etat::E;

/// Un passage : rappels, messages programmés, clôture des sondages, rappels d'événements.
pub fn passage(e: &E) {
    crate::bots_integres::echeances(e);
    crate::programmes::envoyer_dus(e);
    crate::sondages::clore_expires(e);
    crate::evenements::rappels(e);
}

/// Passage plus rare (chaque minute) : rôles automatiques.
pub fn passage_lent(e: &E) {
    crate::regles_roles::appliquer_tout(e);
}
