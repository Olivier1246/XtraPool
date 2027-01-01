# xtrapool-api : l'API publique de la pool

Service en lecture seule qui publie les chiffres de la pool, toutes monnaies dans un seul format. Écrit le 21/12/2026 à la demande d'Olivier, pour deux usages : être listé sur des sites de suivi de pools, et permettre aux mineurs d'écrire leurs propres outils. Sa règle : « dans tous les cas elle ne doit être qu'en lecture seule ».

## Ce que c'est

| Adresse | Contenu |
| --- | --- |
| `/api/v1` | Ce que sert le service (nom, version, routes) |
| `/api/v1/pools` | La liste des monnaies servies, avec l'adresse du document de chacune |
| `/api/v1/pool/{id}` | Une monnaie : pool, réseau, adresses de connexion |

`{id}` est le symbole de la monnaie en minuscules (`btc`, `xmr`, `ltr`). Une monnaie à deux algorithmes a un document par algorithme (`fzy-randomx`, `fzy-fizzyhash`).

Les noms de champs sont ceux du format « miningboard-pool-v1 » (site MiningBoard) là où il en a un : `coin`, `pool.hashrate`, `pool.miners`, `network.height`… La même adresse sert donc à un site de suivi et à un outil de mineur. Les puissances sont en hachages par seconde, les montants dans la monnaie, les heures en UTC.

## Pourquoi c'est en lecture seule, et pourquoi ça le reste

- Le service ne répond qu'à `GET` (et `HEAD`). nginx refuse les autres méthodes avant lui (403).
- Il n'a aucun réglage modifiable de l'extérieur et n'écrit rien : ni fichier, ni base, ni nœud, ni portefeuille. Son compte système n'a aucun droit d'écriture.
- Il ne parle à aucune base, aucun nœud, aucun portefeuille. Il lit ce que les programmes de la pool publient déjà sur la machine : la liste des pools de l'API de Miningcore, les statistiques de `ltr-pool`, du service `xtrapool-ltr` et de la pool FIZZY, et les deux fichiers du site (`site.json`, `external.json`).
- Une demande venue d'Internet est servie depuis une copie que le service renouvelle lui-même une fois par minute. Elle n'atteint donc jamais Miningcore ni PostgreSQL, quel que soit son débit.
- Rien dans ces documents ne concerne un mineur en particulier : ni adresse de mineur, ni trouveur de bloc, ni adresse de la pool.

## D'où viennent les chiffres

| Monnaie | Source | Particularités |
| --- | --- | --- |
| Monnaies de Miningcore | `GET /api/pools` de Miningcore (127.0.0.1:4000) ; la liste des blocs d'une pool, seulement si son dernier bloc a moins de 24 h | Les pools d'une monnaie (solo, PPLNS) sont additionnées, et détaillées une à une sous `modes` |
| Lataris | `/stats` de `ltr-pool`, et `/pool` de `xtrapool-ltr` s'il répond | `pool.miners` est le nombre de connexions : `ltr-pool` ne compte rien d'autre |
| FIZZY | `/pool/stats` de la pool, `/node/info` de son nœud | Un document par algorithme, jamais additionnés. La pool ne compte ses mineurs qu'une fois pour les deux algorithmes : un algorithme dont la puissance est 0 annonce 0 mineur ; si les deux sont minés en même temps, le même nombre figure dans les deux documents et il est alors trop grand |
| Canary | `/pool/stats` de la pool (`xtrapool-canary`) | Un document (`canary`), les deux modes ensemble : `payout_scheme` « PPLNS+SOLO », une adresse par mode dans `connect`. Les puissances sont en tickets par seconde, pas en H/s : `pool.hashrate_unit` et `network.hashrate_unit` le disent. `blocks_24h` absent quand les 50 blocs que la pool liste ont tous moins de 24 heures |
| Shear | `/pool/stats` du relais local de la pool (`xtrapool-shear-front`), qui porte les chiffres du serveur de pool du projet | Un document (`she`), un seul port. `payout_scheme` « DINS » et `custody` faux : la pool ne détient rien et ne paie pas, donc pas de `min_payout`. `miner_url` se complète par un nom de machine (`{worker}`), pas par une adresse. Puissance du réseau estimée : 2^bits hachages par bloc, divisés par la durée visée. Pas de document quand le relais répond sans sa pool. `blocks_24h` absent quand les 10 blocs que la pool liste ont tous moins de 24 heures |
| Nostra | `/pool/stats` de la pool (`xtrapool-nostra`) | Un document (`n` : la clé est le symbole en minuscules), les deux modes ensemble comme pour Canary : `payout_scheme` « PPLNS+SOLO », une adresse par mode dans `connect` (`protocol` « xtrapool-nostra », `miner` « xtrapool-nostra-miner »). Puissances en H/s, donc sans `hashrate_unit`. Pas de `block_reward` : la pool ne la publie pas. `blocks_24h` absent quand les 50 blocs listés ne couvrent pas 24 h |
| Covenant Standard | `/pool/stats` de la pool (`xtrapool-covenant`) | Un document (`cvn`) ; un ou deux ports selon les modes ouverts, `payout_scheme` « PPLNS », « SOLO » ou « PPLNS+SOLO », `protocol` « stratum », `miner` « xmrig-cvn ». Puissances en H/s ; `network.hashrate` est l'estimation du nœud, que la pool transmet. `testnet` vrai tant que le réseau annoncé est un réseau d'essai (champ absent sinon) |
| Internet Money | `/pool/stats` de `xtrapool-imoney-front`, à côté de la pool du projet | Un document (`imn`) ; deux ports, `payout_scheme` `PPLNS+SOLO` ; puissance et mineurs du port partagé seulement (le port solo ne publie rien) ; puissance du réseau : estimation du nœud |

Seules les monnaies que le site affiche sont publiées : une monnaie décochée dans l'administration disparaît de l'API, une pool retirée du site aussi. Depuis le 22/12/2026 cela vaut pour Lataris et FIZZY : masquée dans l'administration (clé `external` de `site.json`), une pool quitte la liste à la lecture suivante, et les valeurs annoncées qui y sont choisies (`minPayout`) remplacent celles de `external.json`.

Un champ que la pool ne peut pas donner exactement est absent plutôt que deviné :

- `pool.blocks_24h` manque quand la liste de blocs lue ne remonte pas à 24 h.
- `pool.fee_percent` et `pool.min_payout` manquent quand les modes d'une monnaie n'ont pas la même valeur ; chaque mode garde la sienne.

Si une source ne répond plus, ses documents restent servis 10 minutes avec l'heure de leur dernière lecture (`updated_at`), puis sont retirés.

## Réglages

Un fichier, écrit par `install.sh` à chaque passage : `/etc/xtrapool/api.json`. Aucun secret dedans.

| Clé | Rôle |
| --- | --- |
| `listen` | Adresse d'écoute, locale : `127.0.0.1:4103` |
| `miningcore` | API de Miningcore : `http://127.0.0.1:4000` |
| `site_file`, `external_file` | Les deux fichiers du site |
| `sources` | Pour chaque chemin que `external.json` nomme (`/lataris/stats`…), l'adresse locale où le lire |
| `homepage` | Facultatif. Sans lui : `https://` suivi de l'adresse de connexion des mineurs réglée dans l'administration |

`xtrapool-api check /etc/xtrapool/api.json` fait une lecture et affiche la liste qui serait publiée.

## Devant le service : nginx

`installation/nginx/locations/api-v1.conf` : `GET` seulement, limite de débit de l'API (10 par seconde et par adresse, rafale de 40), une copie par adresse gardée 15 secondes, paramètres de l'adresse ignorés.

**Lecture depuis une page d'un autre site.** Les routes de lecture (cette API, l'API de Miningcore, les relais Lataris et FIZZY) envoient `Access-Control-Allow-Origin: *`. Le site, `site.json` et l'administration ne l'envoient pas. Ces routes n'ont ni cookie ni connexion : `*` ne donne à un navigateur rien de plus qu'à une demande ordinaire. Constat fait pendant les essais : Miningcore envoyait déjà cet en-tête de lui-même à toute demande portant une origine ; nginx le masque maintenant et envoie le sien, sinon le navigateur en reçoit deux et refuse la réponse.

`install.sh --no-public-api` retire le relais, arrête le service et ferme la lecture depuis les autres sites, y compris celle que Miningcore accordait de lui-même.

## Essais du 21/12/2026 (laboratoire)

Bitcoin Core 31.1 et Bitcoin Cash Node 29.1.0 en chaînes privées, Miningcore `xtrapool-6`, nginx 1.24, `ltr-pool` (regtest), les parties de `install.sh` jouées par `outils-labo/api_install_part.sh`.

| Essai | Résultat |
| --- | --- |
| Configuration nginx d'une version précédente (sans dossier de relais) | Ligne `include` ajoutée, relais posé, deux lignes d'en-têtes ajoutées aux routes de Miningcore ; rien d'autre de changé (`diff`) |
| `/api/v1/pools`, `/api/v1/pool/btc` | Bitcoin et Bitcoin Cash listés ; après deux blocs minés : `blocks_24h` 2, heure du dernier bloc, hauteur du réseau |
| En-têtes | `Access-Control-Allow-Origin: *` et les cinq en-têtes de sécurité sur `/api/v1/…`, `/api/pools`, `/api/pools/…/blocks` ; pas d'en-tête d'ouverture sur `/`, `/site.json`, `/external.json`, `/admin/`, `/api/admin/…`, `/metrics` |
| `POST`, `PUT`, `DELETE`, `PATCH`, `OPTIONS` | 403 |
| Adresses inconnues, `..`, majuscules | 404 en JSON ; `/api/v1/pool/BTC` répond comme `btc` |
| Deux paramètres différents sur la même adresse | Même réponse |
| 120 demandes d'un coup | 34 servies, 86 refusées (429) |
| Miningcore injoignable 80 s | `/api/v1/pool/btc` répond toujours, avec l'heure de la dernière lecture ; le service note la panne puis le retour |
| Service arrêté | `/api/v1/…` : 502 ; le site et `/api/pools` : 200 |
| Relance du script | Rien d'ajouté une seconde fois, `xtrapool.conf` inchangé |
| `--no-public-api`, puis retour | Relais retiré, plus d'en-tête d'ouverture ; puis tout revient |
| nginx refuse le relais (fichier faussé exprès) | Le relais précédent est remis, identique, et continue de servir |
| nginx refuse le dossier des relais (fichier faux dedans) | Ligne `include` retirée, API non servie ; les deux lignes d'en-têtes sont posées (nginx les accepte) ; le site répond |
| Configuration neuve (`--behind-proxy 8080`) | Acceptée par nginx, aucune ligne ajoutée par le script |
| Lataris, vraie `ltr-pool` avec un mineur | Document `ltr` : puissance, connexions, hauteur et difficulté égales à celles de `/stats`. Défaut trouvé et corrigé : `ltr-pool` écrit ses grands nombres en texte, lus comme 0 au premier essai |
| Relais Lataris avec les en-têtes partagés | Accepté par nginx ; un seul en-tête d'ouverture |
| Chrome (`outils-labo/ui_api_check.py`) | 22 contrôles réussis, aucune erreur de console : page « API », 1180 px et 390 px, liens des monnaies, autres pages ; depuis un autre site, `/api/v1/…` et `/api/pools` lisibles, `/`, `/site.json`, `/external.json` non lisibles, écriture refusée |
| Tests du service | 15 réussis |

**Sur le serveur d'Olivier, le 21/12/2026** (après la mise à jour, lu depuis l'extérieur, à travers Caddy) : service `active` ; la liste et les sept documents répondent 200 (`btc`, `bch`, `xmr`, `zmr`, `ltr`, `fzy-randomx`, `fzy-fizzyhash`) ; POST, PUT et DELETE répondent 403 ; une monnaie inconnue 404 ; un seul `Access-Control-Allow-Origin: *` sur `/api/v1/pools` et sur `/api/pools`, aucun sur `/` ni sur `/site.json` ; documents Monero et Zecnero complets ; chiffres FIZZY égaux à ceux que la pool publie. Défaut trouvé ce jour-là et corrigé : avec un seul mineur, sur RandomX, le document `fzy-fizzyhash` annonçait lui aussi 1 mineur.

**Outil de vérification de MiningBoard** : appelé directement le 21/12/2026, il répond « 422 Invalid nonce » : il demande un jeton que seule leur page d'inscription donne. Il n'a donc rien vérifié ; la vérification se fait depuis leur page.

**Sur le serveur d'Olivier, le 21/12/2026, après la mise à jour** : `fzy-fizzyhash` annonce `"miners":0,"workers":0`, `fzy-randomx` `"miners":1,"workers":1`.

**Non essayé** : les deux algorithmes de FIZZY minés en même temps ; le service `xtrapool-ltr` comme seconde source ; le refus par nginx des deux lignes d'en-têtes ; un arrêt d'une source sur le serveur.

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `src/model.rs` | Ce que disent les documents, à partir des réponses des sources ; aucune entrée-sortie |
| `src/fetch.rs` | Un `GET` en HTTP simple vers une adresse locale |
| `src/main.rs` | Réglages, lecture des sources une fois par minute, réponses |
| `../installation/systemd/xtrapool-api.service` | Unité du service |
| `../installation/nginx/locations/api-v1.conf` | Relais nginx |
| `../outils-labo/api_install_part.sh` | Laboratoire : les parties de `install.sh` jouées seules |
| `../outils-labo/ui_api_check.py` | Contrôles dans Chrome |
