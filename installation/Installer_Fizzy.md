# Installer FIZZY (FZY) : nœud, portefeuille de la pool, pool sur XtraPool

État au 21/12/2026. Trois scripts pour la machine du nœud, et deux options du script d'installation de la pool pour le serveur. Étude préalable : `Etude_Fizzy.md`.

Choix d'Olivier (21/12/2026) :

| Sujet | Choix |
| --- | --- |
| Montage | Nœud, portefeuille et pool dans le même conteneur, chez lui. Le serveur de la pool (VPS) relaie seulement le port des mineurs. La clé du portefeuille n'est jamais sur le VPS |
| Mot de passe du portefeuille | Dans un fichier réservé à root, lu à chaque démarrage de la pool |
| Frais de pool | 1 % |
| Site | FIZZY affichée sur le site dans le même lot |

Valeurs par défaut des scripts, toutes modifiables par option : port des mineurs 3343, paiement à partir de 1 FZY, relais du conteneur sur le port 8656. Les 10 confirmations avant de créditer un bloc sont fixées par le programme de la pool.

**Tout a été essayé sur le laboratoire, sur une chaîne privée. Rien n'a été essayé sur un conteneur Proxmox, sous systemd, à travers le tunnel, ni sur le réseau principal** : voir « Essayé, non essayé ».

## Le chemin d'un mineur

```
mineur --> VPS :3343 (nginx, limite par adresse) --> tunnel WireGuard --> passerelle 192.168.0.38
       --> conteneur :8656 (nginx, relais filtrant) --> 127.0.0.1:8655 (pool) --> 127.0.0.1:8645 (nœud)
```

- La pool est le programme du projet, `fizzy_pool.py`, **sans modification**. Les mineurs lui parlent en HTTP, pas en Stratum : seul le mineur du projet FIZZY convient.
- Le nœud et la pool n'écoutent que sur 127.0.0.1. La seule porte du conteneur est le relais, qui ne laisse passer que sept adresses ; tout le reste répond 404, dont `/pool/unlock` (le mot de passe du portefeuille).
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
2. Copie les programmes FIZZY dans `/opt/fizzy/app`, au commit `7f65bb5` (étiquette `v2.1.0`), celui qui a été relu et essayé.
3. Compile les deux bibliothèques pour Linux : `libfizzyhash.so` depuis le source du projet, `libfizzyrx.so` avec RandomX v1.2.1 de tevador.
4. Contrôle, avant de démarrer quoi que ce soit : valeur de référence officielle de RandomX, hachage du bloc d'origine du réseau principal, contrôle d'intégrité du projet, puis l'auto-test du projet (59 contrôles sur une chaîne privée, une quinzaine de secondes). Un de ces contrôles, « 2.1 batch stops at a block with bad work », échoue par hasard environ une fois sur 40 (voir « Essayé, non essayé ») : quand il est le seul à échouer, le script relance l'auto-test, trois essais au plus. Tout autre échec arrête le script au premier essai.
5. Crée le compte `fizzy` et le service `fizzy-node`, qui écoute sur `127.0.0.1:8645`.

Le nœud suit la chaîne en interrogeant ses pairs : rien à ouvrir sur la box. Il ne détient aucune clé.

Contrôle de la synchronisation :

```bash
curl -s http://127.0.0.1:8645/info
curl -s http://118.82.235.248:8645/tip
```

La hauteur (`height`) de la première réponse doit rejoindre celle de la seconde, qui vient du nœud officiel. Attendre ce point avant l'étape 4.

## 3. Le portefeuille de la pool : `install-wallet.sh`

```bash
./install-wallet.sh
```

Il demande le mot de passe deux fois (8 caractères au moins), puis :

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

Options utiles : `--fee 1`, `--payout 1`, `--relay-port 8656`, `--gateway 192.168.0.38`. Une option non donnée garde la valeur déjà en place.

Ce qu'il installe :

| Élément | Rôle |
| --- | --- |
| `/etc/fizzy/pool.env` | Les réglages (frais, paiement minimum, ports) |
| `/usr/local/lib/fizzy/run-pool` | Le lanceur : il ouvre le fichier du mot de passe en root, puis passe au compte `fizzy-pool` |
| `fizzy-pool.service` | La pool, sur `127.0.0.1:8655`. Arrêtée par le signal qui lui fait écrire son registre avant de s'arrêter |
| `/etc/nginx/conf.d/fizzy-relay.conf` | Le relais, sur l'adresse du conteneur, port 8656 |

À la fin il contrôle lui-même : adresse de la pool, frais, **paiements actifs**, relais qui répond, `/pool/unlock` refusé. Il affiche ensuite les deux commandes des étapes 5 et 6 avec vos valeurs.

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
| Suivre le nœud, la pool | `journalctl -u fizzy-node -f`, `journalctl -u fizzy-pool -f` |
| État de la pool | `curl -s http://127.0.0.1:8655/pool/stats` |
| Changer les frais ou le paiement minimum | `./install-pool.sh --fee 2` : il redémarre la pool |
| Arrêter la pool | `systemctl stop fizzy-pool` : elle écrit son registre avant de s'arrêter |
| Solde du portefeuille | `curl -s http://127.0.0.1:8645/balance/ADRESSE_DE_LA_POOL` |
| Nouvelle version de FIZZY | `./install-node.sh --ref COMMIT` (40 caractères). Contrôles refaits ; s'ils échouent, les programmes d'avant sont remis. La pool est redémarrée avec les nouveaux programmes |

À sauvegarder régulièrement : `/var/lib/fizzy-pool/state/pool_state.json`. C'est le seul registre de ce qui est dû aux mineurs.

Un commit autre que `7f65bb5` n'a pas été relu. Le script le signale et ne le met en service que si tous les contrôles réussissent, mais ces contrôles ne remplacent pas une relecture.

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

Non essayé :

- **Un conteneur Proxmox, systemd lui-même** (démarrage, redémarrage automatique, arrêt par `systemctl`), `ufw` actif.
- **Le réseau principal** : la synchronisation avec le nœud officiel, un bloc, un paiement réels.
- **Le VPS, le tunnel, la passerelle**, Caddy à côté, et `install.sh` en entier avec ces options.
- **Un mineur Windows** vers cette pool.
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
| `installation/install.sh` | Étape 6 : `--fizzy-upstream`, `--fizzy-port`, `--no-fizzy` |
| `installation/nginx/fizzy-miners.conf`, `installation/nginx/locations/fizzy.conf` | Modèles du port des mineurs et des relais du site |
| `site-public/app.js` | Ligne de l'accueil, page `#fizzy`, « My miner » |
| `outils-labo/fzy_lab_up.sh`, `fzy_install_part.sh`, `fzy_api_stub.py`, `ui_fizzy_check.py` | Laboratoire |
