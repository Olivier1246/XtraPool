# Pool de minage — dossier de cadrage

Version 5 — 7 décembre 2026 (ajouts : nom XtraPool, exigence d'activation des monnaies par case à cocher)
Statut : deux tests techniques réussis sur une installation temporaire (voir `claude/Rapport_test_regtest.md` et `claude/Rapport_test_multi-monnaies.md`). Rien n'est encore installé chez Olivier ni en production.

Convention de lecture : **[vérifié]** = constaté le 07/12/2026 dans le code source cloné ou sur la page officielle citée. **[non vérifié]** = à confirmer avant de s'appuyer dessus.

---

## 1. Besoin et choix déjà validés

Demande initiale :

- pages web pour l'utilisateur et pour l'administrateur ;
- base de données fiable, rapide, avec la consommation mémoire la plus faible possible ;
- accès Internet pour les utilisateurs, et pour les nœuds si nécessaire ;
- réutiliser et améliorer un projet existant quand c'est possible.

Choix faits par Olivier le 07/12/2026 :

| Sujet | Choix |
| --- | --- |
| Monnaies | Plusieurs monnaies |
| Rémunération | Solo et partagé (PPLNS), les deux |
| Public visé | Pool publique sur Internet |
| Hébergement | Pas encore décidé |
| Base logicielle | Fork **NINJAK1DD/miningcore**, **ligne v0.4.0** (rc.3 aujourd'hui, stable dès sa sortie) — confirmée par Olivier. La v0.3.0 validée au départ ne se compile pas (dépendances vulnérables, voir 11 bis) |
| Monnaies de lancement | « Les plus connues pour commencer », avec possibilité d'en ajouter. Liste de travail : Bitcoin, Litecoin, Dogecoin (proposée, non contestée ; voir 8). Les trois ont été testées en solo et en PPLNS (voir 11 bis) |
| Garde des fonds (PPLNS) | **Option B** : tout construire et valider en réseau de test (voir 9 bis) |
| Volet légal | Mis de côté par décision d'Olivier ; à reprendre à la fin. Travail technique uniquement d'ici là |
| Frais et paiement minimum | Définis au cas par cas, par pool |
| Nom de la pool | **XtraPool** (susceptible de changer) : défini à un seul endroit |
| Activation des monnaies | Une case à cocher par monnaie dans l'administration : décochée, la monnaie disparaît de la liste et son minage s'arrête. Mécanisme vérifié, voir `claude/Specification_activation_monnaies.md` |

---

## 2. Ce qui existe sur GitHub

### 2.1 Moteurs de pool

Parmi les projets trouvés et examinés, un seul moteur couvre à la fois « plusieurs monnaies » et « solo + PPLNS » : **Miningcore** (C#/.NET, PostgreSQL). Les autres projets du tableau sont limités à une monnaie ou au solo. NOMP (Node.js, multi-monnaies) et ses forks sont apparus dans la recherche mais n'ont pas été examinés en détail **[non vérifié]**.

| Projet | Langage / licence | Monnaies | Solo | PPLNS | Base de données | Remarque |
| --- | --- | --- | --- | --- | --- | --- |
| Miningcore (famille) | C# / MIT | Multi | Oui | Oui | PostgreSQL | Voir 2.2 |
| mkpool (Mecanik) | C++23 / GPLv3 | 9 familles (BTC, BCH, BSV, FB, XEC, DGB, LTC, DOGE, ZEC) | Oui | Non décrit | PostgreSQL | Site web et API publique hors du dépôt ouvert |
| Hydrapool (256 Foundation) | Rust / AGPLv3 | Bitcoin | Oui | Oui | — | Bitcoin uniquement |
| Public Pool | TypeScript (NestJS) / MIT | Bitcoin | Oui | Non | — | Bitcoin solo uniquement |
| ckpool | C / GPLv3 | Bitcoin | Oui | — | — | Bitcoin uniquement |
| jtgrassie/monero-pool | C | Monero | — | — | LMDB | Monero uniquement |

Toutes les lignes ci-dessus : **[vérifié]** sur la page du projet ou une page le décrivant ; les cases « — » n'ont pas été vérifiées.

### 2.2 Miningcore : le dépôt d'origine est archivé, il faut choisir un fork

**[vérifié]** par clonage des dépôts (dernier commit de la branche par défaut) et lecture de `Miningcore.csproj`, `coins.json` et `Payments/PaymentSchemes`.

| Dépôt | État | Dernier commit | .NET visé | Monnaies dans coins.json | Modes de paiement |
| --- | --- | --- | --- | --- | --- |
| oliverw/miningcore (origine, 791 étoiles) | Archivé le 20/10/2023 | 31/01/2023 | 6 | 120 | PPLNS, PROP, SOLO |
| blackmennewstyle/miningcore | Archivé le 10/09/2025 | 16/06/2025 | 6 | 181 | + PPLNSBF |
| xiaolin1579/miningcore | Actif ? | 12/09/2025 | 6 | 211 | idem |
| Kudaraidee/miningcore | Actif ? | 12/09/2025 (dernière poussée GitHub, toutes branches : 18/04/2026) | 6 | 213 | idem |
| ocminer/miningcore | Actif | 02/03/2026 | 8 | 164 | idem |
| Blockistry/miningcore (« MCCE ») | Actif | 29/08/2026 | 9 | 260 | idem |
| lurchinms/miningcoreV4 | Actif | 28/11/2026 | 9 | 261 | idem |
| minershaven/miningcore | Actif | 02/12/2026 | 9 | non relevé | idem |
| Aalnase/miningcore-ubuntu24-mflex-webui | Actif ? | 25/07/2026 | **10** | non relevé | idem |
| **NINJAK1DD/miningcore** | Actif | 05/12/2026 | **10** | 225 | SOLO, PPLNS, PROP, PPS |

« idem » = PPLNS, PPLNSBF, PROP, SOLO. L'écosystème est très fragmenté : des dizaines de forks, presque tous à moins de 10 étoiles ; cette liste couvre les plus récents trouvés, pas tous.

Point décisif pour une pool publique : la version de .NET. **[vérifié]** sur le site Microsoft : .NET 6 n'est plus supporté depuis le 12/11/2024 ; .NET 8 et .NET 9 depuis le 10/11/2026 (plus de correctifs de sécurité) ; .NET 10 est la version LTS, supportée jusqu'au 14/11/2028. Parmi les forks examinés, **deux seulement visent un runtime encore corrigé** : NINJAK1DD (généraliste, 291 fichiers de tests, versions publiées) et Aalnase (installateur centré sur une seule monnaie, MFLEX ; 19 fichiers de tests, 0 étoile).

### 2.3 Interfaces web existantes pour Miningcore

**[vérifié]** par clonage.

| Dépôt | Technique | Dernier commit | Licence | Remarque |
| --- | --- | --- | --- | --- |
| minernl/Miningcore.WebUI | HTML/JS statique | 01/07/2021 | Aucun fichier de licence | Ancien |
| NINJAK1DD/Miningcore.WebUI | HTML/JS statique (même base) | 13/10/2026 | Aucun fichier de licence | Compagnon du fork NINJAK1DD |
| bitweb-project/miningcore-ui | JS sans dépendance + Bootstrap 5, 14 langues dont le français, PWA | 09/08/2026 | MIT | Écrite pour le fork bitweb ; compatibilité avec un autre fork à tester |
| soosho/miningcore.ui | Next.js | — | — | Le dépôt ne contient qu'un README : code source non publié, vendu |

Constat : ces interfaces couvrent la partie **utilisateur** (statistiques de la pool, tableau de bord d'un mineur). **Aucune ne fournit d'interface administrateur.** Celle-ci est à développer.

---

## 3. Recommandation

**Moteur : partir du fork NINJAK1DD/miningcore, version stable v0.3.0.**

Raisons, toutes **[vérifié]** dans le dépôt :

- cible .NET 10 LTS ;
- SOLO, PPLNS, PROP et PPS, choisis pool par pool dans la configuration ;
- versions publiées avec sommes de contrôle (stable v0.3.0, candidates v0.4.0-rc.1 à rc.3) ;
- 291 fichiers de tests, intégration continue, documentation d'exploitation (base de données, sauvegarde/restauration, sécurité de l'API d'administration, arrêt d'urgence des paiements) ;
- API d'administration protégée par jeton et liste blanche d'adresses IP ; la route publique de modification des réglages mineur a été supprimée ;
- solo Bitcoin « direct » : le bloc paie directement le mineur, la pool ne détient pas la récompense.

Réserves, à connaître avant de valider :

- projet tenu par un seul exploitant (BTCPool.co.uk, service solo), 4 étoiles sur GitHub : peu de regards extérieurs sur le code **[vérifié]** ;
- son README précise lui-même que la mise en production exige des contrôles d'exploitation ; son relevé de validation (`docs/mainnet-validation.md`) indique un cycle financier complet observé en réel pour Dogecoin (minage fusionné), et « en attente » pour Bitcoin et Litecoin, validés seulement en réseau de test **[vérifié]** ;
- dépendance AutoMapper 16, sous double licence (RPL-1.5 ou licence commerciale Lucky Penny avec un niveau gratuit sous conditions) : l'exploitant doit choisir et documenter son cas **[vérifié]** dans `docs/lucky-penny-licence.md` ; l'éligibilité d'une pool qui prélève des frais est **[non vérifié]** ;
- faire tourner la même monnaie en deux pools (une SOLO, une PPLNS) : **[vérifié]** par le test regtest du 07/12/2026 (Bitcoin, v0.4.0-rc.3).

Solutions écartées :

- écrire un moteur sur mesure (Rust + base embarquée) : mémoire minimale, mais il faudrait réécrire stratum, validation des parts par algorithme, comptabilité et paiements pour chaque monnaie. Risque d'erreur financière élevé ; contraire à la demande de réutiliser l'existant ;
- mkpool, Hydrapool, Public Pool, ckpool : ne couvrent pas « multi-monnaies + PPLNS » ensemble.

---

## 4. Architecture cible

```
Internet
   |
   |-- 443/tcp (HTTPS) ----> Proxy inverse (TLS, limitation de débit)
   |                             |-- pages utilisateur (statiques)
   |                             |-- /api  -> API publique Miningcore (lecture seule)
   |                             '-- /admin -> service d'administration (authentifié)
   |
   '-- ports stratum (tcp, TLS possible) ----> Miningcore
                                                 |-- PostgreSQL (local uniquement)
                                                 '-- nœud de chaque monnaie (RPC/ZMQ local uniquement)
                                                        '-- pair-à-pair vers Internet
```

Composants :

1. **Miningcore** : serveurs stratum, validation des parts, comptabilité, paiements, API REST et WebSocket.
2. **PostgreSQL** : parts, blocs, soldes, statistiques, paiements.
3. **Un nœud complet par monnaie** (plus son portefeuille pour les modes où la pool paie).
4. **Proxy inverse HTTPS** devant le web et l'API publique.
5. **Interface utilisateur** : pages statiques qui n'appellent que l'API publique.
6. **Interface administrateur** : petit service côté serveur, avec sa propre authentification, qui appelle l'API d'administration. Le jeton d'administration ne doit jamais atteindre le navigateur (exigence de la documentation du fork **[vérifié]**).

Identité des mineurs : pas de compte ni de mot de passe. Le mineur se connecte avec son adresse de portefeuille comme nom d'utilisateur (`ADRESSE.nom_du_rig`) et consulte ses statistiques avec cette adresse **[vérifié]**. Conséquence : pas de données personnelles ni de mots de passe à stocker côté utilisateur.

---

## 5. Base de données

- PostgreSQL est imposé : c'est le seul stockage implémenté dans Miningcore, dans le dépôt d'origine comme dans le fork **[vérifié]** (`Persistence/Postgres`).
- Version : la documentation du fork recommande PostgreSQL 15 ou plus, et teste les versions 15 à 18 **[vérifié]**.
- Fiabilité : base transactionnelle ; le fork documente sauvegarde, restauration, reprise après disque plein et partitionnement de la table des parts **[vérifié]**.
- Mémoire : la consommation de PostgreSQL dépend de ses réglages (tampons, nombre de connexions) et du volume de parts. Première mesure, à vide, réglages par défaut : **61 Mo pour PostgreSQL, 227 Mo pour Miningcore** (test regtest du 07/12/2026) ; avec six pools sur trois monnaies : **48 Mo pour PostgreSQL, 288 Mo pour Miningcore**. La mesure en charge reste à faire, puis les réglages seront ajustés au plus bas qui tient la charge.
- La demande « mémoire la plus petite possible » ne peut donc pas être satisfaite par un changement de moteur de base sans abandonner Miningcore. Sur la machine, le poste mémoire dominant sera très probablement les nœuds des monnaies, pas la base **[non vérifié]**, à mesurer.

---

## 6. Interfaces web

### Utilisateur (public, sans connexion)

- accueil : liste des pools, hashrate, mineurs, frais, derniers blocs ;
- page par pool : statistiques, blocs, paiements, adresses et ports de connexion, aide à la configuration du mineur ;
- tableau de bord mineur par adresse : hashrate, rigs, solde, paiements, gains journaliers.

Routes de l'API publique disponibles **[vérifié]** : `/api/pools`, `/api/pools/{id}`, `/performance`, `/miners`, `/blocks`, `/payments`, `/miners/{adresse}` et ses sous-routes (`blocks`, `payments`, `balancechanges`, `earnings/daily`, `performance`, `settings`).

Base proposée : partir de bitweb-project/miningcore-ui (MIT, français déjà présent, sans dépendance) et l'adapter à l'API du fork retenu ; compatibilité à tester.

### Administrateur (accès restreint)

À développer. Fonctions que l'API d'administration du fork permet **[vérifié]** : activer ou suspendre les paiements (globalement ou par pool), régler le niveau de journalisation, modifier les réglages d'un mineur, routes de lecture réservées. Le reste (vue des soldes, blocs en attente, état des nœuds, alertes) sera lu dans l'API et dans PostgreSQL en lecture seule.

---

## 7. Accès Internet

| Flux | Sens | Exposition |
| --- | --- | --- |
| Web utilisateur (HTTPS 443) | Entrant | Public |
| Stratum (un port ou plus par pool) | Entrant | Public |
| Pair-à-pair des nœuds | Sortant (entrant facultatif) | Internet |
| RPC / ZMQ des nœuds | Local | Jamais exposé |
| PostgreSQL | Local | Jamais exposé |
| API Miningcore (port 4000, écoute sur 127.0.0.1 par défaut **[vérifié]**) | Local, derrière le proxy | Jamais exposée directement |
| Administration | Entrant restreint (VPN ou liste d'adresses) | Non public |

---

## 8. Hébergement

Recommandation de principe : **serveur loué avec adresse IP publique fixe** (VPS ou dédié), plutôt qu'une connexion domestique. Une pool publique attire des attaques par saturation et expose l'adresse du serveur ; les mineurs attendent une disponibilité continue.

### Monnaies de lancement proposées

Bitcoin, Litecoin et Dogecoin. Raisons **[vérifié]** dans le dépôt : ce sont les trois monnaies du fichier `config.example.json` du fork ; le fork gère le minage fusionné Litecoin + Dogecoin (un mineur Litecoin mine aussi Dogecoin) ; le relevé de validation en conditions réelles du fork porte sur cette famille (Dogecoin observé en réel, Bitcoin et Litecoin en attente).

Ajouter une monnaie plus tard = ajouter une entrée de pool dans la configuration et installer son nœud, si la monnaie figure parmi les 225 définitions de `coins.json`. Sinon il faut d'abord écrire et tester sa définition.

### Chiffrage (premier ordre de grandeur)

| Nœud | Disque | Source |
| --- | --- | --- |
| Bitcoin Core | 750 Go minimum (prérequis officiel) ; chaîne d'environ 770 Go fin 2026, +60 à 80 Go par an | bitcoin.org, spark.money **[vérifié]** |
| Dogecoin Core | 136,6 Go relevés mi-2024 ; valeur actuelle non trouvée | coinlore **[vérifié]** pour 2024, actuel **[non vérifié]** |
| Litecoin Core | Aucun chiffre fiable trouvé | **[non vérifié]** |

Conséquences :

- **Disque** : SSD de 2 To pour les trois nœuds complets, PostgreSQL et la marge de croissance. Un nœud Bitcoin élagué (« pruned ») réduirait fortement ce besoin, mais sa compatibilité avec le fork n'est **[non vérifié]** ; la documentation précise seulement que `txindex` n'est pas requis **[vérifié]**.
- **Mémoire** : le prérequis officiel de Bitcoin Core est de 512 Mo au strict minimum ; les guides pratiques recommandent 4 à 8 Go pour ce seul nœud **[vérifié]**. Hypothèse de départ pour trois nœuds + PostgreSQL + Miningcore : 16 Go. C'est une hypothèse, pas une mesure ; elle sera corrigée après l'installation de test.
- **Prix** : aucun tarif d'hébergeur n'a été relevé à ce stade.

Système : la version stable du fork fournit une archive pour Ubuntu 26.04 x64 (et une archive de compatibilité pour Ubuntu 22.04) **[vérifié]**.

---

## 9. Risques

1. **Garde des fonds.** En PPLNS, la pool reçoit les récompenses puis paie les mineurs : elle détient l'argent d'autrui. Un portefeuille compromis ou une erreur de comptabilité coûte de l'argent réel. Le solo Bitcoin direct du fork évite ce point pour Bitcoin uniquement.
2. **Obligations légales** d'une pool publique qui détient et redistribue des crypto-actifs depuis la France : question ouverte, détaillée au point 9 bis. À faire valider par un professionnel avant toute ouverture au public. Ce document n'est pas un avis juridique.
3. **Sécurité d'exposition** : saturation des ports stratum, abus de l'API, compromission du serveur.
4. **Maturité du fork** : voir les réserves du point 3.
5. **Charge d'exploitation** : mises à jour des nœuds lors des évolutions de chaque réseau, surveillance, sauvegardes.

---

## 9 bis. Garde des fonds : conséquences et alternatives

### Ce que « détenir les fonds » veut dire

Tout ce qui suit est **[vérifié]** dans la documentation du fork, sauf mention contraire.

- **PPLNS, PROP, PPS** (toutes monnaies) : la récompense du bloc arrive sur le portefeuille de la pool, puis la pool paie chaque mineur. La garde est inhérente à ces modes : ce n'est pas une option.
- **SOLO Bitcoin** : par défaut dans le fork, le bloc paie directement le mineur ; la récompense ne passe jamais par la pool. La documentation précise que cela réduit la garde sans supprimer la confiance (le mineur fait confiance à la pool pour construire le bloc honnêtement).
- **SOLO des autres monnaies** (Litecoin, Dogecoin…) : le paiement direct n'existe que pour Bitcoin. La récompense passe donc par le portefeuille de la pool.

### Conséquences pratiques

1. **Portefeuille « chaud » sur le serveur** : les clés qui signent les paiements sont en ligne. Un serveur compromis = fonds volés. La documentation demande de limiter le solde de ce portefeuille à la réserve de fonctionnement et aux paiements proches.
2. **Réserve pour les frais de transaction** : si la pool paie les frais, le portefeuille doit contenir une réserve confirmée en plus des récompenses, sinon les paiements échouent. Alternative : faire payer les frais par les mineurs (`minersPayTxFees`).
3. **Dette envers les mineurs** : les soldes en base sont de l'argent dû. Une erreur de comptabilité, une base perdue ou un bloc orphelin mal traité se règle avec de l'argent réel. D'où sauvegardes testées de la base et des portefeuilles.
4. **Délai** : une récompense n'est dépensable qu'après maturité (100 blocs sur Bitcoin ; seuil par défaut de 102 confirmations dans le fork pour la famille Bitcoin).
5. **Charge d'exploitation** : surveillance des soldes, rapprochement après chaque arrêt brutal, procédure d'arrêt d'urgence des paiements.

### Conséquences légales

- **[vérifié]** La « conservation et administration de crypto-actifs pour le compte de clients » est un service réglementé par le règlement européen MiCA : le fournir exige un agrément de prestataire de services sur crypto-actifs (PSCA).
- **[vérifié]** En France, la période transitoire a pris fin le 1er juillet 2026 ; l'ancien régime national (PSAN) est abrogé depuis le 2 juillet 2026 (AMF).
- **[non vérifié]** Aucune source trouvée ne dit si une pool de minage qui garde temporairement les récompenses de ses mineurs avant de les payer entre ou non dans cette définition. La question est ouverte et doit être posée à l'AMF ou à un avocat spécialisé **avant** d'ouvrir un mode avec garde au public. Ce document n'est pas un avis juridique.

### Ce n'est pas obligatoire : trois façons de procéder

| Option | Contenu | Garde des fonds |
| --- | --- | --- |
| A | Bitcoin en SOLO direct uniquement | Aucune récompense de mineur détenue |
| B (proposée) | Tout construire et valider en réseau de test (solo et PPLNS). Ouverture publique par étapes : d'abord Bitcoin SOLO direct ; les modes avec garde seulement après réponse sur le point légal | Aucune tant que la question légale n'est pas tranchée |
| C | Ouverture publique directe de tous les modes | Oui, dès le départ ; risque légal non levé |

L'option B ne retarde pas le travail technique : seule la date d'ouverture au public des modes avec garde dépend de la réponse légale.

---

## 10. Décisions

Prises le 07/12/2026 :

1. Base **NINJAK1DD/miningcore v0.3.0** : validée.
2. Garde des fonds en PPLNS : accord de principe.
3. Frais et paiement minimum : au cas par cas.

4. Option **B** du point 9 bis retenue ; volet légal reporté à la fin.

5. Version : poursuite sur la ligne **v0.4.0** (rc.3 aujourd'hui, stable à sa sortie) à la place de v0.3.0.

Restant à confirmer : rien à ce stade.

---

## 11. Étapes proposées

1. Installation de test locale : PostgreSQL + Miningcore + un nœud en réseau de test (regtest/testnet), sans argent réel.
2. Validation du minage solo et PPLNS sur ce réseau de test, y compris un cycle complet bloc trouvé → maturité → paiement.
3. Mesure de la mémoire réelle (Miningcore, PostgreSQL, nœud) et réglage de PostgreSQL.
4. Interface utilisateur adaptée et branchée sur l'API publique.
5. Interface administrateur.
6. Chiffrage et choix de l'hébergement, durcissement (pare-feu, TLS, sauvegardes, supervision).
7. Mise en service progressive, monnaie par monnaie.

---

## 11 bis. Premier test technique (07/12/2026)

Détail dans `claude/Rapport_test_regtest.md`. En résumé, sur une chaîne Bitcoin privée (regtest), sans argent réel :

- **v0.3.0 ne se compile pas** : l'audit des dépendances du fork bloque sur AutoMapper 16.2.0 et System.Security.Cryptography.Pkcs 10.0.0 (vulnérabilités connues). Test réalisé avec **v0.4.0-rc.3**, qui passe cet audit.
- Pool solo et pool PPLNS sur la même monnaie : fonctionnent ensemble.
- Solo direct : le bloc paie 49,5 BTC au mineur et 0,5 BTC (1 %) à l'adresse de frais, rien à la pool.
- PPLNS : soldes calculés par la pool identiques au recalcul indépendant ; paiement constaté sur la chaîne.
- Les étapes 1 à 3 du point 11 sont faites pour Bitcoin, à vide.

Deuxième test, même jour, détail dans `claude/Rapport_test_multi-monnaies.md` :

- Une seule instance, **six pools sur trois monnaies** : Bitcoin, Litecoin, Dogecoin, chacune en solo et en PPLNS, avec minage fusionné Litecoin + Dogecoin.
- Pour les neuf adresses de mineurs, le montant reçu sur la chaîne est identique au recalcul indépendant.
- Un incident, dû à la préparation du portefeuille Dogecoin de test (compte de portefeuille), corrigé ; la pool a réessayé et payé une seule fois.
- Restent : interfaces web, charge, pannes, difficulté réelle (hors regtest).

---

## 12. Sources

Dépôts clonés et lus le 07/12/2026 :

- https://github.com/oliverw/miningcore
- https://github.com/blackmennewstyle/miningcore
- https://github.com/ocminer/miningcore
- https://github.com/Kudaraidee/miningcore
- https://github.com/xiaolin1579/miningcore
- https://github.com/Blockistry/miningcore
- https://github.com/lurchinms/miningcoreV4
- https://github.com/minershaven/miningcore
- https://github.com/Aalnase/miningcore-ubuntu24-mflex-webui
- https://github.com/NINJAK1DD/miningcore
- https://github.com/NINJAK1DD/Miningcore.WebUI
- https://github.com/minernl/Miningcore.WebUI
- https://github.com/bitweb-project/miningcore-ui
- https://github.com/soosho/miningcore.ui

Pages consultées :

- https://github.com/Mecanik/mkpool
- https://github.com/benjamin-wilson/public-pool
- https://github.com/jtgrassie/monero-pool
- Hydrapool (256 Foundation) : https://github.com/256-foundation/Hydrapool
- Comparatif des logiciels de pool Bitcoin : https://www.spark.money/tools/bitcoin-open-source-pool-software-comparison
- Politique de support .NET : https://dotnet.microsoft.com/en-us/platform/support/policy/dotnet-core
- Configuration Miningcore (wiki d'origine) : https://github.com/oliverw/miningcore/wiki/Configuration
- Prérequis Bitcoin Core : https://bitcoin.org/en/bitcoin-core/features/requirements
- Taille de la chaîne Bitcoin : https://www.spark.money/tools/bitcoin-node-storage-calculator
- Taille de la chaîne Dogecoin (juillet 2024) : https://www.coinlore.com/coin/dogecoin
- AMF, fin de la période transitoire MiCA : https://www.amf-france.org/fr/actualites-publications/communiques/communiques-de-lamf/crypto-actifs-la-fin-de-la-periode-de-transition-entre-la-loi-pacte-et-le-reglement-europeen-mica
- AMF, liste des PSAN radiés : https://www.amf-france.org/fr/espace-professionnels/fintech/mes-relations-avec-lamf/prestataire-de-services-sur-crypto-actifs-psca/liste-des-psan-radies
- Services soumis à agrément MiCA : https://proofoftalk.io/blog/mica-casp-authorisation/
- Documentation du fork lue pour le point 9 bis : `docs/bitcoin-direct-solo.md`, `docs/operations.md`, `docs/custodial-confirmation-policy.md`, `README.md`

Page non lue : https://github.com/soosho/miningcore (limite du service de lecture, puis clonage refusé — dépôt inaccessible).
