# xtrapool-ltr : les chiffres par mineur de la pool Lataris

État au 18/12/2026. Service en lecture seule, posé à côté de `ltr-pool` (la pool de référence de Lataris, `Installer_pool_Lataris.md`). `ltr-pool` ne publie rien par adresse : ce service lit ce qu'elle écrit et en tire, pour une adresse de mineur, de quoi remplir la page « My miner » du site.

**Il ne peut rien dépenser** : ni portefeuille, ni mot de passe de portefeuille, ni transaction signée. Il n'écoute que sur une adresse locale (`127.0.0.1:4102`), ne répond qu'à `GET`, et n'écrit qu'un fichier : son propre état.

## Ce qu'il lit

| Source | Ce qu'il en tire |
| --- | --- |
| Le registre de `ltr-pool` (`ledger.jsonl`), suivi toutes les 2 secondes | Chaque part est **datée à l'instant où elle apparaît** (le registre ne donne ni heure ni nom de machine) : puissance estimée par adresse, heure de la dernière part. Chaque bloc donne la part de chaque adresse |
| Le nœud, toutes les minutes (`getblockcount`, `getblockhash`, `getblockheader`) | Quels blocs sont encore dans la chaîne, lesquels sont dépensables ; puissance du réseau sur les 60 derniers blocs |
| La copie du journal des paiements, quand le payeur l'envoie | Ce qui a été payé à chaque adresse |

## Ce qu'il répond

| Adresse | Contenu |
| --- | --- |
| `/pool` | Puissance du réseau (travail des 60 derniers blocs ÷ temps écoulé entre eux), hauteur, depuis quand les parts sont datées, date de la copie des paiements ; depuis le 18/12/2026 au soir : blocs de la pool sur 24 heures (`blocks24h`, orphelins exclus), dernier bloc (`lastBlock`), travail du tour en cours (`round`) |
| `/miner/ADRESSE` | Puissance estimée (10 minutes, 1 heure, 24 heures), parts acceptées, dernière part, un point par heure sur 24 heures ; gagné dépensable, pas encore dépensable, perdu dans des blocs orphelins ; payé, en cours d'envoi, reste dû ; les 20 derniers blocs et les 20 derniers paiements de l'adresse |

Une adresse qui n'a pas la forme d'une adresse (minuscules et chiffres, 8 à 120 caractères) reçoit 400. nginx relaie ces deux adresses sous `/lataris/pool` et `/lataris/miner/`.

## Règles de calcul

- **Puissance d'une adresse** : somme du travail de ses parts sur la période ÷ durée de la période. Le travail d'une part est le nombre de hachages qu'elle représente en moyenne : c'est le calcul que `ltr-pool` fait pour la pool entière. Tant que le service tourne depuis moins longtemps que la période, il divise par le temps depuis lequel il date les parts.
- **Dépensable** : même règle que `ltr-pool --balances`. Un bloc encore dans la chaîne est dépensable quand il a le nombre de confirmations voulu (`--maturity`, 1 000 sur le réseau principal), le dernier bloc comptant pour une. Un bloc que le nœud n'a pas encore confirmé dans la chaîne compte comme non dépensable.
- **Tour en cours** : somme du travail des parts arrivées depuis le dernier bloc de la pool. Il n'est dit complet (`complete`) que si le service a vu ce bloc arriver ; un tour trouvé déjà commencé n'est pas complet, et le site n'affiche alors pas d'effort. Le tour est gardé dans le fichier d'état : après un redémarrage du service il continue si le dernier bloc est le même (les parts arrivées pendant l'arrêt manquent), sinon il repart incomplet.
- **Payé** : lots du journal dont le dernier état est `confirmed`. `prepared` et `sent` comptent comme « en cours d'envoi ». Un lot `abandoned` ne compte pas.
- **Frais de transaction retenus** (payeur modifié pour XtraPool, option `--payout-miners-pay-fees`) : un lot porte alors, à côté de `outputs`, un champ `fees` (part de frais de chaque adresse). Ce qui compte comme payé à une adresse est ce qui lui a été envoyé plus sa part de frais, comme le compte le payeur. Chaque paiement de `/miner/ADRESSE` donne `units` (ce qui a quitté le solde) et `fee` (la part de frais, 0 quand la pool paie les frais) ; le site écrit « of which … transaction fee » sous le montant quand `fee` n'est pas nul. Ajouté le 18/12/2026 : 19 tests réussis, dont 1 nouveau ; la ligne du site n'a pas été regardée dans un navigateur.
- **Reste dû** : dépensable − payé − en cours d'envoi, jamais sous zéro. Affiché seulement quand le nœud a répondu et qu'une copie du journal a été reçue.

## Limites

- Rien n'est connu des parts avant le premier démarrage du service. Les parts datées sont gardées 24 heures, et sauvées chaque minute (`shares.json`) pour survivre à un redémarrage ; les parts acceptées pendant que le service est arrêté ne sont pas comptées.
- Pas de détail par machine : le registre ne garde que l'adresse.
- Quand `ltr-pool` redémarre, elle réécrit son registre : le service le relit en entier (blocs), sans redater les parts qu'il contient.
- Les paiements affichés sont ceux de la dernière copie reçue : avec un paiement par jour, ils ont jusqu'à un jour de retard.
- Un bloc dépensable n'est plus redemandé au nœud ; les autres le sont toutes les dix minutes.

## Lancement

```
xtrapool-ltr serve --ledger FICHIER [--listen 127.0.0.1:4102] [--node-url http://HÔTE:PORT/ --node-cookie FICHIER]
                   [--payouts FICHIER] [--state FICHIER] [--maturity BLOCS]
```

`--listen` refuse toute adresse qui n'est pas locale. `--node-cookie` est un fichier `utilisateur:mot de passe`, comme celui de `ltr-pool`. Sur le serveur, `installation/install.sh` compile le programme, crée le compte `xtrapool-ltr` et pose l'unité `installation/systemd/xtrapool-ltr.service` : rien à lancer à la main.

## Essais (18/12/2026, laboratoire)

Programmes Lataris officiels 0.1.1, réseau privé regtest (maturité de 100 blocs) : nœud, `ltr-pool`, deux mineurs, portefeuille et payeur réels.

| Essai | Résultat |
| --- | --- |
| `cargo fmt`, `cargo clippy -D warnings`, `cargo test` | Propres ; 15 tests réussis, 18 avec le tour en cours et les blocs sur 24 heures |
| Tour en cours, sur le laboratoire | Incomplet au premier démarrage ; complet dès le bloc suivant trouvé par la pool. Sur regtest chaque part est un bloc : un travail non nul n'a été vérifié que par les tests |
| Gains de trois adresses comparés à `ltr-pool --balances` | Identiques à l'unité près, dépensable et non dépensable |
| Bloc retiré de la chaîne (`invalidateblock`) | Quatre blocs passés en orphelins ; totaux de nouveau identiques à `--balances` |
| Deux mineurs arrêtés après 15 et 5 parts | 15 et 5 parts comptées ; puissance = travail ÷ temps |
| Redémarrage du service | Parts datées retrouvées dans `shares.json` |
| Quatre lots payés par le vrai payeur, copie du journal envoyée | Quatre paiements listés, 1 000 LTR payés, reste dû = dépensable − payé |
| Nœud arrêté | `nodeAnswers` à faux après une minute ; les derniers chiffres connus restent servis |
| `POST`, adresse mal formée, chemin inconnu | 405, 400, 404 |
| Lancé sous son propre compte, avec le seul groupe `lataris-pool` en plus | Lit le registre (mode 640) et la copie des paiements |

## Constats réels (18/12/2026)

D'après les sorties envoyées par Olivier, sur le serveur de la pool (Ubuntu 26.04) et le conteneur du nœud, réseau principal ; Claude n'a accès ni à l'un ni à l'autre.

| Constat | Détail |
| --- | --- |
| Installation par `install.sh`, service lancé par systemd avec l'unité du dépôt | `/pool` répond sur `127.0.0.1:4102` |
| Identifiant du nœud chargé par systemd (`LoadCredential`), nœud joint par le tunnel | `"nodeAnswers":true`, hauteur 5 931 |
| Registre lu sous le compte `xtrapool-ltr` | `"ledgerRead":true`, 2 blocs de la pool |
| Puissance du réseau | 1 171 208 H/s : travail de 60 blocs trouvés en 3 561 secondes. L'estimation par la difficulté (71 988 116 hachages par bloc ÷ 60 s, relevée plus tôt le même jour) donnait 1,2 MH/s |
| Clé SSH du registre, passée par `xtrapool-ltr-gate`, à travers le vrai serveur SSH | Le registre se lit toujours depuis le conteneur (572 lignes) |
| `ltr-payout.sh` dans le conteneur, avec `JOURNAL_PUSH_CMD` | `copie du journal des paiements envoyee au serveur de la pool` |

Non constaté à cette date : la page « My miner » dans le navigateur d'Olivier ; un paiement réel affiché (le premier bloc de la pool, 5 868, n'est dépensable qu'à la hauteur 6 867) ; plusieurs jours de marche ; un grand nombre d'adresses ; un registre de grande taille.
