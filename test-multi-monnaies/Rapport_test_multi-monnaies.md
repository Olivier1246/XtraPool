# Pool de minage — rapport du deuxième test (multi-monnaies, regtest)

Date : 7 décembre 2026
Version testée : Miningcore fork NINJAK1DD **v0.4.0-rc.3** (ligne v0.4.0 confirmée par Olivier le 07/12/2026).
Périmètre : technique uniquement. Aucun argent réel : trois chaînes privées « regtest ».

Tout ce qui figure ici a été exécuté et observé le 07/12/2026, dans l'environnement de travail temporaire de Claude (Ubuntu 24.04, 2 cœurs, 8 Go), pas sur une machine d'Olivier. L'installation n'est pas conservée.

---

## 1. Résultat en une ligne

Une seule instance de Miningcore a fait tourner **six pools sur trois monnaies** — Bitcoin, Litecoin et Dogecoin, chacune en solo et en PPLNS — avec le **minage fusionné Litecoin + Dogecoin**. Pour les neuf adresses de mineurs, le montant reçu sur la chaîne est identique au montant recalculé séparément.

## 2. Configuration testée

| Pool | Monnaie | Mode | Port mineur | Remarque |
| --- | --- | --- | --- | --- |
| `btc-solo` | Bitcoin | SOLO direct | 3032 | le bloc paie directement le mineur |
| `btc-pplns` | Bitcoin | PPLNS | 3042 | |
| `ltc-solo` | Litecoin | SOLO | 3052 | fusionné avec `doge-solo` |
| `ltc-pplns` | Litecoin | PPLNS | 3062 | fusionné avec `doge-pplns` |
| `doge-solo` | Dogecoin | SOLO | aucun | alimentée par `ltc-solo` |
| `doge-pplns` | Dogecoin | PPLNS | aucun | alimentée par `ltc-pplns` |

Minage fusionné : le mineur se connecte **uniquement au port Litecoin**, avec son adresse Litecoin comme nom d'utilisateur et `doge=ADRESSE_DOGECOIN` comme mot de passe. Chaque preuve de travail sert aux deux chaînes.

Logiciels : Litecoin Core 0.21.5.8 et Dogecoin Core 1.14.9 (les versions citées par la documentation du fork), Bitcoin Core 31.1. Sommes SHA-256 vérifiées pour les trois ; signatures GPG des fichiers de sommes **non vérifiées**.

Frais de pool : 1 % partout. Fenêtre PPLNS : 30 parts.

## 3. Ce qui a été miné

| Pool | Parts acceptées | Rejetées | Blocs |
| --- | --- | --- | --- |
| `btc-solo` | 3 | 0 | 3 |
| `btc-pplns` | 12 (rapport 3/2/1) | 0 | 12 |
| `ltc-solo` | 7 (4 pour M1, 3 pour M2) | 0 | 7 Litecoin + 7 Dogecoin |
| `ltc-pplns` | 60 (rapport 3/2/1) | 0 | 60 Litecoin + 60 Dogecoin |

Hauteurs des chaînes après minage, conformes au décompte : Bitcoin 16, Litecoin 69, Dogecoin 97. Chaque part Litecoin a bien produit un bloc sur les deux chaînes.

## 4. Vérification des montants

Après maturité (110 blocs sur Bitcoin et Litecoin, 260 sur Dogecoin), tous les blocs sont passés à `confirmed` et tous les soldes ont été payés puis remis à zéro.

« Attendu » = recalcul indépendant, par un script séparé, à partir des parts et des blocs exportés de la base **avant** la maturité. « Reçu » = lu dans le portefeuille des mineurs, sur un second nœud, après une confirmation.

| Monnaie | Adresse | Attendu | Reçu sur la chaîne |
| --- | --- | --- | --- |
| Bitcoin | M1 | 128,7 (49,5 solo + 79,2 PPLNS) | 128,7 |
| Bitcoin | M2 | 135,3 (99 solo + 36,3 PPLNS) | 135,3 |
| Bitcoin | M3 | 13,2 | 13,2 |
| Litecoin | M1 | 1 361,25 (198 solo + 1 163,25 PPLNS) | 1 361,25 |
| Litecoin | M2 | 882,75 (148,5 solo + 734,25 PPLNS) | 882,75 |
| Litecoin | M3 | 354,75 | 354,75 |
| Dogecoin | M1 | 13 612 500 (1 980 000 solo + 11 632 500 PPLNS) | 13 612 500 |
| Dogecoin | M2 | 8 827 500 (1 485 000 solo + 7 342 500 PPLNS) | 8 827 500 |
| Dogecoin | M3 | 3 547 500 | 3 547 500 |

Paiements enregistrés par la pool :

| Pool | Lignes de paiement | Transactions | Total |
| --- | --- | --- | --- |
| `btc-pplns` | 3 | 1 | 128,7 |
| `ltc-solo` | 2 | 1 | 346,5 |
| `ltc-pplns` | 6 | 2 | 2 252,25 |
| `doge-solo` | 2 | 1 | 3 465 000 |
| `doge-pplns` | 3 | 1 | 22 522 500 |

`btc-solo` n'a aucun paiement : le bloc a payé directement les mineurs. Pour Litecoin PPLNS, le paiement s'est fait en deux transactions parce que les blocs ont mûri sur deux cycles de paiement.

## 5. Incident pendant le test : paiements Dogecoin refusés

Les paiements Dogecoin ont d'abord échoué pendant 4 cycles avec l'erreur du portefeuille « fonds insuffisants » (code −6), alors que le portefeuille contenait 48,5 millions de DOGE.

- **Cause** : une erreur dans ma préparation du portefeuille de test. Dogecoin Core 1.14 utilise encore des « comptes » dans le portefeuille. J'avais créé l'adresse de la pool avec `getnewaddress pool`, ce qui range ses fonds dans un compte nommé `pool`. Miningcore paie depuis le compte par défaut, qui était vide.
- **Correction** : déplacement des fonds vers le compte par défaut (`move "pool" "" …`).
- **Comportement de la pool** : elle a conservé les soldes, a réessayé au cycle suivant et a payé une seule fois. Aucune intervention dans la base.

À retenir pour l'installation réelle : avec Dogecoin Core 1.14, créer l'adresse de la pool **sans nom de compte** (`getnewaddress` seul).

Ces 8 lignes d'erreur (4 cycles × 2 pools) sont les seules du journal. 82 parts acceptées, 0 rejetée.

## 6. Mémoire mesurée

Mesure en PSS, installation au repos après le test.

| Composant | Test 1 (2 pools, 1 monnaie) | Test 2 (6 pools, 3 monnaies) |
| --- | --- | --- |
| Miningcore | 227 Mo | 288 Mo |
| PostgreSQL (réglages par défaut) | 61 Mo | 48 Mo |
| Nœud Bitcoin (regtest) | 57 Mo | 53 Mo |
| Nœud Litecoin (regtest) | — | 77 Mo |
| Nœud Dogecoin (regtest) | — | 47 Mo |

Lecture : tripler le nombre de pools a ajouté environ 60 Mo à Miningcore. La base reste le plus petit poste ; elle pesait 10 Mo sur disque. Ces mesures sont à vide et sur des chaînes minuscules : elles ne valent ni pour la charge réelle ni pour des nœuds sur les réseaux principaux.

## 7. Autres constats

1. **Deux paires fusionnées sur les mêmes nœuds** : `ltc-solo`/`doge-solo` et `ltc-pplns`/`doge-pplns` partagent le même nœud Litecoin et le même nœud Dogecoin sans conflit.
2. **Adresses Litecoin bech32** : il faut `"addressType": "Litecoin"` et `"bechPrefix"` (`rltc` en regtest ; `ltc` attendu sur le réseau principal, non testé).
3. **Maturité Dogecoin** : la définition de la monnaie dans le fork (`coins.json`) fixe 251 confirmations avant de créditer un bloc Dogecoin ; d'après sa documentation, le seuil par défaut est 102 pour Bitcoin et Litecoin.
4. **Écriture différée des parts** : les parts sont écrites en base par lots, avec quelques secondes de retard. Une lecture immédiate de la base peut donc être incomplète ; elle était complète quelques secondes plus tard.
5. **Arrêt brutal d'un nœud de test** : entre les deux tests, l'environnement a été arrêté sans fermeture propre et la chaîne Bitcoin regtest du premier test a été perdue (retour au bloc 0). La base de test a donc été recréée pour ce deuxième test. C'est probablement un effet du laboratoire (chaîne très courte, nœud arrêté sans fermeture propre), mais cela confirme qu'un test de panne dédié reste à faire.

## 8. Limites de ce test

- Regtest : difficulté minimale, chaque part est aussi un bloc. Le comportement à difficulté réelle (parts ordinaires, difficulté variable) n'est pas couvert.
- Mineur de test logiciel, un seul à la fois : pas de vrai matériel, pas de mineurs simultanés, pas de charge.
- Pas de test de panne ni de bloc orphelin.
- Le cas d'un mineur Litecoin sans adresse Dogecoin n'a pas été testé.
- Pas d'interface web : uniquement l'API.
- Miningcore lancé en root dans le laboratoire.

## 9. Fichiers de ce dossier

| Fichier | Contenu |
| --- | --- |
| `config.regtest-multi.json` | Configuration Miningcore des six pools. Mots de passe de laboratoire, à ne jamais réutiliser. |
| `litecoin.*.conf`, `dogecoin.*.conf` | Configurations des nœuds Litecoin et Dogecoin (pool et pair). Celles de Bitcoin sont dans `test-regtest`. |
| `regtest_miner.py` | Mineur de test, désormais SHA-256d **et** Scrypt, avec mot de passe Stratum réglable. Remplace la version du premier test. |
| `api-exemples.zip` | 36 réponses réelles de l'API publique (pools, blocs, paiements, mineurs), pour développer l'interface sans relancer le laboratoire. |

Commandes propres à ce test (le reste est identique à `test-regtest/Procedure_test_regtest.md`) :

```bash
# Nœuds : mêmes principes que Bitcoin (un nœud pool + un nœud pair par monnaie)
ltc/bin/litecoind  -datadir=$PWD/ltcdata ;  ltc/bin/litecoind  -datadir=$PWD/ltcdata2
doge/bin/dogecoind -datadir=$PWD/dogedata ; doge/bin/dogecoind -datadir=$PWD/dogedata2
L1="ltc/bin/litecoin-cli -datadir=$PWD/ltcdata";  D1="doge/bin/dogecoin-cli -datadir=$PWD/dogedata"
$L1 createwallet pool
$L1 generatetoaddress 2  $LPOOL
$D1 generatetoaddress 30 $DPOOL       # 30 blocs par précaution avant le minage fusionné (nécessité non vérifiée)

# Minage fusionné : port Litecoin, adresse Dogecoin dans le mot de passe
MINER_ALGO=scrypt MINER_PASSWORD="doge=$DM1" python3 regtest_miner.py 127.0.0.1 3062 $LM1.rig1 3 0.3

# Maturité
$L1 generatetoaddress 110 <adresse hors pool>
$D1 generatetoaddress 260 <adresse hors pool>
```

## 10. Suite proposée

1. Interface utilisateur, développée contre les réponses de `api-exemples.zip` puis vérifiée sur un laboratoire relancé.
2. Interface administrateur.
3. Tests de charge et de panne, mesure mémoire en charge.
4. Passage à la version stable v0.4.0 dès sa publication, avec rejeu de ces deux tests.
