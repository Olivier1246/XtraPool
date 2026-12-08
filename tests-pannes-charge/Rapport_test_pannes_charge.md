# Tests de panne et de charge — côté minage

Réalisés le 08/12/2026 sur le laboratoire regtest : Miningcore v0.4.0-rc.3 lancé sous le compte `miningcore`, six pools sur Bitcoin, Litecoin et Dogecoin, PostgreSQL 16, machine à 2 cœurs et 8 Go. Aucun argent réel.

## Résumé

- **Une panne d'un nœud de monnaie se répare toute seule.** Les autres monnaies continuent de miner.
- **Toute coupure de PostgreSQL, même de 2 secondes, arrête Miningcore, et il ne repart pas seul.** Il faut une intervention manuelle en deux étapes. Aucune part n'a été perdue.
- **Un arrêt brutal de Miningcore** demande la même intervention manuelle.
- **Charge** : 4 000 mineurs connectés à une pool tiennent sans erreur ; Miningcore monte à environ 660 Mo. Le fork plafonne de lui-même à 4 096 connexions par pool.

## 1. Pannes

| Panne provoquée | Ce qui se passe | Reprise |
| --- | --- | --- |
| Miningcore tué brutalement | Au redémarrage : refus, code de sortie 78, message `A durable payout-manager ownership marker remains` | Manuelle : assistant du fork (voir 2) |
| PostgreSQL arrêté 45 s pendant qu'un mineur envoie des parts | Miningcore s'arrête de lui-même 13 s après, sans message expliquant la cause. Les parts non enregistrées sont écrites dans le journal de secours | Manuelle : import du journal, puis assistant |
| PostgreSQL simplement redémarré (2,3 s), sans mineur | Miningcore continue une minute, puis s'arrête de la même façon (code de sortie 1). Reproduit deux fois | Manuelle : assistant |
| Nœud Litecoin arrêté 30 s (arrêt propre) | Miningcore reste en marche. La pool Litecoin n'accepte plus de parts ; le mineur reste connecté. Un mineur Bitcoin a eu ses 20 parts acceptées pendant la panne | Automatique : au retour du nœud, le minage Litecoin reprend (blocs de nouveau acceptés) |
| Arrêt propre de Miningcore (signal d'arrêt normal) | Redémarrage normal en 4 à 6 s | Aucune action |

Comptage des parts pendant la coupure de PostgreSQL : 25 parts acceptées par la pool d'après son journal ; 92 parts en base avant le test, 117 après l'import du journal de secours. Le compte est exact.

Pourquoi Miningcore s'arrête : le fork se protège contre un double paiement. Il tient en base une marque indiquant quel processus a le droit de payer ; s'il perd sa connexion à la base, il préfère s'arrêter. C'est documenté par le fork (`docs/systemd-postgresql-ordering.md`). Avec l'unité systemd du fork, la suite attendue est : redémarrage automatique, nouveau refus avec le code 78, puis plus de tentative (non essayé : le laboratoire n'a pas systemd).

## 2. Reprise manuelle : ce qu'il faut faire

Essayé quatre fois sur le laboratoire, avec succès.

1. **Si le journal de secours existe** (`shareRecoveryFile`, ici `/var/lib/miningcore/recovered-shares.txt`) : en garder une copie, puis l'importer, PostgreSQL étant revenu.
   ```bash
   Miningcore -c /etc/miningcore/config.json -rs /var/lib/miningcore/recovered-shares.txt
   ```
   Résultat constaté : `Successfully imported 8 shares`, journal archivé sous un nouveau nom.
2. **Lever la marque de paiement** avec l'assistant du fork, dans un terminal, sous le compte `miningcore` :
   ```bash
   Miningcore -c /etc/miningcore/config.json --recover-payout-ownership
   ```
   L'assistant affiche l'ancien processus et les derniers paiements enregistrés, puis demande cinq réponses : le choix `3`, le mot `STOPPED` (l'ancien processus est bien arrêté), le mot `CHECKED` (l'historique des portefeuilles a été comparé aux paiements enregistrés), une référence d'incident, puis `RELEASE` suivi du jeton affiché. Chaque levée est inscrite dans une table d'audit.
3. Redémarrer Miningcore.

Les deux vérifications demandées par l'assistant sont à faire réellement : c'est ce qui évite de payer deux fois un mineur. Sur le laboratoire, les portefeuilles n'avaient rien envoyé depuis la prise de la marque.

## 3. Conséquences pour l'exploitation

- **Les mises à jour automatiques ne doivent pas redémarrer PostgreSQL.** Une mise à jour de sécurité de PostgreSQL appliquée automatiquement arrêterait la pool jusqu'à une intervention manuelle. PostgreSQL est à exclure des mises à jour automatiques et à mettre à jour à la main, Miningcore arrêté proprement avant. Les autres paquets (nginx compris) restent en mise à jour automatique. Réglage non écrit ni testé ici.
- **Une alerte est indispensable** quand Miningcore s'arrête : il ne repartira pas seul. Supervision non traitée à ce stade.
- **Coupure de courant ou plantage du serveur** : même reprise manuelle au retour.
- Le fork fournit un réglage systemd pour que Miningcore s'arrête avant PostgreSQL lors d'un arrêt normal du serveur (`configure-postgresql-ordering.sh`). À appliquer à l'installation ; non essayé.

## 4. Charge : connexions de mineurs

Mineurs simulés sur le port Bitcoin PPLNS : connectés et autorisés, sans envoyer de parts. Un nouveau bloc est créé pendant qu'ils sont connectés pour mesurer la diffusion du nouveau travail.

| Mineurs demandés | Autorisés | Mémoire de Miningcore | Nouveau travail reçu par tous en | Processeur pendant la diffusion |
| --- | --- | --- | --- | --- |
| 0 (au repos) | — | 190 à 200 Mo | — | — |
| 1 000 | 1 000 | 335 Mo | 0,03 s | 1,4 % d'un cœur |
| 4 000 | 4 000 | 659 Mo | 0,14 s | 7,8 % d'un cœur |
| 4 500 | 4 096 | 665 Mo | 0,11 s | 2,4 % d'un cœur |

- Coût mesuré : environ 80 Ko de mémoire par mineur connecté.
- La mémoire ne redescend pas après le départ des mineurs (environ 670 Mo), mais ne monte pas davantage au second essai : elle est réutilisée.
- PostgreSQL pendant ces essais : 65 Mo, 7 connexions.
- **Plafond de 4 096 connexions par pool** : c'est la valeur par défaut du fork ; les 404 connexions en trop ont été refusées. Réglable par pool (`connectionAdmission`).
- **Limite par adresse** : par défaut, une même adresse IP a droit à 32 connexions d'un coup, puis 2 par seconde, et 256 en même temps. Constaté : depuis une seule adresse, 36 connexions sur 1 000 ont été admises. Une ferme de plus de 256 machines derrière une seule adresse IP devra être prévue dans ce réglage.

## 5. Constats annexes

- Pendant la première seconde de son démarrage, l'API de Miningcore répond par une erreur 500 à `/api/pools`.
- `/api/pools?topMinersRange=4000000000` fait répondre une erreur 500 (déjà neutralisé par la configuration nginx).
- Sur une pool Litecoin avec minage fusionné actif, un mineur qui ne donne pas d'adresse Dogecoin dans son mot de passe est refusé à l'autorisation. C'est le comportement documenté du fork.

## 6. Non testé

- Débit de parts réel : le laboratoire ne peut pas produire assez de parts valides par seconde. À faire avec de vraies machines ou sur un réseau de test public.
- Difficulté réelle, mineurs réels, connexions chiffrées (TLS) sur les ports de minage.
- Plantage d'un nœud (au lieu d'un arrêt propre), disque plein, coupure réseau, panne longue.
- Charge sur plusieurs pools à la fois ; plus de 4 096 connexions après relèvement du plafond.
- Limite de fichiers ouverts : 20 000 sur le laboratoire, au lieu des 65 536 de l'unité du fork.
- Tout ce qui dépend de systemd.

## Outils

Dans `outils-labo/` : `lab_up.sh` (relance du laboratoire sans effacer la base), `mc_fg.sh` (Miningcore au premier plan), `pty_drive.py` et `lab_release_marker.sh` (pilotage de l'assistant, laboratoire uniquement), `stratum_load.py` et `load_run.sh` (charge).
