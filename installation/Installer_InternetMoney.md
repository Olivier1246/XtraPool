# Installer Internet Money (IMN) : nœud, pool, serveur de la pool

État au 01/01/2027. **Rien n'est installé chez Olivier ni sur le VPS.** Étude préalable : `Etude_InternetMoney.md` (documents du projet).

| Partie | État |
| --- | --- |
| Nœud | `imoney/install-node.sh`, essayé sur le laboratoire avec la version 1.0.0 |
| Portefeuille | **Aucun script : le nœud n'a pas de portefeuille.** La pool crée sa propre clé. Portefeuille personnel : page web ou application du projet, non essayées |
| Pool | `imoney/install-pool.sh` : pool du projet (`imoney-stratum --pool`), port solo en option, et `xtrapool-imoney-front` pour les chiffres du site. Essayé sur le laboratoire |
| Passerelle | Trois couples à ajouter (partie 5). Non essayée |
| Serveur de la pool (VPS) et site | `install.sh --imoney-upstream` : relais des mineurs, site, API, administration. Essayé sur le laboratoire |

Le réseau principal a démarré le 01/01/2027 à 00:00 UTC, avec la version 1.0.0 du projet (étiquette `v1.0.0`, commit `428e666270c5080687c8df788223b08d95cc1fb2`). C'est elle que `install-node.sh` compile sans option.

## 0. Réglages retenus

| Sujet | Valeur | Décidé par Olivier |
| --- | --- | --- |
| Adresse du conteneur | 192.168.0.52 | 01/01/2027 |
| Port des mineurs (PPLNS) | 3351 | 01/01/2027 |
| Port solo | 3352 | 01/01/2027 |
| Port des chiffres | 8662 | valeur par défaut, libre d'après ses listes |
| Frais de la pool | 1 % | 01/01/2027 |
| Paiement minimum | 1 IMN | 01/01/2027 |
| Frais de transaction des paiements | payés par la pool (programme du projet, non modifié sur ce point) | **pas de réponse : gardé tel quel pour démarrer** |
| Passerelle | 192.168.0.38 | |

## 1. Le conteneur

Chiffres du projet pour un nœud : 2 cœurs, 2 Go de mémoire, 40 Go de disque. **Non mesuré sur le réseau principal.** La compilation se fait dans le conteneur.

- Ubuntu 24.04, option « nesting » activée (les unités systemd utilisent `ProtectSystem`).
- Adresse fixe : 192.168.0.52.
- Le DNS doit résoudre `seed.internetmoneynetwork.org`, `seed1`, `seed2` et `seed3` du même domaine. Le script le contrôle et prévient.
- Sortie vers Internet : `gitlab.com`, `sh.rustup.rs`, `static.rust-lang.org`, `crates.io`, `static.crates.io`, `index.crates.io`, et le port 18555 des autres nœuds.

Copier dans le conteneur les deux fichiers `install-node.sh` et `install-pool.sh` (rien d'autre : l'adaptateur des chiffres est dans `install-pool.sh`).

## 2. Le nœud

```
./install-node.sh
```

Ce que fait le script :

1. installe les paquets (`git`, `build-essential`, `pkg-config`, `jq`, `python3`, `curl`) ;
2. copie le dépôt du projet et se place au commit exact de la version 1.0.0 ;
3. refuse le réseau principal si la source n'a pas son premier bloc ;
4. installe Rust pour un compte à part (`imoney-build`) et compile `imoney-node` et `imoney-stratum` (environ 2 minutes sur 2 cœurs au laboratoire, téléchargements en plus) ;
5. installe les programmes dans `/opt/imoney/bin` ;
6. crée le compte `imoney`, le dossier `/var/lib/imoney`, l'unité `imoney-node.service` et la commande `imnctl`.

Le nœud écoute les autres nœuds sur le port 18555. Son API reste sur `127.0.0.1:18556`.

### Contrôle

```
imnctl status
```

- **« premier bloc »** : `3b4ef15fef27f97a…` pour la version 1.0.0 (lu sur un nœud compilé au laboratoire ; à comparer avec ce que le projet annonce). Un autre début : le nœud est sur une autre chaîne.
- **pairs** : au moins 1.
- **hauteur** : monte pendant le téléchargement de la chaîne, puis d'environ 12 par minute.
- **alerte réseau**, **conflit de finalité** : `false` en temps normal.

**Attendre que la hauteur ait rejoint celle de l'explorateur du projet avant d'installer la pool.**

### Une version suivante

```
./install-node.sh --tag vX.Y.Z --commit <40 caractères hexadécimaux>
```

Le script vérifie que l'étiquette désigne bien ce commit, arrête la pool et le nœud, remplace les programmes (les précédents restent dans `/opt/imoney/bin.previous`), puis relance tout. Les parts de la pool pas encore rattachées à un bloc sont perdues à chaque arrêt.

### La correction du programme de pool (02/01/2027)

`install-node.sh` change **une ligne** de la source du projet avant de compiler, dans le programme de pool seulement (`imoney-stratum`, fichier `crates/imoney-stratum/src/runtime.rs`). Le nœud n'est pas touché.

- **Le défaut** : quand un paiement doit rendre à la pool une monnaie inférieure à 100 000 unités (0,001 IMN), le programme crée quand même cette sortie. Les nœuds refusent une telle transaction (« An output of … atoms is below the 100000-atom minimum »). La pool la renvoie à l'identique toutes les 10 à 30 secondes, et comme elle n'envoie qu'un paiement à la fois, **plus personne n'est payé**.
- **Vu en vrai** : sur la pool d'Olivier, du 01/01/2027 vers 15 h UTC au 02/01/2027 07:16 (heure du conteneur), version 1.0.1. Monnaie de 51 810 unités ; 1 207 IMN dus et non versés. Le défaut est encore dans la version 1.0.2.
- **La correction** : une monnaie sous ce minimum est laissée aux frais de la transaction, comme le font le portefeuille et les autres programmes du projet. Coût pour la pool : moins de 0,001 IMN par paiement concerné.
- **Un paiement déjà coincé repart seul** au démarrage du programme corrigé : il est reconstruit sans la petite sortie, sous un nouvel identifiant. Ne pas toucher à `pool-state.json`.
- Le journal du script dit « Correction du programme de pool : faite (dust-change) », et `install-node.sh` relancé affiche « correction de la pool : dust-change ».
- Si le projet corrige lui-même sa source, le script le voit (« inutile ») et ne change rien. Si la ligne a changé sans que rien montre une correction, il s'arrête : à relire. `--no-pool-fix` compile la source telle quelle.
- La pool n'est donc plus « le programme du projet non modifié » : à dire tel quel dans les annonces.

Reconnaître le blocage : `imnctl log pool` répète `Payout … is not in the ledger; sending it again as …` avec **le même identifiant des deux côtés**, suivi de `Payout not accepted by the node`. Et « dû aux mineurs » monte sans que « déjà payé » bouge.

## 3. Le portefeuille

Le nœud ne signe rien. Il écrit quand même une clé à lui dans `/var/lib/imoney/miner-key.hex` à son premier démarrage ; elle ne sert que si le nœud mine lui-même, ce que cette installation ne fait pas. Le projet demande de ne jamais la supprimer.

- **Portefeuille de la pool** : créé par la pool à son premier démarrage (partie 4).
- **Portefeuille personnel** : page `internetmoneynetwork.org/wallet/` ou application de bureau du projet. Phrase de 12 mots à noter. Non essayé.

## 4. La pool

```
./install-pool.sh --solo-port 3352 --allow <adresse de ton PC>
```

Les autres réglages retenus sont les valeurs par défaut (frais 1 %, paiement minimum 1 IMN, ports 3351 et 8662, adresse annoncée `xtrapool.net:3351`).

Ce que fait le script :

1. crée le compte `imoney-pool` et le dossier `/var/lib/imoney-pool` ;
2. installe `wait-node.sh`, lancé avant chaque démarrage : la pool ne démarre que si le nœud répond **et a au moins un pair** ;
3. installe `xtrapool-imoney-front` et son unité `imoney-front.service` : les chiffres pour le site, en lecture seule, sur 192.168.0.52:8662 ;
4. écrit `imoney-pool.service` (mineurs sur le port 3351) et `imoney-solo.service` (port 3352) ;
5. ouvre les trois ports à la passerelle et aux machines de `--allow`, si `ufw` est actif.

### La clé de la pool

**Cette pool détient des pièces.** Chaque bloc trouvé paie l'adresse de la pool ; la pool garde ses frais et paie les mineurs elle-même.

- La clé est le fichier `/var/lib/imoney-pool/pool-key.hex`, **non chiffré**. Elle ne quitte pas le conteneur.
- `imnctl backup` en fait une copie dans `/root/imoney-backup/`. À faire dès le premier démarrage, puis ranger la copie hors du conteneur.
- `pool-state.json` contient ce que la pool doit à chacun.

### Comment tes frais te reviennent

**Aucun outil du projet ne sort les frais du portefeuille de la pool.** Ils restent sur l'adresse de la pool, mêlés à ce qui est dû aux mineurs. Un petit programme reste à écrire pour n'envoyer que la part des frais. Rien ne presse : ils s'accumulent sans risque tant que la clé est gardée.

### Premier essai, depuis ton réseau

```
imoney-gpu-miner --stratum 192.168.0.52:3351 --address imn:q….PC
```

Le mineur se télécharge sur la page des versions du projet. Carte de 6 Go au moins ; le premier démarrage construit une table de 4,6 Go, pendant plusieurs minutes.

### Exploitation

| Commande | Rôle |
| --- | --- |
| `imnctl status` | Nœud, pool, solo : hauteur, pairs, mineurs, blocs, dû et payé |
| `imnctl log pool` | Journal de la pool (`node`, `solo` de même) ; `journalctl -u imoney-front` pour les chiffres du site |
| `imnctl miner imn:q…` | Ce que la pool doit et a payé à une adresse |
| `imnctl backup` | Copie de la clé et de l'état |

### Ce que cette pool ne fait pas

- **Les frais de transaction des paiements sont payés par la pool**, pas par les mineurs (lu dans le code). Contraire à ta règle ; pas de réglage pour cela.
- **Pas de frais sur le port solo**, et aucun chiffre : ni puissance, ni mineurs, ni blocs pour ce port sur le site.
- **Pas de liste des machines ni des parts** d'un mineur : seulement une puissance par adresse.
- **Pas de connexion chiffrée**, pas de compte, pas de mot de passe.
- **256 connexions par port** par défaut (`--max-miners`), un fil d'exécution par mineur.
- Le garde-fou « au moins un pair » ne joue qu'au démarrage. Ensuite, le site affiche un bandeau si le nœud n'a plus de pair, mais la pool continue.

## 5. La passerelle

Ajouter à la liste de la passerelle (192.168.0.38), comme pour les autres pools (`Ajouter_un_noeud.md`) :

```
192.168.0.52 . 3351,      # Internet Money : mineurs pplns
192.168.0.52 . 3352,      # Internet Money : mineurs solo
192.168.0.52 . 8662       # Internet Money : chiffres
```

## 6. Le serveur de la pool (VPS) et le site

Après la fusion de la demande sur GitHub, sur le VPS :

```
cd ~/XtraPool && git pull && installation/install.sh --imoney-upstream 192.168.0.52
```

Le script lit les chiffres de la pool par le tunnel, puis :

- installe le relais des mineurs pour les ports 3351 et 3352 (`xtrapool-relay-imoney.service`) et les ouvre dans `ufw` ;
- pose les relais `/imoney/stats` et `/imoney/miner/` ;
- inscrit Internet Money sur le site, dans l'API publique et dans l'administration ;
- envoie une première ligne de mineur par chaque port, et dit si la pool a répondu.

Les autres sites du VPS ne sont pas touchés : seuls les fichiers de XtraPool changent, et nginx n'est rechargé que si sa configuration est acceptée.

Retirer la monnaie : `installation/install.sh --no-imoney`.

Ensuite, dans l'administration : saisir les liens de la monnaie (site, explorateur, dépôt).

## Essais (laboratoire)

Ubuntu 24.04, 2 cœurs, sans systemd, sans carte graphique. Réseau privé (`--devnet`), table de 32 Mo. Le mineur du projet n'accepte que des cartes graphiques : une copie **modifiée d'une ligne, pour le laboratoire seulement**, lui fait accepter un OpenCL logiciel (pocl).

### Programmes du projet (26/12/2026, commit `8dfe557` ; refaits en 1.0.0 le 01/01/2027)

| Essai | Résultat |
| --- | --- |
| Compilation du nœud, de la pool et du mineur processeur | Réussie, 1 min 52 s |
| Nœud sur réseau privé | Démarre ; 13 Mo de mémoire ; 0,9 Mo de disque pour 470 blocs |
| `imoney-stratum --pool`, premier démarrage | Crée `pool-key.hex` (lisible par son compte seul) et annonce son adresse |
| Mineur du projet sur la pool | Parts, blocs, paiements envoyés et confirmés |
| Solde du mineur lu sur le nœud, comparé au « payé » de la pool | Identiques |
| Frais de 1 % | 18,86 IMN gardés pour 377 blocs payés |
| Second `imoney-stratum` sans `--pool` sur le même nœud (solo) | Un second mineur reçoit ses blocs directement ; aucun fichier écrit ; aucun chiffre publié |
| Redémarrage de la pool | Clé et état repris ; le mineur se reconnecte après 15 s |
| Arrêt puis relance du nœud, pool en marche | La pool écrit des erreurs puis reprend seule |
| Pool lancée sans nœud | S'arrête avec une erreur (d'où l'attente et la relance par systemd) |
| Second nœud relié au premier | Même nombre de blocs après quelques secondes |
| Réorganisations | Le nœud en a noté de 9 à 14 blocs, « alerte réseau » levée. Réseau privé à difficulté très basse, deux mineurs en parallèle : cela ne dit rien du réseau principal |

### Scripts du conteneur

| Essai | Résultat |
| --- | --- |
| `install-node.sh --devnet`, première fois | Comptes, source, Rust, compilation, installation, `imnctl` |
| Relance sans option | « déjà compilé », rien n'est refait |
| Réseau principal avec une source d'avant la version 1.0.0 | Refusé |
| `--tag` avec le commit d'une autre version ; `--tag` sans `--commit` | Refusés |
| Passage à un autre commit, puis à `v1.0.0` | Recompilé, programmes précédents gardés |
| Nœud 1.0.0 lancé sur le réseau principal (31/12, avant le démarrage) | Premier bloc `3b4ef15f…`, annonce lui-même l'heure de démarrage. Aucun pair : le laboratoire ne sort pas sur le port 18555 |
| `install-pool.sh --solo-port 3352`, dans un espace réseau séparé (10.99.0.2) | Unités, attente du nœud, adaptateur des chiffres, réglages ; services lancés à la main avec les commandes des unités |
| `xtrapool-imoney-front` | `/pool/stats` et `/pool/miner/ADRESSE` répondent ; adresse mal formée ou refusée par la pool : 400 ; autre chemin : 404 ; écriture : 405 |
| `imnctl status`, `miner`, `backup` | Chiffres lus ; copie de la clé faite |
| Relance avec `--fee 0 --no-solo` | Clé gardée, avertissement, port solo retiré |
| Port solo égal au port des mineurs | Refusé |
| Unités systemd | `systemd-analyze verify` sans remarque |
| Correction de la pool (02/01/2027, version 1.0.1) : relance sur des programmes compilés sans elle | Recompilés avec la correction, notée dans le fichier de suivi ; relance suivante : rien n'est refait |
| `--no-pool-fix`, puis relance sans l'option | Source du projet telle quelle, avec l'avertissement ; puis correction remise |
| Fichier source modifié à la main avant la relance | Remis à l'état du projet, puis corrigé |
| Ligne à corriger introuvable (simulé) | Arrêt avec une erreur, rien n'est compilé ni installé |
| Essais du programme de pool (`cargo test -p imoney-stratum`) avec la correction | Les 27 du projet passent, plus un essai ajouté au laboratoire (monnaie de 51 810 unités) qui échoue sans la correction |

### Côté VPS (01/01/2027, `outils-labo/imoney_lab_up.sh`, `api_install_part.sh --imoney-upstream 10.99.0.2`)

| Essai | Résultat |
| --- | --- |
| La partie Internet Money de `install.sh` | Lit la pool, installe le relais, pose les relais du site, écrit `external.json` et les sources de l'API ; nginx accepte sa configuration |
| Un mineur par le port 3351 et un par le port 3352 de « ce serveur » | Parts acceptées sur les deux ; blocs et paiements sur le port partagé ; le mineur solo payé directement |
| Première ligne de mineur envoyée par `install.sh` | « la pool répond à un mineur par le relais », sur les deux ports |
| Relance sans option | Rien ne change ; relais « déjà à jour » |
| `--no-imoney`, puis de nouveau `--imoney-upstream` | Service, relais du site et entrée du site retirés, puis remis |
| API publique | Un document `imn` dans `/api/v1/pools` |
| Site dans Chrome sans écran (`outils-labo/ui_imoney_check.py`) | 28 contrôles sur 28 : accueil, page de la monnaie, « My miner », 1180 px et 390 px |
| Tests de `xtrapool-api` et de `xtrapool-admin` | 21 sur 21 et 133 sur 133 |

Défauts trouvés et corrigés pendant ces essais : le contrôle de version du programme compilé, le contrôle de l'étiquette quand le commit était déjà compilé, la réponse de l'adaptateur à une adresse refusée par la pool.

## Non essayé

- **Le réseau principal avec des pairs** : synchronisation, mémoire, disque, durée.
- **La correction de la pool posée par le script sur une vraie pool** : chez Olivier elle a été faite à la main le 02/01/2027 (même ligne), et les paiements sont repartis. Le script, lui, ne l'a appliquée qu'au laboratoire, sans nœud du réseau principal.
- **Les services sous systemd** : le laboratoire n'en a pas. Démarrages, arrêts et relances automatiques ne sont vérifiés que par lecture des unités.
- Un conteneur Proxmox ; les paquets sur un système neuf.
- `ufw`, la passerelle, le tunnel, le VPS réel et ses autres sites.
- Une vraie carte graphique ; le mineur du projet sous Windows ; la table de 4,6 Go.
- Plus de deux mineurs ; la limite de connexions.
- La page d'administration dans un navigateur (tests unitaires seulement).
- Le portefeuille web et l'application de bureau.

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `imoney/install-node.sh` | Nœud, compilation, `imnctl` |
| `imoney/install-pool.sh` | Pool, port solo, attente du nœud, adaptateur des chiffres, pare-feu. Assemblé par `imoney/labo/pack.sh` |
| `imoney/front/xtrapool-imoney-front.py` | L'adaptateur des chiffres (source) |
| `imoney/labo/install-pool.head.sh`, `imoney/labo/pack.sh` | Le script de la pool sans l'adaptateur, et l'assemblage |
| `nginx/locations/imoney.conf`, `systemd/xtrapool-relay-imoney.service` | Côté VPS |
