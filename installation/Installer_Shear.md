# Installer Shear (SHE) : nœud, portefeuille, pool, serveur de la pool

État au 26/12/2026 au soir (Shear Sentinel 11.3.1, étiquette `v11.3.1`, commit `df8a329`). **En service chez Olivier depuis le 26/12/2026 à 16:36 UTC** : voir « Constaté sur le réseau principal ». Deux scripts pour la machine du nœud, la marche à suivre pour le portefeuille sous Windows, et le côté serveur de la pool (VPS). Étude préalable : `Etude_Shear.md`.

Demande d'Olivier (26/12/2026) : tous les scripts, frais de pool de 0,5 %.

| Partie | État |
| --- | --- |
| Nœud | Script `install-node.sh`, essayé sur le laboratoire |
| Portefeuille | **Aucun script : le nœud n'a pas de portefeuille.** Marche à suivre pour Continuum sous Windows, **non essayée** |
| Pool | Script `install-pool.sh` (serveur de pool du projet Shear, frais 0,5 %, relais local), essayé sur le laboratoire |
| Serveur de la pool (VPS) et site | Option `--shear-upstream` de `install.sh`, relais des mineurs, pages du site, API publique, administration : fusionnés (demande n° 43) et installés sur le VPS le 26/12/2026 |

Les essais des scripts ont été faits sur le laboratoire, sans systemd, sur une chaîne privée. La première installation réelle (conteneur « Shear », 192.168.0.47) a montré trois défauts de ces scripts, corrigés le soir même : mémoire sous-estimée, limite de mémoire de la pool trop basse, pool lancée avant la fin du nœud.

## Constaté sur le réseau principal (26/12/2026, chez Olivier)

Conteneur Proxmox « Shear », d'abord 2 Go de mémoire, puis 6 Go, puis 12 Go avec 2 Go de swap. Chaîne à la hauteur 5 900 environ.

| Mesure | Valeur |
| --- | --- |
| Première synchronisation du nœud | 48 blocs par minute au début, 38 ensuite |
| Mémoire du nœud | **Pic à 5,4 Go** pendant sa synchronisation, 2,2 Go en marche |
| Avec 2 Go dans le conteneur | Le noyau a tué le nœud 7 fois (« oom-kill ») ; il tournait en rond au bloc 4 043. systemd l'a relancé à chaque fois |
| Reprise de la chaîne par la pool, à chaque démarrage | **4 h 18** (12:18 → 16:36 UTC), dont plus de 2 heures freinées par la limite de mémoire d'alors ; 4 h 28 de processeur. Une fois libre : 8 blocs par minute sur les blocs récents, 9 secondes de calcul par bloc |
| Mémoire de la pool | **Pic à 5,0 Go** pendant la reprise, 3,1 Go en marche. Elle monte et redescend de plus d'un gigaoctet à chaque lot de blocs |
| Pool pendant sa reprise | Répond « pool_syncing » aux mineurs, et ne répond à ses chiffres qu'entre deux lots de blocs |
| Limite `MemoryHigh` à 1 Go (ancien script) | Le noyau a freiné la pool 1 576 196 fois : elle n'avançait presque plus. Relevée à chaud par `systemctl set-property`, sans redémarrage |
| Pool lancée devant un nœud encore en synchronisation | Restée au bloc 80 pendant 1 h 43, le nœud étant au bloc 4 000. Cause non établie (la mémoire manquait aussi à ce moment-là) |
| Mineur `shear-k` de Windows par `xtrapool.net:3346` | « the pool takes 0.5% of each share you find », 276 H/s. Première part : pas encore rapportée |
| systemd | Les trois unités démarrent et tiennent ; le nœud repart de son disque en 15 secondes |

Conséquences :

- **12 Go de mémoire pour le conteneur**, et un peu de swap.
- **Un redémarrage de la pool coûte des heures sans travail pour les mineurs**, et cette durée grandira avec la chaîne. Olivier a écarté le 26/12/2026 les deux moyens de l'éviter : une copie de la chaîne sur disque pour la pool (espace disque limité), et une modification du code de Shear pour qu'elle lise les fichiers du nœud (non engagée).
- Le site affiche « syncing its chain » pendant la reprise, et non « offline ».

Choix pris par défaut, à me dire s'ils ne conviennent pas :

| Sujet | Valeur | Pourquoi |
| --- | --- | --- |
| Montage | « Comme Canary » : nœud et pool dans le même conteneur, le VPS ne fait que relayer | Le projet demande que la pool tourne sur la machine de son nœud |
| Port des mineurs | 3346, sans chiffrement | Le suivant de la série. Le mineur de Shear vérifie le certificat : un certificat privé ne passe pas |
| Annonce de l'adresse du nœud | Non | Le nœud appelle les autres ; ton adresse n'est pas diffusée comme celle d'un nœud qui écoute |

## 0. Fiche à remplir

| Valeur | Défaut | La tienne |
| --- | --- | --- |
| Nom et adresse fixe du conteneur | — | |
| Adresse de ton PC (pour le portefeuille et un premier mineur) | — | |
| Étiquette de minage du portefeuille (`shc1…`, 87 caractères) | — | |
| Port des mineurs | 3346 | |

## 1. Le conteneur

| Réglage | Valeur |
| --- | --- |
| Modèle | **Ubuntu 24.04 ou plus récent** (ou Debian 13). Le pack de Shear demande glibc 2.39 : Ubuntu 22.04 et Debian 12 sont refusés |
| Type | Non privilégié. Si un service s'arrête sur « status=226/NAMESPACE », cocher l'option « nesting » du conteneur |
| Processeur, mémoire, disque | 2 cœurs, **12 Go de mémoire et 2 Go de swap** (mesuré le 26/12/2026 : pics à 5,4 Go pour le nœud et 5,0 Go pour la pool ; `install-pool.sh` refuse sous 8 Go). Disque : non mesuré |
| Réseau | Adresse fixe. Aucun port à ouvrir sur la box |
| Horloge | Celle de l'hôte Proxmox : elle doit être juste. Le nœud refuse un bloc en avance de plus de 15 s sur sa propre horloge. `install-node.sh` la compare à celle de github.com |
| Démarrage | Au démarrage de l'hôte |

Les scripts sont dans ton dossier `shear`. Les copier dans le conteneur, puis, en `root` :

```bash
chmod +x install-node.sh install-pool.sh
```

## 2. Le nœud : `install-node.sh`

```bash
./install-node.sh
```

Ce qu'il fait, dans l'ordre :

1. Installe les paquets (`curl`, `tar`…) et contrôle glibc et le processeur (x86_64).
2. Télécharge le pack publié par le projet, `shear-sentinel-11.3.1-linux-x64.tar.gz` (50 Mo), et contrôle son empreinte SHA-256 contre celle inscrite dans le script (`ef804437…f44b2d`, lue dans le `SHA256SUMS.txt` de la version le 26/12/2026). Une empreinte différente : rien n'est installé.
3. Demande au programme sa version avant de l'installer.
4. Installe le pack dans `/opt/shear-sentinel` (le précédent est gardé à côté), crée le compte `shear`, la chaîne ira dans `/var/lib/shear`.
5. Écrit les réglages du nœud dans `/etc/shear/sentinel.json` et les fait relire par le nœud lui-même ; un fichier qu'il refuse n'est pas gardé.
6. Installe l'unité du projet, `shear-sentinel.service`, complétée pour qu'elle lise ces réglages et relance le nœud après une panne (l'unité du projet le laisse arrêté).
7. Installe la commande `shearctl`, compare l'horloge, démarre le nœud.

Rien n'est compilé : le pack porte son propre Node.js (24.22.2) et ne télécharge rien au démarrage. Les 61 fichiers de texte du pack ont été comparés au code de l'étiquette `v11.3.1` : identiques.

Ports du nœud :

| Port | Rôle | Par défaut |
| --- | --- | --- |
| 30303 | Les autres nœuds | Toutes les adresses du conteneur ; rien à ouvrir depuis Internet, le nœud appelle les autres |
| 44044 | Les portefeuilles | 127.0.0.1 seulement |
| 30505 | Un mineur (`shear-k --node`) | 127.0.0.1 seulement |

Le nœud n'a ni RPC ni portefeuille.

### Contrôle de la synchronisation

```bash
shearctl status
shearctl log
```

- Le nœud écrit une ligne par minute : `height N, peers N, waiting transactions N`.
- `peers` doit dépasser 0. La hauteur doit rejoindre celle de l'explorateur du projet, `https://explorer.shear.digital`.
- Durée de la première synchronisation : 40 à 50 blocs par minute mesurés le 26/12/2026, soit environ 2 heures pour 5 900 blocs (calcul : chez Olivier elle a été interrompue par le manque de mémoire).

### Options

| Option | Effet |
| --- | --- |
| `--wallet-listen ADRESSE` avec `--allow IP` | Sert les portefeuilles sur l'adresse du conteneur (port 44044), pour la machine nommée seulement (étape 3) |
| `--miner-listen ADRESSE` avec `--allow IP` | Laisse un mineur d'une autre machine miner sur ce nœud (port 30505) (étape 4) |
| `--no-wallet-listen`, `--no-miner-listen`, `--no-allow` | Retour à 127.0.0.1 seulement |
| `--peer HÔTE:PORT` | Un nœud toujours appelé (répétable) ; `--no-peers` les oublie |
| `--seed HÔTE:PORT` | Un nœud de départ en plus (répétable) ; `--no-extra-seeds` les oublie |
| `--announce`, `--no-announce` | Faire connaître ou non l'adresse du nœud aux autres |
| `--pack FICHIER` | Un pack déjà téléchargé ; son empreinte est contrôlée quand même |
| `--version V --sha256 EMPREINTE` | Une autre version ; le script prévient qu'elle n'a pas été lue |

Relancé sans option, le script garde tout ce qui est en place et ne redémarre pas le nœud si rien n'a changé. Les ports 44044 et 30505 ne demandent aucun identifiant : ils ne s'ouvrent qu'avec `--allow`, et `ufw` doit être actif dans le conteneur pour que la limite tienne (le script le dit).

### Nœud sans pair

Le projet n'a **qu'un seul nœud de départ** : `pool.shear.digital` (62.83.53.101). D'abord le DNS, comme pour Canary :

```bash
getent ahostsv4 pool.shear.digital
```

Une réponse `0.0.0.0` vient de ton filtre DNS : y autoriser ce nom. Le nœud appelle d'abord l'adresse en chiffres, puis le nom. Depuis la 11.3.1, il retient les nœuds qu'il a rencontrés (`peers.json`) et les rappelle sans le nœud de départ. Si le nœud de départ ne répond pas à un nœud neuf, il faut l'adresse d'un autre nœud : `./install-node.sh --seed HÔTE:30303`. Je n'en connais pas d'autre.

### Mise à jour

Ce projet change vite (quatre versions en cinq jours, du 21 au 25/12/2026). Pour une nouvelle version : me donner le lien, je la relis et je mets les scripts à jour. La pool et le nœud doivent être de la même version : `install-pool.sh` le contrôle et refuse sinon.

## 3. Le portefeuille : Continuum, sur ton PC

**Non essayé** (pas de Windows au laboratoire, et le portefeuille est une application graphique). Ce qui suit vient du README du projet, de son code et du message de son auteur sur Bitcointalk (25/12/2026).

Le nœud ne détient aucune clé. Le portefeuille sert à trois choses : miner (son étiquette de minage), réclamer ce que tu as miné, et **réclamer les frais de la pool**.

1. Page des versions : `https://github.com/r45ku1/SHEAR/releases`. Fichier `shear-wallet-11.3-windows.zip` (Windows 10 ou plus, 64 bits).
2. Contrôler l'empreinte : `certutil -hashfile shear-wallet-11.3-windows.zip SHA256` doit donner `027e3606b617ebb91d679999219d61c098fa3e5244e01613d60086decd25a9f9` (valeur du `SHA256SUMS.txt` de la version, lue le 26/12/2026).
3. Créer le portefeuille, puis, dans l'onglet « Closure », exporter la sauvegarde (bouton « Export shewall.bin »). **Il n'y a pas de phrase de secours** : ce fichier et son mot de passe sont la seule sauvegarde. Les ranger hors du PC.
4. Onglet « Flux » : l'étiquette de minage, `shc1…`, 87 caractères. Elle est publique : elle ne dépense rien. C'est elle que `install-pool.sh` demande.

Pour que le portefeuille lise **ton** nœud plutôt que ceux du projet (un nœud qui n'est pas le tien voit ton adresse IP et tes envois) :

```bash
./install-node.sh --wallet-listen IP_DU_CONTENEUR --allow IP_DU_PC
```

puis, dans Continuum, onglet « Closure », partie « Node connection », champ « Own node » : `IP_DU_CONTENEUR:44044`.

## 4. Miner sur son nœud, sans pool (facultatif)

Pour suivre le réseau avant d'ouvrir la pool. Mineur : `ShearK-Miner-11.2.0-win-x64.zip` sur la même page (empreinte `75ad3022857a90c6cd0b5c46e350b4524a47b436c7def83e1549766fceca7217`).

```bash
./install-node.sh --miner-listen IP_DU_CONTENEUR --allow IP_DU_PC
```

Sur le PC, dans le dossier du mineur :

```
shear-k.cmd --claim-key shc1… --node IP_DU_CONTENEUR:30505
```

Le mineur garde le secret de chaque part dans `%LOCALAPPDATA%\Shear\shear-mainnet-q1\sheark-shares.jsonl`. **Ce fichier ne se supprime pas et ne se montre à personne** : sans lui, les parts ne peuvent plus être réclamées. Pour réclamer : Continuum, « Flux », « Import mined shares », choisir ce fichier, puis « Claim ».

À la difficulté lue le 26/12/2026, la part la plus petite demande 65 536 hachages en moyenne.

## 5. La pool : `install-pool.sh`

```bash
./install-pool.sh --fee-tag shc1…
```

`shc1…` est l'étiquette de minage de ton portefeuille (étape 3). Sans portefeuille encore, un premier essai est possible sans frais : `./install-pool.sh --fee 0`.

**Attendre que le nœud ait rejoint le réseau avant de s'occuper de la pool.** Le script peut être lancé avant : la pool attend alors d'elle-même que le nœud suive le réseau (au moins un pair, et pas plus de 6 blocs pris sur ses trois dernières lignes d'état), puis démarre. Elle reprend ensuite toute la chaîne à son tour, pendant des heures, avant de donner du travail. `shearctl status` dit où elle en est.

| Sujet | Valeur | D'où elle vient |
| --- | --- | --- |
| Frais de pool | 0,5 % | Ta décision du 26/12/2026 |
| Modes | Un seul port : ni solo ni PPLNS | Le partage est fait par la chaîne, pour tout le réseau |
| Paiements | Aucun | La pool ne détient aucun fonds : chaque mineur réclame lui-même |
| Port des mineurs | 3346 | Le suivant de la série |
| Port des chiffres | 8658 | Mon choix |

Ce qu'il fait, dans l'ordre :

1. Contrôle sa propre intégrité (il porte à sa fin le code du relais local, avec son empreinte) : un script coupé pendant la copie s'arrête avec un message.
2. Copie le code de Shear à l'étiquette `v11.3.1` et contrôle que c'est bien le commit `df8a329…`, celui qui a été lu.
3. Contrôle que les 61 fichiers du pack du nœud sont identiques dans ce code : la pool et le nœud sont le même programme. Une différence : rien n'est installé.
4. Reprend les modules compilés du pack du nœud. Rien n'est compilé.
5. Convertit l'étiquette `shc1…` avec le code même du nœud, qui refuse une étiquette mal recopiée.
6. Installe deux services, sous deux comptes sans droits :

| Élément | Rôle |
| --- | --- |
| `/opt/shear-pool/src` | Le code de la pool |
| `shear-pool.service` (compte `shear-pool`) | La pool du projet : mineurs sur 127.0.0.1:3333, chiffres sur 127.0.0.1:8088. Le programme ne permet pas d'autre adresse |
| `shear-front.service` (compte `shear-front`) | Le relais local, écrit pour XtraPool (280 lignes) : présente à la passerelle le port des mineurs (3346) et les chiffres en lecture seule (8658). Il ne lit rien de ce que disent les mineurs et ne détient aucun secret |
| `/etc/shear/pool.env`, `/etc/shear/front.env` | Les réglages. Aucun secret : l'étiquette des frais est publique |
| `/var/lib/shear-pool/fees/pool-fee-shares.ndjson` | **Les secrets des frais** (voir plus bas) |

7. Si `ufw` est actif, n'ouvre les deux ports qu'à la passerelle (et aux machines données par `--allow`). S'il est inactif, il le dit et donne les commandes.
8. Démarre, attend la pool, lit ses chiffres par le relais local et lui envoie la première ligne d'un mineur.

Options : `--fee 0|0.5|1|1.5|2`, `--fee-tag`, `--port`, `--stats-port`, `--listen ADRESSE`, `--gateway 192.168.0.38`, `--allow IP`, `--no-allow`, `--max-connections 2000`, `--memory-max 8192`, `--no-restart`. Une option non donnée garde la valeur en place.

**Relancer le script ne redémarre plus la pool si rien n'a changé pour elle** (son unité, ses réglages, son code). Si quelque chose a changé, il prévient qu'elle redémarre. `--no-restart` écrit tout et laisse la pool en marche : le changement vaudra à son prochain démarrage. Le relais local, lui, est toujours relancé : les mineurs se reconnectent seuls.

### Premier essai, depuis ton réseau

```bash
./install-pool.sh --allow IP_DU_PC
```

puis, sur le PC :

```
shear-k.cmd --claim-key shc1… --pool IP_DU_CONTENEUR:3346 --worker pc-maison --max-fee 0.5
```

Le mineur annonce « the pool takes 0.5% of each share you find ». Le nom donné par `--worker` (lettres, chiffres, `_` et `-`, 32 au plus) est tout ce que la pool sait du mineur.

### Les frais : comment ils te reviennent

La pool ne prélève rien elle-même. Chaque part minée chez toi porte le taux de 0,5 % et un engagement pour ta clé ; la chaîne retient ces 0,5 % sur le crédit de la part. Pour les toucher, ton portefeuille a besoin du secret de chaque part, que la pool écrit dans `pool-fee-shares.ndjson`.

```bash
shearctl fees            # combien de parts, où est le fichier
shearctl fees export     # une copie pour root : /root/shear-fees/pool-fee-shares.ndjson
```

Copier ce fichier vers le PC (WinSCP, `scp`), puis Continuum, « Flux », « Import mined shares », « Claim ». Le code de la pool écrit ce fichier au format des parts d'un mineur, pour cet usage ; **l'import lui-même n'a pas été essayé**.

- **Ce fichier se garde comme un portefeuille** : une ligne perdue, les frais de cette part ne sont à personne. Le sauvegarder régulièrement.
- Il n'est lisible que par le compte `shear-pool` et par root.
- Je ne sais pas si le portefeuille accepte de réimporter un fichier dont il connaît déjà le début : à voir au premier essai.

### Exploitation

| Besoin | Commande, dans le conteneur |
| --- | --- |
| État du nœud et de la pool | `shearctl status` |
| Journaux, suivis en continu | `shearctl log`, `shearctl log pool`, `shearctl log front` |
| Les 40 dernières lignes d'un journal | `shearctl log pool 40` |
| État de la pool vu par le site | `curl -s http://IP_DU_CONTENEUR:8658/pool/stats` : `state` vaut `ready`, `syncing` (avec `sync_height`) ou `down` |
| Chiffres | `curl -s http://IP_DU_CONTENEUR:8658/pool/stats` |
| Une machine | `curl -s http://IP_DU_CONTENEUR:8658/pool/miner/NOM` |
| Changer un réglage | `./install-pool.sh --fee 1` : il redémarre la pool, qui reprend toute la chaîne (des heures) |

### Ce que cette pool ne fait pas

- **Pas de paiement, pas de solde par mineur.** Si un mineur perd son fichier de parts, personne ne peut l'aider.
- Pas de port chiffré.
- Pas d'historique : les chiffres sont en mémoire et repartent de zéro à chaque redémarrage de la pool.
- **À chaque démarrage, la pool reprend toute la chaîne auprès du nœud** et répond « pool_syncing » en attendant : 4 h 18 le 26/12/2026 (voir « Constaté »). Le code de Shear garde cette chaîne en mémoire seulement, sans réglage pour qu'il en soit autrement. Ne redémarrer la pool, le conteneur ou l'hôte que par nécessité.
- La pool est plafonnée à 8 192 Mo de mémoire (pic mesuré : 5,0 Go), sans seuil de ralentissement. Si systemd l'arrête pour cela (`shearctl log pool 40`) : `./install-pool.sh --memory-max 12288`, avec la mémoire du conteneur en rapport.
- La pool ne démarre qu'une fois son nœud à jour. Limite de ce contrôle : il ne connaît pas la hauteur du réseau. Un nœud qui n'avance plus, avec un pair, est pris pour un nœud à jour.
- **Pas de garde-fou « nœud seul »** comme pour FIZZY : le nœud ne publie son nombre de pairs que dans son journal. La pool ne donne du travail que tant qu'elle est au niveau de son nœud, mais un nœud isolé du réseau continuerait à faire miner sur sa propre chaîne. À surveiller par `shearctl status` ; je peux écrire une surveillance du journal si tu la veux.
- La puissance affichée vient des parts des dix dernières minutes ; une machine en envoie environ une par heure. Sur une petite pool, ce chiffre varie beaucoup.
- **Blocs affichés : seulement ceux que la chaîne a gardés** (demande d'Olivier du 27/12/2026). Le compteur de la pool compte toute part qui valait un bloc à son arrivée, même si le bloc d'un autre mineur l'a devancée : le 27/12/2026 il disait 2 pour un seul bloc gardé (le 6 947). Le relais local (0.3.0) remplace donc ce chiffre par le nombre de blocs gardés, qu'il tient lui-même à partir de la liste des dix derniers blocs de la pool, et qu'il garde dans `/var/lib/shear-front/kept-blocks.json` ; le compteur d'origine reste lisible sous `blocksFound`. Un bloc compte dès qu'il est dans la liste et pour de bon une fois confirmé. Limites : le compte repart de zéro avec la pool, comme tous ses chiffres ; le nombre de blocs par machine (« My miner ») reste celui de la pool ; une pool qui trouverait plus de dix blocs en un quart d'heure serait sous-comptée (vu au laboratoire, à un bloc toutes les 5 secondes).

### Mettre à jour une installation faite avant le 26/12/2026 au soir

Même marche pour toute mise à jour des scripts (dernière : 27/12/2026, relais local 0.3.0). Dans le conteneur, avec les nouveaux scripts, sans arrêter la pool :

```bash
./install-node.sh
./install-pool.sh --no-restart
systemctl show shear-pool -p MemoryHigh -p MemoryMax
```

- `install-node.sh` ne redémarre pas le nœud si rien n'a changé pour lui ; il réécrit `shearctl`.
- `install-pool.sh --no-restart` écrit la nouvelle unité de la pool et relance le relais local (les mineurs se reconnectent seuls). La pool continue. Il retire les limites posées à la main par `systemctl set-property` : celles de l'unité valent alors (`MemoryHigh=infinity`, `MemoryMax` 8 192 Mo).
- Puis le VPS, comme d'habitude (`git pull`, `install.sh` sans option).

## 6. La passerelle

Deux lignes dans la liste `noeuds` de `/etc/nftables.conf` (`install-pool.sh` les affiche avec ton adresse) :

```
    IP_DU_CONTENEUR . 3346,      # Shear : mineurs
    IP_DU_CONTENEUR . 8658,      # Shear : chiffres
```

puis `nft -c -f /etc/nftables.conf && nft -f /etc/nftables.conf`. Attention à la virgule de l'ancienne dernière ligne.

## 7. Le serveur de la pool (VPS) et le site

**Fusionné sur GitHub (demande n° 43) et installé sur le VPS d'Olivier le 26/12/2026.**

```
mineur --> VPS :3346 (xtrapool-relay, limite par adresse) --> tunnel WireGuard
       --> passerelle 192.168.0.38 --> conteneur :3346 (relais local) --> 127.0.0.1:3333 (pool) --> 127.0.0.1:30303 (nœud)
site   --> VPS nginx /shear/stats, /shear/miner/NOM --> tunnel --> conteneur :8658 (lecture seule)
```

Sur le VPS :

```bash
cd ~/XtraPool && git pull
sudo installation/install.sh --shear-upstream IP_DU_CONTENEUR
```

| Élément sur le VPS | Détail |
| --- | --- |
| Lecture de la pool | `http://IP:8658/pool/stats` par le tunnel : le relais local dit son port, ses frais, son réseau. Rien n'est saisi deux fois |
| `xtrapool-relay-shear.service` | Le port des mineurs, par `xtrapool-relay` (déjà installé pour Canary). 64 connexions ouvertes et 256 nouvelles par minute pour une même adresse |
| `/etc/xtrapool/shear.env` | L'adresse de la pool et les options du relais : les lancements suivants n'ont plus besoin de l'option |
| `/etc/nginx/xtrapool-locations/shear.conf` | Les relais du site, en lecture seule, gardés si `nginx -t` les accepte |
| `external.json`, `/etc/xtrapool/api.json` | Shear déclarée au site, à l'API publique et à l'administration |
| `ufw` | S'il est actif : le port 3346 |
| Contrôle final | La première ligne d'un mineur est envoyée à la pool par le relais : le script dit si elle donne du travail. La pool compte ce contrôle comme une machine nommée `xtrapool-check` |

- Caddy et les autres sites ne sont pas touchés. Dans nginx, un seul fichier est écrit. Canary, FIZZY et Lataris ne sont pas modifiés.
- Pool injoignable au premier passage : rien n'est servi, l'adresse est notée ; relancer le script sans option ensuite.
- Retrait : `sudo installation/install.sh --no-shear` (la règle `ufw` reste à retirer à la main).

Limite par adresse : le mineur de Shear demande chaque travail sur une connexion neuve, au moins une fois par minute, et ferme la précédente ensuite. Une soixantaine de machines derrière une même adresse Internet tiennent dans ces limites. Au-delà : `--shear-max-per-address N`.

### Ce que le site montre

| Page | Contenu |
| --- | --- |
| Accueil | Une ligne Shear : « Shared », frais, puissance de la pool et du réseau, machines, blocs |
| `#shear` | Sept indicateurs, la commande du mineur prête à copier (étiquette de minage et nom de machine), ce qu'un mineur doit savoir (pas de paiement, garder le fichier de parts, où réclamer), les 10 derniers blocs |
| « My miner » | Par **nom de machine**, pas par adresse : puissance, parts, blocs, première et dernière vue |
| API publique | `/api/v1/pool/she` : un document, `payout_scheme` « DINS », `custody` faux, pas de paiement minimum |
| Administration | Ligne du tableau de bord, page de la pool (pool, réseau, paiements : « aucun »), case « affichée sur le site », le port dans « Accès aux nœuds » |

## Essais (laboratoire, 26/12/2026)

Ubuntu 24.04, 2 cœurs, sans systemd. Chaîne privée `regtest`. Les scripts lancés tels quels ; les services démarrés à la main avec les commandes mêmes de leurs unités.

### Machine du nœud

| Essai | Résultat |
| --- | --- |
| `install-node.sh`, première fois, avec le vrai téléchargement du pack | Empreinte conforme, version demandée au programme, installé, réglages acceptés par le nœud |
| Relance sans option | « déjà en place », rien de réinstallé, réglages gardés |
| `--wallet-listen`, `--miner-listen`, `--allow`, `--peer`, `--seed`, `--announce`, puis leur contraire | Écrits dans `sentinel.json`, acceptés et relus par le nœud (`shearctl config`) ; retour à l'état de départ |
| Refus : `--wallet-listen 0.0.0.0`, port ouvert sans `--allow`, `--peer` mal écrit, `--version` sans `--sha256`, pack dont l'empreinte diffère | Refusés avec un message, rien de changé |
| Horloge | Écart lu contre nodejs.org (github.com ne répond pas à cette question depuis le laboratoire) : 0 s |
| Nœud démarré par la commande de l'unité, sous le compte `shear` | Démarre ; ses trois ports sur 127.0.0.1 |
| `shearctl status`, `config`, `tag`, `fees`, `fees export` | Répondent ; une étiquette fausse est refusée |
| `install-pool.sh` sans étiquette ; étiquette fausse ; taux 0,7 ; port 3333 ; adresse qui n'est pas celle de la machine | Refusés avec un message, rien d'installé |
| Script coupé ; un caractère changé dans le code du relais local | Refusés : « incomplet », « abîmé » |
| `install-pool.sh --fee-tag shc1…` | Code copié à l'étiquette, commit conforme, 61 fichiers identiques à ceux du pack, deux comptes, réglages à 0,5 % |
| Pool et relais local démarrés par les commandes de leurs unités | La pool écoute, se met au niveau du nœud ; contrôle de fin : « la pool donne du travail par le front » |
| Mineur du pack (`shear-k`) par le relais local, `--max-fee 0.5` | « the pool takes 0.5% of each share you find » ; parts acceptées, blocs trouvés, la hauteur du nœud suit |
| Fichier des frais | Une ligne par part acceptée, en 0600, compte `shear-pool` ; `shearctl fees export` en fait une copie en 0600 pour root |
| Port de la pool elle-même (8088) depuis une autre adresse | Injoignable : seul le relais local répond |
| Pool arrêtée, relais local laissé | Le relais répond `"up": false` ; le mineur attend et reprend seul au retour de la pool |
| Tests du relais local (`front/test.mjs`) : réglages refusés, aller-retour des octets, limite de connexions, pool absente, les deux adresses de lecture, 404 et 405 | 6 sur 6, avec le Node.js du pack (24.22.2) et avec Node.js 22 |
| Unités `shear-sentinel` (avec son complément), `shear-pool`, `shear-front` | `systemd-analyze verify` sans remarque |

### Serveur de la pool

La pool tournait dans un espace réseau séparé (10.99.0.2), joint par son adresse comme par le tunnel ; nginx, le relais et le mineur de l'autre côté (`outils-labo/shear_lab_up.sh`).

| Essai | Résultat |
| --- | --- |
| Partie Shear de `install.sh`, jouée seule : premier passage, relances | Port, frais et réseau lus auprès de la pool ; relais réglé ; site et API servis |
| Mineur du pack par `xtrapool-relay`, puis le relais local, jusqu'à la pool | Parts acceptées, blocs trouvés |
| Contrôle final du script | « la pool donne du travail à un mineur par le relais » |
| `/shear/stats`, `/shear/miner/NOM` par nginx ; nom inconnu ; nom mal formé ; `POST` | 200 ; 404 ; 404 ; 403 |
| Pool arrêtée | Le script le dit : le relais local répond, pas la pool |
| Machine injoignable au premier passage ; `--no-shear` ; cinq options mal écrites | Rien n'est servi ; tout est retiré (404 ensuite) ; refusées |
| Pages du site dans Chrome (`outils-labo/ui_shear_check.py`) : accueil, `#shear`, « My miner » par nom de machine, saisies refusées, largeur téléphone | 37 contrôles sur 37 ; captures regardées |
| API publique : `/api/v1/pools`, `/api/v1/pool/she` | Shear listée, document conforme ; tests de `xtrapool-api` 18 sur 18 |
| Administration : tests du programme | 128 réussis, dont celui de Shear |
| Unité `xtrapool-relay-shear.service` | `systemd-analyze verify` sans remarque |

Corrections du 26/12/2026 au soir, sur le laboratoire : tests du relais local 8 sur 8 (états `ready`, `syncing`, `down`) ; le relais lu devant une vraie pool en reprise, à jour, figée puis arrêtée ; `install.sh` devant une pool en reprise (« la pool reprend sa chaîne… bloc 4864 ») ; le site dans Chrome, pool en reprise (`outils-labo/ui_shear_sync_check.py`, 18 contrôles sur 18, captures regardées) puis pool en marche avec un mineur (`ui_shear_check.py`, 37 sur 37) ; script d'attente du nœud sur six cas ; tests de l'administration 128 réussis.

Une première version affichait « Shared by the chain » sur l'accueil : la ligne débordait de 7 points à 1 180 points de large. Raccourci en « Shared ».

## Non essayé

- Sur le réseau principal : une part acceptée et un bloc trouvé par la pool (pas encore rapportés) ; la place prise sur le disque ; plus d'un mineur.
- Les corrections du 26/12/2026 au soir n'ont tourné que sur le laboratoire : la pool qui attend son nœud sous systemd (le script d'attente a été essayé sur des lignes de journal fabriquées, l'unité contrôlée par `systemd-analyze verify`), le script qui ne redémarre pas une pool inchangée, `--no-restart`, `shearctl log N`.
- `ufw` actif dans le conteneur, Debian.
- **Continuum et Windows** : création du portefeuille, lecture de ton nœud, import des parts, réclamation des gains, **réclamation des frais de la pool**.
- Que l'étiquette de minage reste utilisable si le portefeuille en change un jour.
- Sur le VPS : `install.sh` en entier, tunnel, passerelle et Caddy ont servi le 26/12/2026 chez Olivier pour la demande n° 43 ; l'affichage « syncing its chain » n'y a pas encore tourné.
- Les pages de l'administration dans un navigateur : seuls les tests du programme ont été lancés.
- Les autres contrôles du site (`ui_canary_check.py`, `ui_fizzy_check.py`…) n'ont pas été relancés ; la page « My miner » a été vérifiée pour Shear et pour une pool de Miningcore.
- Plus d'un mineur à la fois ; plusieurs jours de marche ; la limite de 2 000 connexions.
- Une mise à jour du pack par `install-node.sh` alors que le nœud tourne sous systemd.

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `shear/install-node.sh` | Étape 2 |
| `shear/install-pool.sh` | Étape 5. Porte à sa fin une copie de `front/xtrapool-shear-front.mjs` |
| `shear/front/xtrapool-shear-front.mjs`, `shear/front/test.mjs` | Le relais local et ses tests : c'est l'original |
| `shear/labo/install-pool.head.sh`, `shear/labo/pack.sh` | Le corps de `install-pool.sh`, et ce qui le rassemble avec le relais local après un changement |
| `shear/Etude_Shear.md`, `shear/Installer_Shear.md` | L'étude et ce guide |

Dans le dépôt GitHub XtraPool (demande n° 43, fusionnée le 26/12/2026) : les scripts sous `installation/shear/`, ce guide sous `installation/Installer_Shear.md`, et le côté serveur (`installation/install.sh`, `installation/nginx/locations/shear.conf`, `installation/systemd/xtrapool-relay-shear.service`, `site-public/app.js`, `xtrapool-api/`, `xtrapool-admin/`, `outils-labo/`).
