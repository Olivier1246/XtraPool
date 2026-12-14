# Ajouter une monnaie : réglages du nœud et du portefeuille

Vérifié le 08/12/2026 sur le laboratoire regtest (fork NINJAK1DD v0.4.0-rc.3), à la demande d'Olivier : le nœud et le portefeuille d'une monnaie peuvent-ils être sur une autre machine, du réseau local ou d'Internet ?

## Réponse

**Oui.** Le nœud d'une monnaie n'a pas besoin d'être sur le serveur de la pool. Quatre cas essayés avec Bitcoin :

| Cas | Réglage | Résultat |
| --- | --- | --- |
| Même machine | `"host": "127.0.0.1"` | Fonctionne (tous les tests précédents) |
| Autre adresse, sans chiffrement (réseau local) | `"host": "192.0.2.2"` | Fonctionne : 15 parts, 15 blocs acceptés. Aucun avertissement de Miningcore |
| Autre adresse, avec chiffrement (Internet) | `"host": "192.0.2.2", "ssl": true` | Fonctionne : 10 parts, 10 blocs acceptés, et un paiement envoyé par le portefeuille du nœud à travers cette connexion |
| Chiffrement demandé, certificat non reconnu | idem, certificat inconnu du serveur | Miningcore refuse la connexion (`tls-handshake`) et attend ; les autres monnaies continuent. Aucun repli vers une connexion non chiffrée |

Limite du test : le laboratoire n'a qu'une machine. Le nœud écoutait sur son adresse réseau (192.0.2.2) au lieu de l'adresse locale ; ce n'est pas une vraie seconde machine, ni un vrai lien Internet.

## Où se règle le nœud

Dans la configuration de référence, `/etc/xtrapool-admin/config.base.json`, bloc `daemons` de chaque pool de la monnaie :

```json
"daemons": [
  {
    "host": "192.168.1.50",
    "port": 8332,
    "user": "UTILISATEUR_RPC",
    "password": "MOT_DE_PASSE_RPC",
    "ssl": false,
    "zmqBlockNotifySocket": "tcp://192.168.1.50:28332"
  }
]
```

| Réglage | Rôle |
| --- | --- |
| `host`, `port` | Adresse et port RPC du nœud |
| `user`, `password` | Identifiants RPC du nœud |
| `ssl` | `true` : connexion chiffrée, certificat vérifié |
| `zmqBlockNotifySocket` | Facultatif : annonce immédiate des nouveaux blocs. Sans lui, Miningcore interroge le nœud à intervalle régulier (`blockRefreshInterval`) |
| `category` | Sert aux monnaies qui ont un service de portefeuille séparé (voir plus bas) |

**Depuis le 08/12/2026, ces réglages se saisissent dans la page d'administration** : à la création de la monnaie (écran « Ajouter une monnaie »), puis à tout moment dans l'écran « Accès aux nœuds » — adresse, port, identifiant, mot de passe, chiffrement, ZMQ. Le service interroge le nœud avant d'appliquer, y compris à travers une connexion chiffrée ; s'il ne répond pas, rien n'est changé. Il n'y a plus de fichier à modifier pour cela. Détail et essais : `Service_administration_xtrapool-admin.md`.

Appliquer un accès redémarre Miningcore : de quelques secondes à une minute environ de coupure pour les mineurs.

## Où se règle le portefeuille

- **Bitcoin, Litecoin, Dogecoin** : le portefeuille est celui du nœud. Il n'a pas de réglage à part : Miningcore paie par la même connexion que ci-dessus. Mettre le nœud sur une autre machine y met donc aussi le portefeuille. L'adresse de la pool (`address`) doit appartenir à ce portefeuille.
- **Monero et sa famille (cryptonote)** : le portefeuille est tenu par un programme séparé du nœud (`monero-wallet-rpc`). Miningcore le joint par une seconde entrée dans `daemons`, avec `"category": "wallet"`. Depuis le 08/12/2026 cette entrée se saisit dans la page (« Ajouter une monnaie », puis « Accès aux nœuds »). Essayé sur le laboratoire avec Monero.
- **Kaspa et sa famille** : le portefeuille est tenu par un programme séparé du nœud (pour Kaspa : `kaspawallet start-daemon`). Miningcore le joint par une seconde entrée dans `daemons`, avec `"category": "wallet"`, et lui envoie le mot de passe du portefeuille à chaque paiement. Depuis le 09/12/2026 tout cela se saisit dans la page. Essayé sur le laboratoire avec Kaspa.
- **Autres monnaies à service de portefeuille séparé** (Beam, Conceal d'après le code du fork) : même principe, non essayé, non proposé par la page.

## Ce qu'il faut savoir selon le cas

**Réseau local, sans chiffrement**

- L'identifiant et le mot de passe RPC circulent en clair sur le réseau local.
- Côté nœud : l'autoriser à répondre au serveur de la pool et à lui seul. Réglages utilisés pendant le test, sur Bitcoin Core : `rpcbind=<adresse du nœud>` et `rpcallowip=<adresse du serveur de la pool>`.
- Le canal ZMQ n'a ni mot de passe ni chiffrement : le limiter par pare-feu au serveur de la pool, ou ne pas le déclarer.

**Internet**

- `"ssl": true` est indispensable : sans lui, le mot de passe RPC, qui commande le portefeuille, passerait en clair.
- Les nœuds essayés ne chiffrent pas eux-mêmes leur RPC : pendant le test, un proxy TLS (nginx) était placé devant le nœud et lui transmettait les demandes par l'adresse locale. En vrai, le nœud ne doit alors écouter qu'en local, derrière ce proxy.
- Le certificat du proxy doit être reconnu par le serveur de la pool et correspondre à l'adresse indiquée dans `host`. Pendant le test : autorité de certification privée, ajoutée aux autorités du système.
- Ne pas déclarer `zmqBlockNotifySocket` (non chiffré) : Miningcore interroge alors le nœud à intervalle régulier.
- Un nœud distant ajoute un délai à chaque nouveau bloc et à chaque bloc trouvé. Effet non mesuré.
- Alternative non essayée : un VPN entre les deux machines, qui ramène au cas « réseau local ».

## Étapes pour ajouter une monnaie

**Depuis la page d'administration (ajouté le 08/12/2026), sans fichier à modifier** — pour les monnaies des familles « bitcoin » (Bitcoin, Litecoin, Dogecoin et leurs dérivés : 149 des 225 définitions de `coins.json`), « progpow » (Ravencoin, Firo et leurs dérivés : 19 définitions), « equihash » (Zcash et sa famille : 10 définitions), « cryptonote » (Monero et ses dérivés : 7 définitions) et « kaspa » (Kaspa et ses dérivés : 18 définitions) de Miningcore, minées séparément. Les étapes ci-dessous sont celles de la famille Bitcoin, et valent telles quelles pour la famille progpow ; celles de Zcash, de Monero et de Kaspa suivent.

1. Installer le nœud de la monnaie et son portefeuille.
2. Créer dans ce portefeuille l'adresse de la pool : une adresse classique d'une clé (P2PKH) ou une adresse bech32 d'une clé (P2WPKH). Sur Bitcoin Core : `getnewaddress "" legacy` ou `getnewaddress "" bech32`. Les adresses de script (P2SH) et taproot sont refusées par la page, parce que Miningcore ne les décode pas correctement.
3. Ouvrir la page d'administration, « Ajouter une monnaie », remplir le formulaire : monnaie, accès au nœud, adresse de la pool, frais et adresse des frais, puis pour chaque mode (solo, PPLNS) le port de minage, les difficultés et le paiement minimum.
4. « Vérifier et ajouter » : le service interroge le nœud et lui fait contrôler les adresses, écrit la configuration, redémarre Miningcore et vérifie qu'il répond. Au moindre refus, rien n'est changé ; en cas d'échec après redémarrage, l'état précédent est rétabli.

Joué sur le laboratoire sur une installation neuve : Bitcoin, Litecoin puis Dogecoin ajoutés ainsi, blocs minés sur chaque port, récompenses arrivées aux bonnes adresses. Essais et limites : `Service_administration_xtrapool-admin.md`, sections « Ajouter une monnaie » et « Retirer une monnaie ».

**Zcash et sa famille (equihash), depuis la page (ajouté le 10/12/2026)** — mêmes étapes que pour la famille Bitcoin, avec en plus, pour ZCash, ZClassic, Zencash, Pirate Chain et Bitcoin Private :

1. Créer dans le portefeuille du nœud l'adresse de la pool (adresse transparente, `getnewaddress`) et une adresse protégée (sur `zcashd` : `z_getnewaddress sapling`).
2. Dans le formulaire, saisir les deux : « Adresse de la pool » et « Adresse protégée de la pool ». Le service fait vérifier par le nœud que la seconde est bien une adresse protégée de son portefeuille.
3. Difficultés de l'exemple Zcash de Miningcore, rappelées dans le formulaire : départ 0,1 (minimale 0,01) ; 12,8 (minimale 6,4) pour un port à haute difficulté.

Le nœud doit avoir au moins un pair, sinon Miningcore n'ouvre pas les ports et l'ajout est annulé au bout de 150 s. **Essai partiel seulement** : sur le laboratoire (`zcashd` 6.20.0, chaîne privée), l'ajout, les contrôles, le démarrage des pools et l'envoi du travail ont été constatés, mais aucune part, aucun bloc ni aucun paiement n'ont pu être essayés, et `zcashd` est en cours de remplacement par d'autres programmes. Détails : `Service_administration_xtrapool-admin.md`, section « Zcash et sa famille (equihash) ».

**Monero, depuis la page** :

1. Installer et synchroniser le nœud (`monerod`). Il doit être connecté au réseau : Miningcore n'ouvre le minage que si le nœud a un pair, et ne paie que s'il en a au moins deux.
2. Créer le portefeuille de la pool et le faire tenir ouvert par le service de portefeuille (`monero-wallet-rpc`, avec `--wallet-file`).
3. **Lancer les deux sans `--rpc-login`** (pour le service de portefeuille : `--disable-rpc-login`) : Miningcore ne sait pas s'identifier auprès d'eux. Les faire écouter sur l'adresse locale si la pool est sur la même machine ; sinon, ne les rendre joignables que par le serveur de la pool (pare-feu ou réseau privé). Le service de portefeuille peut dépenser les fonds de la pool.
4. Page d'administration, « Ajouter une monnaie », choisir Monero : adresse et port du nœud, adresse et port du service de portefeuille, adresse de la pool (l'adresse principale du portefeuille), frais, puis les modes.
5. « Vérifier et ajouter » : mêmes garanties que pour les autres monnaies.

**Difficulté de départ d'un port Monero : ne pas saisir 1.** Une difficulté de 1 vaut un seul hachage : un mineur envoie alors plus de parts que Miningcore n'en traite, et sa connexion est coupée chaque seconde (constaté le 09/12/2026 avec un vrai mineur ; détail dans `Service_administration_xtrapool-admin.md`, section « Monero et sa famille »). Valeurs de l'exemple Monero du fork : 7 500 (minimale 1 000) pour de petites machines, 25 000 (10 000) pour des machines moyennes, 200 000 (100 000) pour de grosses machines.

**Kaspa, depuis la page (ajouté le 09/12/2026)** :

1. Installer et synchroniser le nœud (rusty-kaspa, `kaspad`), lancé avec l'option `--utxoindex` : sans l'index UTXO, Miningcore refuse de démarrer la pool. Le nœud doit être connecté au réseau.
2. Créer le portefeuille de la pool (`kaspawallet create`, qui demande un mot de passe) et lancer le service de portefeuille (`kaspawallet start-daemon`), relié au nœud. Ce programme vient du dépôt `kaspanet/kaspad` ; rusty-kaspa 2.1.0 n'en contient pas qui parle le protocole attendu par Miningcore.
3. Demander une adresse au portefeuille (`kaspawallet new-address`) : ce sera l'adresse de la pool.
4. **Aucun des deux programmes ne demande d'identifiant** : ne les rendre joignables que par le serveur de la pool (adresse locale, pare-feu ou réseau privé). Le service de portefeuille peut dépenser les fonds de la pool dès qu'on lui donne le mot de passe, et Miningcore le lui envoie à chaque paiement.
5. Page d'administration, « Ajouter une monnaie », choisir Kaspa : adresse et port gRPC du nœud (16110 sur le réseau principal), adresse et port du service de portefeuille (8082 par défaut), mot de passe du portefeuille, adresse de la pool, frais, puis les modes. Les noms des services gRPC sont préremplis avec ceux de Kaspa ; ne les changer que pour une monnaie dérivée.
6. « Vérifier et ajouter » : le service interroge le nœud (index UTXO, synchronisation, pairs), contrôle les adresses, vérifie que le service de portefeuille tient l'adresse de la pool et accepte le mot de passe. Au moindre refus, rien n'est changé.

Joué sur le laboratoire avec les programmes officiels de Kaspa (rusty-kaspa 2.1.0, `kaspawallet` 0.12.23) sur une chaîne privée : blocs minés en solo et en PPLNS, paiements reçus par le portefeuille des mineurs et par l'adresse des frais. **À lire avant d'ouvrir une pool Kaspa** : `xtrapool-admin/README.md`, section « Kaspa et sa famille », pour ce qui a été constaté sur Miningcore (un paiement reporté au cycle suivant ; un arrêt complet de Miningcore après un paiement au résultat inconnu, dont la remise en route demande un terminal ; un comptage des parts à vérifier avant d'ouvrir un mode PPLNS au public).

**Zecnero, depuis la page (ajouté le 13/12/2026 ; demande la version `xtrapool-4` de Miningcore)** :

1. Sur la machine du nœud : `zecnerod` avec, dans `zecnerod.toml`, `enable_cookie_auth = false` sous `[rpc]` et `miner_address` sous `[mining]` (l'adresse donnée par `zecnero-wallet receive` du portefeuille de la pool) ; et le service de portefeuille `zecnero-wallet serve`, qui tient ouvert ce portefeuille.
2. **Le port RPC du nœud permet de l'arrêter, et le service de portefeuille peut dépenser les fonds de la pool** : pare-feu de cette machine limité au serveur de la pool (ou à la passerelle) pour ces deux ports.
3. Page d'administration, « Ajouter une monnaie », choisir Zecnero : adresse et port du nœud (8732), adresse et port du service de portefeuille (8735), jeton (contenu du fichier `.rpc-token` à côté du portefeuille), adresse de la pool (l'adresse unifiée « nu1… » donnée par `zecnero-wallet unified-address`, pas l'adresse de minage), frais, puis les modes.
4. « Vérifier et ajouter » : le service interroge le nœud (travail en `rx/zecnero2`, pairs, adresses) et le service de portefeuille (jeton, adresse de la pool). Au moindre refus, rien n'est changé.

Les blocs sont crédités après 30 confirmations, réglable de 21 à 10 000 dans « Difficultés ». Détail et essais : `xtrapool-admin/README.md`, section « Zecnero ». Procédure complète, de l'installation du nœud au premier mineur : `Installer_Zecnero.md`. Joué sur le laboratoire sur une chaîne privée seulement.

**Changer les difficultés d'une monnaie déjà ajoutée** : page d'administration, « Difficultés ». La monnaie n'a pas à être retirée ; Miningcore est redémarré.

Joué sur le laboratoire avec Monero 0.18.3.1 sur une chaîne de test privée : blocs minés en solo et en PPLNS, soldes répartis, paiements reçus par les portefeuilles du mineur et des frais. Le laboratoire passe par un relais pour que Miningcore accepte cette chaîne privée ; détail et limites : `Service_administration_xtrapool-admin.md`, section « Monero et sa famille ».

**Une monnaie absente de la liste de Miningcore, depuis la page (ajouté le 09/12/2026)** — pour une monnaie de la famille « bitcoin » qui fonctionne comme une monnaie de la liste (une dérivée), avec un algorithme que Miningcore possède :

1. Page d'administration, « Définir une monnaie » : choisir le modèle, c'est-à-dire la monnaie de la liste qui fonctionne de la même façon. Ses réglages techniques sont affichés ; ils doivent être aussi ceux de la nouvelle monnaie.
2. Donner un identifiant, un nom et un symbole qui ne sont ceux d'aucune monnaie de la liste, et, si l'on veut, le site et les liens vers un explorateur de blocs.
3. Garder l'algorithme du modèle, ou en choisir un autre dans la liste proposée. Dans ce second cas, indiquer aussi comment la monnaie calcule l'identifiant de ses blocs (SHA-256d de l'en-tête, ou le même algorithme) et le multiplicateur de parts. Ces deux réglages se lisent dans la documentation ou le code de la monnaie ; la page ne peut pas les deviner.
4. « Enregistrer la définition ». Rien n'est redémarré. La monnaie figure ensuite en tête de la liste de « Ajouter une monnaie » : poursuivre avec les étapes de la famille Bitcoin ci-dessus.

Joué sur le laboratoire avec des monnaies d'essai (copies de Bitcoin pointées sur le nœud Bitcoin de test), y compris avec l'algorithme `quark` ; **aucune monnaie réelle n'a été définie ainsi**. La définition n'est mise à l'épreuve qu'à l'ajout : si Miningcore ne démarre pas avec elle, l'ajout échoue et l'état précédent est rétabli. Un identifiant de bloc mal choisi ne se voit pas à l'ajout : la pool compte alors comme échoués des blocs que le nœud a acceptés. Essais et limites : `Service_administration_xtrapool-admin.md`, section « Définir une monnaie ».

**À la main, dans la configuration de référence** — seule voie pour le minage fusionné (Litecoin + Dogecoin) et pour les autres familles de monnaies :

1. Vérifier que la monnaie figure dans `coins.json` du fork. Sinon, pour la famille « bitcoin », la définir depuis la page (ci-dessus) ; pour une autre famille, sa définition est à écrire et à tester d'abord.
2. Ajouter ses pools dans `/etc/xtrapool-admin/config.base.json` : `id`, `coin`, `address`, `daemons`, `ports`, `paymentProcessing`.
3. Ajouter son nom d'affichage dans `/etc/xtrapool-admin/admin.json` (`coin_labels`) et redémarrer `xtrapool-admin`.
4. Ouvrir la page d'administration : la monnaie apparaît avec sa case à cocher. Appliquer.

Cette voie manuelle découle du fonctionnement du service mais **n'a pas été jouée avec une monnaie nouvelle** ; les six pools du laboratoire (dont le minage fusionné) ont été déclarées ainsi.

## Pour une installation sur le réseau local

Trois réglages sont à regarder, sinon rien n'est joignable depuis une autre machine :

- **Ports de minage** : le champ « Adresse d'écoute » du formulaire d'ajout. « * » (valeur proposée) écoute sur toutes les adresses du serveur ; `127.0.0.1` ne serait joignable que du serveur lui-même.
- **Site et administration** : nginx demande un certificat. Sans nom de domaine public, il faudra un certificat privé (le navigateur affichera un avertissement tant que son autorité n'est pas installée). Les lignes `allow` de `/admin/` sont à ouvrir à votre réseau local.
- **`stratum_host`** dans `admin.json` : l'adresse ou le nom que les mineurs utiliseront.

## Non testé

- Une vraie seconde machine, un vrai lien Internet, un VPN.
- Un nœud distant pour Litecoin et Dogecoin (même code côté Miningcore que Bitcoin, mais non joué), et le minage fusionné avec des nœuds sur deux machines différentes.
- L'ajout par la page d'une monnaie autre que Bitcoin, Litecoin, Dogecoin, Ravencoin, Zcash (essai partiel), Monero, Kaspa et Zecnero, et l'ajout sur un vrai réseau (les essais sont sur des chaînes de test ; seuls Bitcoin et Monero ont été ajoutés sur leur vrai réseau, sur le serveur d'Olivier).
- Une monnaie réelle définie depuis la page, et une pool complète sur une monnaie quark, c11, nist5 ou x15 (aucun nœud d'une telle monnaie sur le laboratoire).
- Monero : le réseau de test public ; sur le vrai réseau, un bloc et un paiement (le travail et les parts y ont été constatés le 09/12/2026 sur le serveur d'Olivier). Un nœud et un service de portefeuille sur une autre machine : cet essai réel n'a pas relevé où ils tournent.
- PostgreSQL sur une autre machine (le fork le prévoit, avec chiffrement : `docs/postgres-tls.md`).
- Zcash et sa famille (equihash) : les parts, les blocs et les paiements, sur quelque réseau que ce soit ; les neuf monnaies autres que Zcash ; les programmes qui remplacent `zcashd`.
- Zecnero : le réseau de test public et le réseau principal ; un nœud et un service de portefeuille sur une autre machine que la pool, derrière la passerelle.
- Kaspa : le réseau principal, le réseau de test public, un vrai logiciel ou une vraie machine de minage, les 17 autres monnaies de la famille, une connexion chiffrée vers le nœud ou le service de portefeuille.
