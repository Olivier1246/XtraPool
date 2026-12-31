# Covenant Standard (CVN) : la pool XtraPool, sur le réseau d'essai

Rédigé le 29/12/2026, refait le 31/12/2026 : la pool est maintenant un programme de XtraPool, `xtrapool-covenant`. Suite de `Etude_CovenantStandard.md` et de `Installer_CovenantStandard.md` (nœud et mineur d'essai). Le détail commande par commande est dans `Pas_a_pas_pool_CovenantStandard.md`. Mis à jour le 31/12/2026 au soir pour la version v5.0.0-rc26 du nœud (`--work-server`).

**Le réseau est un réseau d'essai (`cvn_testnet`) : ses pièces n'ont aucune valeur.** Le programme CVN ne connaît pas encore de réseau principal (version v5.0.0-rc25).

## Pourquoi une pool à nous

Du 29 au 31/12/2026 la pool était celle du programme CVN (`cvn_miner --pool`). Elle n'a pas de frais et n'a pas de réglage pour en avoir : chaque bloc paie lui-même les mineurs. Une demande a été déposée au projet (demande nº 6 du dépôt `kalashnikovski/cvn_rust`). Décision d'Olivier du 31/12/2026 : écrire notre propre pool (« voie B »), en Rust, frais de 1 % réglables, modes PPLNS et solo, paiement dès 1 CVN chaque heure.

## En bref

| Sujet | Choix |
| --- | --- |
| Pool | `xtrapool-covenant` 0.2.0 (`covenant/pool/`, Rust), à côté du nœud CVN |
| Machine | Le conteneur du nœud (« Covenant-Standard », 192.168.0.51) |
| Modes | PPLNS, port 3347 (blocs partagés selon les dernières parts) ; solo, port 3348 (le bloc au mineur qui l'a trouvé) |
| Frais | 1 %, réglable : `install-pool.sh --fee N` (0 à 5) |
| Crédit d'un bloc | 100 blocs après avoir été trouvé (un nœud ne remplace jamais plus de 100 de ses blocs, d'après le guide du projet) |
| Paiements | Toutes les heures, tout solde d'au moins 1 CVN (`--pay-minutes`, `--min-payout`) |
| Frais du réseau | 0,001 CVN par transfert, partagés entre les mineurs payés par ce transfert, au prorata, et retenus sur les montants |
| Adresse et clé de la pool | Créées par `install-pool.sh` sur le conteneur (`/etc/xtrapool-covenant/pool.key`, lisible par le compte `cvn-pool` seul). Jamais sur le VPS |
| VPS | Relaie les ports des mineurs (3347, 3348) et lit les chiffres (8661). Aucune chaîne, aucune clé |
| Mineur | XMRig « édition CVN », celui des paquets du projet : `-o xtrapool.net:3347 -u ADRESSE.NOM -a rx/0 --keepalive` (3348 pour le solo) |

## Comment elle marche

```
mineur (XMRig édition CVN)
   --> xtrapool.net:3347 ou 3348      VPS : xtrapool-relay (limites par adresse)
   --> tunnel WireGuard --> passerelle 192.168.0.38
   --> conteneur 192.168.0.51:3347/3348   xtrapool-covenant (service cvn-pool)
   --> 127.0.0.1:18083                    port de travail du nœud CVN (service cvn-node)

site, API, administration
   --> VPS : nginx /covenant/stats, /covenant/miner/ADRESSE
   --> tunnel --> passerelle --> conteneur 192.168.0.51:8661 (xtrapool-covenant, lecture seule)
```

- **Le nœud** ouvre son port de travail à la machine seule (`--work-server --mining-listen 127.0.0.1`, depuis la version v5.0.0-rc26) : il ne mine pas lui-même et ne réserve pas la mémoire de minage. Chaque bloc paie l'adresse avec laquelle la pool s'y connecte, la sienne. Avec la rc25, ce port n'existait que sur un nœud lancé en minage pour l'adresse de la pool : `install-node.sh` choisit d'après la version.
- **La pool** ouvre, pour chaque mineur, une connexion au port de travail du nœud, au nom de l'adresse de la pool. Le nœud donne à chaque connexion un travail distinct ; la pool le passe au mineur avec une difficulté de part à elle (une part toutes les 20 secondes environ par machine, ajustée seule).
- **Une part** est recalculée par la pool avec le calcul du projet lui-même (`cvn-randomx`, `cvn-core`, pris dans les sources de la version du nœud). Une part qui vaut un bloc est remise au nœud ; la pool relit ensuite le bloc dans la chaîne et n'inscrit que ce que le bloc a vraiment payé à son adresse.
- **Les comptes** (parts, blocs, soldes, paiements) sont dans un registre, `/var/lib/cvn-pool/state.json`, écrit avant tout envoi.
- **Un paiement** : la pool demande ses pièces au nœud (`/utxos`), fait construire et signer le transfert par `cvn_sign` (programme du projet, clé lue dans le fichier), relit le transfert construit (montants, frais, destinataires), l'inscrit au registre, puis le remet au nœud (`POST /transaction`). Jusqu'à 49 adresses par transfert. Réponse perdue : le paiement est marqué « à vérifier », rien n'est renvoyé à cette adresse entre-temps.
- **Pause** : si le nœud ne donne plus de travail, la pool n'en donne plus ; les mineurs attendent et reprennent seuls.

## Les fichiers

| Fichier | Rôle |
| --- | --- |
| `covenant/linux/install-node.sh` | Nœud CVN (inchangé pour un nœud seul ; réglage « pool » : minage pour l'adresse de la pool, port de travail local) |
| `covenant/linux/install-pool.sh` | La pool : clé, nœud, sources de CVN, compilation, service, pare-feu, contrôles. Porte le code de la pool à sa fin |
| `covenant/linux/check-node.sh` | État du nœud et de la pool |
| `covenant/pool/` | Code de `xtrapool-covenant` : `main.rs`, `stratum.rs`, `engine.rs`, `ledger.rs`, `pay.rs`, `node.rs` |
| `covenant/pack-pool.sh` | Recopie `pool/` à la fin de `install-pool.sh` ; à relancer après tout changement sous `pool/` (`--check` : dit si c'est à jour) |
| `covenant/windows/` | Mineur et portefeuille Windows (inchangés ; `miner.cmd` : ports dans les commentaires) |

Pour compiler la pool dans le dépôt (essais) : `git clone --depth 1 --branch v5.0.0-rc25 https://github.com/kalashnikovski/cvn_rust installation/covenant/src`, puis `cargo test --release` dans `covenant/pool/`. Le dépôt du projet range ses objets git en SHA-256, que cargo ne sait pas lire seul : d'où une copie prise avec git.

## Installer, ou passer de l'ancienne pool à la nouvelle

`Pas_a_pas_pool_CovenantStandard.md`. En résumé, sur le conteneur, en root, avec `install-pool.sh`, `install-node.sh` et `check-node.sh` dans le même dossier :

```
bash install-pool.sh
```

Options : `--fee 1` · `--min-payout 1` · `--pay-minutes 60` · `--confirmations 100` · `--pplns-port 3347` · `--solo-port 3348` (0 : pas de solo) · `--stats-port 8661` · `--allow IP,IP` (si `ufw` est actif) · `--tag vX` (met à jour le nœud et recompile la pool) · `--no-pool` (retour au nœud seul). Les réglages sont gardés dans `/etc/cvn-node.conf` : un nouveau passage sans option ne change rien.

Ce que fait le script : paquets (`git`, `curl`, `build-essential`), Rust pour le compte `cvn-build` seul (`/opt/cvn/pool-build`), clé de la pool, arrêt et retrait de l'ancienne pool s'il y en a une (front et payeur ; ses clés et son registre sont gardés), nœud relancé avec le nouveau réglage, sources de CVN à la version du nœud (empreinte git contrôlée pour v5.0.0-rc25), compilation, tests de la pool, contrôle du calcul (`--selftest` : les deux valeurs publiées par le projet), service `cvn-pool`, contrôles.

Mémoire, avec la rc26 : 271 Mo pour le nœud et 265 Mo pour la pool, mesurés au laboratoire (chaîne privée courte, trois mineurs). Avec la rc25 le nœud en gardait environ 2 400 à 2 700. Disque : environ 1,5 Go pour Rust et la compilation.

## Sur le VPS

1. Passerelle : ajouter le couple `192.168.0.51 . 3348` (3347 et 8661 y sont déjà).
2. GitHub : fusionner la demande de fusion de la branche `covenant-own-pool`. Je ne la fusionne pas sans ta demande.
3. Sur le VPS : `cd ~/XtraPool && git pull && installation/install.sh` (l'adresse de la pool est déjà notée dans `/etc/xtrapool/covenant.env`).

Le script lit les chiffres de la pool par le tunnel (version, réseau, ports, frais), règle le relais des mineurs sur les deux ports, ajoute `pplnsPort` et `soloPort` à `external.json`, ouvre le port 3348 dans `ufw`, puis pose la première question d'un mineur à travers le relais sur chaque port. Rien d'autre n'est touché sur le VPS.

### Ce que le site montre

- Accueil : une ligne Covenant Standard (PPLNS · Solo, frais).
- Page de la monnaie : étiquette « test network » et bandeau tant que le réseau s'appelle `…testnet…` ; puissance par mode, mineurs, blocs, une commande XMRig par mode ; blocs récents (mode, état, trouvé par) ; paiements récents (montant, part des frais du réseau, état).
- « My miner » : par adresse `CVN_…` : machines connectées et leur mode, parts, solde dû, en attente de confirmations, total payé, paiements.
- API publique : `/api/v1/pool/cvn`, deux entrées `connect`, `"testnet": true` tant que le réseau est un réseau d'essai.
- Administration : page de la pool (modes, frais, travail donné, paiements, « gardé par la pool », paiements à vérifier).

## Exploiter

| Besoin | Commande (conteneur) |
| --- | --- |
| État | `bash check-node.sh` |
| Journal de la pool | `journalctl -u cvn-pool -f` (blocs trouvés, crédits, paiements, pauses) |
| Journal du nœud | `journalctl -u cvn-node -f` |
| Chiffres | `curl -s http://127.0.0.1:8661/pool/stats` ; un mineur : `…/pool/miner/CVN_…` |
| Changer les frais | `bash install-pool.sh --fee 1.5` : la pool redémarre, les mineurs se reconnectent seuls. S'applique aux blocs trouvés ensuite |
| Mettre à jour CVN | `bash install-pool.sh --tag vX.Y.Z-rcNN` (nœud et pool ensemble). Essayé de la rc25 à la rc26 ; l'empreinte des sources est connue du script pour ces deux versions |
| Ce que la pool a gardé (frais) | Ligne `kept` de `/pool/stats`. Ces pièces sont à l'adresse de la pool ; les sortir se fait à la main avec `cvn_sign` (pas d'outil pour cela pour l'instant) |
| Sauvegarde | La clé `/etc/xtrapool-covenant/pool.key` (une ligne de 64 caractères) et le registre `/var/lib/cvn-pool/state.json` |

## Essayé, non essayé

**Essayé le 31/12/2026, au laboratoire** (bac à sable Ubuntu 24.04, paquet v5.0.0-rc25, chaîne privée `devnet` démarrée seule, systemd remplacé par un programme qui lance les commandes des fichiers de service, trois XMRig édition CVN en mode léger, confirmations à 2 et payeur chaque minute pour voir le cycle entier) :

| Essai | Résultat |
| --- | --- |
| Tests de la pool (`cargo test`), `clippy` | 13 tests passés, aucun avertissement |
| `--selftest` | Les deux valeurs publiées par le projet (`MINING_SOFTWARE.md`) retrouvées, sur `cvn_testnet` et `devnet` ; 8 à 15 parts contrôlées par seconde et par processeur (4 sans le code machine du projet) |
| `install-pool.sh` sur une machine qui portait l'ancienne pool | Front et payeur retirés, clé créée, nœud relancé, Rust installé, sources prises et contrôlées, compilation, service démarré, contrôles passés. Second passage : rien n'est refait ni redémarré |
| `--fee 1.5`, `--fee 9`, `--pool-address`, `--no-pool` puis réinstallation | Frais changés ; refus ; refus avec explication ; retour au nœud seul, puis pool remise avec la même clé et le même registre |
| Parts, blocs | Parts acceptées sur les deux ports ; blocs trouvés en PPLNS et en solo, relus dans la chaîne (50 CVN), crédités après les confirmations, 1 % gardé |
| Paiements | Transferts réels construits par `cvn_sign`, acceptés par le nœud, retrouvés dans un bloc par la pool ; les mineurs ont bien les pièces (`/utxos`) ; frais du réseau partagés au prorata |
| Arrêt du nœud, puis relance | Pool en pause, mineurs en attente ; reprise seule |
| Arrêt et relance de la pool | Registre relu : soldes, blocs et paiements gardés |
| Côté VPS (`outils-labo/covenant_lab_up.sh`, `api_install_part.sh --covenant-upstream`) : pool dans un espace réseau séparé, nginx, `xtrapool-relay` | Deux ports relayés, `external.json` avec les deux ports, mineurs par le relais sur les deux ports, première question d'un mineur : la pool répond |
| Pages du site dans Chrome (`outils-labo/ui_covenant_check.py`) | 32 contrôles, 0 échec, à 1180 px et 390 px |
| `xtrapool-api` et `xtrapool-admin` | Tests unitaires passés (20 et 132) ; `/api/v1/pool/cvn` lu au laboratoire (deux entrées `connect`) |

**Essayé le 31/12/2026 au soir, au laboratoire, pour la rc26** (même montage) :

| Essai | Résultat |
| --- | --- |
| `install-pool.sh --tag v5.0.0-rc26` sur la pool en rc25 | Paquet rc26 pris et contrôlé, nœud relancé avec `--work-server`, sources rc26 prises (empreinte contrôlée), pool recompilée, 13 tests passés, contrôle du calcul passé, registre repris |
| Cycle complet avec le nœud rc26 | Blocs trouvés en PPLNS et en solo, crédités, paiement réel retrouvé dans un bloc |
| Pool arrêtée 150 secondes | Le nœud ne mine pas : hauteur inchangée |
| Mémoire | Nœud 271 Mo, pool 265 Mo |

**Vu chez Olivier le 31/12/2026, avec la rc25** (réseau d'essai public, vrai systemd, passerelle, VPS, mineur Windows) : installation, 69 blocs trouvés dont 1 orphelin, crédits après 100 blocs, cinq paiements confirmés, PPLNS puis solo, changement de réglages avec redémarrage. Détail dans `Pas_a_pas_pool_CovenantStandard.md`.


**Non essayé :**

- La rc26 chez Olivier : le nœud avec `--work-server` sur le réseau d'essai public et sous le vrai systemd. Les notes de la rc26 disent elles-mêmes que ce réglage n'a pas été essayé en vrai par le projet.
- `ufw` actif sur le conteneur.
- Plus de trois mineurs à la fois (chez Olivier : un seul) ; une charge réelle ; le mode rapide de XMRig au laboratoire.
- Un paiement « à vérifier », un changement de clé de calcul du réseau (tous les 1 920 blocs) pendant que la pool tourne : le code les traite, je ne les ai pas vus se produire.
- Une autre version de CVN que v5.0.0-rc25 et v5.0.0-rc26.
- La page de l'administration dans un navigateur (tests unitaires seulement).

## Limites connues

- **Blocs du nœud quand la pool est arrêtée** : seulement avec la rc25, où le mineur du nœud (1 thread) mine alors pour l'adresse de la pool sans que personne soit crédité. Avec la rc26 le nœud ne mine pas (vu au laboratoire : hauteur inchangée, pool arrêtée).
- **Contrôle des parts** : 8 à 15 par seconde et par processeur au laboratoire. Avec une part toutes les 20 secondes par machine, un processeur suit quelques centaines de machines. Au-delà : plus de processeurs au conteneur, ou des parts plus espacées (option `--share-time` du programme, que `install-pool.sh` ne propose pas encore).
- **Compteurs par machine** (parts, puissance) : repartent de zéro quand la pool redémarre. Les soldes, non.
- **L'ancienne pool** : ce que son adresse détient y reste ; les blocs qu'elle a trouvés ont payé les mineurs directement et ne dépendent plus d'elle.
- **Pas de TLS** sur les ports des mineurs.
- **Seeds** : les six nœuds de départ sont ceux du mainteneur.

## Ce qui changera au réseau principal

| Sujet | Aujourd'hui | À faire |
| --- | --- | --- |
| Nom du réseau, ports du nœud | `cvn_testnet`, 18080 à 18083, en dur dans les trois scripts | Ceux du réseau principal, quand le programme les connaîtra |
| Clé de la pool | Créée pour le réseau d'essai | Une nouvelle clé, un nouveau registre |
| Sources de CVN | Empreinte git connue pour v5.0.0-rc25 et v5.0.0-rc26 | L'empreinte de la version du réseau principal dans `install-pool.sh` |
| Site, API, administration | Disent « réseau d'essai » d'après le nom du réseau | Rien : le bandeau disparaît quand le nom ne contient plus `testnet` |
| Frais | 1 % | Ta décision, par `--fee` |
