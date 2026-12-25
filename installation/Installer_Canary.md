# Installer Canary (CANARY) : nœud, portefeuille du nœud, pool, serveur de la pool, wallet personnel sous Windows

État au 24/12/2026 au soir (Canary : branche principale du 24/12/2026 20:37 UTC, commit `453640b`, qui porte le hard fork du 25/12/2026 12:00 UTC ; voir « Mise à jour »). Trois scripts pour la machine du nœud, le programme de la pool, et la marche à suivre pour un wallet personnel sous Windows. Étude préalable : `Etude_Canary.md`.

Demande d'Olivier (24/12/2026) : scripts du nœud, du portefeuille et de la pool ; il installe d'abord le nœud seul, et un wallet personnel sous Windows.

| Partie | État |
| --- | --- |
| Nœud | Script `install-node.sh`, essayé sur le laboratoire |
| Portefeuille du nœud | Script `install-wallet.sh`, essayé sur le laboratoire, lancé chez Olivier |
| Wallet personnel sous Windows | Marche à suivre ci-dessous, **non essayée** (pas de Windows au laboratoire) |
| Pool | Programme `xtrapool-canary` écrit pour XtraPool et script `install-pool.sh`, essayés sur le laboratoire |
| Serveur de la pool (VPS) et site | Relais des mineurs `xtrapool-relay`, option `--canary-upstream` de `install.sh`, pages du site, API publique, administration : écrits et essayés sur le laboratoire (partie 7). **Pas encore sur GitHub** |

**Les essais ont été faits sur le laboratoire, sans systemd et sans accès au réseau principal** (ses nœuds de départ n'y sont pas joignables). La synchronisation réelle a été faite chez Olivier le jour même : voir « Constaté chez Olivier ».

## 0. Fiche à remplir

| Valeur | Défaut | La vôtre |
| --- | --- | --- |
| Nom et adresse fixe du conteneur | — | |
| Version de Canary | Commit `453640b` (branche principale du 24/12/2026 20:37 UTC ; le projet l'appelle encore 0.2.2) | |

## 1. Le conteneur

| Réglage | Valeur |
| --- | --- |
| Modèle | Ubuntu ou Debian. Script essayé sous Ubuntu 24.04 |
| Type | Non privilégié |
| Processeur, mémoire, disque | 2 cœurs, 3 Go, 12 Go : mon estimation. Mesuré au laboratoire pendant la compilation, sur 2 cœurs : 1,2 Go de mémoire au plus, 1,4 Go de disque. Avec plus de cœurs, la compilation demande plus de mémoire |
| Réseau | Adresse fixe. Aucun port à ouvrir, ni sur la box ni sur la passerelle |
| Démarrage | Au démarrage de l'hôte |

Les deux scripts sont dans votre dossier `canary`. Les copier dans le conteneur, puis, en `root` :

```bash
chmod +x install-node.sh install-wallet.sh
```

## 2. Le nœud : `install-node.sh`

```bash
./install-node.sh
```

Ce qu'il fait, dans l'ordre :

1. Installe les paquets (`git`, `curl`, `build-essential`…).
2. Crée deux comptes : `canary-build`, qui compile, et `canary`, qui fait tourner le nœud. Rien n'est compilé en `root`.
3. Installe Rust pour le compte `canary-build` seulement (`/opt/canary/build`), puis copie le code de Canary au commit `453640b`, celui qui a été lu et essayé (le premier passage, le 24/12/2026 au matin, a installé le commit `7c81dab`, étiquette `v0.2.2`).
4. Compile `canary` avec les versions de bibliothèques fixées par le projet. Au laboratoire : 2 min 30 s.
5. Contrôle le programme **avant de l'installer** : bloc d'origine du réseau principal (`2e3eda38…b1db`), puis l'essai privé du projet (3 nœuds, minage, un paiement, quelques secondes). Un échec arrête tout, et le programme en service n'est pas touché.
6. Installe `/usr/local/bin/canary`, la commande `canaryctl`, le service `canary-node` et sa surveillance `canary-node-watch` (voir « RPC fermé alors que le nœud tourne »).
7. Démarre le nœud et affiche son état.

Le nœud appelle les autres nœuds : rien à ouvrir. Son RPC n'écoute que sur `127.0.0.1:18621` (le programme ne permet rien d'autre) et s'ouvre par le fichier `rpc.cookie` de son dossier, lisible par le compte `canary` seul.

### Contrôle de la synchronisation

```bash
canaryctl status
canaryctl peers
journalctl -u canary-node -f
```

- `peers` doit dépasser 0. À 0 après quelques minutes, les nœuds de départ du projet ne répondent pas : voir « Nœud sans pair ».
- `height` doit rejoindre la hauteur affichée par l'explorateur du projet, `https://canarycoin.si`.
- Chaque bloc reçu est revérifié par le calcul complet. Mesuré chez Olivier le 24/12/2026 : environ 3,1 blocs par seconde, soit un peu plus de deux heures pour 24 800 blocs.
- Une fois à jour : `canaryctl rpc getblockchaininfo` doit montrer `"active": true` sous `difficulty_upgrade`. C'est la règle du hard fork du 24/12/2026 ; un nœud qui resterait bloqué juste avant ne suit pas la bonne chaîne.

Le journal ne garde qu'une ligne d'état quand le nombre de pairs change, et une toutes les cinq minutes : le programme en écrit une par seconde.

### `canaryctl`

Toute commande vers le nœud passe par `canaryctl`, en `root` : elle s'exécute sous le compte `canary`. Une commande `canary … --datadir /var/lib/canary` lancée directement en `root` écrirait des fichiers que le nœud ne pourrait plus relire.

| Besoin | Commande |
| --- | --- |
| État | `canaryctl status` |
| Pairs | `canaryctl peers` |
| Une commande RPC | `canaryctl rpc getblockcount` |
| Portefeuille du nœud | `canaryctl wallet address`, `canaryctl wallet balance` |

### Options du script

| Option | Effet |
| --- | --- |
| `--ref COMMIT` | Autre version de Canary (commit complet, 40 caractères). Les contrôles sont refaits ; le script prévient que ce code n'a pas été relu |
| `--seed HÔTE:PORT` | Un nœud de plus à appeler au démarrage (répétable). Les deux nœuds du projet sont toujours gardés |
| `--no-extra-seeds` | Revenir aux deux nœuds du projet |
| `--skip-selftest` | Sauter l'essai privé du projet |

Relancé sans option, le script ne recompile pas et garde la liste des nœuds en place ; il redémarre le nœud.

### Nœud sans pair

D'abord le DNS : `getent ahostsv4 iriguchi.proxy.rlwy.net reseau.proxy.rlwy.net` doit rendre de vraies adresses (`66.33.22.219` et `66.33.22.224` le 24/12/2026). Une réponse `0.0.0.0` ou `::` vient d'un filtre DNS qui bloque ces noms : les y autoriser. C'est ce qui est arrivé chez Olivier.

Le projet n'a que deux nœuds de départ, chez le même hébergeur. S'ils ne répondent pas :

```bash
canaryctl rpc addnode HÔTE:PORT          # essai immédiat
./install-node.sh --seed HÔTE:PORT       # pour le garder aux redémarrages
```

Il faut l'adresse d'un autre nœud qui accepte les connexions ; je n'en connais pas d'autre que ces deux-là.

Troisième cas, vu chez Olivier le 24/12/2026 : le DNS répond, les deux ports sont ouverts, et le nœud reste sans pair. Les deux nœuds de départ sont alors en train de redémarrer : le projet les redéploie ensemble chaque fois qu'il fusionne du code sur sa branche principale (fusion à 17:36:58 UTC, pairs perdus à 17:38, revenus à 17:50 ; fusion à 20:37:50, pairs perdus à 20:39). Leur hébergeur garde le port ouvert pendant ce temps. Il n'y a qu'à attendre une douzaine de minutes ; la pool est en pause pendant ce temps et reprend seule.

### RPC fermé alors que le nœud tourne (24/12/2026)

Arrivé chez Olivier le 24/12/2026 à 14:47 UTC : le nœud suivait le réseau, mais plus rien n'écoutait sur son port RPC (`canaryctl status` : « Connection refused »). La pool est restée en pause cinq heures.

Deux défauts du programme du projet, lus dans son code (commit `7c81dab` ; les deux sont toujours là dans `453640b`) :

| Défaut | Effet |
| --- | --- |
| Le serveur RPC s'arrête pour de bon à la première erreur reçue en acceptant une connexion, sans une ligne au journal | Le port 18621 se ferme, le reste du nœud continue |
| Le nœud rappelle ses nœuds de départ toutes les 30 secondes, même connecté à eux, et garde chaque connexion en trop jusqu'à une heure | Chez Olivier : 552 fichiers ouverts dont 544 connexions, pour 2 pairs, avec une limite de 1 024 |

Reproduit au laboratoire : nœud lancé avec une limite de 16 fichiers ouverts, douze connexions RPC tenues ensemble ; le port RPC se ferme et ne revient pas, le nœud reste vivant. **Non prouvé** : que la limite était atteinte chez Olivier à 14:47 (le compte de ce moment-là n'existe plus) ; le mécanisme et le symptôme concordent.

Ce que `install-node.sh` fait depuis :

| Mesure | Détail |
| --- | --- |
| `LimitNOFILE=65536` | Dans `canary-node.service` |
| `canary-node-watch.timer` | Chaque minute : si le nœud tourne, a déjà répondu sur son port RPC depuis son démarrage, et que ce port est fermé trois fois de suite, `systemctl restart canary-node`, avec une ligne au journal (`journalctl -u canary-node-watch`). La pool redémarre avec le nœud |

Un nœud qui relit sa chaîne au démarrage n'a pas encore ouvert son port : la surveillance ne le touche pas.

**Un redémarrage du nœud coûte du temps** : il relit toute sa chaîne avant de répondre. Mesuré chez Olivier : 5 min 50 s pour 25 260 blocs. La pool est en pause pendant ce temps, et ce délai grandit avec la chaîne.

### Mise à jour

Ce projet change vite (trois versions et deux hard forks en quatre jours). Pour une nouvelle version : me donner le lien, je la relis ; puis `./install-node.sh --ref COMMIT`. Un nœud resté à une version antérieure à un hard fork refuse les blocs suivants : sa hauteur cesse de monter.

**Hard fork du 25/12/2026 à 12:00 UTC (13:00 en France).** Le projet a fusionné le 24/12/2026 à 20:37 UTC un second changement de la règle de difficulté (« ASERT retune » : la difficulté réagit en 2 heures au lieu de 8). Il s'applique dès que l'heure médiane des onze derniers blocs atteint le 25/12/2026 12:00 UTC. Pas d'étiquette de version à cette date. Un nœud au commit `7c81dab` quitte le réseau à ce moment-là. `install-node.sh` installe maintenant le commit `453640b`, relu (la règle, son annonce dans `getblockchaininfo`, rien d'autre dans le nœud) et essayé au laboratoire.

À faire avant cette heure, dans le conteneur, avec les scripts du dossier `canary` :

```bash
./install-node.sh      # compile le nouveau code (quelques minutes), redémarre le nœud, qui relit sa chaîne (six minutes)
./install-pool.sh      # recompile la pool contre ce code ; elle passe en 0.1.1
canaryctl rpc getblockchaininfo | grep -A5 asert_retune
```

La dernière commande doit montrer `"activation_mtp_ms": 1798200000000`. Le projet a déjà déplacé cette date une fois (du 27 au 25) : la revérifier le 25 au matin.

## 3. Le portefeuille du nœud : `install-wallet.sh`

Le nœud n'en a pas besoin pour suivre le réseau. Il sert à la pool (les récompenses y arrivent), ou pour miner en solo depuis ce nœud. Fait chez Olivier le 24/12/2026.

```bash
./install-wallet.sh
```

Il demande un mot de passe deux fois (10 caractères au moins), puis le nœud crée le portefeuille et **affiche 24 mots, une seule fois**.

| Élément | Où | Droits |
| --- | --- | --- |
| Le portefeuille : les 24 mots, chiffrés par le mot de passe | `/var/lib/canary/wallet.json` | Compte `canary` seul |
| Une copie de ce fichier | `/root/canary-wallet-backup/` | root seul |
| Les 24 mots | Nulle part : sur votre papier | — |
| Le mot de passe | Nulle part | — |

- **Les 24 mots suffisent à dépenser les pièces**, sans mot de passe. Les ranger hors de la machine.
- Le fichier, lui, ne sert qu'avec son mot de passe.
- Le portefeuille reste verrouillé : il reçoit et montre son solde, il n'envoie pas.
- Un portefeuille en place n'est jamais remplacé. Relancé, le script affiche seulement son adresse.
- `./install-wallet.sh --restore` rebâtit le portefeuille à partir des 24 mots, avec un nouveau mot de passe. Essayé : même adresse qu'à la création.

Ce script n'écrit pas le mot de passe sur la machine. C'est `install-pool.sh` qui le fait, parce que la pool en a besoin pour payer.

## 4. Wallet personnel sous Windows

**Non essayé.** Ce qui suit vient du code du projet et de ses pages.

Un wallet Canary n'existe que dans un nœud : sous Windows aussi, il faut faire tourner le programme du projet. Deux formes, sur la page des versions `https://github.com/CrimsonLuckyLabs/Canary-Coin/releases` :

| Forme | Ce que c'est |
| --- | --- |
| Application de bureau (installateur Windows) | Fenêtre avec nœud, wallet et mineur. Le plus simple |
| `canary.exe` | Le même programme qu'ici, en ligne de commande |

Avant d'installer :

- **Prendre la version 0.2.2 ou plus récente.** Une version plus ancienne ne suit plus le réseau depuis le 24/12/2026. Je n'ai pas pu lire la liste des fichiers publiés : la dernière copie lisible, du 22/12, ne montrait que la 0.2.0. Si l'installateur Windows 0.2.2 n'y est pas, attendre, ou me le dire.
- **Les installateurs ne sont pas signés** (le projet l'écrit). Windows affichera un avertissement SmartScreen, et aucune empreinte publiée ne permet de vérifier le fichier. C'est votre décision ; je ne peux pas contrôler ce programme.

Avec l'application de bureau :

1. L'installer, la lancer. Elle démarre un nœud sur le réseau principal.
2. « Create wallet » : choisir un mot de passe. **Les 24 mots s'affichent une seule fois : les noter.**
3. « Receive » : c'est votre adresse, `canary1…` (environ 120 caractères). Elle est disponible tout de suite, avant la fin de la synchronisation.
4. L'application propose « Check the 24 words » pour vérifier ce qui a été noté.
5. Le solde ne s'affiche qu'une fois le nœud du PC synchronisé (même durée que pour le conteneur). En attendant, l'explorateur `https://canarycoin.si` montre le solde d'une adresse.

Les données sont dans `%APPDATA%\dev.canary.wallet\` : le fichier `wallet.json` s'y trouve. Sauvegarde : les 24 mots.

Avec `canary.exe`, dans un terminal :

```
canary.exe node --datadir %USERPROFILE%\canary
```

puis, dans un second terminal :

```
canary.exe wallet create --datadir %USERPROFILE%\canary
canary.exe wallet address --datadir %USERPROFILE%\canary
```

`wallet create` demande le mot de passe, qui s'affiche à la saisie, puis montre les 24 mots. `wallet address` ne répond que si le nœud tourne (essayé sous Linux).

## 5. Miner

Rien n'est installé pour miner. Les possibilités, d'après les essais :

| Façon | Condition |
| --- | --- |
| Depuis le PC Windows | L'application de bureau mine vers son propre wallet |
| Sur une pool | `canary pool-mine --pool HÔTE:PORT --user ADRESSE.machine`, sans nœud. La seule pool connue est `canarypool.space` |
| Sur le nœud du conteneur | Il lui faut son portefeuille (étape 3) : sans lui, `canaryctl mine-start` répond « create a wallet before mining » (essayé). Miner vers une autre adresse demande une option de démarrage que le service n'a pas : à ajouter si vous le voulez |

## 6. La pool : `install-pool.sh`

Choix d'Olivier (24/12/2026) : **montage 1, « comme FIZZY »**. Nœud, portefeuille et pool dans le même conteneur ; le serveur de la pool (VPS) ne fera que relayer les ports des mineurs ; la clé n'est jamais sur le VPS.

| Sujet | Valeur | D'où elle vient |
| --- | --- | --- |
| Modes | PPLNS (port 3344) et solo (port 3345) | Règle du projet : les deux |
| Frais de pool | 1 % | Repris de FIZZY |
| Mot de passe du portefeuille | Dans un fichier réservé à root, lu à chaque démarrage de la pool | Repris de FIZZY |
| Paiement minimum | 1 CANARY | Mon choix, modifiable |
| Confirmations avant de créditer un bloc | 110 | La chaîne interdit de dépenser une récompense avant 100 blocs |

Les valeurs reprises de FIZZY l'ont été faute d'indication contraire : à me dire si vous en voulez d'autres. Toutes se changent par une option du script.

### Le programme : `xtrapool-canary`

Le projet Canary ne fournit pas de serveur de pool. Celui-ci a été écrit pour XtraPool (Rust, 1 800 lignes tests compris, dossier `pool`, version 0.1.1). Il contrôle les parts avec le code même du projet, celui que le nœud utilise.

| Sujet | Ce qu'il fait |
| --- | --- |
| Travail | Demande au nœud le prochain bloc (`getblocktemplate`). Regarde le dernier bloc toutes les demi-secondes ; nouvelle tâche à chaque bloc, et toutes les 45 secondes |
| Parts | Contrôle rapide, puis le calcul complet refait (0,19 s de processeur par part, mesuré), autant à la fois que la machine a de processeurs |
| Difficulté des parts | Par machine : une part toutes les 20 secondes environ. Départ 32, plancher 4 |
| PPLNS | Fenêtre de 2 fois la difficulté du réseau. La récompense moins les frais est partagée au prorata des parts de la fenêtre |
| Solo | La récompense moins les frais va à celui qui a trouvé le bloc |
| Bloc | Un seul par hauteur. Crédité après 110 confirmations, s'il est toujours sur la chaîne ; sinon noté orphelin, rien n'est dû |
| Paiements | Toutes les 10 minutes, dès 1 CANARY, 400 CANARY au plus par transaction. Le portefeuille est ouvert le temps du passage, puis reverrouillé |
| Frais du réseau | Retenus sur le paiement du mineur (0,00002 à 0,0003 CANARY dans les essais). À 0 % de frais de pool, les paiements ne coûtent rien à la pool |
| Jamais deux fois | Chaque paiement est inscrit au registre avant d'être demandé au nœud. Si la réponse se perd, le journal écrit « PAYMENT TO CHECK » et cette adresse n'est plus payée tant que vous n'avez pas regardé |
| Nœud sans pair | Le nœud refuse alors de donner du travail : la pool se met en pause, déconnecte les mineurs une fois, et reprend seule. Pas de garde-fou à part comme pour FIZZY |
| Redémarrage du nœud | Son cookie change : la pool s'arrête d'elle-même et systemd la relance avec le nouveau |
| Registre | `/var/lib/canary-pool/state.json`, écrit toutes les 5 secondes au plus, à chaque bloc, à chaque paiement et à l'arrêt |
| Chiffres | `/pool/stats` et `/pool/miner/ADRESSE`, en lecture seule, pour le site |

### Installation

Copier dans le conteneur le seul fichier `install-pool.sh`, puis en `root` :

```bash
chmod +x install-pool.sh
./install-pool.sh
```

Le script porte le code de la pool à sa fin (une copie du dossier `pool`) : il n'y a pas de dossier à copier, et un dossier `pool` posé à côté n'est pas lu. Il contrôle l'empreinte de ce code avant de s'en servir ; un script coupé ou abîmé pendant la copie s'arrête avec un message.

Il demande le mot de passe du portefeuille (celui choisi avec `install-wallet.sh`), vérifie qu'il l'ouvre, puis :

| Élément | Rôle |
| --- | --- |
| `/usr/local/bin/xtrapool-canary` | La pool, compilée sur place contre le code de Canary installé (une à deux minutes), ses 9 tests passés avant l'installation |
| `/etc/canary/pool.pass` | Le mot de passe du portefeuille, root seul |
| `/etc/canary/pool.env` | Les réglages |
| `/usr/local/lib/canary/run-pool` | Le lanceur : lit le cookie du nœud et le mot de passe en root, puis passe au compte `canary-pool`. Les secrets n'apparaissent pas dans la liste des processus |
| `canary-pool.service` | La pool, sur l'adresse du conteneur : ports 3344, 3345 et 8657 (chiffres) |

Options : `--fee 1`, `--min-payout 1`, `--confirmations 110`, `--pplns-port 3344`, `--solo-port 3345` (0 pour fermer un mode), `--stats-port 8657`, `--listen ADRESSE`, `--gateway 192.168.0.38`, `--proxy-protocol` et `--no-proxy-protocol` (partie 7), `--new-password`. Une option non donnée garde la valeur en place.

Pare-feu : si `ufw` est actif, le script n'ouvre les trois ports qu'à la passerelle. S'il est inactif, il le dit et donne les commandes.

**Après une mise à jour du nœud** (`install-node.sh --ref …`), relancer `./install-pool.sh` : la pool est recompilée contre le nouveau code.

### Premier essai, depuis votre réseau

Avant d'ouvrir la pool au public, un mineur de chez vous peut s'y connecter directement. Si `ufw` est actif dans le conteneur, les ports ne sont ouverts qu'à la passerelle : le mineur attend puis échoue (« os error 10060 » sous Windows). Autoriser d'abord l'adresse du PC, `ufw allow from IP_DU_PC to any port 3344 proto tcp` (et 3345), à retirer ensuite par `ufw delete allow …` :

```
canary pool-mine --pool IP_DU_CONTENEUR:3344 --user VOTRE_ADRESSE.machine
```

Fait chez Olivier le 24/12/2026 : voir « Constaté chez Olivier ». Donner au mineur l'adresse d'un wallet personnel, pas celle du portefeuille de la pool : la pool se paierait elle-même et perdrait les frais du réseau.

### Exploitation

| Besoin | Commande, dans le conteneur |
| --- | --- |
| Suivre la pool | `journalctl -u canary-pool -f` |
| Chiffres | `curl -s http://IP_DU_CONTENEUR:8657/pool/stats` |
| Un mineur | `curl -s http://IP_DU_CONTENEUR:8657/pool/miner/ADRESSE` |
| Changer un réglage | `./install-pool.sh --fee 2` : il redémarre la pool |
| Arrêter | `systemctl stop canary-pool` : elle écrit son registre avant de s'arrêter |

À sauvegarder régulièrement : `/var/lib/canary-pool/state.json`. C'est le seul compte de ce qui est dû aux mineurs.

### Ce que cette pool ne fait pas

- Pas de port chiffré : le mineur du projet ne sait ouvrir qu'une connexion simple.
- Pas de courbes ni d'historique sur le site : les chiffres du moment seulement, comme FIZZY et Lataris (partie 7).
- Pas de limite par adresse de mineur dans la pool : toutes les connexions lui arrivent sous l'adresse de la passerelle. La limite est tenue par le relais du VPS (partie 7), qui peut aussi transmettre la vraie adresse (`--proxy-protocol`).
- La puissance par machine repart de zéro quand la pool redémarre ; les soldes et les paiements, eux, sont dans le registre.

### Essais de la pool (laboratoire, 24/12/2026)

| Essai | Résultat |
| --- | --- |
| Tests du programme (cibles, partage PPLNS, frais, paiements, registre, difficulté variable) | 9 sur 9 |
| Chaîne privée rapide, deux nœuds, le mineur officiel `canary pool-mine` : deux mineurs en PPLNS, puis un en PPLNS et un en solo | Parts acceptées, un bloc par hauteur, aucun orphelin, blocs crédités après les confirmations, paiements automatiques, portefeuille reverrouillé |
| Comptes, après 165 puis 256 blocs sur une chaîne, et 80 sur une autre | Portefeuille des mineurs égal au « payé » du registre, portefeuille de la pool égal à ce qu'elle doit et garde : **au feather près, les trois fois** |
| Chaîne privée aux réglages du réseau principal (dimension 16, difficulté 2 791), 5 minutes | 26 parts acceptées, 0 refusée, 1 bloc parmi elles ; 5 secondes de processeur pour la pool |
| Arrêt par SIGTERM, relance | Registre écrit ; soldes, blocs et paiements retrouvés |
| Mot de passe du portefeuille faux ; absent | Rien n'est payé, le dû reste dû, le journal le dit ; « payouts: OFF » |
| Second nœud arrêté (nœud sans pair) | Pause, plus aucun bloc, mineur déconnecté puis en attente ; reprise seule au retour du pair |
| Redémarrage du nœud | La pool s'arrête sur le cookie refusé ; relancée par le lanceur, elle repart |
| Parts fausses, par un relais d'essai : vecteur opposé, vecteur nul, tâche inconnue, nonce mal écrit, extranonce d'un autre, part rejouée | Toutes refusées ; déconnexion après 20 parts invalides |
| Adresse de mineur fausse, envoi sans s'identifier, ligne illisible | Refusés |
| Identifiant RPC faux, adresse de pool fausse, option inconnue | La pool refuse de démarrer, avec un message |
| `install-pool.sh` : sans portefeuille, mauvais mot de passe, installation, relances, réglages changés, valeurs refusées | Conformes |
| `install-pool.sh --proxy-protocol`, puis `--no-proxy-protocol` (version 0.1.1) | Réglage écrit, lu par le lanceur ; la pool publie `proxy_protocol` dans ses chiffres |
| Pool lancée avec `--proxy-protocol` : mineurs par le relais ; connexion directe sans la ligne | Parts et blocs comme sans elle ; connexion directe fermée sans réponse |
| `install-pool.sh` seul dans un dossier, avec un dossier `pool` vide à côté (la situation d'Olivier) | Code déballé, compilé, 9 tests sur 9, installé ; fichiers identiques à ceux du dossier `pool` ; rien ne reste dans `/tmp` |
| Script coupé avant ou dans le code de la pool ; un caractère changé dans ce code | Refusés avec un message, rien de changé |
| Lanceur | Un seul processus, sous le compte `canary-pool` ; aucun secret dans sa ligne de commande ; ce compte ne lit ni le mot de passe, ni le portefeuille, ni le cookie |
| Ports | Ouverts sur l'adresse de la machine seulement ; chiffres : 404 hors des deux adresses, 405 hors lecture |
| Unité `canary-pool.service` | `systemd-analyze verify` sans remarque |

Un défaut de livraison, vu chez Olivier : la première version du script attendait le dossier `pool` à côté de lui, et s'arrêtait sur « fichier absent » quand ce dossier était vide. Le script porte maintenant le code.

Deux défauts trouvés et corrigés pendant ces essais : la pool envoyait plusieurs blocs pour une même hauteur quand des parts arrivaient juste après un bloc ; la difficulté variable oscillait (ses pas sont limités à un facteur 2 depuis).

Non essayé pour la pool :

- Sur le réseau principal, constaté chez Olivier : démarrage par systemd, relance automatique tant que le nœud ne répond pas, redémarrage avec le nœud, pause et reprise sur nœud sans pair, premières parts. **Pas encore vu : un bloc trouvé, son crédit après 110 confirmations, un paiement.**
- Plus de deux mineurs ; plusieurs jours de marche ; un gros mineur à sa connexion.
- Un bloc réellement orphelin, une réorganisation.
- Une réponse perdue pendant un paiement : la règle est vérifiée par les tests du programme, pas par une vraie coupure.
- Un vecteur court valable qui ne serait pas celui que le calcul rend : je n'ai pas su en fabriquer un. Le refus est écrit, pas essayé.
- Une part rejouée sur une tâche encore en cours : sur la chaîne rapide chaque part est un bloc, la part rejouée y est refusée comme périmée.
- La limite de connexions par adresse de la pool elle-même (`--max-per-ip`, non utilisée : c'est le relais qui limite), un paiement au-dessus de 400 CANARY.

## 7. Le serveur de la pool (VPS) et le site

Demande d'Olivier (24/12/2026) : relais des mineurs par un petit programme Rust, avec limite par adresse. **Écrit et essayé sur le laboratoire ; rien n'est sur GitHub ni sur le VPS.**

### Le chemin d'un mineur

```
mineur --> VPS :3344 ou :3345 (xtrapool-relay, limite par adresse) --> tunnel WireGuard
       --> passerelle 192.168.0.38 --> conteneur :3344 ou :3345 (xtrapool-canary) --> 127.0.0.1:18621 (nœud)
site   --> VPS nginx /canary/stats, /canary/miner/ADRESSE --> tunnel --> conteneur :8657 (lecture seule)
```

- Les mineurs de Canary parlent en TCP simple. nginx ne les relaierait que par son proxy `stream`, écarté dans `xtrapool.conf` : c'est `xtrapool-relay` qui tient les deux ports.
- **Limite par adresse** : 64 connexions ouvertes à la fois et 120 nouvelles par minute pour une même adresse, 2 000 en tout. Ce n'est pas une limite de minage : un mineur ouvre une connexion par machine. Elle empêche un seul ordinateur d'occuper toutes les places de la pool.
- La passerelle remplace l'adresse des mineurs par la sienne : seul le VPS les voit, c'est donc lui qui compte.
- Avec `--proxy-protocol`, le relais dit à la pool la vraie adresse de chaque mineur (une ligne de texte en tête de connexion) : le journal de la pool nomme alors le mineur qu'elle déconnecte. La pool croit cette ligne sur parole : ses ports ne doivent être ouverts qu'à la passerelle (`ufw`).

### Ordre de mise en place

1. **Conteneur** : le nouveau `install-pool.sh` (0.1.1), puis `./install-pool.sh --proxy-protocol`. À partir de là, un mineur branché directement sur le conteneur est refusé : faire le premier essai depuis votre réseau avant.
2. **Passerelle** : trois lignes dans la liste `noeuds` de `/etc/nftables.conf` (`install-pool.sh` les affiche) : `IP_DU_CONTENEUR . 3344`, `. 3345`, `. 8657` ; puis `nft -c -f /etc/nftables.conf && nft -f /etc/nftables.conf`.
3. **VPS**, après la fusion sur GitHub :

```bash
cd ~/XtraPool && git pull
sudo installation/install.sh --canary-upstream IP_DU_CONTENEUR
```

| Élément sur le VPS | Détail |
| --- | --- |
| Lecture de la pool | `http://IP:8657/pool/stats` par le tunnel : la pool dit ses ports et si elle attend la ligne PROXY. Rien n'est saisi deux fois |
| `/usr/local/bin/xtrapool-relay`, compte `xtrapool-relay`, `xtrapool-relay-canary.service` | Les ports des mineurs, compilé sur place |
| `/etc/xtrapool/canary.env` | L'adresse de la pool et les options du relais : les lancements suivants n'ont plus besoin de l'option |
| `/etc/nginx/xtrapool-locations/canary.conf` | Les relais du site, en lecture seule, gardés si `nginx -t` les accepte |
| `external.json`, `/etc/xtrapool/api.json` | Canary déclarée au site, à l'API publique et à l'administration |
| `ufw` | S'il est actif : les deux ports des mineurs |
| Contrôle final | La première question d'un mineur est posée à la pool par le relais : le script dit si elle répond |

- Caddy et les autres sites ne sont pas touchés. Dans nginx, un seul fichier est écrit.
- Pool injoignable au premier passage (passerelle pas encore réglée) : rien n'est servi, l'adresse est notée ; relancer le script sans option ensuite.
- Après un changement de port ou de `--proxy-protocol` dans le conteneur : relancer `install.sh` sur le VPS, il relit la pool.
- Retrait : `sudo installation/install.sh --no-canary` (les règles `ufw` restent à retirer à la main).

### Ce que le site montre

| Page | Contenu |
| --- | --- |
| Accueil | Une ligne Canary : « PPLNS · Solo », frais, puissance de la pool et du réseau, mineurs, blocs |
| `#canary` | Huit indicateurs, une commande prête à copier par mode, les 15 derniers blocs et paiements. Un bandeau si la pool est en pause ou ses paiements arrêtés |
| « My miner » | Les machines connectées d'une adresse, ce qui est dû, en attente et payé, ses paiements |
| API publique | `/api/v1/pool/canary` : un document, les deux modes |
| Administration | Ligne du tableau de bord, page de la pool, case « affichée sur le site », les deux ports dans « Accès aux nœuds » |

Les puissances sont en **tickets par seconde**, la mesure du mineur de Canary : sa preuve de travail n'est pas un hachage.

### Essais du serveur de la pool (laboratoire, 24/12/2026)

La pool tournait sur une chaîne privée dans un espace réseau séparé, joint par son adresse comme par le tunnel ; nginx, le relais et les mineurs de l'autre côté.

| Essai | Résultat |
| --- | --- |
| Tests de `xtrapool-relay` | 10 sur 10 |
| Partie Canary de `install.sh`, jouée seule : premier passage, relance, pool sans puis avec `--proxy-protocol` | Ports et ligne PROXY lus auprès de la pool, relais réglé en conséquence, site et API servis |
| Contrôle final du script, relais réglé à l'envers de la pool | « pas de réponse de la pool par le relais » |
| Mineur officiel par le relais, PPLNS et solo, sans puis avec la ligne PROXY | Parts, blocs, crédits et paiements comme en direct ; aucun orphelin |
| Troisième connexion d'une adresse limitée à deux | Refusée, les deux premières continuent |
| `/canary/stats`, `/canary/miner/ADRESSE` par nginx ; autre adresse sous `/canary/` ; `POST` | 200 ; 404 ; 403 |
| Machine injoignable (premier passage, puis avec des valeurs d'avant) ; port déjà pris ; `--no-canary` ; six options mal écrites | Rien n'est servi et l'adresse est notée ; valeurs gardées ; rien n'est fait ; tout est retiré ; refusées |
| Pages du site dans Chrome (`ui_canary_check.py`) : accueil, `#canary`, « My miner », adresses refusées, largeur téléphone | 38 contrôles sur 38, aucune erreur de console |
| API publique : `/api/v1/pools`, `/api/v1/pool/canary` | Canary listée, document conforme ; tests de `xtrapool-api` 17 sur 17 |
| Administration : tests du programme | 126 sur 126, dont celui de Canary |
| Unité `xtrapool-relay-canary.service` | `systemd-analyze verify` sans remarque |

Non essayé :

- **Le VPS d'Olivier, le tunnel et la passerelle réels, Caddy devant nginx.**
- `install.sh` en entier (seule sa partie « pools à côté de Miningcore » et celle de l'API ont été jouées), systemd, `ufw` actif, IPv6.
- Les pages de l'administration dans un navigateur : son laboratoire n'a pas été remonté.
- Plus de deux mineurs, la limite de 2 000 connexions, une attaque réelle.
- Les autres contrôles du site (`ui_fizzy_check.py`, `ui_lataris_check.py`…) n'ont pas été relancés.

## Constaté chez Olivier (24/12/2026)

D'après les sorties qu'il a envoyées, conteneur « Canary » :

| Moment (UTC) | Constat |
| --- | --- |
| 10:13 | `install-node.sh` terminé ; service démarré par systemd, journal filtré comme prévu |
| 10:14 à 10:24 | Aucun pair. Le DNS du réseau local répondait `::` pour les deux nœuds de départ. Olivier a autorisé les deux noms dans son DNS |
| 10:27 | Premier pair, sans redémarrage du nœud ; deux pairs à 10:29 |
| 10:29 à 10:39 | 957 puis 942 blocs par tranche de cinq minutes : 3,1 blocs par seconde |
| Vers 13:02 | Nœud à jour, hauteur 24 791, 2 pairs. `difficulty_upgrade` : `"active": true`, `anchor_height` 23 919. Bloc d'origine attendu |
| Ensuite | Portefeuille du nœud créé par `install-wallet.sh` : adresse `canary1qqqw7q2w…dn5duc7ca`, solde 0, verrouillé |
| Vers 13:55 | `install-pool.sh` (première version) arrêté tout de suite : « fichier absent : /root/pool/Cargo.toml ». Rien n'a été changé sur la machine. Script refait en un seul fichier |
| 13:59:30 | Pool 0.1.0 démarrée par systemd : réseau principal, paiements activés, ports 3344, 3345 et 8657 sur 192.168.0.45 |
| 14:03:01 | Pause : le nœud n'avait plus de pair. Reprise seule 28 secondes plus tard |
| 14:47:30 | Pause : « node unreachable: Connection refused ». Le port RPC du nœud s'est fermé, le nœud a continué (hauteur 24 959 puis 25 258 à 19:56, 2 pairs). La pool est restée en pause jusqu'au redémarrage du nœud |
| Vers 19:50 | Mineur lancé depuis le PC (192.168.0.111) : délai dépassé. `ufw` actif dans le conteneur, ports ouverts à la passerelle seule ; PC autorisé ensuite |
| Peu avant 20:06 | Nœud : 552 fichiers ouverts, dont 544 connexions ; limite 1 024 |
| 20:06 | `systemctl restart canary-node` : la pool se relance toutes les 5 secondes en attendant. Le nœud a répondu après 5 min 50 s |
| 20:14 | Nouveau `install-node.sh` : limite à 65 536, `canary-node-watch.timer` actif. Le script n'attendait alors que cinq minutes et a affiché une fausse alerte ; attente portée à vingt minutes |
| 20:19:58 | Pool repartie, sans pause |
| Vers 20:24 | Premier mineur sur le réseau principal (`canary.exe pool-mine`, 31 fils, PPLNS) : travaux des hauteurs 25 280 à 25 286, 33 parts envoyées, 33 acceptées, 0 refusée. Difficulté du réseau 20,2 millions |
| 20:39 | Le nœud perd ses deux pairs en quatre secondes (hauteur 25 298). La pool se met en pause (« no peers connected ») et coupe le mineur, qui se reconnecte et attend. 77 parts acceptées, 0 refusée jusque-là. RPC du nœud toujours ouvert, 10 fichiers ouverts, surveillance sans action. DNS correct, ports des deux nœuds de départ ouverts : ils redémarraient après la fusion de 20:37:50 chez le projet |
| Vers 21:00 | Nœud mis à jour par `install-node.sh` au commit `453640b` : `asert_retune` annoncé (`activation_mtp_ms` 1798200000000, pas encore actif), à jour à la hauteur 25 303, 2 pairs. Pool recompilée par `install-pool.sh`, repartie à 21:00:08 en 0.1.1, sans pause |

Puissance estimée par la pool pour ce mineur, qui affichait lui-même 112 tickets par seconde : 167 puis 192 dans les cinq premières minutes, 102 après neuf minutes (48 parts, difficulté 1 636), 77 après quinze minutes (68 parts, difficulté 3 126). L'estimation repose sur les parts des dix dernières minutes, une trentaine pour une machine : elle varie de 20 à 30 % autour de la vraie valeur, et davantage pendant la montée de la difficulté des parts. Ces quatre lectures ne montrent pas d'erreur de sens constant. Sans effet sur le partage entre mineurs, qui compte les parts et leur difficulté.

Recoupement : à 13:05 UTC, la pool `canarypool.space` annonçait la hauteur 24 795 et une difficulté de 9 211 649. L'identifiant du dernier bloc n'a pas pu être comparé à un explorateur (leurs adresses de lecture n'ont pas répondu).

Depuis le hard fork : 872 blocs en 4 h 02, soit 17 secondes par bloc en moyenne, encore loin des 120 secondes visées ; la difficulté continue de monter (1 048 576 avant la bascule).

## Essayé, non essayé

Essayé le 24/12/2026 sur le laboratoire (Ubuntu 24.04, 2 cœurs, sans systemd), les deux scripts lancés tels quels, puis le nœud démarré à la main avec le lanceur du service :

| Essai | Résultat |
| --- | --- |
| `install-node.sh`, première fois | Comptes, Rust, code, compilation (2 min 26 s), contrôles, installation : 168 secondes en tout |
| Relance sans option | Ne recompile pas, ne réinstalle pas |
| `--seed` deux fois, relance sans option, `--no-extra-seeds` | 4 nœuds dans la liste ; liste gardée ; retour aux 2 nœuds du projet |
| Refus : option inconnue, `--seed` mal écrit, `--ref` trop court, commit inexistant, fichier du code modifié à la main | Refusés avec un message, rien de changé |
| `--ref` vers la 0.2.1, puis retour à la 0.2.2 | Recompilé (33 s, puis 15 s), contrôles réussis, programme remplacé ; le script prévient que la 0.2.1 n'a pas été relue |
| Unité `canary-node.service` | `systemd-analyze verify` sans remarque |
| Nœud démarré par le lanceur du service, sous le compte `canary` | Réseau principal, bloc d'origine attendu, règle du 24/12 connue (`difficulty_upgrade`), RPC sur 127.0.0.1 seulement, rien d'ouvert sur l'adresse de la machine |
| Fichiers du nœud | `chain.redb`, `p2p.key`, `rpc.cookie` : compte `canary` seul |
| Filtre du journal | Les lignes de démarrage, puis une ligne d'état par changement |
| Arrêt par le signal de l'unité (SIGINT) | « shutting down », nœud et filtre arrêtés en 5 secondes |
| Arrêt par SIGTERM, le signal habituel de systemd | Le programme s'arrête net, sans « shutting down » ; il redémarre ensuite normalement. D'où le signal SIGINT dans l'unité |
| `canaryctl` : `status`, `rpc`, `wallet` ; autre commande ; autre compte que root | Répondent ; refusée ; refusé |
| `install-wallet.sh` : mot de passe trop court, pas de terminal, nœud arrêté | Refusés avec un message |
| Création | 24 mots affichés, adresse `canary1…`, mot de passe contrôlé, portefeuille verrouillé, fichier en 0600, copie pour root |
| Relance | Adresse affichée, rien de changé |
| `--restore` : 23 mots, 24 mots faux, puis les bons | Refusé ; refusé par le nœud, rien d'écrit ; rebâti avec la même adresse, ancien mot de passe refusé, nouveau accepté |
| Adresse lue après redémarrage du nœud, portefeuille verrouillé | Lue |
| `canaryctl mine-start` sans portefeuille | Refusé : « create a wallet before mining » |
| RPC du nœud : 4 000 connexions coupées net, 2 000 requêtes coupées au milieu, 1 500 connexions tenues ensemble (limite 1 024) | Le RPC tient : ses connexions muettes sont fermées après 5 secondes |
| Nœud lancé avec 16 fichiers ouverts au plus, douze connexions RPC tenues ensemble | Port RPC fermé pour de bon, nœud vivant, `canaryctl status` : « Connection refused » : le symptôme d'Olivier |
| Surveillance, sur cette panne (commande `systemctl` simulée) : nœud arrêté ; RPC ouvert ; trois contrôles port fermé ; contrôles suivants sans avoir revu le port ouvert | Rien ; rien ; redémarrage demandé au troisième ; rien |
| Unités `canary-node-watch.service` et `.timer` | `systemd-analyze verify` sans remarque. Constaté chez Olivier : minuterie active, limite du nœud à 65 536 |

Un défaut trouvé et corrigé pendant ces essais : après `--restore`, le nœud ne donne une adresse que portefeuille ouvert. Le script la lit donc avant de reverrouiller.

Non essayé :

- Au laboratoire, **le réseau principal** : fait chez Olivier (ci-dessus). Restent non mesurés : la mémoire et le disque du nœud synchronisé.
- **systemd** : le démarrage et le redémarrage par `systemctl` ont été constatés chez Olivier. La surveillance n'y a pas encore eu à agir : son redémarrage du nœud n'a été essayé qu'avec une commande simulée.
- Debian. La version d'Ubuntu du conteneur d'Olivier ne m'a pas été donnée.
- Tout ce qui est sous Windows.
- La saisie au clavier du mot de passe et des 24 mots : les essais les ont donnés par variable.
- Un portefeuille qui reçoit des pièces ; le solde après `--restore` sur une chaîne qui en contient.
- `canaryctl rpc addnode`.

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `canary/install-node.sh` | Étape 2 |
| `canary/install-wallet.sh` | Étape 3 |
| `canary/install-pool.sh` | Étape 6 |
| `canary/pool/` | Le code de la pool : `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `src/*.rs`. C'est l'original ; `install-pool.sh` en porte une copie |
| `canary/labo/pack.sh` | Remet dans `install-pool.sh` la copie du dossier `pool`, après un changement du code |
| `canary/labo/` | Laboratoire de la pool : chaîne privée à deux nœuds, relais de parts fausses, rapprochement des comptes |
| `canary/xtrapool-canary-vps.patch` | Tout le lot de la partie 7, prêt pour le dépôt XtraPool : `xtrapool-relay/`, `installation/` (dont `installation/canary/`), `site-public/app.js`, `xtrapool-api/`, `xtrapool-admin/`, `outils-labo/` |
| `canary/Etude_Canary.md`, `canary/minipool_essai.py` | Étude du 24/12/2026 et mini-pool d'essai |

Rien de tout cela n'est dans le dépôt GitHub XtraPool : le lot est prêt dans une copie locale du dépôt, à déposer par une demande de fusion quand vous le direz.
