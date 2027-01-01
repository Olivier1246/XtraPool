# Site public XtraPool

Site web des mineurs : trois fichiers statiques et une image, sans dépendance et sans requête vers l'extérieur.

**Depuis le 12/12/2026, le site est en anglais et n'a plus qu'un thème, sombre** (décision d'Olivier ; les pages d'administration restent en français). Les noms de pages et les libellés cités dans ce document sont ceux de l'écran, donc en anglais. Détail et essais : section « Version anglaise, style sombre (12/12/2026) ».

État au 08/12/2026 :

- La version avec courbes, page mineur détaillée et calculateur a été testée sur le laboratoire regtest, dans Chrome sans affichage, à travers nginx avec les en-têtes de sécurité de l'installation.
- Les courbes sur 24 heures et 30 jours ont été regardées avec un **historique fabriqué pour le laboratoire** (`outils-labo/lab_history.sql`), pas avec 30 jours de minage réel.
- Le site est installé sur un premier serveur réel (réseau local). Le 09/12/2026, d'après Olivier, la page « Mon mineur » y affiche la puissance de calcul d'un mineur Monero, sa courbe et le nombre de machines connectées. Rien d'autre n'a été rapporté sur les autres pages de ce serveur.

## Ce que le site affiche

| Page | Contenu |
| --- | --- |
| Accueil (« Coins ») | Un titre, quatre compteurs (monnaies actives, pools ouvertes, mineurs connectés, blocs trouvés), un tableau d'une ligne par monnaie active (algorithme, modes, frais, hashrate de la pool, hashrate du réseau, mineurs, bouton « Mine »), puis les derniers blocs de toutes les pools. |
| Monnaie (`#bitcoin`, `#litecoin`…) | Onglets Solo / PPLNS, 8 indicateurs, 3 courbes, adresse de connexion à copier, derniers blocs avec leur effort, derniers paiements. |
| « My miner » (`#miner`) | Pour une adresse : 8 indicateurs, courbe du hashrate par machine, tableaux des machines, des paiements, des versements par jour et des mouvements du solde. |
| « Calculator » (`#calculator`) | Estimation des gains en monnaie pour un hashrate donné. Aucun prix. |

Aucun compte : l'adresse de portefeuille du mineur sert d'identifiant.

Depuis le 16/12/2026, une pool qui a des ports chiffrés affiche aussi leur adresse (`stratum+ssl://…`, libellé « Pool address (TLS) ») et, dessous, l'empreinte SHA-256 du certificat lue dans `site.json` (`tlsFingerprint`). Regardé dans Chrome sans affichage sur le laboratoire, sans erreur de console.

### Page d'une monnaie

Indicateurs :

| Indicateur | Détail |
| --- | --- |
| Hashrate de la pool | avec sa part du hashrate du réseau ; en Sol/s pour la famille equihash (Zcash), en H/s pour les autres |
| Mineurs connectés | avec le nombre de parts par seconde |
| Effort du tour en cours | travail fourni depuis le dernier bloc, 100 % = un bloc attendu en moyenne |
| Dernier bloc trouvé | ancienneté et date |
| Hashrate du réseau | avec la difficulté |
| Hauteur de bloc | avec l'ancienneté du dernier bloc du réseau |
| Récompense d'un bloc | celle du dernier bloc **confirmé** de la pool ; « — » tant que la pool n'en a pas |
| Blocs trouvés | confirmés, en attente, total payé |

Courbes, sur 24 heures ou 30 jours :

- hashrate de la pool ;
- mineurs connectés ;
- réseau : hashrate (échelle de gauche) et difficulté (échelle de droite).

Quand la pool n'a rien enregistré (arrêt), ses courbes tombent à zéro ; celles du réseau sont coupées, le réseau ne s'étant pas arrêté.

### Page « My miner »

Indicateurs : hashrate actuel (avec la part de la pool), machines en ligne, solde en attente, total payé, payé aujourd'hui, meilleure part, effort du mineur, blocs trouvés.

Courbe du hashrate sur 1 heure, 24 heures ou 30 jours, une ligne par machine jusqu'à 5 machines, le total au-delà. La période choisie est retenue par le navigateur.

Tableaux : machines (hashrate, parts par seconde, meilleure part), paiements reçus, versements par jour, mouvements du solde.

### Ce qu'est un point d'une courbe

| Période | Un point | Arrêt visible |
| --- | --- | --- |
| 1 heure (page mineur) | 3 minutes | oui |
| 24 heures | la moyenne d'une heure | s'il couvre une heure entière |
| 30 jours | la moyenne d'une journée | s'il couvre une journée entière |

Ces moyennes sont calculées par Miningcore, sur les mesures qu'il a enregistrées (une toutes les 2 minutes). Un arrêt plus court que la période d'un point n'apparaît donc pas : le point reste la moyenne des mesures existantes. Constaté sur le laboratoire : un arrêt de 40 heures d'une machine ne se voit pas sur 30 jours quand il ne couvre aucune journée entière.

### Calculateur

Calcul : `hashrate × 86 400 ÷ (difficulté × 2³²)` donne le nombre moyen de blocs par jour ; il est multiplié par la récompense d'un bloc, moins les frais de la pool. Pour Monero et sa famille, la difficulté compte directement les hachages : le calcul est `hashrate × 86 400 ÷ difficulté`. La page affiche le résultat par jour, par semaine, par mois, et le temps moyen pour trouver un bloc seul.

- La difficulté et les frais viennent de l'API.
- **La récompense d'un bloc est un champ à remplir.** Elle est préremplie quand la pool a déjà un bloc confirmé pour cette monnaie ; sinon la page demande de la saisir. Miningcore ne donne pas la récompense courante du réseau.
- Proposé pour les pools dont la monnaie est de la famille Bitcoin ou de la famille progpow (Ravencoin : une difficulté de 1 vaut 2³² hachages), de la famille Monero (une difficulté de 1 vaut 1 hachage) ou de la famille Kaspa dans Miningcore. Pour la famille Kaspa, la difficulté que publie Miningcore est déjà le nombre moyen de hachages par bloc (lu dans son code : 2²⁵⁶ ÷ cible) : le calcul est celui de Monero. Il en va de même pour Zecnero (ajouté le 13/12/2026 ; constaté sur le laboratoire : cible `7fffff…`, difficulté publiée 2), dont le calcul n'a pas été regardé dans un navigateur. Le champ d'adresse de la page « My miner » accepte 512 caractères au lieu de 120 : une adresse unifiée de Zecnero en compte 107 sur le réseau principal, 183 sur le réseau de test. Spectre Network, de la même famille, n'est pas proposée : Miningcore calcule sa difficulté par une autre règle, non essayée. Les autres familles ne sont pas proposées.
- Aucun prix, aucun service extérieur : le résultat est en monnaie.
- C'est une moyenne sur une longue durée, à difficulté constante.

## D'où viennent les données

| Source | Contenu | Écrite par |
| --- | --- | --- |
| `site.json` | Nom de la pool, monnaies affichées, mode de minage de chaque pool, nom d'hôte de connexion | le service d'administration |
| `/api/...` | Statistiques, historique, blocs, paiements, mineurs | Miningcore (API publique, lecture seule) |

Depuis le 22/12/2026, `site.json` peut porter une clé `external` : les choix faits dans l'administration pour les pools à côté de Miningcore, par identifiant de pool. `"shown": false` retire la pool du site (accueil, page, « My miner ») ; `payoutEvery`, `minPayout` et `maturityBlocks` remplacent, pour l'affichage, les valeurs de `external.json`. Sans cette clé, ou avec un choix mal formé, le site affiche `external.json` tel quel. Essais : `xtrapool-admin/README.md`, « Pools à côté de Miningcore ».

Le site lit ces deux sources, sur sa propre adresse, plus deux autres là où une pool tourne à côté de Miningcore (voir « Lataris »). Il se met à jour toutes les 30 secondes ; la mise à jour est sautée pendant qu'un champ de la page est en cours de saisie.

Routes de l'API utilisées par les nouvelles parties :

| Route | Sert à |
| --- | --- |
| `/api/pools` | indicateurs, calculateur |
| `/api/pools/{id}/performance` | courbes de la pool |
| `/api/pools/{id}/miners/{adresse}` | indicateurs et machines du mineur |
| `/api/pools/{id}/miners/{adresse}/performance` | courbe par machine |
| `/api/pools/{id}/miners/{adresse}/payments`, `/earnings/daily`, `/balancechanges` | tableaux du mineur |

L'historique existe déjà dans la base : Miningcore le garde 180 jours. Rien n'a été ajouté côté serveur.

Ce que `site.json` pilote, vérifié en test :

- **Nom de la pool** : titre de l'onglet (et l'en-tête jusqu'au 27/12/2026 ; voir « Image d'en-tête »).
- **Monnaie décochée dans l'administration** : sa ligne disparaît de l'accueil et sa page répond « Coin unavailable ». Elle reste proposée dans « My miner », avec la mention « mining stopped, payments still running », tant qu'elle n'est pas complètement éteinte.
- **Minage fusionné** : la page Litecoin donne le mot de passe `doge=YOUR_DOGE_ADDRESS` ; la page Dogecoin explique qu'elle se mine par la connexion Litecoin. Si Dogecoin est décochée, le mot de passe Litecoin redevient `x`.
- **Bitcoin solo direct** : la page indique que le bloc paie directement le mineur et n'affiche ni paiement minimum ni liste de paiements.

## Lataris : une pool à côté de Miningcore (18/12/2026)

Lataris (LTR) a son propre protocole de pool et un seul mineur, `ltr-miner` : Miningcore ne la sert pas. Sur le serveur, elle est servie par `ltr-pool`, la pool de référence du projet Lataris (`Installer_pool_Lataris.md`). Le site l'affiche avec les autres monnaies, à partir de deux sources de plus :

| Source | Contenu | Écrite par |
| --- | --- | --- |
| `external.json` | Les pools qui tournent à côté de Miningcore : nom, symbole, algorithme, port des mineurs, adresse de leurs statistiques sur le site, règle de paiement | `install.sh`, seulement s'il trouve le service `lataris-pool` ; vide (`{"pools":[]}`) partout ailleurs |
| `/lataris/stats` | Le document `/stats` de `ltr-pool` : puissance estimée, mineurs connectés, parts, travail en cours, derniers blocs | `ltr-pool`, relayé par nginx en lecture seule |
| `/lataris/pool`, `/lataris/miner/ADRESSE` | Puissance du réseau mesurée ; chiffres d'une adresse de mineur | `xtrapool-ltr` (`xtrapool-ltr/README.md`), relayé de même |

Ce que le site affiche pour Lataris :

- **Accueil** : une ligne (algorithme RandomX-LTR, mode PPLNS, frais, puissance de la pool, puissance du réseau, mineurs). Elle compte dans les quatre compteurs : une monnaie, une pool ouverte, ses mineurs connectés, ses blocs trouvés. Ses derniers blocs entrent dans « Latest blocks found », avec l'état « accepted » (accepté par le nœud).
- **Page `#lataris`** : huit indicateurs, la commande de connexion à copier, le lien vers la page de téléchargement de `ltr-miner` sur GitHub, les limites de cette pool, et les derniers blocs trouvés (hauteur, hash, récompense, ancienneté).

D'où vient chaque valeur :

| Valeur | Origine |
| --- | --- |
| Frais, puissance de la pool, mineurs, parts, hauteur du travail, récompense du bloc en cours, blocs | `/stats` de `ltr-pool` |
| Puissance du réseau | **Estimation**, comme pour tout réseau. Quand `xtrapool-ltr` répond : travail des 60 derniers blocs ÷ temps réellement écoulé entre eux (le calcul de l'explorateur du projet). Sinon : hachages attendus par bloc (`job.block_work`) ÷ 60 secondes, la durée visée d'un bloc |
| Port des mineurs | `LTR_POOL_PORT` de `/etc/lataris/pool.env`, lu par `install.sh` |
| Nom d'hôte de la commande | `site.json`, comme pour les autres monnaies |
| Version du mineur et lien GitHub | `ltr-pool --version` sur le serveur |
| Connexions par adresse IP | 4, la valeur par défaut de `ltr-pool`, ou `--max-per-ip` de son unité systemd |
| Paiement « once a day », 10 LTR, 1 000 blocs | Écrit en dur dans `install.sh` : c'est la règle de `Paiements_pool_Lataris.md`, le payeur tourne sur une autre machine et ne peut pas être lu depuis le serveur |

Limites, dites sur la page elle-même :

- pas de calculateur pour Lataris ; la page « My miner » existe depuis le 18/12/2026 (ci-dessous), sans détail par machine ;
- pas de courbes : `ltr-pool` ne publie que des valeurs du moment ;
- PPLNS seul, pas de port chiffré, quatre connexions par adresse IP ;
- le compteur « Blocks found » repart de zéro quand `ltr-pool` redémarre (constaté) ; la liste des derniers blocs, elle, est relue dans son registre ;
- pas de lien vers un explorateur de blocs ;
- rien dans la page d'administration : ni case à décocher, ni réglage. Pour retirer Lataris du site : `sudo installation/install.sh --no-lataris`.

Si `ltr-pool` ne répond pas, la ligne de l'accueil indique « statistics unavailable », la page garde la commande de connexion, et le reste du site n'est pas touché.

### « My miner » pour Lataris (18/12/2026)

Quand `xtrapool-ltr` répond, la liste des pools de « My miner » propose « Lataris — PPLNS ». Pour une adresse :

| Indicateur | Détail |
| --- | --- |
| Hashrate | Estimation sur 10 minutes, avec 1 heure et 24 heures, toutes machines de l'adresse confondues |
| Last share | Ancienneté de la dernière part ; « this address is mining » sous 5 minutes |
| Shares accepted | 24 heures et dernière heure |
| Balance due | Gagné dépensable, moins payé et en cours d'envoi ; « — » tant qu'aucune copie des paiements n'est reçue |
| Not yet spendable | Part des blocs de moins de 1 000 blocs |
| Total paid | Paiements confirmés, avec la date de la copie reçue |
| Total earned | Dépensable plus non dépensable ; les blocs orphelins sont signalés |
| Blocks shared in | Nombre de blocs où l'adresse a une part |

Puis la courbe de puissance sur 24 heures (un point par heure ; rien avant le moment où le service a commencé à dater les parts), les 20 derniers blocs avec leur état (« new », « maturing », « spendable », « orphaned ») et les 20 derniers paiements.

Ce que la page dit elle-même : pas de détail par machine ; les paiements sont faits par l'exploitant, ailleurs que sur ce serveur, et la liste est la copie reçue à telle date.

Essayé avec `outils-labo/ui_lataris_check.py`, porté à 47 contrôles, tous réussis, aucune erreur de console : les huit indicateurs comparés à `/lataris/miner/…` (payé, reste dû, non dépensable, parts), la courbe, les deux tableaux, une adresse inconnue, une saisie qui n'est pas une adresse (refusée, rien d'injecté), une pool Miningcore toujours proposée, largeur d'un téléphone. Regardé sur capture.

### Essais (18/12/2026, laboratoire)

Programmes officiels 0.1.1 (deux signatures et somme vérifiées), réseau privé regtest : nœud, `ltr-pool`, un `ltr-miner`. Site servi par nginx sur un port local, avec un fichier de configuration produit comme celui du serveur d'Olivier (`--behind-proxy 8080`, même nom de site) et **de la même taille que le sien, 8 351 octets**, avant mise à jour, Miningcore du laboratoire Zecnero derrière `/api/`.

Script `outils-labo/ui_lataris_check.py`, Chrome sans affichage : 34 contrôles réussis à ce stade (47 avec la page mineur, ci-dessus), aucune erreur de console — ligne de l'accueil, les quatre compteurs comparés à l'API et à `/stats`, derniers blocs, les huit indicateurs, la commande, le lien, chaque limite, « My miner » et « Calculator » sans Lataris, page Zecnero inchangée, largeur d'un téléphone. Regardé sur captures : accueil et page Lataris.

| Cas | Résultat |
| --- | --- |
| `ltr-pool` arrêtée | Relais : 502. Accueil : « statistics unavailable », compteurs sans ses mineurs ni ses blocs ; page Lataris : bandeau, commande toujours affichée ; aucune erreur de script. La console du navigateur note la réponse 502 |
| `external.json` vide | Aucune ligne Lataris, compteurs comme avant, `#lataris` répond « Coin unavailable », aucune erreur de console |
| `ltr-pool` redémarrée | Compteurs de `/stats` à zéro, dix derniers blocs toujours listés |

Constaté sur le serveur d'Olivier le 18/12/2026 : `https://xtrapool.net/lataris/stats` renvoie le document de `ltr-pool` (réseau principal, un bloc trouvé à la hauteur 5 868, 5 LTR) et `external.json` déclare Lataris, port 3341. Les pages elles-mêmes n'ont pas été rapportées.

Non essayé : les pages avec les valeurs du réseau principal (grands nombres) ; un autre navigateur que Chrome ; `ui_site_check.py` et les autres scripts de contrôle du site, non relancés sur cette version (ils demandent le laboratoire Bitcoin).

## FIZZY : une pool sur une autre machine (21/12/2026)

FIZZY (FZY) se mine en HTTP avec le mineur de son projet, sur la pool de son projet (`fizzy_pool.py`). Cette pool tourne avec son nœud et son portefeuille sur une machine du réseau local (`Installer_Fizzy.md`) ; le serveur relaie le port des mineurs et trois adresses en lecture seule. Le site l'affiche comme Lataris, à partir de `external.json` (type `fizzy-pool`) :

| Source | Contenu |
| --- | --- |
| `/fizzy/stats` | Le `/pool/stats` de la pool : puissance par algorithme, mineurs, machines, frais, paiement minimum, confirmations, frais de transaction du réseau, 15 derniers blocs, 15 derniers paiements, dû, en attente, payé |
| `/fizzy/node` | Le `/info` du nœud : hauteur, difficulté des deux algorithmes |
| `/fizzy/miner/ADRESSE` | Le `/pool/miner/…` de la pool : puissance par algorithme, machines une par une, dû, en attente, payé, 10 derniers paiements |

Une chaîne, deux algorithmes (RandomX et FIZZYHASH), chacun avec sa difficulté : **chaque puissance est donnée deux fois, jamais additionnée**.

- **Accueil** : une ligne, deux pastilles d'algorithme, deux puissances de pool et deux puissances de réseau dans le même ordre. Mineurs et blocs trouvés entrent dans les compteurs. Effort : « — », la pool ne publie pas le travail du tour. « Blocks 24 h » est compté dans les 15 blocs listés (« 15+ » s'ils ont tous moins de 24 heures).
- **Page `#fizzy`** : huit indicateurs, l'adresse de la pool telle que le mineur la prend (`http://HÔTE:PORT`), la marche à suivre dans FIZZY HQ, la ligne de commande `python fizzy_miner.py --pool … --address … --worker … --algo rx`, le lien vers la page GitHub du projet, les limites, les derniers blocs (algorithme, état) et les derniers paiements (montant reçu, frais du réseau). Un bandeau si la pool a ses paiements arrêtés.
- **« My miner »** : « FIZZY — PPLNS » ; huit indicateurs, le tableau des machines (en ligne ou non, puissance par algorithme, parts, dernière part) et les paiements. Une adresse doit avoir la forme `FZY` + 40 chiffres hexadécimaux.

D'où vient chaque valeur : tout vient de la pool et du nœud, sauf le port des mineurs et la durée visée d'un bloc (1 200 s par algorithme), écrits par `install.sh` dans `external.json`. Puissance du réseau : difficulté ÷ 1 200 s, une estimation.

Limites, dites sur la page : seul le mineur du projet, publié pour Windows ; PPLNS seul, pas de port chiffré ; ni courbes ni calculateur ; les chiffres par machine repartent de zéro quand la pool redémarre.

Essayé le 21/12/2026 avec `outils-labo/ui_fizzy_check.py` (laboratoire de `fzy_lab_up.sh` : vraie pool FIZZY sur chaîne privée, à travers les deux relais nginx ; API de Miningcore remplacée par `fzy_api_stub.py`) : 38 contrôles réussis, aucune erreur de console — ligne de l'accueil et compteurs comparés à `/fizzy/stats`, le tableau tient dans 1 180 px, les huit indicateurs, l'adresse et la commande, saisie reprise dans la commande, nom de machine inutilisable refusé, blocs et paiements comparés à la pool, « My miner » comparé à `/fizzy/miner/…`, adresse inconnue, saisie qui n'est pas une adresse (refusée, rien d'injecté), pool Miningcore toujours proposée, calculateur sans FIZZY, largeur d'un téléphone. Regardé sur captures : accueil, page FIZZY, « My miner ». Pool arrêtée : « statistics unavailable », commande gardée, aucune erreur de script. Lataris simulée à côté : les deux lignes et les deux pages s'affichent.

Non essayé : les valeurs du réseau principal ; un autre navigateur que Chrome ; `ui_lataris_check.py` et les autres scripts de contrôle du site, non relancés (ils demandent leurs laboratoires) ; le serveur d'Olivier.

## Bandeau d'informations (23/12/2026)

Une bande sous le menu, « News ». Rien à dire : pas de bande.

| Information | Pages | Couleur et forme | D'où elle vient |
|---|---|---|---|
| `Pools offline: …` | toutes | rouge, carré | l'API de Miningcore (`/api/pools`) ne répond pas : toutes ses monnaies ouvertes au minage sont comptées hors ligne |
| `<monnaie> pool offline` | toutes | rouge, carré | une monnaie ouverte au minage dont aucune pool n'est dans `/api/pools` ; ou une pool à côté de Miningcore (Lataris, FIZZY) dont les statistiques ne répondent pas |
| `<monnaie>: the node of the pool has no peer` | toutes | rouge, carré | `networkStats.connectedPeers` vaut 0 pour une pool de la monnaie |
| `Payouts paused: …` | toutes | jaune, losange | `payoutsPaused` de `site.json`, écrit par l'administration (toutes les monnaies de Miningcore) ; `payouts` à faux dans les statistiques de la pool FIZZY |
| message de l'opérateur | toutes | bleu ou jaune | `notice` de `site.json`, saisi dans « Réglages de la pool » de l'administration |
| `<symbole> block <hauteur> found … ago` | accueil | vert, rond | le dernier bloc non orphelin de chaque monnaie, six au plus, du plus récent au plus ancien ; lien vers la page de la monnaie |

L'ordre est celui du tableau. Le cadre est rouge dès qu'une ligne rouge est présente.

**Défilement.** Le texte ne défile que s'il est plus large que son cadre ; il est alors écrit deux fois à la suite, la seconde copie étant cachée aux lecteurs d'écran et au clavier. Il s'arrête sous la souris et quand le clavier est sur un de ses liens. La durée d'un tour est choisie parmi sept classes de `style.css` (15 à 120 s) pour une vitesse d'environ 70 pixels par seconde : la politique de contenu du site interdit les styles posés dans la page. Pour un visiteur qui a demandé moins d'animations à son système, rien ne défile : le texte passe sur plusieurs lignes.

**Rafraîchissement.** Toutes les 30 secondes, comme le reste de la page. Si les informations n'ont pas changé, seuls les âges (« 12 min ago ») sont récrits : le défilement ne repart pas du début.

**Message de l'opérateur.** `notice` : `text` (200 caractères au plus), `level` (`info` ou `warn`), `until` (secondes Unix, ou `null`). Le texte est posé avec `textContent` : il n'est jamais lu comme du HTML. Passé `until`, le site ne l'affiche plus, à l'heure de l'ordinateur du visiteur.

`site.json` est maintenant gardé même quand `/api/pools` ne répond pas : le bandeau donne alors le message de l'opérateur et dit que les pools sont hors ligne, y compris à la première visite.

### Limites

- Le nombre de pairs d'un nœud est celui que Miningcore publie. Pour la famille Bitcoin, Miningcore ne le relit que toutes les 10 minutes (`BitcoinJobManagerBase`) : mesuré au laboratoire, l'alerte est apparue environ 6 minutes après la coupure, et peut mettre jusqu'à 10 minutes.
- Un nœud arrêté alors que Miningcore tourne encore : non essayé. Miningcore ne publie rien qui le dise ; ce cas n'est pas signalé par le bandeau.
- Lataris : `ltr-pool` ne publie pas l'état de ses paiements ; leur suspension n'est pas signalée.
- Quand `/api/pools` ne répond pas à la première visite, les pages de Lataris et de FIZZY ne s'affichent pas non plus, alors que ces pools tournent : comportement antérieur, inchangé.
- Le dernier bloc d'une monnaie est affiché quel que soit son âge.
- Pas de bouton de pause : l'arrêt se fait par la souris ou le clavier. Sur un écran tactile, non essayé.

### Essais (23/12/2026, laboratoire)

Laboratoire : Bitcoin et Bitcoin Cash en regtest sur Miningcore, Lataris réel en regtest, relais FIZZY simulé, `ext_lab_site.py` qui envoie la politique de contenu du vrai site, Chrome sans écran. `outils-labo/ui_news_check.py base` : 42 vérifications, passées deux fois, l'état de l'administration retrouvé identique.

| Cas | Résultat |
|---|---|
| Accueil sans alerte | un bloc par monnaie (LTR, BTC, BCH), liens vers les pages, cadre gris |
| Autre page sans alerte ni message | pas de bandeau |
| Message avec `<b>` et `&` | affiché tel quel, aucun élément HTML créé |
| Autre page avec message | le message seul, sans les blocs |
| Fenêtre de 420 px | défile vers la gauche, seconde copie cachée, s'arrête sous la souris et au clavier |
| Moins d'animations demandé | rien ne bouge, plusieurs lignes, tout dans le cadre |
| Rafraîchissement de 30 s | le bandeau n'est pas redessiné |
| Paiements suspendus depuis l'administration | `Payouts paused: Bitcoin, Bitcoin Cash. Balances keep being counted.` sur toutes les pages, avant le message ; retiré à la reprise |
| Paiements suspendus dans la base, hors de l'administration | `site.json` l'a dit environ 25 s après ; bandeau à jour |
| FIZZY dit ses paiements arrêtés | `FIZZY: payouts paused. Balances keep being counted.`, cadre gris |
| Relais FIZZY arrêté | `FIZZY pool offline`, cadre rouge, sur toutes les pages ; plus de bloc FZY à l'accueil |
| Nœuds Bitcoin coupés de leurs pairs | `Bitcoin: the node of the pool has no peer`, environ 6 minutes après |
| Miningcore arrêté, première visite | `Pools offline: Bitcoin, Bitcoin Cash` et le message de l'opérateur |
| Miningcore arrêté, page déjà ouverte | idem au rafraîchissement suivant, tableau des monnaies gardé ; retour à la normale après le redémarrage |
| Console du navigateur | aucune erreur, aucun refus de la politique de contenu |

Non essayé : le serveur réel, nginx et Caddy devant le site, Monero et Zecnero (leur nombre de pairs vient d'un autre code de Miningcore), un écran tactile, un autre navigateur que Chrome, `ui_site_check.py` et les autres contrôles plus anciens du site.

## Pied de page : adresse de contact (25/12/2026)

Demande d'Olivier : l'adresse e-mail de l'administrateur au pied des pages. Le pied de page est commun à toutes les pages ; il affiche `Contact: adresse`, avec un lien `mailto:`, à gauche de l'heure des données. L'adresse vient de `contactEmail` dans `site.json`, saisie dans « Réglages de la pool » de l'administration. Sans cette clé, ou avec une valeur qui n'a pas la forme d'une adresse, rien n'est affiché. L'adresse est publique dès qu'elle est saisie.

Essayé le 25/12/2026 au laboratoire (Bitcoin et Bitcoin Cash en regtest, Chrome sans écran, politique de contenu du vrai site), `outils-labo/ui_contact_check.py`, 22 vérifications passées : rien sans adresse ; cinq saisies invalides refusées par l'administration ; adresse et lien sur l'accueil, une monnaie, « My miner », « Calculator », « API » et une page inconnue ; pas de défilement horizontal à 360 px ; formulaire du tableau de bord sans effet sur l'adresse ; champ vidé, l'adresse disparaît et l'état de l'administration redevient celui du départ ; aucune erreur de console. Non essayé : le serveur réel, l'ouverture du logiciel de messagerie par le lien, un autre navigateur que Chrome.

## Liens d'une monnaie (27/12/2026)

Demande d'Olivier : voir sur la page de chaque monnaie le site du projet, l'explorateur et le lien GitHub. Sous le titre de la page d'une monnaie, une ligne de liens : « Website », « Explorer », et « GitHub » (« Source code » quand l'adresse n'est pas sur github.com). Ils s'ouvrent dans un nouvel onglet, sans transmettre l'adresse de la page d'origine.

Les adresses viennent de `links` dans `site.json`, par monnaie (ou par identifiant de pool à côté de Miningcore) : `website`, `explorer`, `source`. Elles sont saisies dans « Réglages de la pool » de l'administration (`xtrapool-admin/README.md`, « Liens des monnaies »). Une adresse qui n'est pas en `https://` n'est pas affichée ; sans adresse, pas de ligne. Les autres pages (accueil, « My miner », « Calculator », « API ») n'ont pas cette ligne.

Essayé le 27/12/2026 au laboratoire (Bitcoin et Bitcoin Cash sur Miningcore, Lataris et FIZZY déclarées à côté, Chrome sans écran, politique de contenu du vrai site), `outils-labo/ui_links_check.py`, 24 vérifications passées : rien avant l'application ; les trois liens de Bitcoin avec leurs libellés ; aucun lien pour une monnaie vidée ; GitHub seul pour FIZZY ; « Source code » pour un dépôt hors de GitHub ; pas de ligne sur l'accueil ni sur « My miner » ; pas de défilement horizontal à 360 px ; aucune erreur de console. Non essayé : le serveur réel, les pages de Canary et de Shear (même fonction, non jouées), un autre navigateur que Chrome.

## Image d'en-tête (27/12/2026)

Demande d'Olivier : une bannière de 468 × 60 en haut au centre du site, au nom « XtraPool.net ». Une première version, le même jour, portait une rangée de machines de minage dessinées (fichier `miners.svg`) ; il l'a fait remplacer par le nom seul, et a fait retirer le nom « XtraPool » qui restait écrit dans l'en-tête.

- Fichier `masthead.svg` : le nom, en texte, avec les polices du système du visiteur comme le reste du site ; « .net » dans le vert du site. Sans script, sans lien, sans ressource extérieure, sans fond.
- Elle est au-dessus du menu, centrée, sur toutes les pages ; un clic ramène à l'accueil. Sur un écran plus étroit que 468 px elle rétrécit en gardant ses proportions.
- Le menu est centré dessous. L'en-tête ne porte plus le nom de la pool : celui saisi dans l'administration reste le titre de l'onglet, et le nom écrit dans l'image est fixe.
- Ni le fichier ni sa classe (`masthead`) ne portent les mots « banner », « ad » ou « 468 », que les bloqueurs de publicité masquent.
- `install.sh` copie le fichier avec les trois autres, et retire `miners.svg` s'il est resté de la première version.

Essayé le 27/12/2026 au laboratoire (site servi par `ext_lab_site.py` avec la politique de contenu du vrai site, Miningcore arrêté, Chrome sans écran), `outils-labo/ui_masthead_check.py`, 17 vérifications passées : fichier servi en `image/svg+xml`, 468 × 60, centrée, au-dessus de l'en-tête, plus de second nom dans l'en-tête, menu centré avec ses quatre liens, titre de l'onglet inchangé, présente sur l'accueil, « My miner », « Calculator », « API » et une page inconnue, retour à l'accueil au clic, largeurs de 800, 480 et 360 px sans défilement horizontal, rien de refusé par la politique de contenu. Regardé sur capture à 1 280 px. Non essayé : le serveur réel (nginx et Caddy devant le fichier), `install.sh` en entier, un autre navigateur que Chrome, un navigateur avec bloqueur de publicité. `outils-labo/ui_check.py`, script ancien déjà hors d'usage, lit encore le nom dans l'en-tête.

## Affichage sans cadre (30/12/2026)

Demande d'Olivier : les cadres posaient des problèmes de visualisation. Parmi trois maquettes sans cadre (filets, bandes, aéré), il a retenu **« Bandes »**. Seul `style.css` change : ni la page, ni le script, ni les données.

Plus aucune bordure autour d'un bloc. Ce qui sépare les éléments :

| Élément | Avant | Maintenant |
| --- | --- | --- |
| Bandeau « News » | cadre arrondi dans la colonne | bande de fond sur toute la largeur de la fenêtre ; fond rouge sombre quand il porte une alerte |
| Compteurs de l'accueil, indicateurs d'une monnaie et de « My miner » | une carte encadrée par valeur | une seule bande de fond sur toute la largeur, les valeurs posées dessus |
| Tableaux | panneau encadré, un trait sous chaque ligne | pas de panneau ni de trait : une ligne sur deux teintée |
| « Connect your miner » | cadre vert | liste sans cadre, une ligne sur deux teintée |
| Courbes | panneau encadré | panneau de fond, sans bordure |
| Menu | page courante sur fond gris | page courante en pastille verte pleine |
| Onglets (Solo / PPLNS, 24 hours / 30 days) | boutons encadrés | pastilles : verte pleine pour le choix en cours |
| Boutons « Mine », « Copy » | bouton encadré | pastille pleine (verte dans la liste des monnaies) |
| Étiquettes (algorithme, frais…), textes à copier | contour fin | fond teinté, sans contour |
| Messages d'avertissement et d'erreur | cadre jaune ou rouge | fond jaune sombre ou rouge sombre |
| Traits sous le menu et au-dessus du pied de page | présents | retirés |

- **Les champs de saisie gardent leur contour** (adresse, nom de la machine, listes) : un champ doit se reconnaître comme tel.
- Une bande déborde de la colonne par une ombre portée découpée (`box-shadow` et `clip-path`) : elle ne prend pas de place, rien ne défile de côté.
- Couleurs ajoutées : `--zebra` (ligne teintée), `--chip` (étiquettes), `--warn-bg` et `--bad-bg` (fonds d'alerte).

Essayé le 30/12/2026 au laboratoire (Bitcoin et Bitcoin Cash sur Miningcore, relais FIZZY simulé, Lataris arrêtée puis en marche, Chrome sans écran, politique de contenu du vrai site) :

- `outils-labo/ui_frameless_check.py`, 42 vérifications passées : aucune bordure sur l'accueil, une monnaie, une pool à côté de Miningcore, une pool qui ne répond pas, « Calculator », « API », « My miner » vide et avec une adresse ; bandes d'un bord à l'autre ; une ligne de tableau sur deux teintée ; pastilles du menu et des onglets ; contour gardé sur un champ ; rien ne défile de côté à 1 280, 800 et 360 px ; aucune erreur de console.
- `ui_masthead_check.py` : 17 sur 17. `ui_news_check.py base` : 41 sur 42 ; la vérification en échec compare l'état de l'administration avant et après, et diffère par les liens des monnaies que le formulaire des réglages enregistre depuis le 27/12/2026 : sans rapport avec l'affichage, le script n'avait pas été mis à jour.
- Regardé sur captures : accueil, page Bitcoin, page FIZZY à 1 280 px ; les trois à 360 px.

Non essayé : le serveur réel ; les pages de Canary, Shear, Nostra et Covenant Standard (mêmes éléments, non jouées) ; « My miner » d'une pool à côté de Miningcore ; un autre navigateur que Chrome ; `ui_links_check.py`, `ui_contact_check.py` et les contrôles plus anciens, non relancés.

### Pleine largeur, et bouton « Mine » toujours visible (30/12/2026)

Constat d'Olivier sur le vrai site, après la mise à jour : avec dix monnaies, la liste de l'accueil était plus large que la colonne de la page (1 268 px pour 1 152). Elle défilait de côté dans son propre cadre et le bouton « Mine » de chaque ligne sortait de l'écran, même sur un écran de 1 920 px. Le défaut existait avant l'affichage sans cadre : la page tenait dans une colonne centrée de 1 152 px au plus, vide à gauche et à droite. Sa demande : que la page s'adapte à l'écran pour être visible en entier autant que possible.

- **La page occupe toute la largeur de la fenêtre**, avec une marge de 24 px de chaque côté : tableaux, compteurs, indicateurs, courbes, bandeau « News ». Il n'y a plus de colonne centrée.
- Les paragraphes de texte gardent une longueur de ligne lisible (68 caractères), alignés à gauche. Le nom du site et le menu restent centrés.
- Les colonnes de la liste des monnaies sont un peu resserrées.
- La dernière colonne de cette liste (le bouton) reste collée au bord droit : sur une fenêtre plus étroite que la liste, le reste défile dessous.

Mesuré le 30/12/2026 avec les réponses du vrai site enregistrées ce jour-là (dix monnaies), rejouées par `outils-labo/replay_site.py`, `outils-labo/ui_coins_table_check.py`, 15 vérifications passées : à 1 903, 1 366 et 1 280 px la liste ne défile plus ; à 1 100, 800 et 360 px elle défile et le bouton des dix lignes reste à l'écran ; la page ne défile jamais de côté. Le même script échouait 9 fois sur le style d'avant. À 1 903 px, aucune des pages accueil, Zecnero, Nostra, « API » et « Calculator » ne défile de côté ; regardé sur captures : accueil et page Nostra. Non essayé : le serveur réel ; « My miner » et les courbes à cette largeur (les réponses enregistrées ne les couvrent pas) ; un écran plus large que 1 920 px ; un autre navigateur que Chrome.

## Page « API » (21/12/2026)

Quatrième entrée du menu, adresse `#api`. Elle décrit en anglais les routes de lecture : règles (lecture seule, `GET`, limite de débit, ouverture aux autres sites), la route unifiée `/api/v1/` avec la table de ses champs, les routes d'un mineur et celles des blocs et paiements d'une pool. Les exemples sont écrits avec l'adresse du site ouvert, la liste des monnaies est lue dans `/api/v1/pools` (la page s'affiche sans elle), et les exemples par pool prennent un identifiant de pool réel. Service, règles et essais : `xtrapool-api/README.md` ; contrôles dans Chrome : `outils-labo/ui_api_check.py` (22 contrôles réussis le 21/12/2026, à 1180 px et 390 px).

## Commandes préremplies et indicateurs de l'accueil (18/12/2026)

Deux idées reprises de l'analyse de koboldpool.com.

### Commandes de connexion préremplies

Sur la page de chaque monnaie, « Connect your miner » commence par deux champs, « Wallet address » et « Worker name ». Ce qui est à copier les reprend dès la saisie :

| Monnaie | Valeur |
| --- | --- |
| Servie par Miningcore | Nom d'utilisateur `ADRESSE.MACHINE`, avec un bouton « Copy » |
| Minage fusionné | Un troisième champ pour l'adresse de la seconde monnaie, reprise dans le mot de passe |
| Lataris | `ltr-miner --pool HÔTE:PORT --user ADRESSE --worker MACHINE --large-pages` |

- Champs vides : les textes d'avant restent (`YOUR_XXX_ADDRESS.worker_name`, `lt1YOUR_ADDRESS`, `NAME`).
- Les valeurs sont gardées dans le navigateur du visiteur, par monnaie (`xp-addr-…`, `xp-worker-…`), et ne partent nulle part. Sans stockage disponible, la page marche, sans rien retenir.
- Une valeur qui n'a pas la forme attendue n'est ni gardée ni mise dans une commande, et le champ le dit : adresse faite de lettres, chiffres et `: _ . -` ; nom de machine fait de lettres, chiffres et `_ . -`, 32 au plus.
- « My miner » reprend l'adresse saisie sur la page de la monnaie, et la page de la monnaie reprend celle saisie sur « My miner ».
- Aucune ligne de commande n'est proposée pour un autre mineur que `ltr-miner`.

### Indicateurs de l'accueil

Le tableau de l'accueil a deux colonnes de plus, « Blocks 24 h » et « Effort », et deux petites lignes :

| Indicateur | Où | Monnaies Miningcore | Lataris |
| --- | --- | --- | --- |
| Part du réseau | Sous « Pool hashrate » | Puissance de la pool ÷ puissance du réseau (`/api/pools`) | Puissance de `/lataris/stats` ÷ puissance du réseau |
| Blocs sur 24 heures | Colonne « Blocks 24 h » | Comptés dans les 100 derniers blocs de chaque pool (le plus que l'API donne en une demande) ; « 100+ » si les 100 ont moins de 24 heures. Aucune route de Miningcore ne donne ce compte | Compte exact de `xtrapool-ltr` (`blocks24h`, blocs orphelins exclus) ; sans ce service, compté dans les 10 blocs de `/lataris/stats` |
| Dernier bloc | Petite ligne sous « Blocks 24 h » | `lastPoolBlockTime` | `lastBlock` de `xtrapool-ltr`, sinon le premier bloc de la liste |
| Effort du tour | Colonne « Effort » | `poolEffort` de la pool PPLNS, seulement si elle a déjà trouvé un bloc | Travail des parts depuis le dernier bloc (`round` de `xtrapool-ltr`) ÷ hachages attendus par bloc ; seulement pour un tour que le service a vu commencer |

Ce qui n'est pas connu s'affiche « — ».

Une monnaie qui a un mode solo et un mode PPLNS garde une seule ligne : les puissances et les blocs des deux pools sont additionnés, le dernier bloc est le plus récent des deux, et l'effort est celui de la pool PPLNS (les mineurs d'une pool solo ne partagent pas un tour). Une monnaie qui n'a que du solo affiche « — » pour l'effort.

Conséquence à connaître : l'accueil demande maintenant 100 blocs par pool au lieu de 15, toutes les 30 secondes. nginx garde chaque réponse 5 secondes pour tous les visiteurs.

Pour Lataris, l'effort reste « — » après une mise à jour du service jusqu'au prochain bloc trouvé par la pool, sauf si le tour en cours avait déjà été vu depuis son début (il est gardé dans le fichier d'état).

### Essais (18/12/2026, laboratoire)

`outils-labo/ui_lataris_check.py`, porté à 63 contrôles, tous réussis, aucune erreur de console. Ajoutés : les deux colonnes ; blocs sur 24 heures et dernier bloc de Lataris comparés à `/lataris/pool` ; part du réseau ; effort de Lataris affiché seulement pour un tour complet ; blocs sur 24 heures et effort de Zecnero comparés à l'API ; le tableau tient dans une fenêtre de 1 180 px sans défiler ; champs vides, adresse et machine reprises dans la commande `ltr-miner`, nom de machine inutilisable refusé, valeurs retrouvées après rechargement, adresse reprise par « My miner », nom d'utilisateur `ADRESSE.MACHINE` pour Zecnero, balises saisies comme adresse refusées sans rien injecter, valeurs propres à chaque monnaie. Regardé sur captures : accueil et page Lataris remplie.

Non essayé : le minage fusionné (champ de la seconde adresse) et Bitcoin en solo direct, faute de ces monnaies sur le laboratoire du jour ; une pool de plus de 100 blocs en 24 heures côté Miningcore (« 100+ ») ; un effort Lataris non nul (sur regtest chaque part est un bloc) ; les grandes valeurs du réseau principal dans le tableau élargi ; le bouton « Copy » lui-même (le presse-papiers n'est pas lu par l'essai) ; `ui_site_check.py`, non relancé ; un autre navigateur que Chrome ; le serveur d'Olivier.

## Canary : une pool sur une autre machine, deux modes (24/12/2026)

Canary (CANARY) se mine avec le programme de son projet (`canary pool-mine`), sur la pool écrite pour XtraPool (`xtrapool-canary`), qui tourne avec son nœud et son portefeuille sur une machine du réseau local (`Installer_Canary.md`). Le serveur relaie les ports des mineurs (`xtrapool-relay`) et deux adresses en lecture seule. Le site l'affiche à partir de `external.json` (type `canary-pool`) :

| Source | Contenu |
| --- | --- |
| `/canary/stats` | Le `/pool/stats` de la pool : par mode (PPLNS, solo) port, puissance, mineurs, machines ; frais, paiement minimum, confirmations ; hauteur, difficulté et récompense du réseau ; 50 derniers blocs et paiements ; dû, en attente, payé |
| `/canary/miner/ADRESSE` | Le `/pool/miner/…` de la pool : machines connectées une par une (mode, puissance, difficulté des parts, parts), dû, en attente, payé, 50 derniers paiements |

La preuve de travail de Canary n'est pas un hachage : **les puissances sont en tickets par seconde**, la mesure du mineur du projet, jamais en H/s.

- **Accueil** : une ligne, « PPLNS · Solo », puissance de la pool (les deux modes additionnés : une seule difficulté) et du réseau. Effort : « — ».
- **Page `#canary`** : huit indicateurs, une commande prête à copier par mode (`canary pool-mine --pool HÔTE:PORT --user ADRESSE.NOM`), le lien vers la page GitHub du projet, les limites, les 15 derniers blocs (mode, état) et paiements (montant reçu, frais du réseau). Un bandeau si la pool est en pause, si ses paiements sont arrêtés, ou si elle n'est pas sur le réseau principal.
- **« My miner »** : « Canary — PPLNS · Solo » ; six indicateurs, les machines connectées et les paiements. Une adresse commence par `canary1` (celle du réseau que la pool annonce), minuscules et chiffres, sans le nom de la machine.

D'où vient chaque valeur : tout vient de la pool, sauf la durée visée d'un bloc (120 s), écrite par `install.sh` dans `external.json`. Puissance du réseau : difficulté ÷ 120 s, une estimation.

Limites, dites sur la page : seul le programme du projet ; pas de port chiffré ; ni courbes ni calculateur ; les chiffres par machine repartent de zéro quand la pool redémarre.

Essais du 24/12/2026 (laboratoire, `outils-labo/ui_canary_check.py`, pool sur chaîne privée avec un mineur par mode) : 38 contrôles sur 38 dans Chrome (accueil, page, « My miner », adresses refusées, largeur téléphone, aucune erreur de console). Non essayé : le réseau principal (grands nombres), un autre navigateur que Chrome ; les autres scripts de contrôle du site n'ont pas été relancés.


## Nostra : une pool sur une autre machine, son propre mineur à télécharger (28/12/2026)

Nostra (N) se mine au processeur (RandomX). Le projet ne fournit pas de mineur de pool : la pool écrite pour XtraPool (`xtrapool-nostra`) vient avec le sien (`xtrapool-nostra-miner`), que le site donne à télécharger. Genre `nostra-pool` dans `external.json` ; la pool publie le même document que celle de Canary.

| Lu | Ce que c'est |
| --- | --- |
| `/nostra/stats` | Le `/pool/stats` de la pool : par mode (PPLNS, solo) port, puissance, mineurs, machines ; frais, paiement minimum, confirmations ; réseau, preuve de travail du moment, hauteur, difficulté ; 50 derniers blocs et paiements |
| `/nostra/miner/ADRESSE` | Le `/pool/miner/…` de la pool : machines connectées une par une, dû, en attente, payé, 50 derniers paiements |
| `/downloads/xtrapool-nostra-miner.zip` | L'archive du mineur, un fichier du site (`minerDownload` dans `external.json`, absent si l'archive n'existe pas) |

Différences avec Canary : **les puissances sont en H/s** ; une adresse est `0x` et 64 caractères hexadécimaux, et le nom de la machine est une option à part (`--worker`), pas un suffixe de l'adresse ; un paiement que la pool a annulé (`void`) n'est pas listé ; pas de récompense du prochain bloc (la pool ne la publie pas) ; la puce de l'algorithme est celle que la pool annonce.

- **Accueil** : une ligne Nostra, et ses blocs dans les derniers blocs trouvés.
- **Page `#nostra`** : huit indicateurs ; « Connect your miner » en trois étapes (Node.js 22, Nostra par le lien `projectUrl`, l'archive) puis une commande prête à copier par mode (`node xtrapool-nostra-miner.mjs --pool HÔTE:PORT --address 0x… --worker NOM`) ; les limites (seul ce mineur, mémoire du mode rapide, pas de TLS, solo et PPLNS, confirmations, frais du réseau) ; 15 blocs et 15 paiements récents. Bandeaux : pool hors du réseau principal (`nostra-mainnet-1`), pool en pause, paiements en pause.
- **« My miner »** : « Nostra — PPLNS · Solo » ; six indicateurs, les machines connectées et les paiements (« waiting for a block » tant qu'un paiement n'est pas dans un bloc). Une adresse tapée en majuscules est la même adresse. Bandeau quand un paiement de cette adresse est à vérifier par l'exploitant.
- Le lien de téléchargement et le lien du projet ne sont suivis que s'ils ont la forme attendue (`/downloads/….zip`, `https://…/`).
- Pas de courbes d'historique ni de calculateur.

Essais du 28/12/2026 (laboratoire, `outils-labo/ui_nostra_check.py`, pool sur le réseau privé « local » de Nostra avec deux machines en PPLNS et une en solo) : 44 contrôles sur 44 dans Chrome (liste du site, archive et son contenu, accueil, page, téléchargement par le lien, « My miner », adresses refusées sans rien injecter, calculateur, largeur de téléphone, aucune erreur de console). **Non essayé** : les pages des autres pools n'ont pas été rejouées dans Chrome après ce changement (leurs laboratoires n'étaient pas montés) ; le code qui les sert n'a changé que par l'ajout du genre `nostra-pool` aux aiguillages.

## Installation

Le script `installation/install.sh` copie les fichiers et configure nginx : fichiers du site, `site.json` écrit par le service d'administration, `/api/` transmis à l'API publique de Miningcore. Pour mettre à jour le site sur un serveur installé : `git pull`, puis `sudo installation/install.sh` (voir `installation/README.md`).

Les courbes sont dessinées par le site lui-même (SVG), sans bibliothèque : la politique de sécurité posée par nginx (`script-src 'self'; style-src 'self'`) n'a pas eu à être assouplie.

## Version anglaise, style sombre (12/12/2026)

Choisie par Olivier parmi trois maquettes (tableau sombre, cartes claires, console). Ce qui a changé :

- **Langue** : tous les textes du site sont en anglais ; nombres et dates au format anglais (`1,234.5`, `Dec 12, 2026, 15:10`). Dans le calculateur, une virgule saisie reste lue comme séparateur décimal.
- **Adresses des pages** : `#miner` et `#calculator`. Les anciennes (`#mineur`, `#calculateur`) ouvrent toujours les mêmes pages.
- **Apparence** : un seul thème, sombre, quel que soit le réglage du système du visiteur. Polices du système, comme avant : aucune ressource extérieure, politique de sécurité de nginx inchangée.
- **Accueil** : les cartes sont remplacées par un tableau d'une ligne par monnaie, précédé de quatre compteurs. Les compteurs sont des sommes de ce que donne l'API pour les pools des monnaies affichées ; pour une monnaie qui a un mode solo et un mode PPLNS, le hashrate et les mineurs de la ligne sont la somme des deux pools.
- **Pastille de monnaie** : un disque de couleur portant le symbole. Couleur fixée pour Bitcoin, Litecoin, Dogecoin, Monero, Ravencoin, Kaspa et Zcash ; pour les autres, une des six couleurs de réserve, toujours la même pour une monnaie donnée. Pas de logo : ce seraient des fichiers à ajouter.
- **Monnaie listée mais non servie par Miningcore** : sa ligne indique « statistics unavailable » et le site ne demande plus ses blocs (cela produisait une erreur 404 dans la console).
- Les pages d'une monnaie, « My miner » et « Calculator » gardent le même contenu qu'avant.

**Non fait** : le filtre par matériel (ASIC / GPU / CPU) de la maquette. Il demande de classer chaque algorithme par type de matériel, classement qui reste à établir.

Essai du 12/12/2026 sur le laboratoire, Chrome sans affichage, à travers nginx en HTTPS : script `outils-labo/ui_site_check.py`, 31 contrôles réussis, aucune erreur de console. Il reprend les contrôles de `ui_charts_check.py` (pages, courbes, page mineur, calculateur égal au calcul refait à part, largeur d'un téléphone) et ajoute : les quatre compteurs comparés à l'API, une pastille et un bouton par monnaie, la mention « statistics unavailable », l'absence de texte français sur l'accueil, l'ancienne adresse `#mineur`, le fond sombre avec un système réglé en clair. Regardé sur captures : accueil (ordinateur et téléphone), page Bitcoin, « My miner » sur 30 jours.

Limites de cet essai :

- Le laboratoire avait été relancé après plusieurs jours d'arrêt : aucun mineur connecté, et les nœuds de test Ravencoin et Zcash ne redémarraient pas. Ces deux monnaies ont servi à vérifier le cas « statistics unavailable » ; les pages Ravencoin, Zcash (Sol/s) et le minage fusionné n'ont pas été revus dans ce style.
- **Les scripts `ui_charts_check.py`, `ui_xmr_check.py`, `ui_progpow_check.py`, `ui_kaspa_check.py`, `ui_equihash_check.py` et `ui_check.py` attendent les textes français** : ils échouent sur cette version et n'ont pas été traduits. Les résultats qu'ils ont donnés, cités plus bas, valent pour la version française.
- Un seul navigateur (Chrome). Non vu sur le serveur d'Olivier.

## Tests

### Version avec courbes (08/12/2026)

Script `outils-labo/ui_charts_check.py`, Chrome sans affichage, à travers nginx en HTTPS, laboratoire en marche avec l'historique de `outils-labo/lab_history.sql`. 21 contrôles, tous réussis, aucune erreur dans la console du navigateur :

- accueil, monnaie inconnue, adresse inconnue ou contenant du HTML (rien n'est injecté) ;
- page d'une monnaie : 8 indicateurs, 3 courbes, deux échelles sur la courbe du réseau, colonne « Effort », passage de 24 heures à 30 jours, arrêt de la pool visible à zéro ;
- page mineur : 8 indicateurs, une ligne par machine, 4 tableaux, périodes 1 heure et 30 jours, période retenue après rechargement ;
- calculateur : 4 résultats, valeur par jour égale au calcul refait à part depuis l'API ;
- téléphone (390 px de large) : pas de défilement horizontal.

Regardé sur captures d'écran : les trois pages en thème clair, la page mineur en thème sombre, la page d'une monnaie à la largeur d'un téléphone.

Ravencoin (famille progpow, ajouté le 09/12/2026) : script `outils-labo/ui_progpow_check.py`, 7 contrôles réussis, aucune erreur de console — carte de l'accueil, page de la monnaie, page mineur avec une adresse Ravencoin, calculateur égal au calcul refait à part.

Zcash (famille equihash, ajouté le 10/12/2026) : script `outils-labo/ui_equihash_check.py`, 6 contrôles réussis, aucune erreur de console — carte de l'accueil et page de la monnaie en Sol/s, les autres monnaies en H/s, calculateur sans Zcash. Aucune part n'existe sur le laboratoire pour cette famille : la page mineur n'a pas été essayée avec elle.

Kaspa (ajouté le 09/12/2026) : script `outils-labo/ui_kaspa_check.py`, 7 contrôles réussis, aucune erreur de console — carte de l'accueil, page de la monnaie, page mineur avec une adresse à préfixe (`kaspasim:…`), calculateur égal au calcul refait à part. Sur la chaîne privée du laboratoire, le hashrate affiché pour le mineur de test n'a pas de sens (voir `xtrapool-admin/README.md`, section Kaspa).

Monero (ajouté le 08/12/2026) : script `outils-labo/ui_xmr_check.py`, 7 contrôles réussis, aucune erreur de console — carte de l'accueil, page de la monnaie (onglets, indicateurs, courbes, adresse de connexion, blocs), page mineur avec une adresse Monero, calculateur égal au calcul refait à part.

Vérifié à part, avec `outils-labo/ui_server.py` et une copie de `site.json` où Dogecoin est minée par Litecoin : les mentions du minage fusionné sont toujours là sur l'accueil, la page Litecoin et la page Dogecoin, sans erreur de console.

### Version précédente

Script `outils-labo/ui_check.py`, 19 contrôles, tous réussis sur le laboratoire d'alors (trois monnaies, dont Litecoin en solo). **Il n'a pas été relancé sur cette version** : il attend cette ancienne disposition du laboratoire. Ce qu'il couvrait et que les contrôles ci-dessus ne refont pas : le décochage d'une monnaie depuis l'administration et ses effets sur le site.

## Écart par rapport à la maquette validée

- « Part dans le tour en cours » n'est pas affichée : Miningcore donne les parts du mineur, pas le total du tour, donc pas de pourcentage. La tuile est remplacée par « Machines en ligne ».
- « Gains par jour » est devenu « Versements par jour » : la route de l'API regroupe les paiements envoyés, pas les gains acquis.
- Le calculateur a un champ « Récompense d'un bloc » (voir plus haut).

## Écart par rapport au cadrage

Le cadrage prévoyait d'adapter `bitweb-project/miningcore-ui`. Après lecture de son code, je ne l'ai pas repris :

- il appelle `/api/pools-list`, une route qui n'existe pas dans le fork retenu (vérifié dans le code du fork) ;
- il modifie les réglages d'un mineur par une route publique que le fork retenu a supprimée ;
- il affiche une pool à la fois, sans notion de monnaie regroupant un mode solo et un mode PPLNS, ni de minage fusionné, ni de `site.json` ;
- il pèse environ 260 Ko de code propre, plus Bootstrap et Font Awesome.

Le site actuel fait environ 56 Ko au total, écrits pour ce modèle.

## Limites connues

- Courbes vérifiées avec un historique fabriqué et des valeurs de laboratoire (hashrates presque nuls, difficulté minuscule). L'affichage sur 30 jours de données réelles, et celui de très grands nombres, restent à regarder sur le vrai serveur.
- Calculateur : comparé au calcul avec les valeurs de Bitcoin et de Monero du laboratoire uniquement ; non comparé aux gains réels d'un mineur.
- Pas de prix de la monnaie, pas de conversion (reporté).
- Pas de mise à jour instantanée par WebSocket (rafraîchissement toutes les 30 s).
- Le motif des mouvements du solde est le texte de Miningcore, en anglais (par exemple « Reward for … shares for block … »).
- La part du hashrate de la pool n'est pas affichée sur la page mineur quand le hashrate du mineur dépasse celui de la pool (les deux mesures ne sont pas prises au même instant).
- Anglais uniquement, thème sombre uniquement.
- Les liens vers les explorateurs de blocs sont ceux que fournit l'API ; en laboratoire ils pointent vers des transactions qui n'existent pas sur les vrais réseaux.
- L'API répond par des zéros pour une adresse inconnue ; le site affiche alors « No known activity for this address on this pool ».
- Un seul navigateur testé (Chrome).

## Constat annexe du laboratoire

Deux blocs Litecoin n'ont pas été acceptés pendant la préparation des données : le mineur de test passait d'une pool Litecoin à l'autre en moins d'une seconde, et la seconde pool travaillait encore sur l'ancien bloc. Les parts ont été acceptées, les blocs périmés n'ont pas été comptés, ce qui est le comportement attendu. Dans le laboratoire, Litecoin et Dogecoin sont interrogés toutes les secondes ; Bitcoin est notifié immédiatement (ZMQ). Activer la même notification pour Litecoin et Dogecoin sur le vrai serveur réduirait cette fenêtre (non testé).

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `index.html` | Structure de la page. |
| `masthead.svg` | Image d'en-tête : le nom du site. |
| `style.css` | Apparence (un seul thème, sombre), courbes. |
| `app.js` | Lecture de `site.json`, de l'API et de `external.json`, pages, courbes, calculateur, mise à jour. |
| `external.json` | Liste vide des pools à côté de Miningcore ; `install.sh` la remplace là où `ltr-pool` existe ou là où `--fizzy-upstream` a été donné. |

## Covenant Standard : la pool de XtraPool, sur le réseau d'essai (29/12/2026, refait le 31/12/2026)

Covenant Standard (CVN) se mine au processeur (RandomX avec des réglages propres : XMRig « édition CVN » seulement). La pool est le programme de XtraPool, `xtrapool-covenant`, qui publie ses chiffres dans la forme de Canary : deux modes (PPLNS, solo), un port chacun. Genre `covenant-pool` dans `external.json`. Jusqu'au 31/12/2026 c'était la pool du programme CVN derrière un front (un mode, les blocs payaient les mineurs) : les indicateurs « Paid by the blocks » et « Paid by the pool » ont disparu avec elle.

| Adresse du site | Ce qu'elle donne |
| --- | --- |
| `/covenant/stats` | Par mode : port, puissance, mineurs, machines ; frais ; réseau, hauteur, difficulté, puissance du réseau (estimation du nœud) ; derniers blocs (mode, état, trouvé par) ; dû, en attente de confirmations, payé, gardé ; paiement minimum, rythme du payeur, frais du réseau par transfert ; derniers paiements |
| `/covenant/miner/ADRESSE` | Machines connectées une par une avec leur mode, solde dû, en attente, payé, frais du réseau retenus, paiements |

Ce que le site en fait :

- **Accueil** : une ligne Covenant Standard (PPLNS · Solo), et ses blocs dans les derniers blocs trouvés.
- **Page `#covenant`** : indicateurs comme pour Nostra (puissance, une tuile par mode, mineurs, dernier bloc, réseau, hauteur, blocs) ; une commande `xmrig -o HÔTE:PORT -u ADRESSE.NOM -a rx/0 --keepalive` par mode, prête à copier ; les limites (modes, confirmations, paiements et partage des frais du réseau) ; blocs et paiements récents. Tant que le réseau annoncé contient `testnet` (ou vaut `devnet`) : étiquette « test network » et bandeau « the coins mined here have no value ». Bandeaux aussi quand la pool ne donne pas de travail ou que les paiements sont suspendus.
- **« My miner »** : par adresse `CVN_` suivie de 48 caractères (le préfixe tapé en minuscules est remis en majuscules) ; six indicateurs, les machines et leur mode, les paiements.

Essais du 31/12/2026 (laboratoire, `outils-labo/ui_covenant_check.py`, pool sur une chaîne privée avec trois machines, blocs confirmés et paiements réels) : 32 contrôles sur 32 dans Chrome, à 1180 px et 390 px.

## Internet Money : la pool du projet, lue par un adaptateur (01/01/2027)

Internet Money (IMN) se mine à la carte graphique, avec le seul mineur du projet (`imoney-gpu-miner`). La pool est le programme du projet (`imoney-stratum`), sur une autre machine ; `xtrapool-imoney-front` en publie les chiffres dans la forme de Canary (`imoney-pool` dans `external.json`).

| Adresse | Contenu |
| --- | --- |
| `/imoney/stats` | Ports des deux modes ; puissance et mineurs du port partagé ; frais ; réseau, hauteur, difficulté, puissance du réseau (estimation du nœud) ; 50 dernières récompenses reçues par la pool ; 50 derniers paiements ; dû et payé |
| `/imoney/miner/ADRESSE` | Puissance de l'adresse, solde dû, paiement en cours, total payé, ses derniers paiements |

- **Accueil** : une ligne Internet Money (PPLNS · Solo).
- **Page `#imoney`** : six indicateurs ; une commande `imoney-gpu-miner --stratum … --address …` par port ; récompenses récentes (hauteur déduite des confirmations, identifiant de la récompense) ; paiements récents.
- **« My miner »** : quatre indicateurs et les paiements de l'adresse. Le nom de machine tapé après l'adresse est écarté.

Ce que la pool du projet ne publie pas, et que le site dit : les machines et les parts d'une adresse ; tout chiffre du port solo ; le mineur qui a trouvé un bloc ; le détail des blocs « rouges » (seulement leur nombre).

Essais du 01/01/2027 (laboratoire, `outils-labo/ui_imoney_check.py`, pool 1.0.0 sur une chaîne privée, un mineur sur chaque port, récompenses et paiements) : 28 contrôles sur 28, à 1180 px et 390 px. Non essayé : le serveur réel, le réseau principal, une vraie carte graphique.
