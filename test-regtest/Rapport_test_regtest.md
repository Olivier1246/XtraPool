# Pool de minage — rapport du premier test (regtest)

Date : 7 décembre 2026
Périmètre : technique uniquement (le volet légal est mis de côté, à reprendre à la fin — décision d'Olivier). Option B retenue : tout construire et valider en réseau de test.

Tout ce qui figure ici a été exécuté et observé le 07/12/2026. Aucun argent réel : chaîne Bitcoin privée « regtest ».

**Où le test a tourné** : dans l'environnement de travail temporaire de Claude (Ubuntu 24.04, 2 cœurs, 8 Go), pas sur une machine d'Olivier. Cette installation n'est pas conservée. Les fichiers de ce dossier permettent de la refaire sur une machine Linux.

---

## 1. Résultat en une ligne

La chaîne complète fonctionne : compilation → base → nœud → pool **solo** et pool **PPLNS** sur la même monnaie → blocs trouvés → maturité → comptabilité → paiement sur la chaîne. Les montants calculés par la pool ont été recalculés séparément et correspondent au satoshi près.

## 2. Écart par rapport à la décision : v0.3.0 remplacée par v0.4.0-rc.3

La version validée, **v0.3.0, ne se compile pas** : la restauration des paquets s'arrête sur des vulnérabilités connues dans deux dépendances.

| Dépendance (v0.3.0) | Gravité signalée | Avis |
| --- | --- | --- |
| AutoMapper 16.2.0 | élevée | GHSA-6vhm-j9h7-f9gh, GHSA-gpwp-5797-mjff |
| System.Security.Cryptography.Pkcs 10.0.0 | modérée et élevée | GHSA-2fmv-rv2c-59x7, GHSA-846f-f764-76mx |

Ce blocage est voulu par le fork lui-même (son `Directory.Build.props` traite ces avis comme des erreurs). Le contourner aurait signifié tester une version à dépendances vulnérables.

Le test a donc été fait avec **v0.4.0-rc.3** (commit `8dc11d24`, 30/11/2026), qui référence AutoMapper 16.3.0 et Pkcs 10.0.15 et passe l'audit de dépendances. C'est une version candidate, pas une version stable.

**Décision à prendre** : poursuivre sur la ligne v0.4.0 (rc.3 aujourd'hui, stable dès sa publication) à la place de v0.3.0.

## 3. Ce qui a été installé

| Composant | Version | Remarque |
| --- | --- | --- |
| Miningcore (fork NINJAK1DD) | 0.4.0-rc.3, compilé depuis les sources | script `build-ubuntu-24.04.sh` du dépôt ; plus de 10 minutes sur 2 cœurs |
| .NET | 10.0.15 (paquets Ubuntu) | |
| PostgreSQL | 16.15 (paquets Ubuntu), réglages par défaut | schéma `createdb.sql` + `add_wallet_payout_control.sql` |
| Bitcoin Core | 31.1 (bitcoincore.org) | somme SHA-256 vérifiée ; signature GPG du fichier de sommes **non vérifiée** |

## 4. Tests et résultats

### 4.1 Deux pools sur la même monnaie

Une pool `btc-solo` (SOLO direct, port 3032) et une pool `btc-pplns` (PPLNS, port 3042) tournent ensemble sur le même nœud Bitcoin. Le point noté « non vérifié » dans le dossier de cadrage est levé.

### 4.2 Solo direct

4 blocs minés par l'adresse mineur M1.

- Sortie du bloc (coinbase) relevée sur la chaîne pour le bloc 2 : **49,5 BTC à l'adresse du mineur, 0,5 BTC à l'adresse de frais (1 %)**, rien à l'adresse de la pool.
- En base : 4 blocs de type `bitcoin-coinbase-direct`, passés de `pending` à `confirmed` après maturité. Aucun solde, aucun paiement : la pool ne détient rien.

### 4.3 PPLNS

60 parts soumises par trois adresses, dans le rapport 3 / 2 / 1 (30, 20 et 10 parts). Fenêtre PPLNS réglée à 30 parts. Sur regtest, chaque part acceptée est aussi un bloc : 60 blocs.

Après 110 blocs de maturité :

| Adresse | Parts | Solde calculé par la pool | Recalcul indépendant | Reçu sur la chaîne |
| --- | --- | --- | --- | --- |
| M1 | 30 | 1163,25 | 1163,25 | 1163,25 (+ 198 du solo = 1361,25) |
| M2 | 20 | 734,25 | 734,25 | 734,25 |
| M3 | 10 | 354,75 | 354,75 | 354,75 |
| Frais (1 %) | — | 30,00 | 30,00 | 30,00 |

- Le recalcul indépendant est un script séparé qui rejoue la règle PPLNS à partir des parts exportées de la base **avant** la maturité.
- Paiement : une seule transaction (`e3e7e8d7…a759`), 3 lignes dans la table `payments`, soldes remis à zéro, 1 confirmation observée. Frais de transaction : 0,0006564 BTC, payés par la pool.
- Portefeuille de la pool après paiement : 799,7493436 BTC, soit exactement 3052 − 2252,25 − 0,0006564.

À savoir : 717,75 BTC des 60 blocs n'ont été attribués à personne. C'est l'effet normal du démarrage d'une pool PPLNS (les 29 premiers blocs ont une fenêtre incomplète) ; ce reliquat reste dans le portefeuille de la pool.

### 4.4 Garde-fou des paiements

À l'installation, le contrôle des paiements est **en pause** : la pool a crédité les soldes mais n'a rien envoyé tant que la reprise n'a pas été ordonnée dans la base (`set_paused(false, …)`). Comportement conforme à la documentation du fork.

### 4.5 API

- Publique (port 4000) : `/api/pools` renvoie les deux pools, leur mode, leurs frais, le nombre de blocs et le total payé ; `/api/pools/btc-pplns/miners/{adresse}` renvoie le total payé et le lien du dernier paiement.
- Administration (port 4001) : **401 sans jeton, 200 avec jeton**. La même route demandée sur le port public répond 404.

### 4.6 Journal

Depuis le dernier redémarrage : 62 parts acceptées, 0 rejetée, 0 ligne d'erreur.

## 5. Mémoire mesurée

Mesure en PSS (mémoire réellement attribuable à chaque composant), installation au repos après le test.

| Composant | Mémoire | Conditions |
| --- | --- | --- |
| Miningcore | 227 Mo | 2 pools, aucun mineur connecté |
| PostgreSQL | 61 Mo | réglages par défaut (`shared_buffers` 128 Mo, 100 connexions max), 3 connexions ouvertes, base de 9,5 Mo |
| Bitcoin Core | 57 Mo | regtest, chaîne de 176 blocs : **non représentatif** d'un nœud réel |

Lecture : dans ce test, la base de données est le plus petit poste. Ces chiffres sont des planchers à vide. Ils ne disent rien de la charge réelle (nombre de mineurs, volume de parts) ni d'un nœud Bitcoin sur le réseau principal ; ces deux mesures restent à faire.

## 6. Pièges rencontrés (à reprendre tels quels pour l'installation réelle)

1. **Jeton d'administration** : exactement 64 caractères hexadécimaux, dans la variable `MININGCORE_ADMIN_API_TOKEN`. Sinon l'API d'administration est désactivée au démarrage.
2. **Contrôle des paiements** : sans le script `add_wallet_payout_control.sql`, appliqué par un administrateur de la base distinct du compte de l'application, Miningcore refuse de démarrer.
3. **Un seul portefeuille chargé** sur le nœud utilisé par la pool : choix de précaution. Le test n'a pas démontré qu'un second portefeuille chargé fait échouer le démarrage (non vérifié).
4. **Adresse de pool en bech32** (pool avec garde) : il faut `"addressType": "BechSegwit"` et `"bechPrefix"` (`bcrt` en regtest ; `bc` attendu sur le réseau principal, non testé).
5. **Le nœud doit avoir au moins un pair**, sinon la pool attend indéfiniment. En regtest, il faut donc un second nœud.
6. **Compilation** : exige l'historique git complet et une branche nommée (l'outil de numérotation de version échoue sur un clone superficiel ou une étiquette détachée).
7. **Licence AutoMapper** : au démarrage, un avertissement rappelle qu'une clé de licence est requise en production (voir dossier de cadrage).
8. **Si une pool échoue au démarrage, l'autre s'arrête aussi.**

## 7. Limites de ce test

- Bitcoin uniquement. Litecoin et Dogecoin (minage fusionné) restent à tester.
- Un mineur de test logiciel, un seul à la fois. Pas de vrai matériel, pas de mineurs simultanés, pas de test de charge.
- Regtest : difficulté minimale, chaque part est un bloc. Le comportement à difficulté réelle (parts qui ne sont pas des blocs, difficulté variable) n'est pas couvert.
- Pas de test de panne (arrêt brutal, perte de la base, bloc orphelin).
- Pas d'interface web : uniquement l'API.
- Miningcore lancé en tant que root pour ce test (il affiche un avertissement) ; l'installation réelle devra utiliser un compte de service dédié.

## 8. Fichiers de ce dossier

| Fichier | Contenu |
| --- | --- |
| `config.regtest.json` | Configuration Miningcore utilisée (2 pools). Mots de passe de laboratoire, à ne jamais réutiliser. |
| `bitcoin.pool-node.conf` | Configuration du nœud Bitcoin de la pool. |
| `bitcoin.peer-node.conf` | Configuration du second nœud (pair). |
| `regtest_miner.py` | Mineur de test Stratum V1 (SHA-256d), pour regtest uniquement. |
| `Procedure_test_regtest.md` | Les commandes exécutées, dans l'ordre. |

## 9. Suite proposée

1. Décision sur la version (point 2).
2. Même test pour Litecoin + Dogecoin en minage fusionné.
3. Interface utilisateur branchée sur l'API publique.
4. Interface administrateur.
5. Tests de charge et de panne, puis mesure mémoire en charge.
