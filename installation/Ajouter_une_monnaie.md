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

**Depuis le 08/12/2026, ces réglages se saisissent dans la page d'administration**, écran « Accès aux nœuds » : adresse, port, identifiant, mot de passe, chiffrement, ZMQ, pour chaque monnaie déjà déclarée. Le service interroge le nœud avant d'appliquer ; s'il ne répond pas, rien n'est changé. Il n'y a plus de fichier à modifier pour cela. Détail et essais : `Service_administration_xtrapool-admin.md`.

Appliquer un accès redémarre Miningcore : environ une minute de coupure quand des mineurs sont connectés.

## Où se règle le portefeuille

- **Bitcoin, Litecoin, Dogecoin** : le portefeuille est celui du nœud. Il n'a pas de réglage à part : Miningcore paie par la même connexion que ci-dessus. Mettre le nœud sur une autre machine y met donc aussi le portefeuille. L'adresse de la pool (`address`) doit appartenir à ce portefeuille.
- **Monnaies à service de portefeuille séparé** (Beam, Conceal, famille Cryptonote d'après le code du fork) : une seconde entrée dans `daemons`, avec `"category": "wallet"` et les mêmes réglages `host`, `port`, `ssl`. Lu dans le code et les exemples du fork, non essayé.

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

1. Vérifier que la monnaie figure dans `coins.json` du fork (225 définitions). Sinon sa définition est à écrire et à tester d'abord.
2. Installer son nœud et son portefeuille, créer l'adresse de la pool.
3. Ajouter ses pools (solo, PPLNS) dans `/etc/xtrapool-admin/config.base.json` : `id`, `coin`, `address`, `daemons`, `ports`, `paymentProcessing`. Le plus simple est de copier les pools d'une monnaie existante de la même famille. **Cette étape reste un fichier à modifier à la main** : la page d'administration ne crée pas encore une monnaie nouvelle, elle règle l'accès au nœud des monnaies déclarées.
4. Ajouter son nom d'affichage dans `/etc/xtrapool-admin/admin.json` (`coin_labels`) et redémarrer `xtrapool-admin`.
5. Ouvrir la page d'administration : la monnaie apparaît avec sa case à cocher. Appliquer. Le service écrit la configuration, redémarre Miningcore et vérifie qu'il répond ; en cas d'échec il remet la configuration précédente.

Les étapes 4 et 5 découlent du fonctionnement du service (il lit la liste des monnaies dans la configuration de référence) mais **n'ont pas été jouées avec une quatrième monnaie**.

## Pour une installation sur le réseau local

Trois réglages actuels du laboratoire sont à adapter, sinon rien n'est joignable depuis une autre machine :

- **Ports de minage** : `"listenAddress": "127.0.0.1"` dans `ports` de chaque pool. À remplacer par l'adresse du serveur sur le réseau local.
- **Site et administration** : nginx demande un certificat. Sans nom de domaine public, il faudra un certificat privé (le navigateur affichera un avertissement tant que son autorité n'est pas installée). Les lignes `allow` de `/admin/` sont à ouvrir à votre réseau local.
- **`stratum_host`** dans `admin.json` : l'adresse ou le nom que les mineurs utiliseront.

## Non testé

- Une vraie seconde machine, un vrai lien Internet, un VPN.
- Un nœud distant pour Litecoin et Dogecoin (même code côté Miningcore que Bitcoin, mais non joué), et le minage fusionné avec des nœuds sur deux machines différentes.
- L'ajout réel d'une quatrième monnaie.
- PostgreSQL sur une autre machine (le fork le prévoit, avec chiffrement : `docs/postgres-tls.md`).
