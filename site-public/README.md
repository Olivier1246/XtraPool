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

Le site ne lit que ces deux sources, sur sa propre adresse. Il se met à jour toutes les 30 secondes ; la mise à jour est sautée pendant qu'un champ de la page est en cours de saisie.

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

## Installation

Le script `installation/install.sh` copie les trois fichiers et configure nginx : fichiers du site, `site.json` écrit par le service d'administration, `/api/` transmis à l'API publique de Miningcore. Pour mettre à jour le site sur un serveur installé : `git pull`, puis `sudo installation/install.sh` (voir `installation/README.md`).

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
| `app.js` | Lecture de `site.json` et de l'API, pages, courbes, calculateur, mise à jour. |
