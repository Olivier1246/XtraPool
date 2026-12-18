# Site public XtraPool

Site web des mineurs : trois fichiers statiques, sans dépendance et sans requête vers l'extérieur.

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

- **Nom de la pool** : titre de l'onglet et en-tête.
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
| `style.css` | Apparence (un seul thème, sombre), courbes. |
| `app.js` | Lecture de `site.json`, de l'API et de `external.json`, pages, courbes, calculateur, mise à jour. |
| `external.json` | Liste vide des pools à côté de Miningcore ; `install.sh` la remplace là où `ltr-pool` existe. |
