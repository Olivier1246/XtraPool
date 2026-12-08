# XtraPool — activer ou désactiver une monnaie

Date : 7 décembre 2026
Statut : mécanisme vérifié en laboratoire ; interface d'administration écrite et testée depuis (`xtrapool-admin/`). Durée de redémarrage corrigée le 08/12/2026.

Nom de la pool : **XtraPool** (susceptible de changer). Il sera défini à un seul endroit, le fichier de réglages du site, et repris partout.

---

## 1. Exigence

Demande d'Olivier (07/12/2026) : pouvoir désactiver une monnaie simplement, par une case à cocher. La monnaie disparaît alors de la liste et son minage s'arrête.

## 2. Ce que Miningcore permet réellement

Vérifié dans le code et sur le laboratoire (fork NINJAK1DD v0.4.0-rc.3, chaînes de test) :

- **Aucune commande à chaud.** L'API d'administration ne propose aucune route pour activer ou désactiver une pool. Ses seules actions sont : suspendre ou reprendre les paiements, changer le niveau de journalisation, modifier les réglages d'un mineur.
- **Le réglage se fait dans le fichier de configuration**, puis Miningcore doit être **redémarré**.
- **Le redémarrage coupe toutes les monnaies.** Tous les mineurs connectés sont déconnectés, y compris ceux des monnaies non concernées. Durée mesurée : 7 à 8 secondes sans mineur connecté (4 mesures le 07/12/2026 : 7,2 à 7,9 s), mais **environ une minute quand des mineurs sont connectés** (64 s mesurés le 08/12/2026 avec 50 mineurs). Le fork réserve ses ports de minage de façon exclusive et attend que le système libère les anciennes connexions ; il n'a pas de réglage pour raccourcir ce délai. Détail : `xtrapool-admin/README.md`, « Durée réelle d'un redémarrage ».

Deux réglages par pool font le travail :

| Réglage | Effet constaté |
| --- | --- |
| `"enableInternalStratum": false` | Le port de minage est fermé (connexion refusée). La pool reste active : les blocs déjà trouvés mûrissent et **les paiements continuent**. Elle reste visible dans l'API. |
| `"enabled": false` | La pool est entièrement éteinte : plus de port, plus de paiements, absente de l'API. |

## 3. Les trois états d'une monnaie

La case à cocher pilote trois états, dont un automatique :

| État | Ce que voit le public | Minage | Paiements |
| --- | --- | --- | --- |
| **Active** (case cochée) | Dans la liste | Ouvert | Oui |
| **En extinction** (case décochée, soldes restants) | Hors de la liste | Arrêté | Oui, jusqu'au dernier solde |
| **Éteinte** (case décochée, plus rien à payer) | Hors de la liste | Arrêté | Non |

Pourquoi l'état intermédiaire : éteindre d'un coup une monnaie avec garde des fonds laisserait des mineurs avec des récompenses non mûres ou des soldes jamais payés. Le passage de « en extinction » à « éteinte » se fera quand il n'y a plus ni bloc en attente ni solde à payer pour cette monnaie.

Décocher la case : la monnaie disparaît de la liste et le minage s'arrête immédiatement (après le redémarrage). C'est le comportement demandé.

## 4. Règles particulières, toutes constatées en test

1. **Bitcoin solo direct** : Miningcore refuse de démarrer si cette pool n'a pas de port de minage (« requires the internal Stratum server »). Comme le bloc paie directement le mineur, la pool ne doit rien : cette pool passe donc directement à « éteinte ».
2. **Minage fusionné** : il n'est actif que si Litecoin **et** Dogecoin sont actives.
   - Dogecoin désactivée : Litecoin continue seule. Vérifié : parts acceptées sans adresse Dogecoin, la chaîne Dogecoin n'avance plus.
   - Litecoin désactivée : Dogecoin n'est plus minée non plus, puisqu'elle n'a pas de port propre. Ses paiements en cours continuent.
3. **Dernière monnaie** : si toutes les pools sont éteintes, Miningcore refuse de démarrer (« No pools are enabled »). L'interface doit donc soit empêcher de décocher la dernière monnaie, soit traiter ce cas comme un arrêt complet du service.
4. **Réactivation** : recocher une monnaie la remet en service au redémarrage. Vérifié : après un passage par tous les états, les six pools sont revenues et ont accepté des parts (Bitcoin, et Litecoin + Dogecoin en fusionné).

## 5. Résultats du test

Scénario joué sur le laboratoire, sans argent réel :

| Étape | État demandé | Résultat |
| --- | --- | --- |
| 1 | Tout actif ; 6 parts PPLNS minées sur Bitcoin, 6 sur Litecoin + Dogecoin | 6 pools, ports 3032, 3042, 3052, 3062 ouverts |
| 2 | Bitcoin et Dogecoin « en extinction », Litecoin active | Ports Bitcoin fermés (connexion refusée) ; Litecoin mine seule |
| 3 | Maturité des trois chaînes | **Paiements effectués pour les monnaies en extinction** : Bitcoin 34,65 ; Dogecoin 346 500 ; Litecoin 59,4. Montants conformes au calcul. Soldes à zéro |
| 4 | Bitcoin et Dogecoin « éteintes » | L'API ne liste plus que Litecoin |
| 5 | Litecoin « en extinction », le reste éteint | Aucun port ouvert, Miningcore tourne et l'API liste encore Litecoin |
| 6 | Tout éteint | Miningcore refuse de démarrer |
| 7 | Tout actif | Les 6 pools reviennent, parts acceptées |

Aucune ligne d'erreur dans le journal de Miningcore pendant ces étapes. Deux refus de démarrage : celui de l'étape 6, et la première tentative de l'étape 2, qui a révélé la règle du solo direct (point 4.1).

## 6. Conception retenue pour l'interface

```
Administrateur ──> page d'administration (authentifiée)
                        │  coche / décoche une monnaie
                        ▼
                 service d'administration
                        │ 1. écrit l'état voulu dans le fichier de réglages du site
                        │ 2. régénère la configuration de Miningcore selon les règles du point 4
                        │ 3. redémarre Miningcore et vérifie qu'il a bien démarré
                        │ 4. en cas d'échec, remet la configuration précédente
                        ▼
                 Miningcore                    site public ──> lit le fichier de réglages
                                                               (nom de la pool, monnaies visibles)
```

- **Fichier de réglages du site** : contient le nom de la pool et l'état de chaque monnaie. Le site public n'affiche que les monnaies « actives ». Changer le nom de la pool = modifier une ligne.
- **Monnaie en extinction** : absente de la liste publique, mais un mineur peut toujours consulter son adresse pour suivre ses paiements restants.
- **Confirmation avant application** : la page rappelle que le changement redémarre le service et coupe tous les mineurs quelques secondes.
- **Retour arrière automatique** : si Miningcore ne redémarre pas, la configuration précédente est rétablie.

La règle de transformation « état des monnaies → configuration Miningcore » existe déjà sous forme de prototype testé : `outils-labo/make_config.py`.

## 7. Solution écartée

Une instance de Miningcore par monnaie éviterait de couper les autres monnaies. Écartée : environ 230 Mo de mémoire en plus par instance (227 Mo mesurés sur une instance de 2 pools), et, d'après la documentation du fork, un seul gestionnaire de paiements peut détenir une base, ce qui imposerait une base par instance (non testé). Contraire à l'objectif de mémoire minimale, pour une opération rare.

## 8. Limites

- Durée de coupure : mesurée sur des chaînes de test, avec des mineurs simulés (voir point 2), pas avec de vraies machines.
- La reconnexion automatique de vrais mineurs après le redémarrage n'a pas été testée (le mineur de test ne se reconnecte pas).
- Le passage automatique de « en extinction » à « éteinte » n'est pas encore écrit : les états ont été appliqués à la main.
- Une monnaie éteinte alors qu'il lui reste des blocs solo direct « en attente » : leur statut ne devrait plus être mis à jour tant qu'elle est éteinte (non vérifié ; aucun argent en jeu, le mineur a déjà été payé par le bloc).

## 9. Fichiers

Dossier `outils-labo` :

| Fichier | Rôle |
| --- | --- |
| `make_config.py` | Génère la configuration Miningcore à partir de l'état de chaque monnaie. |
| `lab_reset.sh` | Remet le laboratoire à zéro : chaînes, portefeuilles, adresses, base. Exécuté de bout en bout. |
| `lab_apply.sh` | Applique un état, redémarre Miningcore, mesure la coupure, liste les pools et les ports ouverts. |
| `regtest_miner.py` | Mineur de test (SHA-256d et Scrypt). |
| `etats/*.json` | Les états joués pendant le test. |
