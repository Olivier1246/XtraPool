# Site public XtraPool

Site web des mineurs : trois fichiers statiques, sans dépendance et sans requête vers l'extérieur.

État : version testée le 08/12/2026 sur le laboratoire regtest, dans un navigateur sans affichage (Chrome). **Pas encore installée sur un vrai serveur.**

## Ce que le site affiche

| Page | Contenu |
| --- | --- |
| Accueil | Une carte par monnaie active (solo et PPLNS : hashrate, mineurs, frais, blocs trouvés), puis les derniers blocs de toutes les pools. |
| Monnaie (`#bitcoin`, `#litecoin`…) | Onglets Solo / PPLNS, statistiques de la pool et du réseau, adresse de connexion à copier, derniers blocs, derniers paiements. |
| Mon mineur (`#mineur`) | Pour une adresse : solde en attente, total payé, rigs actifs, paiements reçus. |

Aucun compte : l'adresse de portefeuille du mineur sert d'identifiant.

## D'où viennent les données

| Source | Contenu | Écrite par |
| --- | --- | --- |
| `site.json` | Nom de la pool, monnaies affichées, mode de minage de chaque pool, nom d'hôte de connexion | le service d'administration |
| `/api/...` | Statistiques, blocs, paiements, mineurs | Miningcore (API publique, lecture seule) |

Le site ne lit que ces deux sources, sur sa propre adresse. Il se met à jour toutes les 30 secondes.

Ce que `site.json` pilote, vérifié en test :

- **Nom de la pool** : titre de l'onglet et en-tête.
- **Monnaie décochée dans l'administration** : sa carte disparaît de l'accueil et sa page répond « Monnaie indisponible ». Elle reste proposée dans « Mon mineur », avec la mention « minage arrêté, paiements en cours », tant qu'elle n'est pas complètement éteinte.
- **Minage fusionné** : la page Litecoin donne le mot de passe `doge=VOTRE_ADRESSE_DOGE` ; la page Dogecoin explique qu'elle se mine par la connexion Litecoin. Si Dogecoin est décochée, le mot de passe Litecoin redevient `x`.
- **Bitcoin solo direct** : la page indique que le bloc paie directement le mineur et n'affiche ni paiement minimum ni liste de paiements.

## Installation (principe)

Un serveur web doit, sur une même adresse :

1. servir `index.html`, `style.css`, `app.js` ;
2. servir le fichier `site.json` écrit par le service d'administration ;
3. transmettre `/api/` à l'API publique de Miningcore (port 4000 en local).

Dans le laboratoire, ce rôle est tenu par `outils-labo/ui_server.py`. **Aucune configuration nginx ou Caddy n'a été écrite ni testée.**

## Tests

Script `outils-labo/ui_check.py`, navigateur Chrome sans affichage, contre le laboratoire en marche. 19 contrôles, tous réussis, aucune erreur dans la console du navigateur :

- accueil : nom XtraPool, 3 cartes, derniers blocs, mention « minée avec Litecoin » ;
- Litecoin : adresse du port solo, mot de passe fusionné, changement d'onglet vers PPLNS, paiements ;
- Dogecoin : explication du minage fusionné, pas d'adresse propre ;
- Bitcoin : mentions du solo direct ;
- Mon mineur : total payé et rig affichés pour une adresse du laboratoire ;
- adresse inconnue ou contenant du HTML : message clair, rien n'est injecté dans la page ;
- monnaie inconnue : page « Monnaie indisponible » ;
- téléphone (390 px de large) : pas de défilement horizontal ;
- après décochage de Dogecoin dans l'administration : 2 cartes, page Dogecoin indisponible, mot de passe Litecoin revenu à `x`, Dogecoin toujours consultable dans « Mon mineur » avec ses paiements.

## Écart par rapport au cadrage

Le cadrage prévoyait d'adapter `bitweb-project/miningcore-ui`. Après lecture de son code, je ne l'ai pas repris :

- il appelle `/api/pools-list`, une route qui n'existe pas dans le fork retenu (vérifié dans le code du fork) ;
- il modifie les réglages d'un mineur par une route publique que le fork retenu a supprimée ;
- il affiche une pool à la fois, sans notion de monnaie regroupant un mode solo et un mode PPLNS, ni de minage fusionné, ni de `site.json` ;
- il pèse environ 260 Ko de code propre, plus Bootstrap et Font Awesome.

Le site actuel fait environ 33 Ko au total, écrits pour ce modèle.

## Limites connues

- Pas de graphique d'historique, pas de mise à jour instantanée par WebSocket (rafraîchissement toutes les 30 s).
- Français uniquement.
- Testé avec les valeurs du laboratoire (hashrates presque nuls, monnaies de test). L'affichage de très grands nombres (hashrate réel, difficulté réelle) n'a pas été vérifié sur des données réelles.
- Les liens vers les explorateurs de blocs sont ceux que fournit l'API ; en laboratoire ils pointent vers des transactions qui n'existent pas sur les vrais réseaux.
- L'API répond par des zéros pour une adresse inconnue ; le site affiche alors « Aucune activité connue ».
- Un seul navigateur testé (Chrome).
- Thème sombre écrit mais non vérifié visuellement.
- Aucun en-tête de sécurité n'est posé par le site lui-même : ils seront à régler sur le serveur web.

## Constat annexe du laboratoire

Deux blocs Litecoin n'ont pas été acceptés pendant la préparation des données : le mineur de test passait d'une pool Litecoin à l'autre en moins d'une seconde, et la seconde pool travaillait encore sur l'ancien bloc. Les parts ont été acceptées, les blocs périmés n'ont pas été comptés, ce qui est le comportement attendu. Dans le laboratoire, Litecoin et Dogecoin sont interrogés toutes les secondes ; Bitcoin est notifié immédiatement (ZMQ). Activer la même notification pour Litecoin et Dogecoin sur le vrai serveur réduirait cette fenêtre (non testé).

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `index.html` | Structure de la page. |
| `style.css` | Apparence, thèmes clair et sombre. |
| `app.js` | Lecture de `site.json` et de l'API, pages, mise à jour. |
