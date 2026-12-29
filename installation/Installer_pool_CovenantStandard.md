# Covenant Standard (CVN) : la pool XtraPool, sur le réseau d'essai

Rédigé le 29/12/2026. Suite de `Etude_CovenantStandard.md` et de `Installer_CovenantStandard.md` (nœud et mineur d'essai).

**Le réseau est un réseau d'essai (`cvn_testnet`) : ses pièces n'ont aucune valeur.** Le programme CVN ne connaît pas encore de réseau principal (version v5.0.0-rc25). Tout ce qui suit est préparé pour qu'il y ait peu à changer le jour où il existera ; ce qui devra changer est listé à la fin.

## En bref

| Sujet | Choix |
| --- | --- |
| Pool | Celle du programme CVN lui-même (`cvn_miner --pool`). Rien n'est écrit ni compilé pour elle |
| Machine | Le conteneur actuel du nœud (« Covenant-Standard », 192.168.0.51) : le nœud devient la pool |
| Frais | 0 %. Le programme n'a pas de réglage de frais ; la question sera étudiée à part avant le réseau principal |
| Paiements | Chaque bloc paie lui-même les mineurs (jusqu'à 50 adresses). Seules les parts de moins de 0,01 CVN passent par la pool, payées par un minuteur toutes les 5 heures |
| Clé de la pool | Sur le conteneur seulement, dans `/root/cvn_pool_keys/cvn_testnet`, lisible par root seul. Jamais sur le VPS |
| VPS | Relaie le port des mineurs (3347) et lit les chiffres (8661). Aucune chaîne, aucune clé |
| Mineur | XMRig « édition CVN », celui des paquets du projet : `-o xtrapool.net:3347 -u ADRESSE.NOM -a rx/0 --keepalive` |

## Comment elle marche

```
mineur (XMRig édition CVN)
   --> xtrapool.net:3347            VPS : xtrapool-relay (limites par adresse)
   --> tunnel WireGuard --> passerelle 192.168.0.38
   --> conteneur 192.168.0.51:3347  front de XtraPool (cvn-front)
   --> 127.0.0.1:18083              pool du programme CVN (cvn-node)

site, API, administration
   --> VPS : nginx /covenant/stats, /covenant/miner/ADRESSE
   --> tunnel --> passerelle --> conteneur 192.168.0.51:8661 (front, lecture seule)
   --> 127.0.0.1:18081/pool.json    chiffres de la pool
```

Ce que fait la pool, d'après le guide du projet (`POOL_GUIDE.md`) et ce que j'ai vu au laboratoire :

- Un bloc trouvé par la pool paie directement les mineurs de ses dernières parts, dans le bloc lui-même. Ces pièces ne passent jamais par l'adresse de la pool.
- Une part de moins de 0,01 CVN va à l'adresse de la pool, qui la doit au mineur. Le payeur (`cvn_miner --pool-pay`) la verse dès que 1 CVN est dû, ou après 12 heures quel que soit le montant (0,002 CVN au moins) ; chaque paiement coûte 0,001 CVN de frais de réseau, pris sur le montant. Ces chiffres sont ceux que la pool publie dans `/pool.json`.
- Un bloc compte après 100 confirmations.
- La pool refuse un mineur qui se connecte avec l'adresse de la pool.

Le front (`xtrapool-covenant-front.py`, 330 lignes de Python sans dépendance, compte `cvn-front`) fait deux choses :

1. Il relaie le port des mineurs, octet pour octet, vers le port de travail de la pool sur la même machine. La pool voit donc tous les mineurs arriver de `127.0.0.1` : sa limite de 32 connexions par adresse distante (qui aurait compté tous les mineurs comme un seul, derrière la passerelle) ne joue pas. Les limites par mineur sont celles du relais du VPS, comme pour Shear et Nostra.
2. Il publie les chiffres de la pool en lecture seule, dans la forme que le site, l'API et l'administration lisent déjà pour Canary et Nostra. En lisant passer les lignes des mineurs, il compte aussi leurs machines une à une (nom, parts acceptées et refusées, puissance) : la pool du projet ne publie pas ce détail.

Il ne détient aucun secret et ne modifie rien de ce que les mineurs et la pool se disent.

## Les fichiers

Dans le dépôt, dossier `installation/covenant/` (et dans ton dossier `covenant\`) :

| Fichier | Rôle |
| --- | --- |
| `linux/install-node.sh` | Le nœud (version du 29/12 plus le réglage « pool »). Appelé par `install-pool.sh` |
| `linux/install-pool.sh` | Fait du nœud une pool : réglage, front, payeur, pare-feu, contrôles |
| `linux/check-node.sh` | État du nœud ; pour une pool : front, mineurs, blocs, dû, payeur |
| `front/xtrapool-covenant-front.py` | Le front |
| `windows/miner.cmd` | Mineur Windows ; nouveau réglage `PORT` (18083 pour un nœud, 3347 pour la pool) |

Côté VPS, dans le dépôt : `installation/install.sh` (`--covenant-upstream`), `installation/nginx/locations/covenant.conf`, `installation/systemd/xtrapool-relay-covenant.service`, `site-public/app.js`, `xtrapool-api`, `xtrapool-admin`.

## Installer la pool (conteneur 192.168.0.51)

### 1. Créer le portefeuille de la pool

Sur ton PC, `wallet.cmd`, choix 5 (« Create a new wallet »). Note les 24 mots sur papier : ils ne sont affichés qu'une fois. Ce portefeuille ne sert qu'à la pool. Ce n'est pas ton adresse de mineur : la pool refuse un mineur qui porte son adresse.

À confirmer par toi : je n'ai pas déroulé le choix 5 du portefeuille (au laboratoire j'ai créé la clé par `cvn_miner --generate-wallet`, qui affiche la même chose : adresse, clé privée, 24 mots).

### 2. Lancer le script

Copie sur le conteneur les dossiers `linux/` et `front/` (les deux, côte à côte), puis, en root, depuis `linux/` :

```bash
bash install-pool.sh --pool-address CVN_ADRESSE_DE_LA_POOL --allow 192.168.0.38,192.168.0.111
```

`--allow` ne sert que si `ufw` est actif (il ne l'est pas aujourd'hui sur ce conteneur) : la passerelle, et ton PC si tu veux miner en direct sur le réseau local.

| Option | Défaut | Effet |
| --- | --- | --- |
| `--pool-address CVN_...` | celle déjà réglée | Adresse de la pool |
| `--miners-port N` | 3347 | Port des mineurs |
| `--stats-port N` | 8661 | Port des chiffres |
| `--allow IP,IP` | celles déjà réglées | Machines autorisées par `ufw` sur ces deux ports |
| `--pay-hours N` | 5 | Paiements automatiques toutes les N heures (1 à 24) |
| `--no-payer` | | Arrête les paiements automatiques |
| `--no-pool` | | Refait du nœud un nœud seul (front et payeur retirés, registre et clés gardés) |

Ce que fait le script :

1. Vérifie que le nœud est installé, que Python 3.10 ou plus est là (l'installe sinon).
2. Écrit le réglage `pool` dans `/etc/cvn-node.conf` et relance `install-node.sh` : le service `cvn-node` redémarre avec `--pool ADRESSE`. Le nœud ne mine plus lui-même.
3. Installe le front (`/opt/cvn/front/`, service `cvn-front`, compte `cvn-front`).
4. Écrit `cvn-pool-pay.service` et son minuteur. Sans clé dans `/root/cvn_pool_keys/cvn_testnet`, le minuteur n'est pas mis en route et le script dit quoi faire.
5. Ouvre les deux ports aux adresses de `--allow` si `ufw` est actif.
6. Contrôle : le front répond, l'adresse est la bonne, le port des mineurs est ouvert. Il affiche les couples à donner à la passerelle et la commande du VPS.

### 3. Mettre en route les paiements automatiques

Sur le conteneur, en root :

```bash
cd /root/cvn_pool_keys/cvn_testnet && /opt/cvn/current/cvn_miner --network cvn_testnet --wallet
```

Choix 6 (« Recovery words and saved key »), puis c (« Save a key on this computer, locked with a password ») : les 24 mots de la pool (ou sa clé privée), puis un mot de passe de 8 caractères au moins, deux fois. Puis :

```bash
( umask 077; read -rsp 'Mot de passe : ' p; echo; printf '%s\n' "$p" > /root/cvn_pool_keys/cvn_testnet/password )
bash install-pool.sh
```

Le script lance le payeur une fois, affiche ce qu'il dit, puis met le minuteur en route. Avec la clé et son mot de passe sur le conteneur, qui devient root sur le conteneur peut prendre ce que l'adresse de la pool détient : c'est le prix du paiement automatique, et la raison de ne rien y garder d'autre.

### 4. Miner dessus en réseau local

Dans `miner.cmd` : `NOEUD=192.168.0.51` et `PORT=3347` (au lieu de 18083). Ton adresse de mineur ne change pas.

## Sur le VPS

1. Passerelle : ajouter les couples `192.168.0.51 . 3347` et `192.168.0.51 . 8661`.
2. GitHub : fusionner la demande de fusion nº 54 (branche `covenant-pool`). Je ne la fusionne pas sans ta demande.
3. Sur le VPS :

```
cd <dossier du dépôt XtraPool>
git pull
sudo installation/install.sh --covenant-upstream 192.168.0.51
```

L'adresse est gardée dans `/etc/xtrapool/covenant.env`. Le script lit les chiffres de la pool par le tunnel (version du front, réseau, port, frais), installe le relais des mineurs (`xtrapool-relay-covenant.service`, 64 connexions par adresse, réglable par `--covenant-max-per-address`), pose le relais du site, ajoute la monnaie à `external.json`, ouvre le port 3347 dans `ufw`, puis pose la première question d'un mineur à travers le relais. `--no-covenant` retire le tout.

Rien d'autre n'est touché sur le VPS : les autres sites n'ont pas de fichier en commun avec cette partie.

4. Administration, « Réglages de la pool », « Liens des monnaies » : les liens de CVN se tapent là.

### Ce que le site montre

- Accueil : une ligne Covenant Standard (PPLNS, frais 0 %).
- Page de la monnaie : étiquette « test network » et bandeau « the coins mined here have no value » tant que le réseau s'appelle `…testnet…` ; puissance, mineurs, blocs, « Paid by the blocks » et « Paid by the pool » ; la commande XMRig prête à copier ; les blocs et les paiements récents.
- « My miner » : par adresse `CVN_…` : machines connectées, parts, payé par les blocs, en attente, dû par la pool.
- API publique : `/api/v1/pool/cvn`, avec `"testnet": true` tant que le réseau est un réseau d'essai.
- Administration : la pool dans la liste des pools à côté de Miningcore, avec sa page (réseau, port, payeur, montants).

## Exploiter

| Besoin | Commande (conteneur) |
| --- | --- |
| État | `bash check-node.sh` |
| Journal de la pool | `journalctl -u cvn-node -f` |
| Journal du front | `journalctl -u cvn-front -f` |
| Dernier passage du payeur | `journalctl -u cvn-pool-pay -n 30` ; prochain : `systemctl list-timers cvn-pool-pay.timer` |
| Page de la pool (du projet) | `http://192.168.0.51:18081/pool` |
| Mise à jour du programme | `bash install-node.sh --tag vX.Y.Z-rcNN` : la pool redémarre sur la nouvelle version, ses réglages sont gardés (essayé au laboratoire avec la même version seulement) |

## Essayé, non essayé

**Essayé le 29/12/2026, au laboratoire** (bac à sable Ubuntu 24.04, paquet v5.0.0-rc25, chaîne privée `devnet` démarrée seule, systemd remplacé par un programme qui lance les commandes des fichiers de service) :

| Essai | Résultat |
| --- | --- |
| `install-node.sh` (nœud qui donne du travail), puis `install-pool.sh` | Le nœud passe en pool, front démarré, contrôles passés ; second passage : rien n'est redémarré |
| `install-node.sh --node-only` sur une pool | Refusé, avec la commande à utiliser |
| Deux XMRig édition CVN par le port 3347 | Blocs trouvés ; les parts comptées par le front sont celles que la pool accepte |
| `/pool/stats`, `/pool/miner/ADRESSE` | Conformes ; adresse inconnue : compte vide ; adresse mal formée : 404 ; autre méthode que GET : 405 |
| Clé enregistrée par le portefeuille (choix 6, c), fichier `password`, `install-pool.sh` | Le payeur passe (« Nothing to pay »), le minuteur est mis en route, le front annonce les paiements |
| Côté VPS (`outils-labo/covenant_lab_up.sh`, `api_install_part.sh --covenant-upstream`) : pool dans un espace réseau séparé, nginx, `xtrapool-relay` | Relais des mineurs, `/covenant/stats`, `/covenant/miner/`, `external.json`, première question d'un mineur par le relais : conformes |
| Pages du site dans Chrome (`outils-labo/ui_covenant_check.py`) | 30 contrôles, 0 échec, à 1180 px et 390 px |
| `xtrapool-api` et `xtrapool-admin` | Tests unitaires passés (20 et 132), dont un nouveau pour chaque ; `/api/v1/pool/cvn` lu au laboratoire |

**Non essayé :**

- Un vrai paiement du payeur : au laboratoire personne n'était dû (un seul mineur reçoit tout dans les blocs). Les colonnes « payé par la pool » et la liste des paiements n'ont donc été vues que vides.
- Un bloc confirmé (100 confirmations) : tous les blocs vus étaient en attente.
- Le réseau d'essai public, systemd réel, `ufw` actif, la passerelle, le tunnel, le VPS.
- Windows : `miner.cmd` modifié (réglage `PORT`) n'a pas été lancé.
- La page de l'administration dans un navigateur (tests unitaires seulement).
- Plus de deux mineurs ; une charge réelle.
- Le choix 5 du portefeuille (création).

## Limites connues

- **Nombre de mineurs.** La pool du projet compte des connexions ; deux machines de la même adresse comptent pour deux « mineurs ».
- **Puissance d'un mineur sans machine connectée** : estimée d'après sa part des dernières parts de la pool.
- **Le front redémarre** : ses compteurs par machine repartent de zéro. Ce qui est payé et dû est tenu par la pool, pas par lui.
- **Frais** : 0 %, sans réglage. Prendre des frais demandera autre chose que la pool du projet telle quelle ; à étudier avant le réseau principal.
- **Seeds** : les six nœuds de départ sont ceux du mainteneur.

## Ce qui changera au réseau principal

| Sujet | Aujourd'hui | À faire |
| --- | --- | --- |
| Nom du réseau | `cvn_testnet`, en dur dans `install-node.sh`, `install-pool.sh`, `check-node.sh` | Le nom et les ports du réseau principal, quand le programme les connaîtra |
| Ports du nœud | 18080 à 18084 | Ceux du réseau principal |
| Dossier des clés | `/root/cvn_pool_keys/cvn_testnet` | Un nouveau portefeuille de pool, un nouveau dossier |
| Site, API, administration | Disent « réseau d'essai » d'après le nom du réseau | Rien : le bandeau disparaît quand le nom ne contient plus `testnet` |
| Frais | 0 % | Décision à prendre |
| Port des mineurs, relais, nginx | 3347, 8661 | Rien |
