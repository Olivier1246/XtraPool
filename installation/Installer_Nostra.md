# Nostra (N) : installer le nœud sur Linux et le mineur sur Windows

État au 27/12/2026, vers 22:30 UTC. Scripts écrits à la demande d'Olivier (« nœud sur Linux et mineur sur Windows »). **Rien n'a été installé chez toi, ni sur le VPS.** L'étude du projet est dans `Etude_Nostra.md`.

Les scripts n'ajoutent rien à Nostra : ils enchaînent les commandes officielles (`install.sh`, `install.ps1`, `nostra node`, `nostra mine`, `nostra update`) et contrôlent le résultat. Ce qui a été essayé et ce qui ne l'a pas été est en fin de document.

## Les fichiers

| Fichier | Où le lancer | Rôle |
| --- | --- | --- |
| `linux/install-node.sh` | Conteneur ou VM, en root | Installe le nœud et son service systemd. Peut être relancé |
| `linux/check-node.sh` | Idem | État du nœud ; ne change rien |
| `linux/update-node.sh` | Idem | Met le nœud à jour, redémarre le service si la version a changé |
| `windows/install-miner.cmd` | PC Windows, double-clic | Lance `install-miner.ps1` |
| `windows/install-miner.ps1` | PC Windows | Installe ou met à jour le mineur officiel |
| `windows/miner.cmd` | PC Windows, double-clic | Lance le minage vers ton adresse |
| `windows/wallet.cmd` | PC Windows, double-clic | Menu du portefeuille : création, adresse, solde, sauvegarde (ajouté le 27/12/2026 au soir) |

La pool a sa propre notice, `Installer_pool_Nostra.md`, avec ses fichiers : `linux/install-pool.sh`, le dossier `pool` et le dossier `miner`.

Les deux parties sont indépendantes. **Le mineur Windows ne passe pas par le nœud Linux** : le mineur de Nostra est lui-même un nœud complet, il télécharge la chaîne et rejoint le réseau par les nœuds de départ du projet.

## Partie 1 : le nœud sur Linux

### Avant de commencer

| Sujet | Valeur |
| --- | --- |
| Système | Debian ou Ubuntu, avec systemd. Le script s'arrête sur autre chose |
| Taille de départ | 2 Go de mémoire (chiffre du projet), 1 Go de swap et 16 Go de disque (ma proposition) |
| Réseau | Accès sortant vers Internet. Ton DNS doit résoudre `nostra.sh`, `seed1.nostra.sh`, `seed2.nostra.sh` et `seed3.nostra.sh`, et `deb.nodesource.com` si Node.js est à installer |
| Passerelle et VPS | Rien à y faire pour le nœud seul |

### Installer

Copie les trois fichiers du dossier `linux` dans le conteneur, puis, en root, dans ce dossier :

```bash
bash install-node.sh
```

Si tu as ouvert un fichier `.sh` sous Windows avant de le copier et que bash répond `$'\r': command not found`, remets les fins de ligne en place : `sed -i 's/\r$//' *.sh`.

Options :

| Option | Effet |
| --- | --- |
| aucune | Connexions sortantes seulement. À une relance : garde le réglage en place |
| `--public` | Accepte les nœuds entrants : `nostra node --public`, port 4200 TCP. Ouvre le port dans `ufw` s'il est actif. La redirection du port 4200 sur la box reste à faire par toi |
| `--no-public` | Revient aux connexions sortantes seulement. La règle `ufw` n'est pas retirée |
| `--reinstall` | Relance aussi l'installeur officiel, même si Nostra est déjà là |
| `--no-nodejs` | N'installe pas Node.js : s'arrête s'il manque ou s'il est trop ancien |

Ce que fait le script, dans l'ordre :

1. `apt-get update`, puis `curl` et `ca-certificates`.
2. Contrôle que les trois nœuds de départ sont résolus par le DNS. Sinon il avertit et continue.
3. Node.js 22 ou plus. S'il manque ou s'il est trop ancien : dépôt NodeSource (`setup_22.x`), puis `apt-get install nodejs`. NodeSource n'est pas cité par la documentation de Nostra, qui renvoie à nodejs.org.
4. Compte `nostra`, sans mot de passe, s'il n'existe pas.
5. Installeur officiel `https://nostra.sh/install.sh`, téléchargé puis lancé sous ce compte. Il contrôle lui-même le SHA-256 de l'archive. Programme dans `/home/nostra/nostra`.
6. Service `nostra` : mêmes réglages que celui de la documentation (`Restart=always`, 10 s, après le réseau), avec `User=nostra`.
7. Refuse de démarrer le service si les ports 4200 ou 4210 sont déjà pris par un autre programme.
8. Attend la réponse du nœud (2 minutes environ) et contrôle qu'il est sur `nostra-mainnet-1`, avec le bon premier bloc.

Il ne crée aucun portefeuille et ne lance aucun minage. Une relance ne touche ni à la chaîne ni à la clé du nœud, et ne redémarre le service que si son fichier a changé.

### Contrôler

```bash
bash check-node.sh
```

Il affiche le service, la version, la mémoire, le réseau, la hauteur du nœud et celle que le nœud estime pour le réseau, les pairs, la taille de la chaîne et le disque libre, puis lance le contrôle officiel du projet (`check.js`). Code de sortie 0 si tout va bien, 1 sinon.

Juste après l'installation, il relève un problème tant que le nœud télécharge la chaîne : c'est attendu. Compare ensuite la hauteur avec `https://explorer.nostra.sh/`.

Autres commandes utiles :

```bash
journalctl -u nostra -f
systemctl status nostra --no-pager
curl -s http://127.0.0.1:4210/api/status
```

### Mettre à jour

```bash
bash update-node.sh --check
bash update-node.sh
```

Le premier dit seulement s'il existe une version plus récente. Le second lance `nostra update` (téléchargement, contrôle du SHA-256, remplacement du programme), puis redémarre le service si la version a changé. D'après le code, un nœud en marche garde l'ancienne version jusqu'à ce redémarrage.

Si la pool est installée sur la même machine, `update-node.sh` rappelle à la fin de relancer `install-pool.sh` : la pool garde sa propre copie de Nostra (ligne ajoutée le 27/12/2026 au soir, relue mais non essayée).

### Où sont les choses

| Quoi | Où |
| --- | --- |
| Programme | `/home/nostra/nostra/bin/nostra`, `/home/nostra/nostra/app` |
| Chaîne | `/home/nostra/nostra/data/mainnet-4200/` (`blocks.dat`, `peers.json`, `node-key.json`, `lock`) |
| Service | `/etc/systemd/system/nostra.service` |
| API | `http://127.0.0.1:4210/api/`, sur la machine seulement |

Après une coupure de courant, si le journal dit « Another node is already using this folder » alors qu'aucun nœud ne tourne, la documentation donne : `systemctl stop nostra`, puis `rm /home/nostra/nostra/data/mainnet-4200/lock`, puis `systemctl start nostra`.

## Partie 2 : le mineur sur Windows

### Avant de commencer

| Sujet | Valeur |
| --- | --- |
| Système | Windows 64 bits (x64). L'extension RandomX de Nostra n'existe pas pour Windows ARM |
| Node.js | 22 ou plus, en version x64. Le script peut l'installer par `winget` |
| Mémoire | 4 Go ou plus pour RandomX à pleine vitesse (environ 2,7 Go pris par le mineur). En dessous : mode léger, environ six fois plus lent |
| Adresse | Ton adresse Nostra, `0x` suivi de 64 caractères. Le mineur n'a besoin que d'elle, jamais des 24 mots |
| Droits | Pas de droits administrateur pour Nostra. L'installation de Node.js par `winget` peut demander une confirmation de Windows |

### Installer

1. Copie le dossier `windows` sur le PC.
2. Double-clique sur `install-miner.cmd`.
3. Si Node.js manque, le script s'arrête et le dit. Installe la version LTS depuis `https://nodejs.org`, ou lance dans une fenêtre de commande : `install-miner.cmd -InstallNode`.

Ce que fait le script :

1. Contrôle Windows x64 et lit la mémoire.
2. S'arrête si un mineur ou un nœud Nostra tourne déjà : Windows ne remplace pas les fichiers d'un programme en marche.
3. Contrôle Node.js 22 ou plus, en x64. Avec `-InstallNode` : `winget install OpenJS.NodeJS.LTS`, la commande que cite l'installeur officiel.
4. Lance la ligne officielle `irm https://nostra.sh/install.ps1 | iex` dans une fenêtre PowerShell à part. Programme dans `%USERPROFILE%\nostra`.
5. Contrôle que `nostra version` répond.

### Miner

1. Ouvre `miner.cmd` dans le Bloc-notes.
2. Sur la ligne `set "ADRESSE=0xTON_ADRESSE"`, mets ton adresse complète.
3. Si tu veux fixer le nombre de threads, mets-le sur la ligne `set "THREADS="`, par exemple `set "THREADS=16"`. Vide : tous les cœurs sauf un, le choix du mineur.
4. Enregistre, puis double-clique sur `miner.cmd`.

Au premier lancement le mineur télécharge la chaîne (« catching up »), puis mine (« synced »). Il se met en pause de lui-même s'il n'a aucun pair. Arrêt : Ctrl+C dans sa fenêtre. S'il s'arrête sur une erreur, le lanceur officiel le relance après 10 secondes.

Pour suivre tes gains : cherche ton adresse dans `https://explorer.nostra.sh/`. En solo, plusieurs jours peuvent passer sans bloc.

### Mettre à jour

Arrête le mineur (Ctrl+C), puis relance `install-miner.cmd`. Sous Windows, `nostra update` ne change rien : il renvoie à l'installeur. La chaîne est gardée.

### Où sont les choses

| Quoi | Où |
| --- | --- |
| Programme | `%USERPROFILE%\nostra\bin\nostra.cmd`, `%USERPROFILE%\nostra\app` |
| Chaîne | `%USERPROFILE%\nostra\data` |

## Partie 3 : le portefeuille sous Windows

Il te faut une adresse pour miner. Trois portefeuilles existent ; d'après la documentation, ils sont compatibles entre eux (mêmes 24 mots, même adresse, et le portefeuille web ouvre les fichiers des deux autres avec le même mot de passe).

| Portefeuille | État au 27/12/2026 | À savoir |
| --- | --- | --- |
| En ligne de commande (`nostra wallet …`) | **Déjà installé avec le mineur** | Fichier `%USERPROFILE%\nostra\wallet.json`, verrouillé par un mot de passe de 16 caractères au moins. Le solde et l'envoi demandent que le mineur ou un nœud tourne sur le PC |
| Web, `https://wallet.nostra.sh/` | Disponible | Les clés restent dans le navigateur : si le navigateur efface ses données, le portefeuille en disparaît. Mot de passe de 12 caractères au moins. Une copie du fichier se garde par « Save a copy » |
| Application Windows | **Pas téléchargeable pour l'instant** : la documentation dit qu'elle est en cours de mise à jour et renvoie au portefeuille web | Ses fichiers sont dans `%APPDATA%\Nostra Wallet` |

### Avec `wallet.cmd`

Double-clique sur `wallet.cmd` : un menu appelle les commandes officielles. Le script ne voit jamais ton mot de passe ni tes 24 mots, c'est `nostra` qui les demande.

| Choix | Commande lancée | Remarque |
| --- | --- | --- |
| 1. Créer le portefeuille | `nostra wallet new` | Mot de passe tapé deux fois, rien ne s'affiche pendant la saisie. Puis Entrée pour voir les 24 mots, à noter sur papier, dans l'ordre. Refusé si un portefeuille existe déjà |
| 2. Afficher mon adresse | `nostra wallet address` | C'est l'adresse à mettre dans `miner.cmd` |
| 3. Solde | `nostra wallet balance` | Sans mineur ni nœud en marche : « No node answers on port 4210 » |
| 4. Historique | `nostra wallet history` | Idem |
| 5. Copie de sauvegarde | `nostra wallet export-backup` | Écrit `nostra-wallet-backup-DATE.json` dans ton dossier utilisateur, verrouillé par le même mot de passe. À mettre sur une clé USB |
| 6. Revoir les 24 mots | `nostra wallet export-backup --words` | |

Pour envoyer des N, le menu n'a pas d'entrée : `nostra wallet send ADRESSE MONTANT` dans une fenêtre de commande, mineur en marche. La commande montre le paiement et demande confirmation avant d'envoyer.

Sans les 24 mots et sans le mot de passe, le portefeuille est perdu : personne ne peut le rétablir.

## Essayé, non essayé

Essais du 27/12/2026 sur le laboratoire, pour les scripts de cette notice. **Pour ces essais-là, aucun programme de Nostra n'a été lancé** (la pool, elle, a été essayée ensuite avec le vrai programme, voir sa notice) : l'installeur officiel, `systemctl`, `apt-get`, `ufw`, `winget` et le nœud ont été remplacés par de faux programmes, dont un faux nœud qui répond sur le port 4210.

| Essai | Résultat |
| --- | --- |
| Syntaxe des trois scripts Linux (`bash -n`, `shellcheck`) | Rien à signaler |
| Syntaxe de `install-miner.ps1` (analyseur de PowerShell 7.4.6) | Aucune erreur |
| Fichier de service produit, lu par `systemd-analyze verify` | Accepté |
| `install-node.sh` : première installation | Compte créé, installeur lancé sous ce compte, service écrit et démarré, nœud contrôlé |
| Relance sans option | Rien n'est refait, service laissé tel quel |
| `--public` avec `ufw` actif, relance sans option, puis `--no-public` | Fichier de service changé, service redémarré, port ouvert ; le réglage est gardé à la relance ; retour en arrière |
| Service arrêté, puis relance | Service redémarré |
| Node.js absent ou trop ancien, avec `--no-nodejs` | Arrêt avec un message |
| Node.js absent | Chemin NodeSource suivi, service écrit avec le bon dossier de `node` |
| Node.js dans un dossier que le compte `nostra` ne peut pas lire | Arrêt avec un message |
| Installeur injoignable ; installeur qui échoue | Arrêt avec un message, rien de démarré |
| Port 4210 déjà pris, service arrêté | Arrêt avec un message |
| Nœud sur un autre réseau | Arrêt avec un message |
| `check-node.sh` : tout va bien ; aucun pair ; service arrêté | Code 0 ; code 1 avec le motif ; code 1 avec les deux motifs |
| `update-node.sh` : `--check` ; échec ; déjà à jour ; nouvelle version | Affichage ; arrêt sans redémarrage ; pas de redémarrage ; redémarrage puis nœud contrôlé |
| `install-miner.ps1` déroulé sous PowerShell 7 pour Linux : première installation, mise à jour, mineur déjà en marche, autre programme Node.js en marche, Windows ARM, 3,5 Go de mémoire, Node.js absent avec et sans `-InstallNode`, installeur qui n'installe rien, `nostra.cmd` muet | Conformes |

Non essayé :

- **Les vrais programmes** : l'installeur officiel de Nostra (Linux et Windows), un vrai nœud, le vrai minage, `nostra update`, `check.js`, le dépôt NodeSource.
- **Windows** : aucun des fichiers n'a tourné sous Windows. `install-miner.ps1` n'a tourné que sous PowerShell 7 pour Linux, pas sous Windows PowerShell 5.1. `install-miner.cmd`, `miner.cmd` et `wallet.cmd` n'ont pas été lancés du tout : ils ont été relus.
- Les trois portefeuilles : aucun n'a été ouvert. Ce qui en est dit vient de la documentation et du code du portefeuille en ligne de commande.
- Un vrai systemd, un conteneur Proxmox, un vrai `ufw`.
- La synchronisation, sa durée, la mémoire et le disque réels.

Le premier lancement chez toi sera donc le premier essai réel : envoie-moi la sortie si quelque chose s'arrête.

## Décisions

| Sujet | État au 27/12/2026 |
| --- | --- |
| Scripts du nœud Linux et du mineur Windows | Faits, à la demande d'Olivier |
| Installation du nœud et du mineur | À faire par Olivier |
| Nœud ouvert aux autres nœuds (`--public`) ou sortant seulement | À décider ; le script installe en sortant seulement sans option |
| Dépôt GitHub XtraPool | Rien n'y a été poussé |
| Pool Nostra | Demandée par Olivier le 27/12/2026 au soir : écrite et essayée sur le laboratoire, voir `Installer_pool_Nostra.md` |
