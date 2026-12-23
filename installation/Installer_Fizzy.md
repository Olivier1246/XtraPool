# Installer FIZZY (FZY) : nœud, portefeuille de la pool, pool sur XtraPool

État au 23/12/2026 (FIZZY 2.2.0 ; première version du 21/12/2026 pour FIZZY 2.1.0 ; garde-fou et nœud joignable ajoutés le 23/12/2026). Trois scripts pour la machine du nœud, et deux options du script d'installation de la pool pour le serveur. Étude préalable : `Etude_Fizzy.md`.

Choix d'Olivier (21/12/2026) :

| Sujet | Choix |
| --- | --- |
| Montage | Nœud, portefeuille et pool dans le même conteneur, chez lui. Le serveur de la pool (VPS) relaie seulement le port des mineurs. La clé du portefeuille n'est jamais sur le VPS |
| Mot de passe du portefeuille | Dans un fichier réservé à root, lu à chaque démarrage de la pool |
| Frais de pool | 1 % |
| Site | FIZZY affichée sur le site dans le même lot |

Valeurs par défaut des scripts, toutes modifiables par option : port des mineurs 3343, paiement à partir de 1 FZY, relais du conteneur sur le port 8656. Les 10 confirmations avant de créditer un bloc sont fixées par le programme de la pool.

**Les essais ont été faits sur le laboratoire, sur une chaîne privée.** Depuis, le montage a servi sur le réseau principal chez Olivier (21 et 22/12/2026), où un incident est survenu le 22/12/2026 : voir « Mise à jour vers FIZZY 2.2.0 » et « Essayé, non essayé ».

## Le chemin d'un mineur

```
mineur --> VPS :3343 (nginx, limite par adresse) --> tunnel WireGuard --> passerelle 192.168.0.38
       --> conteneur :8656 (nginx, relais filtrant) --> 127.0.0.1:8655 (pool) --> 127.0.0.1:8645 (nœud)
```

- La pool est le programme du projet, `fizzy_pool.py`, **sans modification**. Les mineurs lui parlent en HTTP, pas en Stratum : seul le mineur du projet FIZZY convient.
- Le nœud et la pool n'écoutent que sur 127.0.0.1. La seule porte du conteneur est le relais, qui ne laisse passer que sept adresses ; tout le reste répond 404, dont `/pool/unlock` (le mot de passe du portefeuille).
- Depuis le 23/12/2026, le même relais sert aussi, sous `/peer/`, ce qu'un autre nœud FIZZY demande à un nœud : voir « Nœud seul sur sa chaîne ».
- La passerelle remplace l'adresse des mineurs par la sienne. La limite par mineur (40 demandes par seconde, réserve de 80 : celle du programme de la pool) est donc appliquée sur le VPS, qui voit les vraies adresses.

## 0. Fiche à remplir

| Valeur | Défaut | La vôtre |
| --- | --- | --- |
| Adresse fixe du conteneur | — | |
| Port du relais dans le conteneur | 8656 | |
| Port des mineurs sur le VPS | 3343 | |
| Frais de pool | 1 % | |
| Paiement minimum | 1 FZY | |

## 1. Le conteneur

| Réglage | Valeur |
| --- | --- |
| Modèle | Debian ou Ubuntu. Les scripts ont été essayés sous Ubuntu 24.04 avec Python 3.13, puis relancés avec Python 3.14.6 ; le projet annonce Python 3.12. Le script affiche la version trouvée et refait tous ses contrôles avec elle |
| Type | Non privilégié |
| Processeur, mémoire, disque | 2 cœurs, 2 Go, 8 Go : mon estimation. Mesuré sur le laboratoire : environ 290 Mo pour le nœud et autant pour la pool |
| Réseau | Adresse fixe, celle de la fiche |
| Démarrage | Au démarrage de l'hôte |

Les trois scripts sont dans `installation/fizzy/` du dépôt XtraPool, et dans votre dossier `fizzy`. Les copier dans le conteneur, puis, en `root` :

```bash
chmod +x install-node.sh install-wallet.sh install-pool.sh
```

## 2. Le nœud : `install-node.sh`

```bash
./install-node.sh
```

Ce qu'il fait, dans l'ordre :

1. Installe les paquets (`git`, `build-essential`, `cmake`, `python3`…).
2. Copie les programmes FIZZY dans `/opt/fizzy/app`, au commit `41c4ea6` (étiquette `v2.2.0`), celui qui a été relu et essayé. Avant le 22/12/2026 : `7f65bb5` (`v2.1.0`).
3. Compile les deux bibliothèques pour Linux : `libfizzyhash.so` depuis le source du projet, `libfizzyrx.so` avec RandomX v1.2.1 de tevador.
4. Contrôle, avant de démarrer quoi que ce soit : valeur de référence officielle de RandomX, hachage du bloc d'origine du réseau principal, contrôle d'intégrité du projet, puis l'auto-test du projet (91 contrôles en 2.2.0, 59 en 2.1.0, sur une chaîne privée, une quinzaine de secondes). Un de ces contrôles, « 2.1 batch stops at a block with bad work », échoue par hasard environ une fois sur 40 (voir « Essayé, non essayé ») : quand il est le seul à échouer, le script relance l'auto-test, trois essais au plus. Tout autre échec arrête le script au premier essai.
5. Crée le compte `fizzy` et le service `fizzy-node`, qui écoute sur `127.0.0.1:8645`.

Le nœud suit la chaîne en interrogeant ses pairs : rien à ouvrir sur la box. Il ne détient aucune clé.

Contrôle de la synchronisation :

```bash
curl -s http://127.0.0.1:8645/info
curl -s http://127.0.0.1:8645/tip
curl -s http://fizzycoin-cpu.ddns.net:8645/tip
```

La hauteur (`height`) de la première réponse doit rejoindre celle de la troisième, qui vient du nœud officiel, et les deux dernières réponses doivent donner **le même `hash`**. Une même hauteur avec un autre `hash`, ou `"peers": []` dans la première réponse, veut dire que le nœud est seul sur sa propre chaîne (voir « Mise à jour vers FIZZY 2.2.0 »). L'adresse du nœud officiel a changé le 22/12/2026 ; l'ancienne était `118.82.235.248`. Attendre ce point avant l'étape 4.

## 3. Le portefeuille de la pool : `install-wallet.sh`

```bash
./install-wallet.sh
```

Il demande le mot de passe deux fois (10 caractères au moins depuis FIZZY 2.2.0 ; un portefeuille créé avant garde le sien), puis :

| Fichier | Contenu | Droits |
| --- | --- | --- |
| `/var/lib/fizzy-pool/wallet.json` | Le portefeuille : une clé, une adresse, la clé chiffrée | Compte `fizzy-pool` seul |
| `/etc/fizzy/pool.pass` | Le mot de passe | root seul |
| `/root/fizzy-wallet-backup/` | Une copie du portefeuille | root seul |

**À faire aussitôt : sortir du conteneur une copie du dossier de sauvegarde, et noter le mot de passe ailleurs.** Il n'existe pas de mots de secours : sans le fichier et le mot de passe, les pièces sont perdues.

- Un portefeuille en place n'est jamais remplacé. Relancé, le script vérifie seulement que le fichier du mot de passe l'ouvre, et propose de le réécrire.
- `./install-wallet.sh --import FICHIER` installe un `wallet.json` créé ailleurs avec les programmes FIZZY.

## 4. La pool : `install-pool.sh`

```bash
./install-pool.sh
```

Options utiles : `--fee 1`, `--payout 1`, `--relay-port 8656`, `--gateway 192.168.0.38`, `--guard-minutes 5`. Une option non donnée garde la valeur déjà en place.

Ce qu'il installe :

| Élément | Rôle |
| --- | --- |
| `/etc/fizzy/pool.env` | Les réglages (frais, paiement minimum, ports) |
| `/usr/local/lib/fizzy/run-pool` | Le lanceur : il ouvre le fichier du mot de passe en root, puis passe au compte `fizzy-pool` |
| `fizzy-pool.service` | La pool, sur `127.0.0.1:8655`. Arrêtée par le signal qui lui fait écrire son registre avant de s'arrêter |
| `/etc/nginx/conf.d/fizzy-relay.conf` | Le relais, sur l'adresse du conteneur, port 8656 |
| `/usr/local/lib/fizzy/fizzy-guard`, `fizzy-guard.service` | Le garde-fou : arrête la pool quand le nœud n'a plus de pair, la relance quand il suit de nouveau le réseau |

À la fin il contrôle lui-même : adresse de la pool, frais, **paiements actifs**, relais qui répond, `/pool/unlock` refusé, nombre de pairs du nœud. **Si le nœud n'a aucun pair à ce moment-là, il ne démarre pas la pool** : le garde-fou le fera. Il affiche ensuite les deux commandes des étapes 5 et 6 avec vos valeurs.

Pare-feu du conteneur : si `ufw` est actif, le script n'ouvre le port du relais qu'à la passerelle. S'il est inactif, il le dit et donne les deux commandes ; autoriser d'abord votre poste pour SSH s'il y a lieu.

## 5. La passerelle (192.168.0.38)

Une ligne de plus dans la liste `noeuds` de `/etc/nftables.conf` (virgule sur l'ancienne dernière ligne) :

```
            IP_DU_CONTENEUR . 8656       # FIZZY : relais de la pool
```

```bash
nft -c -f /etc/nftables.conf && nft -f /etc/nftables.conf
nft list set inet xtrapool_gw noeuds
```

Détail : `Ajouter_un_noeud.md`, point 2. Le port 8645 du nœud n'a pas à y figurer : le VPS ne le joint jamais.

## 6. Le serveur de la pool (VPS)

Après la fusion sur GitHub :

```bash
cd ~/XtraPool && git pull
sudo installation/install.sh --fizzy-upstream IP_DU_CONTENEUR:8656
```

Ce que cette option ajoute au script habituel :

| Élément | Détail |
| --- | --- |
| `/etc/xtrapool/fizzy.env` | L'adresse du relais et le port des mineurs : les lancements suivants n'ont plus besoin de l'option |
| `/etc/nginx/conf.d/xtrapool-fizzy.conf` | Le port des mineurs (3343), relayé vers le conteneur. Un bloc `server` à part, pas un proxy `stream` |
| `/etc/nginx/xtrapool-locations/fizzy.conf` | Les relais du site, en lecture seule : `/fizzy/stats`, `/fizzy/node`, `/fizzy/miner/ADRESSE` |
| `external.json` | FIZZY déclarée au site, à côté de Lataris |
| `ufw` | S'il est actif : `ufw allow 3343/tcp` |

- Caddy n'est pas touché. Dans nginx, seuls ces deux fichiers sont écrits ; `xtrapool.conf` n'est pas modifié sur votre serveur, qui a déjà la ligne `include`.
- Chaque fichier est essayé par `nginx -t` : en cas de refus, ce qui était en place est remis.
- Le script interroge le relais par le tunnel et dit s'il répond.
- Autre port : `--fizzy-port PORT`. Retrait : `--no-fizzy` (la règle `ufw` reste à retirer à la main).
- Nœud joignable par les autres nœuds FIZZY : `--fizzy-node-port 8645`, voir « Nœud seul sur sa chaîne ».

## 7. Un mineur

Le projet publie son mineur pour Windows (Python 3.12, paquet `FIZZY-2.1.0-mainnet.zip` de sa page GitHub, version 2.1.0 au moins).

- Dans FIZZY HQ : « Pool », coller `http://xtrapool.net:3343`, « Save », puis « Start ».
- Ou `MINE.bat`, qui demande l'adresse de la pool.
- En ligne de commande : `python fizzy_miner.py --pool http://xtrapool.net:3343 --address FZY… --worker NOM --algo rx` (`--algo fizzy` pour FIZZYHASH).

La page `#fizzy` du site donne ces lignes prêtes à copier. « My miner » montre les machines d'une adresse une par une, ce qui est dû, en attente et payé.

Nom de machine : lettres, chiffres, `_ . -`. Un espace ressort codé (`bureau%202`) dans les statistiques de la pool.

## 8. Exploitation

| Besoin | Commande, dans le conteneur |
| --- | --- |
| Suivre le nœud, la pool, le garde-fou | `journalctl -u fizzy-node -f`, `journalctl -u fizzy-pool -f`, `journalctl -u fizzy-guard -f` |
| Le nœud suit-il le réseau ? | `curl -s http://127.0.0.1:8645/info` : `peers` ne doit pas être vide |
| État de la pool | `curl -s http://127.0.0.1:8655/pool/stats` |
| Changer les frais ou le paiement minimum | `./install-pool.sh --fee 2` : il redémarre la pool |
| Arrêter la pool | `systemctl stop fizzy-pool` : elle écrit son registre avant de s'arrêter |
| Solde du portefeuille | `curl -s http://127.0.0.1:8645/balance/ADRESSE_DE_LA_POOL` |
| Qui a été payé, combien reste dû | `./fizzy-payments` : voir ci-dessous |
| Nouvelle version de FIZZY | `./install-node.sh --ref COMMIT` (40 caractères). Contrôles refaits ; s'ils échouent, les programmes d'avant sont remis. La pool est redémarrée avec les nouveaux programmes |

### Tableau des paiements : `fizzy-payments`

Un script en lecture seule, à copier dans le conteneur avec les trois autres et à lancer en `root`. Il lit le registre de la pool et rien d'autre : ni réseau, ni portefeuille, aucun fichier modifié.

```bash
chmod +x fizzy-payments
./fizzy-payments              # une ligne par adresse
./fizzy-payments --details    # chaque ligne suivie de ses paiements
./fizzy-payments FZYc8d7      # les adresses qui commencent ainsi, avec leurs paiements
```

| Colonne | Contenu |
| --- | --- |
| Dernier paiement | Date et heure du dernier paiement à cette adresse (heure du conteneur) |
| Adresse | L'adresse du mineur |
| Reste à payer | Crédité et confirmé, pas encore envoyé |
| En attente | Part des blocs qui n'ont pas encore leurs 10 confirmations ; perdue si le bloc devient orphelin |
| Déjà payé | Ce que l'adresse a reçu |
| Total | Reste à payer + Déjà payé |

Avec `--details`, chaque paiement donne sa date, le montant reçu, les frais du réseau (2 %, retenus en plus) et l'identifiant de la transaction.

- La pool écrit son registre toutes les 5 secondes au plus : le tableau peut avoir ce retard.
- Elle ne garde que ses 1 000 derniers paiements : la liste s'arrête là, les totaux par adresse restent complets.
- Un autre registre (une copie, un ancien) : `./fizzy-payments --state FICHIER`.

À sauvegarder régulièrement : `/var/lib/fizzy-pool/state/pool_state.json`. C'est le seul registre de ce qui est dû aux mineurs.

Un commit autre que `41c4ea6` n'a pas été relu. Le script le signale et ne le met en service que si tous les contrôles réussissent, mais ces contrôles ne remplacent pas une relecture.

## Mise à jour vers FIZZY 2.2.0 (22/12/2026)

### Ce qui s'est passé

Le projet a déplacé son nœud de départ le 22/12/2026 (versions 2.1.1 puis 2.2.0). La version 2.1.0 ne connaît que l'ancienne adresse : le nœud du conteneur s'est retrouvé sans pair et la pool a continué de miner seule, sur sa propre suite de blocs.

Constaté le 22/12/2026 vers 16 h UTC :

| | Nœud du conteneur (par `https://xtrapool.net/fizzy/node`) | Nœud officiel (`fizzycoin-cpu.ddns.net:8645`) |
| --- | --- | --- |
| Version | 2.1.0 | 2.2.1 |
| Hauteur | 91 | 145 |
| Pairs | aucun | — |
| Bloc 35 | le même des deux côtés | |
| Blocs 77 à 91 | absents de la chaîne officielle | |
| Travail cumulé | 498 562 397 | 541 213 346 |

Le point exact de séparation, entre les blocs 36 et 77, n'a pas été lu (le relais ne publie pas la liste des blocs du nœud).

| Compte | Registre de la pool | Chaîne officielle |
| --- | --- | --- |
| Payé au mineur `FZYc8d7…6260` | 1 976,09 FZY | 814,96 FZY reçus |
| En attente | 494,67 FZY | — |
| Portefeuille de la pool `FZYab31…c294` | — | 358,15 FZY, 16 paiements émis |

Les blocs minés après la séparation, et les paiements faits dessus, n'existent que sur la chaîne isolée. Sur la chaîne officielle, il y a 1 173,11 FZY en tout sur les deux adresses.

### Ce que change la 2.2.0

Lu dans le code (nœud, pool, portefeuille, mineur, contrôle d'intégrité, paramètres) :

| Sujet | Changement |
| --- | --- |
| Nœuds de départ | `fizzycoin-cpu.ddns.net:8645` et `118.82.143.142:8645` |
| Points de contrôle | Les blocs 100 et 120 de la chaîne officielle sont inscrits dans le code : une chaîne qui en diffère est refusée |
| Réorganisation | 50 blocs au plus (2 000 avant). Au-delà, le pair est écarté une heure |
| Paiements | Après une réorganisation, les transferts des blocs remplacés retournent en file d'attente (2.1.1) |
| Pool | Une adresse IP qui envoie 30 fausses parts en 5 minutes est bloquée 15 minutes ; `/pool/unlock` se verrouille 5 minutes après 5 mots de passe faux |
| Portefeuille | 10 caractères au moins pour un nouveau mot de passe |
| Contrôle d'intégrité | Une signature invalide fait échouer le contrôle ; il dit si le signataire est l'adresse officielle |
| Règles de la chaîne, bloc d'origine, frais de 2 % | Inchangés |

Deux conséquences pour ce montage :

- La pool voit tous les mineurs sous l'adresse 127.0.0.1 (le relais du conteneur). Le blocage des fausses parts ne s'applique donc à personne, et ne peut pas non plus bloquer tous les mineurs d'un coup. La limite par adresse reste celle du VPS.
- **Un nœud resté sur une chaîne isolée ne doit pas être mis à jour en gardant sa chaîne** : si l'écart dépasse 50 blocs, la 2.2.0 refuse de rejoindre la chaîne officielle ; et à la hauteur 100, elle refuse ses propres blocs. D'où le point 2 ci-dessous.

### Procédure

Rien à faire sur le VPS ni sur la passerelle. Dans le conteneur, en `root` :

1. **Arrêter le mineur** sous Windows, puis la pool et le nœud :

```bash
systemctl stop fizzy-pool
systemctl stop fizzy-node
```

2. **Mettre de côté** la chaîne isolée et le registre de la pool :

```bash
mkdir -p /root/fizzy-avant-2.2.0
grep -o 'FZY[0-9a-f]\{40\}' /var/lib/fizzy-pool/state/pool_state.json | sort | uniq -c
mv /var/lib/fizzy/chain/chain.jsonl /root/fizzy-avant-2.2.0/
mv /var/lib/fizzy-pool/state/pool_state.json /root/fizzy-avant-2.2.0/
```

La ligne `grep` liste les adresses du registre. Le registre n'est à mettre de côté que si elle ne montre que l'adresse de la pool, la vôtre et celle de l'auteur du projet : avec un autre mineur dedans, le garder (dernière ligne à ne pas lancer) et me le dire.

3. **Mettre à jour le nœud** avec le nouveau `install-node.sh` (copié depuis votre dossier `fizzy`) :

```bash
./install-node.sh
```

Il passe les programmes à la 2.2.0, refait les contrôles (91 contrôles du projet) et redémarre le nœud, qui retélécharge la chaîne officielle.

4. **Contrôler la chaîne** : même `height` et même `hash` des deux côtés.

```bash
curl -s http://127.0.0.1:8645/tip
curl -s http://fizzycoin-cpu.ddns.net:8645/tip
curl -s http://127.0.0.1:8645/info
```

La troisième réponse doit donner `"version": "2.2.0"` et au moins un pair dans `peers`.

5. **Redémarrer la pool**, seulement après le point 4 :

```bash
systemctl start fizzy-pool
curl -s http://127.0.0.1:8655/pool/stats
```

Attendu : `"version": "2.2.0"`, `"payouts": true`, compteurs à zéro.

6. Relancer le mineur.

Si le registre est gardé (point 2) : les blocs en attente sont comparés à la chaîne et passent à « orphaned » ; les blocs déjà payés restent affichés comme payés, bien que ces paiements n'existent pas sur la chaîne officielle. Rien n'est payé à tort (essayé au laboratoire).

Les 358,15 FZY du portefeuille de la pool sur la chaîne officielle ne sont dus à personne d'après un registre neuf : ils restent dans le portefeuille.

Le mineur Windows 2.1.0 continue de fonctionner avec la pool en 2.2.0 : entre les deux versions, `fizzy_miner.py` ne diffère que par un texte d'aide.

## Nœud seul sur sa chaîne : garde-fou et nœud joignable (23/12/2026)

### Le problème

Constaté deux fois sur le réseau principal (journal du nœud du conteneur) :

| Moment (UTC) | Événement |
| --- | --- |
| 21/12 19:34 | L'ancien nœud de départ ne répond plus. La pool mine seule jusqu'au lendemain (séparation à partir du bloc 64 d'après le fil Bitcointalk du projet) |
| 22/12 20:13 | Les deux nœuds de départ ne répondent plus. Dernier bloc reçu du réseau : le 186, à 19:58. Le 23/12 à 15 h, le nœud est à la hauteur 200, toujours sans pair |

Le site du projet dit que la pool officielle et le nœud de départ tournent sur un seul PC personnel, qui peut être hors ligne par moments.

Deux causes s'additionnent, lues dans `fizzy_node.py` (2.2.0) :

1. **Un nœud sans pair continue d'accepter ses propres blocs.** La pool mine, crédite et paie sur une chaîne que le reste du réseau ne voit pas.
2. **Personne ne peut venir chercher les blocs d'un nœud injoignable.** Un nœud va chercher les blocs chez ses pairs (`/hashes`, `/blocks`) ; il ne pousse aux autres que chaque nouveau bloc, un par un, et un pair qui n'a pas le bloc précédent le refuse. Le nœud du conteneur n'écoute que sur 127.0.0.1 : au retour du nœud officiel, celui-ci ne peut pas reprendre la chaîne de la pool. Les deux chaînes vivent côte à côte, et celle de la pool est abandonnée le jour où l'autre devient plus lourde (ou séparée pour de bon au-delà de 50 blocs).

Reproduit au laboratoire avec un second nœud qui joue le nœud officiel : nœud officiel arrêté, la pool mine de 20 à 34, nœud officiel relancé : il reste à 20.

### Le garde-fou (conteneur)

Installé par `install-pool.sh` ; rien d'autre à faire. Toutes les 15 secondes il lit `/info` du nœud :

| Situation | Action |
| --- | --- |
| Aucun pair (ou nœud muet) depuis 5 minutes, pool en marche | `systemctl stop fizzy-pool` ; la pool écrit son registre |
| Pool arrêtée par lui, des pairs depuis 60 secondes, nœud à jour (`/syncstatus`) | `systemctl start fizzy-pool` |
| Pool arrêtée à la main | Rien : il ne relance que ce qu'il a arrêté |

- Délai : `./install-pool.sh --guard-minutes N` ; `0` le désactive.
- Pendant un arrêt, les mineurs reçoivent une erreur 502 et reprennent seuls au redémarrage.
- Démarrer la pool à la main alors que le nœud est seul : le garde-fou l'arrête de nouveau. Pour passer outre : `systemctl stop fizzy-guard`.
- Ce qu'il ne fait pas : corriger le registre après coup. Les blocs en attente qui ont disparu passent à « orphaned » d'eux-mêmes ; un bloc déjà confirmé et payé puis disparu reste noté payé.

### Le nœud joignable (VPS)

But : que le nœud officiel, et les autres nœuds, puissent reprendre la chaîne de la pool après une coupure.

```
autre nœud FIZZY --> VPS :8645 (nginx, limite par adresse) --> tunnel --> passerelle
                 --> conteneur :8656 /peer/… (nginx) --> 127.0.0.1:8645 (nœud)
```

Rien de plus à ouvrir chez vous, ni sur la passerelle : c'est le relais déjà en place, port 8656.

Sur le VPS, après `git pull` :

```bash
sudo installation/install.sh --fizzy-node-port 8645
```

| Élément | Détail |
| --- | --- |
| `/etc/nginx/conf.d/xtrapool-fizzy-node.conf` | Un bloc `server` de plus, sur le port donné. Sert seulement ce qu'un nœud demande à un autre : `/info`, `/peers`, `/hashes`, `/blocks`, `/block/N` en lecture, `/submit` (un bloc) et `/tx` (un transfert) en écriture. Tout le reste : 404 |
| Limites | 10 demandes par seconde et par adresse (réserve de 40), 16 connexions |
| `ufw` | S'il est actif : `ufw allow 8645/tcp` |
| `xtrapool-fizzy-hello` (service et minuterie) | Chaque minute, annonce le nœud aux nœuds de départ du projet et aux pairs publics que le nœud connaît (16 au plus) |
| `/etc/xtrapool/fizzy.env` | `FIZZY_NODE_PORT` ; les lancements suivants n'ont plus besoin de l'option |

Pourquoi une annonce : un nœud FIZZY apprend l'adresse d'un autre par le « hello » que celui-ci lui envoie (adresse d'où vient la demande, port annoncé), puis le rappelle pour vérifier qu'un nœud de la même chaîne y répond. Le nœud du conteneur parle au réseau depuis chez vous : son adresse serait celle de votre box. L'annonce est donc faite depuis le VPS, à sa place. Elle ne contient que le port, la hauteur et l'identifiant du nœud.

Retrait : `sudo installation/install.sh --no-fizzy-node` (la règle `ufw` reste à retirer à la main).

**Ce que cela expose.** Le nœud ne détient aucune clé. Mais il devient joignable depuis Internet, à travers deux nginx : un défaut du programme du nœud dans la lecture d'un bloc ou d'un transfert deviendrait atteignable de l'extérieur. Le nœud tourne sous le compte `fizzy`, qui ne peut lire ni le portefeuille de la pool ni son mot de passe (essayé le 21/12/2026). Autre conséquence : le nœud voit toutes ces demandes comme locales, donc ses propres protections par adresse (2.2.0) ne s'appliquent pas ; ce sont les limites de nginx sur le VPS qui en tiennent lieu.

### Ordre de mise en place

1. Conteneur : copier le nouveau `install-pool.sh`, puis `./install-pool.sh`. Le garde-fou démarre ; si le nœud est seul, la pool reste arrêtée.
2. VPS : `cd ~/XtraPool && git pull`, puis `sudo installation/install.sh --fizzy-node-port 8645`.
3. Contrôle, depuis n'importe où : `curl -s http://xtrapool.net:8645/info` renvoie la fiche du nœud ; `curl -s -o /dev/null -w '%{http_code}\n' http://xtrapool.net:8645/addpeer` renvoie 404.
4. Quand le nœud officiel répond : `curl -s http://fizzycoin-cpu.ddns.net:8645/info` doit lister `http://ADRESSE_DU_VPS:8645` dans ses `peers`.

## Ce que cette pool ne fait pas

- Pas de mode solo, pas de port chiffré. Le mineur accepte une adresse `https://`, mais avec un certificat public seulement : non mis en place.
- Rien dans la page d'administration : ni case à décocher, ni réglage.
- Pas de courbes ni de calculateur sur le site : la pool ne publie que des valeurs du moment. Les chiffres par machine repartent de zéro quand la pool redémarre ; les soldes et les paiements, eux, sont dans son registre.
- 10 confirmations, sans réglage : le changer serait modifier le programme du projet, qui n'a pas de licence.
- Les risques du réseau lui-même sont dans `Etude_Fizzy.md` : puissance très faible, pas de maturité des récompenses, réorganisations acceptées jusqu'à 2 000 blocs.

## Essayé, non essayé

Essayé le 21/12/2026 sur le laboratoire (Ubuntu 24.04, Python 3.13.18, nginx 1.24, sans systemd), les trois scripts lancés tels quels, puis nœud et pool démarrés à la main avec les lignes de commande des unités, sur une chaîne privée :

| Essai | Résultat |
| --- | --- |
| `install-node.sh`, première fois et relances | Compilation, 59 contrôles du projet réussis ; relancé, il ne recompile pas |
| Les trois scripts relancés avec Python 3.14.6 à la place de 3.13 (installation déjà faite) | `install-node.sh` : 59 contrôles réussis ; `install-wallet.sh` : le portefeuille existant s'ouvre avec le mot de passe du fichier ; `install-pool.sh` : réglages réécrits. L'auto-test du projet lancé 4 fois de plus : 59 sur 59 à chaque fois ; les 33 blocs réels relus : acceptés |
| Le contrôle « 2.1 batch stops at a block with bad work » de l'auto-test | Échec vu le 21/12/2026 au premier lancement réel (conteneur, Python 3.14.4), les 58 autres réussis. Cause lue dans `test_all.py` et mesurée : le test inverse un bit du nonce d'un bloc miné à la difficulté 20 et attend un refus, or l'en-tête modifié satisfait encore la cible 99 fois sur 4 000 (Python 3.13) et 111 fois sur 4 000 (Python 3.14), soit environ une fois sur 40. Le nœud a alors raison d'accepter le bloc. Sans rapport avec la version de Python |
| La relance de l'auto-test dans `install-node.sh` (boucle du script jouée seule, auto-test remplacé par une doublure) | Réussite directe : un seul lancement ; ce contrôle seul en échec une ou deux fois : relance puis suite ; trois fois : arrêt ; un autre contrôle en échec, les deux à la fois, ou un arrêt sans résultat : arrêt au premier essai |
| Les 33 premiers blocs réels du réseau principal relus par les programmes installés | Tous acceptés, même dernier bloc que le nœud officiel |
| Passage de FIZZY 2.1.0 à 2.2.0 (22/12/2026) : `install-node.sh --ref`, puis sans option une fois le script mis à jour | Bibliothèques recompilées, 91 contrôles du projet réussis, signataire officiel reconnu ; portefeuille existant ouvert ; pool 2.2.0 démarrée avec l'ancien registre, paiements actifs |
| Pool 2.2.0 par le port des mineurs, deux adresses, les deux algorithmes | Parts acceptées, blocs trouvés, paiements automatiques ; `/pool/unlock`, `/addpeer`, `/info`, `/netpeers` : 404 par les deux relais |
| Chaîne privée du laboratoire arrivée à la hauteur 100 sous la 2.2.0 | Bloc refusé : « checkpoint mismatch at height 100 ». Le laboratoire doit donc rester sous 100 blocs avec cette version |
| Chaîne mise de côté, ancien registre gardé | La pool repart ; rien n'est payé à tort |
| Chaîne et registre mis de côté | La pool repart à zéro, paiements actifs, nouveaux blocs en attente |
| `fizzy-payments` (23/12/2026) comparé aux réponses de la pool en marche | Reste à payer, en attente et payé identiques à `/pool/stats` et `/pool/miner/ADRESSE`, au centième de millionième près ; filtre par début d'adresse ; registre absent, illisible, vide, lecture sans droits : message clair ; registre de 1 000 paiements : l'avertissement s'affiche |
| Deux nœuds (23/12/2026, `outils-labo/fzy_net_lab.sh`) : nœud officiel arrêté pendant que la pool mine, puis relancé, sans port public | Le nœud officiel reste à sa hauteur (20), la pool à la sienne (34) : la perte du réseau principal est reproduite |
| Même chose avec le port public et l'annonce | Le nœud officiel ajoute l'adresse publique à ses pairs et reprend la chaîne de la pool (34) ; à la panne suivante il la reprend sans nouvelle annonce |
| Port public du nœud | `/info`, `/peers`, `/hashes`, `/blocks`, `/block/N` : 200 ; `/addpeer`, `/netpeers`, `/syncstatus`, `/work`, `/hello`, `/mempool`, `/tip`, `/balance/…`, `/pool/…`, `/` : 404 ; mauvaise méthode : 403 ; faux bloc et faux transfert : refusés par le nœud ; 150 demandes d'un coup : 44 servies, 106 refusées (429) |
| Relais du conteneur, adresses `/peer/addpeer`, `/peer/netpeers`, `/peer/syncstatus`, `/peer/work`, `/peer/hello` | 404 |
| Garde-fou (délai réglé à 1 minute pour l'essai) : nœud officiel arrêté, mineur qui continue | Pool arrêtée après 1 minute, registre écrit ; nœud officiel relancé : il reprend la chaîne de la pool, puis la pool est relancée 50 secondes plus tard |
| Garde-fou, pool arrêtée à la main | Non relancée |
| `install-pool.sh` avec des doublures de `systemctl` : nœud avec un pair ; nœud seul | Pool redémarrée et contrôles réussis ; pool non démarrée, marque posée, démarrée par le garde-fou au retour du pair |
| `--guard-minutes 0`, puis 5 ; valeur fausse | Désactivé, réactivé ; refusée. `systemd-analyze verify` sans remarque sur l'unité du garde-fou |
| Partie de `install.sh` pour le nœud, jouée seule : pose, relance sans option, port occupé, relais sans `/peer/`, refus de nginx, retrait, options incompatibles | Conformes ; à chaque refus le port déjà en service reste offert et `fizzy.env` garde son numéro |
| Cas de perte : la pool mine seule, le reste du réseau bâtit une chaîne plus lourde, le nœud de la pool la rejoint | Le nœud passe sur l'autre chaîne ; les blocs en attente de la pool passent à « orphaned », les blocs communs sont payés |
| `install-wallet.sh`, nouveau portefeuille avec 9 puis 10 caractères | Refusé ; créé. L'ancien portefeuille remis en place s'ouvre toujours |
| `--ref` vers un commit sans programme de pool | Refusé avant tout changement |
| `--ref` vers un commit qui échoue aux contrôles | Programmes d'avant remis, fichiers identiques |
| `install-wallet.sh` : création, relance, fichier du mot de passe faux, `--import`, refus | Conformes ; le compte du nœud ne peut lire ni le portefeuille ni le mot de passe |
| `install-pool.sh` : réglages, refus, relances | Conformes ; `systemd-analyze verify` sans remarque sur les deux unités |
| Lanceur de la pool | Paiements actifs ; un seul processus, sous le compte `fizzy-pool` |
| Fichier du mot de passe faux | La pool démarre sans payer ; le script l'annonce en clair |
| Relais du conteneur | Les sept adresses répondent ; `/pool/unlock`, `/addpeer`, `/info` et le reste : 404 ; pool et nœud injoignables directement |
| Mineurs par le port 3343, deux adresses, les deux algorithmes | Parts acceptées, 25 blocs, crédités après 10 blocs |
| Paiements automatiques | 1 225 FZY reçus ; 1 % gardé (12,25) ; 1 212,75 payés, frais du réseau compris ; soldes vérifiés sur la chaîne |
| Arrêt par le signal de l'unité, puis redémarrage | Registre écrit à l'arrêt ; soldes et paiements retrouvés |
| 300 demandes d'un coup sur le port 3343 | 110 servies, 190 refusées (429) |
| Partie FIZZY de `install.sh`, jouée seule | Fichiers écrits, `xtrapool.conf` inchangé (même empreinte), port occupé détecté, relais muet signalé, `--no-fizzy`, refus de nginx avec et sans fichiers d'avant |
| Lataris et FIZZY listées ensemble (Lataris simulée) | Deux entrées dans `external.json`, les deux lignes et les deux pages s'affichent |
| Site : `outils-labo/ui_fizzy_check.py`, Chrome sans affichage | 38 contrôles réussis, aucune erreur de console ; captures regardées |
| Pool arrêtée | Accueil « statistics unavailable », page gardant la commande, reste du site intact |

Constaté sur le réseau principal les 21 et 22/12/2026, d'après les sorties d'Olivier et les relais du site : un mineur Windows (paquet 2.1.0) connecté par `http://xtrapool.net:3343`, parts acceptées, blocs trouvés à partir du bloc 35, et 16 paiements émis par le portefeuille de la pool sur la chaîne officielle (814,96 FZY reçus par le mineur). Tout le trajet VPS, tunnel, passerelle, conteneur a donc servi, sous systemd, avec Python 3.14.4.

Mise à jour vers la 2.2.0 faite par Olivier le 22/12/2026, d'après ses sorties : chaîne et registre mis de côté ; `install-node.sh` sous Python 3.14.4, 91 contrôles réussis, signataire officiel reconnu ; nœud resynchronisé à la hauteur 150, même `hash` que le nœud officiel, deux pairs, version 2.2.0 ; pool redémarrée en 2.2.0, paiements actifs, registre à zéro ; soldes lus sur son nœud identiques à ceux du nœud officiel (814,96240481 et 358,14713773 FZY). Un premier lancement avec l'ancien script avait réinstallé la 2.1.0, sans dommage. Reste à constater : un bloc crédité et un paiement sur cette base.

Non essayé :

- Au laboratoire : systemd lui-même (démarrage, redémarrage automatique, arrêt par `systemctl`) et `ufw` actif. Chez Olivier les services ont tourné sous systemd, sans que leurs arrêts et redémarrages m'aient été rapportés.
- Au laboratoire : la synchronisation d'un nœud 2.2.0 avec le nœud officiel (les points de contrôle 100 et 120 du code y ont seulement été comparés à la liste publiée par le nœud officiel : identiques). Faite chez Olivier le 22/12/2026, voir ci-dessus.
- Le garde-fou et le nœud joignable **sur vos machines** : systemd réel, `ufw` actif, tunnel, VPS, vraie adresse publique.
- **Le nœud officiel réel face à l'annonce** : il tourne en 2.2.1, version non publiée et non lue ; l'essai a été fait contre un nœud 2.2.0. Il était injoignable le 23/12/2026.
- Un paiement déjà fait sur des blocs ensuite abandonnés : non observé au laboratoire (aucun paiement n'était parti avant la réorganisation dans les deux essais).
- La minuterie `xtrapool-fizzy-hello` sous systemd (le programme a été lancé à la main, sous le compte `nobody`).
- Le nœud officiel annonçait la version 2.2.1 le 22/12/2026 ; le dépôt du projet s'arrêtait à l'étiquette `v2.2.0`. Cette 2.2.1 n'a pas été lue.
- Au laboratoire : le VPS, le tunnel, la passerelle, Caddy à côté, et `install.sh` en entier avec ces options (faits par Olivier sur ses machines ; les sorties de ces étapes ne m'ont pas été envoyées).
- Python 3.12 ; avec Python 3.14, une première installation entière au laboratoire (les scripts y ont été relancés sur une installation faite avec 3.13) ; Debian ; Ubuntu 26.04.
- Les délais quand le tunnel est coupé (2 s pour le site, 5 s pour les mineurs : réglés, non mesurés).
- La charge : nombre de mineurs, plusieurs jours de marche, un bloc orphelin, une réorganisation.
- Un arrêt brutal du conteneur juste après un paiement : d'après le code, la pool pourrait le refaire au redémarrage.
- `ui_lataris_check.py` et les autres contrôles du site n'ont pas été relancés (ils demandent leurs propres laboratoires).

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `installation/fizzy/install-node.sh` | Étape 2 |
| `installation/fizzy/install-wallet.sh` | Étape 3 |
| `installation/fizzy/install-pool.sh` | Étape 4 |
| `installation/fizzy/fizzy-payments` | Tableau des paiements par adresse, lecture seule |
| `installation/fizzy/xtrapool-fizzy-hello`, `installation/nginx/fizzy-node.conf` | Pour le VPS : annonce du nœud, modèle du port public du nœud |
| `outils-labo/fzy_net_lab.sh` | Laboratoire à deux nœuds (nœud officiel simulé, garde-fou) |
| `installation/install.sh` | Étape 6 : `--fizzy-upstream`, `--fizzy-port`, `--no-fizzy` |
| `installation/nginx/fizzy-miners.conf`, `installation/nginx/locations/fizzy.conf` | Modèles du port des mineurs et des relais du site |
| `site-public/app.js` | Ligne de l'accueil, page `#fizzy`, « My miner » |
| `outils-labo/fzy_lab_up.sh`, `fzy_install_part.sh`, `fzy_api_stub.py`, `ui_fizzy_check.py` | Laboratoire |
