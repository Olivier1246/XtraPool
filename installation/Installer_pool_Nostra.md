# Nostra (N) : la pool XtraPool (serveur, mineur, payeur)

État au 28/12/2026, vers 09:45 UTC. Écrite à la demande d'Olivier (« la pool complète », en Node.js, frais de 1 % modifiables). **La pool est en service sur le réseau principal depuis le 28/12/2026** : installée par toi sur la machine du nœud, relayée par le VPS, affichée sur xtrapool.net, avec tes deux machines connectées (section « En service »). Deux blocs y ont été trouvés, crédités et payés le 28/12 : la chaîne complète est constatée, comptes justes à l'unité près. Le code a d'abord été écrit et essayé sur le laboratoire, avec le programme officiel de Nostra 1.2.6 lancé sur son réseau privé « local » (ton accord du 27/12/2026) : mes essais n'ont pas touché le réseau principal.

L'étude du projet est dans `Etude_Nostra.md`, le nœud et le mineur solo dans `Installer_Nostra.md`.

## En bref

| Sujet | État |
| --- | --- |
| Serveur de pool | Écrit : `xtrapool-nostra` 0.1.0, en JavaScript, sans autre dépendance que Node.js 22 et Nostra lui-même |
| Modes | PPLNS et solo, un port chacun |
| Frais | 1 % par défaut, option `--fee` |
| Mineur | Écrit : `xtrapool-nostra-miner.mjs`, pour Windows et Linux. Le projet n'en fournit pas pour une pool |
| Paiements | Par la commande officielle du portefeuille (`wallet send`), depuis un portefeuille propre à la pool |
| Installation | `install-pool.sh`, sur la machine du nœud, mêmes conventions que la pool Canary |
| Essais | De bout en bout sur le laboratoire : parts, blocs, PPLNS, solo, confirmations, orphelins, paiements réels, pannes. Registre et chaîne rapprochés à l'unité près |
| Deuxième temps | Fait : relais des ports des mineurs sur le VPS, page du site avec le mineur à télécharger, API publique, administration. Demandes de fusion nº 49 et nº 50 fusionnées, VPS mis à jour par toi le 28/12/2026. Section « Sur le VPS » |
| Pas encore vu | Le mode solo avec un vrai mineur, un bloc orphelin ou un paiement perdu sur le réseau principal, plus de trois mineurs, macOS. Détail en fin de document |

## Les fichiers

| Fichier | Rôle |
| --- | --- |
| `linux/install-pool.sh` | Installe la pool sur la machine du nœud. Il porte le code de la pool à sa fin : c'est le seul fichier à copier |
| `pool/pool.mjs` | Le serveur : travail, parts, blocs, paiements, chiffres |
| `pool/ledger.mjs` | Le registre : parts de la fenêtre PPLNS, blocs, soldes, paiements |
| `pool/ledger.test.mjs` | 17 tests du registre, relancés par `install-pool.sh` avant toute installation |
| `pool/register.mjs` | Lire le registre, et le corriger à la main dans les deux cas où la pool s'en remet à toi |
| `pool/pack.sh` | Range le dossier `pool` à la fin de `install-pool.sh`. À relancer après tout changement du code |
| `miner/xtrapool-nostra-miner.mjs` | Le mineur de pool |
| `miner/pool-miner.cmd` | Lanceur Windows du mineur (double-clic) |
| `miner/pool-miner.sh` | Lanceur Linux et Mac du mineur |
| `miner/README.txt` | Notice du mineur, en anglais, pour l'archive que le site donne à télécharger |

Commentaires du code en anglais, messages des scripts en français, comme pour les autres monnaies. Les messages du serveur et du mineur sont en anglais.

L'ensemble complet est dans le dépôt XtraPool, sous `installation/nostra/` (depuis le 28/12/2026), dans le dossier `nostra` du projet sur ton PC et dans l'archive `nostra-scripts.zip`. Les documents du projet « Minig Pool » en portent une partie : les notices, le code du serveur (`pool.mjs`, `ledger.mjs`, `register.mjs`), celui du mineur et les scripts du nœud ; pas `install-pool.sh` (il porte une copie compressée du code, illisible), ni les tests, ni `pack.sh`.

## Comment elle marche

Le montage est celui de tes autres pools « à côté du nœud » : nœud, portefeuille de la pool et serveur de pool sur la même machine chez toi ; le VPS ne fait que relayer les ports des mineurs. Aucune clé et aucune chaîne sur le VPS.

**Le travail.** Le serveur interroge l'API locale du nœud (`127.0.0.1:4210`). Il demande le travail au nom de l'adresse de la pool (`GET /api/work`), deux fois par seconde il regarde si le bloc de tête a changé, et il redemande le travail à chaque changement et toutes les 10 secondes. Le nœud choisit lui-même les paiements du bloc. Tous les blocs, PPLNS comme solo, sont minés vers l'adresse de la pool.

**Les mineurs.** Ils parlent en HTTP et JSON, pas en stratum : c'est la forme de l'API de Nostra, et aucun mineur existant ne lit son en-tête de 117 octets.

| Demande | Rôle |
| --- | --- |
| `GET /v1/job?address=0x…&worker=nom` | Ouvre une session et donne le travail : l'en-tête, la cible de la part, la clé RandomX. Rappelée avec la session, elle attend jusqu'à 20 secondes un nouveau travail |
| `POST /v1/submit` | Rend une part : session, travail, nonce |
| `GET /v1/info` | Frais, paiement minimum, confirmations, mode du port |

Chaque session reçoit trois octets du nonce qui lui sont propres ; le mineur met un octet par fil et compte sur les quatre derniers. Deux mineurs ne cherchent donc jamais au même endroit.

**Les parts.** Chaque part est recalculée par le serveur avec le code de Nostra (scrypt, ou RandomX par le module de la version installée). La difficulté d'une session suit le mineur pour viser une part toutes les 15 secondes. Sont refusées : une part déjà reçue, une part d'un travail dépassé, un nonce hors de la plage de la session, un résultat au-dessus de la cible. Vingt parts invalides ferment la session.

**Les blocs.** Une part qui atteint la cible du réseau est rendue au nœud (`POST /api/work`). Le bloc est « en attente » jusqu'à 31 confirmations, lui compris. Le serveur relit alors le bloc de cette hauteur : même identifiant, il est crédité ; sinon il est « orphelin » et rien n'est crédité.

**Le partage.**

- PPLNS : fenêtre de parts égale à 2 fois la difficulté du réseau. Un bloc ne vide pas la fenêtre. Qui touche quoi est figé au moment où le bloc est trouvé.
- Solo : le mineur qui trouve le bloc touche tout, moins les frais de la pool.
- Les frais de la pool et les unités perdues aux arrondis restent dans le portefeuille de la pool (« gardé »).
- Les frais appliqués à un bloc sont ceux du réglage en vigueur au moment où il est crédité (31 confirmations plus tard), pas au moment où il est trouvé : changer `--fee` vaut aussi pour les blocs encore en attente.

**Les paiements.** Toutes les 10 minutes, les soldes d'au moins 1 N sont payés, le plus gros d'abord, 8 paiements au plus par tour (le nœud garde 10 paiements en attente par expéditeur). Les frais de réseau sont pris sur le solde du mineur, selon ta règle du 18/12 : le mineur reçoit son solde moins ces frais. Le serveur lit le tarif sur le nœud ; d'après l'étude, sur le réseau principal, cela fait 0,011258 N par paiement, et 0,01321 N tant que le compte de la pool n'a pas eu son premier paiement dans un bloc. Sur un paiement de 1 N, ce sont donc 1,1 % de frais de réseau.

**Ce que la pool fait quand un paiement tourne mal.**

| Situation | Ce qu'elle fait |
| --- | --- |
| Le portefeuille refuse clairement (solde insuffisant, nœud arrêté…) | Rien n'est parti, rien n'est changé dans le registre, elle réessaie au tour suivant |
| Pas de réponse du portefeuille, ou réponse « may have been sent » | Elle ne sait pas si le paiement est parti. L'adresse est mise de côté (« PAYMENT TO CHECK ») et n'est plus payée tant que tu n'as pas tranché avec `register.mjs`. Les autres mineurs continuent d'être payés |
| Un paiement envoyé n'est plus sur le nœud et dans aucun bloc (nœud coupé avant le bloc suivant) | Elle n'envoie rien de nouveau, et renvoie le même paiement tel qu'il a été signé (`wallet resend`) : il ne peut entrer qu'une fois |
| Ce paiement ne peut plus arriver : son compteur a été pris par un autre paiement, depuis 31 blocs | Elle l'annule (« PAYMENT VOID ») et remet le montant au solde du mineur, qui est payé de nouveau |
| La pool est arrêtée pendant un envoi | Elle laisse une minute au paiement en cours pour finir. S'il n'a pas fini, il est mis de côté au redémarrage |

Le troisième cas vient d'un défaut trouvé pendant les essais : dans ma première version, un paiement perdu par le nœud restait noté « payé », et le paiement suivant prenait sa place. Le mineur n'aurait jamais reçu la somme. C'est corrigé et réessayé (voir les essais).

**Pause.** Si le nœud ne répond pas, n'est pas sur le bon réseau, charge encore la chaîne ou n'a aucun pair, la pool se met en pause : les mineurs s'arrêtent et reprennent seuls.

## Installer

### Avant de commencer

| Sujet | Valeur |
| --- | --- |
| Machine | Celle du nœud, installé par `install-node.sh` (compte `nostra`, programme dans `/home/nostra/nostra/app`) |
| Nœud | À jour sur le réseau principal de préférence. Sinon la pool s'installe et reste en pause |
| Mémoire | Mesuré sur le laboratoire : 0,35 Go pour le serveur de pool, 0,63 Go autour d'un changement de clé RandomX. À ajouter aux 2 Go du nœud (chiffre du projet). Ma proposition : conteneur de 4 Go |
| Mot de passe | Celui du portefeuille de la pool, à choisir : 16 caractères au moins (règle du portefeuille de Nostra). Le script le demande au clavier, deux fois |

### Lancer

Copie `linux/install-pool.sh` sur la machine, puis, en root :

```bash
bash install-pool.sh
```

| Option | Défaut | Effet |
| --- | --- | --- |
| `--listen ADRESSE` | première adresse de la machine | Adresse où la pool écoute ; les mineurs y arrivent par la passerelle |
| `--pplns-port PORT` | 3349 | Port PPLNS ; 0 = pas de PPLNS |
| `--solo-port PORT` | 3350 | Port solo ; 0 = pas de solo |
| `--stats-port PORT` | 8660 | Chiffres en lecture seule, pour le site |
| `--fee POURCENT` | 1 | Frais de la pool |
| `--min-payout N` | 1 | Solde à partir duquel on paie ; 0,1 au moins |
| `--confirmations N` | 31 | Blocs, celui trouvé compris, avant de créditer ; 20 au moins |
| `--gateway ADRESSE` | 192.168.0.38 | Seule machine admise sur ces ports quand `ufw` est actif |
| `--proxy-protocol`, `--no-proxy-protocol` | sans | Chaque connexion de mineur commence par une ligne PROXY (relais du VPS) |
| `--new-password` | | Redemande le mot de passe du portefeuille et réécrit son fichier |
| `--network NOM`, `--api-port PORT` | `mainnet`, 4210 | Réseau et port de l'API du nœud. Servent aux essais (`testnet`, `local`) |

Une option absente garde la valeur en place. Relancé sans option, le script ne change rien et ne redémarre pas la pool si elle tourne.

### Ce que fait le script

1. Contrôle : root, Nostra installé par `install-node.sh`, Node.js 22 ou plus (celui du service du nœud).
2. Sort le code de la pool de sa propre fin et contrôle sa somme SHA-256.
3. Copie le programme de Nostra du nœud dans `/opt/nostra-pool/app`, au nom de root. La pool n'exécute ainsi aucun fichier que le compte du nœud peut modifier. Contrôle que RandomX fonctionne sur la machine.
4. Lance les 17 tests du registre ; s'arrête si l'un échoue. Installe le code dans `/opt/nostra-pool/pool`.
5. Crée le compte `nostra-pool` et son dossier `/var/lib/nostra-pool`.
6. S'il n'y a pas encore de portefeuille : le crée avec la commande de Nostra (`wallet new`), contrôle que le mot de passe l'ouvre, écrit le mot de passe dans `/etc/nostra/pool.pass` (root seul, mode 0600). S'il y en a un : contrôle que le mot de passe du fichier l'ouvre, sinon le redemande.
7. Écrit les réglages (`/etc/nostra/pool.env`), le lanceur (`/usr/local/lib/nostra/run-pool`) et le service `nostra-pool`.
8. Ouvre les ports à la passerelle seule si `ufw` est actif ; sinon affiche les commandes.
9. Démarre le service, ou le redémarre si quelque chose a changé, et contrôle : réseau, paiements actifs, pause ou non.

Le lanceur lit le mot de passe en root, puis passe la main au compte `nostra-pool`. Le mot de passe va au serveur par l'entrée standard, puis à la commande du portefeuille par sa variable `NOSTRA_PASSWORD` : jamais sur une ligne de commande.

### Juste après

1. **Noter les 24 mots du portefeuille de la pool.** Le script affiche la commande à la fin de la première installation (`wallet.js export-backup --words`). Elle demande le mot de passe et affiche les mots. Sans eux, un disque perdu est un portefeuille perdu. Ne me les envoie pas, ni le mot de passe.
2. Passerelle : une ligne par port dans la liste « noeuds » de `/etc/nftables.conf`. Le script les affiche.
3. Le relais des ports sur le VPS : section « Sur le VPS » ci-dessous.

### Où sont les choses

| Quoi | Où |
| --- | --- |
| Registre | `/var/lib/nostra-pool/state.json`. C'est le seul compte de ce qui est dû : à sauvegarder |
| Portefeuille de la pool | `/var/lib/nostra-pool/wallet.json`, et `wallet.json.sent.json` (les paiements signés, tenus par le portefeuille de Nostra) : à sauvegarder aussi |
| Mot de passe | `/etc/nostra/pool.pass` |
| Réglages | `/etc/nostra/pool.env` (se changent par les options du script) |
| Code | `/opt/nostra-pool/pool`, copie de Nostra dans `/opt/nostra-pool/app` |
| Journal | `journalctl -u nostra-pool -f` |

## Miner sur la pool

Le mineur a besoin de Node.js 22 ou plus et de Nostra installé sur le PC (il se sert de son code de calcul). Pas de chaîne à télécharger, pas de portefeuille sur le PC : seulement l'adresse où être payé.

**Windows.**

1. Lance `windows/install-miner.cmd` si Nostra n'est pas encore installé (voir `Installer_Nostra.md`).
2. Copie le dossier `miner` sur le PC, ou télécharge l'archive que le site propose sur la page Nostra (les mêmes fichiers, avec le nom du site et les ports déjà écrits).
3. Ouvre `pool-miner.cmd` dans le Bloc-notes : mets ton adresse sur la ligne `ADDRESS`. La ligne `POOL` porte l'adresse de la pool et son port (3349 pour PPLNS, 3350 pour solo) : `xtrapool.net:3349` dans le dépôt ; sur ton réseau local, l'adresse de la machine de la pool.
4. Double-clique sur `pool-miner.cmd`.

**Linux.** Même chose avec `pool-miner.sh`, puis `sh pool-miner.sh`. Nostra s'installe sous le compte qui mine par l'installeur du projet, sans sudo : `curl -fsSL https://nostra.sh/install.sh | sh` (il pose le programme dans `~/nostra`, là où le mineur le cherche).

Les lanceurs et leur notice `README.txt` sont en anglais depuis le 28/12/2026, puisque le site les donne à télécharger. Réglages des deux lanceurs : `WORKER` (nom de la machine sur la pool), `THREADS` (vide : tous les cœurs sauf un), `MODE` (vide : RandomX rapide, 2 Go de mémoire ; `--light` : 256 Mo, environ six fois plus lent d'après le projet). Sous 4 Go de mémoire, le mineur prend le mode léger de lui-même.

Au passage en mode rapide, et à chaque changement de clé RandomX (tous les 2 048 blocs), le mineur prépare une table de 2 Go et ne mine pas pendant ce temps : 70 secondes sur le laboratoire, qui est lent.

Depuis le 28/12/2026 le relais du VPS est en place : les mineurs passent par `xtrapool.net`, ports 3349 et 3350.

## Sur le VPS : relais, site, API, administration

Même montage que Canary et Shear. Le VPS ne reçoit ni clé ni chaîne : il relaie les deux ports des mineurs vers la machine de la pool par le tunnel, et lit ses chiffres en lecture seule. Caddy n'est pas touché, les autres sites non plus.

### Ce qui est ajouté au dépôt

| Partie | Ce qu'elle fait pour Nostra |
| --- | --- |
| `installation/install.sh` | Options `--nostra-upstream IP`, `--nostra-stats-port PORT` (8660), `--nostra-max-per-address N` (192), `--no-nostra`. Demande à la pool ses ports et si elle attend la ligne PROXY, règle le relais des mineurs (`xtrapool-relay`, service `xtrapool-relay-nostra`), les relais du site (`/nostra/stats`, `/nostra/miner/ADRESSE`), la liste du site, l'API publique, le pare-feu, et fabrique l'archive du mineur |
| `site-public/app.js` | Genre `nostra-pool` : ligne sur l'accueil, page Nostra (chiffres en H/s, les trois étapes, une commande prête à copier par mode, blocs et paiements récents), page « My miner » |
| `xtrapool-api` | Un document pour Nostra, les deux modes ensemble. Sa clé est le symbole en minuscules, comme pour les autres : `/api/v1/pool/n` |
| `xtrapool-admin` | Ligne sur le tableau de bord, page de la pool (programme, réseau, modes, paiements, paiements à vérifier), case pour afficher ou masquer |
| `outils-labo/` | `nostra_lab_up.sh`, `ui_nostra_check.py`, et les options Nostra des deux scripts qui jouent une partie de `install.sh` |

### Le mineur à télécharger

Le site sert `/downloads/xtrapool-nostra-miner.zip` : `xtrapool-nostra-miner.mjs`, `pool-miner.cmd`, `pool-miner.sh`, `README.txt`. `install.sh` fabrique l'archive à chaque passage à partir de `installation/nostra/miner/`, et y écrit le nom que le site donne aux mineurs et les ports que la pool vient d'annoncer ; un mode fermé n'y figure pas. Mêmes fichiers, même archive, à l'octet près. Si tu changes le nom donné aux mineurs dans l'administration, relance `install.sh` pour que l'archive le porte.

Le mineur n'est pas un programme autonome : il lui faut Node.js 22 et Nostra installé sur le PC. La page le dit en trois étapes, avec le lien vers `https://nostra.sh/`.

### Lancer, dans l'ordre

1. Chez toi : la pool tourne et la passerelle laisse passer, vers la machine de la pool, les deux ports des mineurs et le port des chiffres (c'est fait d'après ton message).
2. Sur GitHub : la demande de fusion nº 49, « Nostra : relais des mineurs, mineur à télécharger, site, API publique, administration », fusionnée à ta demande le 28/12/2026.
3. Sur le VPS :

```
cd <dossier du dépôt XtraPool>
git pull
sudo installation/install.sh --nostra-upstream ADRESSE_DE_LA_MACHINE_DE_LA_POOL
```

L'adresse est celle de la machine de la pool sur ton réseau local, vue par le tunnel. Elle est gardée dans `/etc/xtrapool/nostra.env` : les passages suivants n'ont plus besoin de l'option. Le script dit ce que la pool lui a répondu (version, réseau, ports, ligne PROXY) et finit par poser la première question d'un mineur à travers le relais, sur chaque port.

4. Dans l'administration, « Réglages de la pool », tableau « Liens des monnaies », ligne Nostra : les trois liens se tapent là, pas dans le code. Ceux du projet : site `https://nostra.sh`, explorateur `https://explorer.nostra.sh`, code source `https://github.com/NostraPQ/nostra-chain`.

**La ligne PROXY.** `install.sh` lit dans les chiffres de la pool si elle l'attend, et règle le relais en conséquence : rien à choisir sur le VPS. Avec elle (`install-pool.sh --proxy-protocol` sur la machine de la pool, puis `install.sh` sur le VPS), la pool voit l'adresse de chaque mineur ; sans elle, elle ne voit que celle de la passerelle. Après un changement de ce réglage sur la pool, relancer `install.sh` sur le VPS : entre les deux, les mineurs sont refusés.

**Les limites du relais.** Une machine de minage tient trois connexions à la fois (mesuré sur le laboratoire, où les blocs se suivent de quelques secondes). La limite par défaut est de 192 connexions par adresse IP, soit 64 machines derrière une même adresse, comme pour Canary ; 384 nouvelles connexions par minute et par adresse, 2 000 en tout.

**Retirer.** `sudo installation/install.sh --no-nostra` ferme les deux ports, retire les relais du site et l'archive. La pool chez toi n'est pas touchée.

### Ce que le site montre

- Accueil : une ligne Nostra (RandomX, PPLNS · Solo, frais, puissance, mineurs), et ses blocs dans les derniers blocs trouvés.
- Page Nostra : puissance de la pool et de chaque mode, mineurs, dernier bloc, puissance du réseau (estimée d'après la difficulté, un bloc par minute), hauteur, blocs trouvés ; les trois étapes et les commandes ; les limites ; 15 blocs et 15 paiements récents. La preuve de travail affichée est celle que la pool annonce.
- Bandeaux : pool hors du réseau principal, pool en pause (son nœud ne suit plus), paiements en pause.
- « My miner » : puissance, machines connectées, parts, solde, en attente, total payé, la liste des machines et les 50 derniers paiements. Un paiement annulé par la pool (`void`) n'est pas listé : son montant est revenu dans le solde. Une adresse est `0x` et 64 caractères ; le nom de la machine n'en fait pas partie.
- Pas de courbes d'historique ni de calculateur pour cette monnaie, comme pour Canary.

## En service sur le réseau principal (28/12/2026)

D'après les sorties que tu as envoyées ce jour-là et ce que le site publiait.

| Sujet | Constat |
| --- | --- |
| Machine de la pool | Conteneur « Nostra », 192.168.0.48 : nœud 1.2.6 à jour sur `nostra-mainnet-1`, pool `xtrapool-nostra` 0.1.0 sous systemd, ports 3349, 3350 et 8660, `ufw` ouvert à la passerelle 192.168.0.38 seule, sans ligne PROXY |
| Réglages | Frais 1 %, paiement dès 1 N, 31 confirmations. Les frais ont été à 0 % de 06:17 à 07:50 UTC (ton `--fee 0`), puis remis à 1 % par toi, volontairement |
| VPS | `install.sh --nostra-upstream 192.168.0.48` : la pool répond par le tunnel, service `xtrapool-relay-nostra` démarré par systemd (192 connexions par adresse), archive du mineur écrite, ports ouverts dans `ufw`, et sur chaque port la pool répond à un mineur par le relais. Aucun avertissement |
| Site | `https://xtrapool.net/nostra/stats` et `/api/v1/pools` (clé `n`) lus par moi deux fois ce matin-là, la seconde à 06:37 UTC : conformes à la pool |
| Mineur Windows | Ton PC (machine « PC ») sur `xtrapool.net:3349` : RandomX rapide, 16 fils, environ 7 kH/s, 30 parts acceptées et aucune refusée en six minutes ; difficulté des parts montée de 5 000 à 196 977 |
| Mineur Linux | Sur ton PC2, Nostra n'était pas installé : le mineur s'est arrêté avec un message qui ne citait que Windows. Corrigé dans le mineur 0.1.1 (commandes d'installation pour Linux, Mac et Windows). Nostra installé, PC2 mine avec le mineur 0.1.1 : RandomX rapide, 8 fils, environ 3 kH/s, parts acceptées |
| Premiers blocs | 19 924 (08:50:00 UTC) et 19 950 (09:08:50 UTC), trouvés par la machine « PC » en PPLNS, 89,18378994 N chacun |
| Crédits | À 09:12:32 et 09:37:47 UTC, 31 confirmations après chaque bloc : 88,29195205 N crédités et 0,89183789 N gardés (1 %) pour chacun |
| Paiements | 88,27874205 N à 09:20:04 (frais du réseau 0,01321 N, premier paiement du portefeuille de la pool, entré dans le bloc 19 965) et 88,28069405 N à 09:40:04 (frais 0,011258 N, bloc 19 981), à ton adresse de mineur |
| Rapprochement | Récompenses 178,36757988 N = payé 176,5594361 + frais du réseau 0,024468 + gardé 1,78367578, écart 0. Le site publie les mêmes chiffres (lu à 10:00 UTC : 2 blocs confirmés, rien de dû, aucun paiement à vérifier). L'arrivée sur ton portefeuille personnel n'a pas été vérifiée par moi |

Deux incidents, tous deux du 28/12 :

- **Nœud arrêté faute de mémoire** à 06:17:09 UTC (`oom-kill`), au moment où `install-pool.sh --fee 0` relançait la pool, qui s'est donc mise en pause ; systemd a relancé le nœud et la pool a repris seule en moins de trois minutes. Le conteneur avait alors moins de 4 Go (tu l'as porté à 4 Go juste après). Au pire, nœud, pool, contrôle RandomX du script et ouverture du portefeuille prennent ensemble environ 1,7 Go.
- **`./install-pool.sh --fee` sans valeur** s'arrêtait sans rien dire : corrigé (demande nº 50), le script dit maintenant quelle valeur manque.

Disque du conteneur : 5 Go, dont 3,2 Go libres, gardé tel quel par ta décision du 28/12. Le contrôle officiel de Nostra alerte sous 5 Go libres, donc `check-node.sh` signale ce point à chaque passage ; la chaîne faisait 337 Mo ce jour-là.

## Exploiter

```bash
journalctl -u nostra-pool -f
curl -s http://ADRESSE:8660/pool/stats
curl -s http://ADRESSE:8660/pool/miner/0x…
node /opt/nostra-pool/pool/register.mjs show --state /var/lib/nostra-pool/state.json
```

### Après une mise à jour de Nostra

`update-node.sh` met le nœud à jour. La pool garde sa copie : relance ensuite `bash install-pool.sh`, sans option. Il remplace la copie et redémarre la pool. Si une version de Nostra change la preuve de travail, c'est indispensable : la pool contrôle les parts avec sa copie.

### Les deux cas à trancher à la main

Arrête d'abord la pool (`systemctl stop nostra-pool`) : l'outil refuse d'écrire pendant qu'elle tourne, et garde une copie du registre avant chaque changement.

**« PAYMENT TO CHECK »** : la pool ne sait pas si un paiement est parti. Cherche sur l'explorateur un paiement de l'adresse de la pool vers ce mineur, de ce montant, à cette heure.

```bash
# il est parti : l'écrire comme payé, avec son identifiant sur la chaîne
node /opt/nostra-pool/pool/register.mjs sent --state /var/lib/nostra-pool/state.json --address 0x… --payment IDENTIFIANT
# il n'est pas parti : le solde reste, le mineur sera payé
node /opt/nostra-pool/pool/register.mjs not-sent --state /var/lib/nostra-pool/state.json --address 0x…
```

**« PAYMENT NOT ON THE NODE … correct the register by hand »** : un paiement noté payé n'est ni sur le nœud ni dans un bloc, le portefeuille ne le garde plus, et la pool ne connaît pas son compteur. Avec le code actuel, elle note le compteur de chaque paiement et annule seule ; ce message ne devrait donc venir que pour un paiement dont le nœud n'a pas pu donner le compteur. Si l'explorateur confirme qu'il n'est jamais arrivé :

```bash
node /opt/nostra-pool/pool/register.mjs void --state /var/lib/nostra-pool/state.json --payment IDENTIFIANT
```

Puis `systemctl start nostra-pool`.

## Les chiffres pour le site

`GET /pool/stats` et `GET /pool/miner/ADRESSE`, sur le port 8660, en lecture seule. Mêmes noms de champs que la pool Canary, pour que le site les lise de la même façon :

- pool : `pool`, `version`, `coin` (`N`), `network`, `time`, `uptime`, `fee_percent`, `min_payout`, `confirmations`, `payouts`, `paused`, `proxy_protocol`, `hashrate_unit` (`H/s`), `modes` (`pplns` et `solo` : `port`, `miners`, `workers`, `hashrate`), `network_height`, `network_difficulty`, `blocks_pending`, `blocks_confirmed`, `blocks_orphaned`, `owed`, `pending`, `paid`, `kept`, `payments_to_check`, `blocks`, `payments` ;
- mineur : `address`, `hashrate`, `hashrate_unit`, `workers`, `balance`, `pending`, `paid`, `fees`, `payment_to_check`, `payments`.

Comme pour Canary, `paused` vaut `null` ou le motif de la pause, un bloc porte `hash` et un paiement `txid`. Différences : un paiement porte en plus `height` (son bloc) et `void` (annulé) ; s'ajoutent `nostra_version`, `algorithm` et `node_peers` ; il n'y a pas de champ `block_reward`.

## Essayé, non essayé

Essais du 27/12/2026 au soir sur le laboratoire (2 cœurs, 8 Go, Node.js 22.24.0), avec le programme officiel de Nostra 1.2.6 sur son réseau privé « local ». Deux séries.

**Série A : nœud officiel non modifié** (scrypt, difficulté de départ 100). 36 blocs confirmés et payés, registre égal à la chaîne. Cette série a montré une limite du nœud : 20 blocs rendus par minute au plus. À difficulté 100 les blocs tombaient plusieurs fois par seconde et le nœud en refusait. Sur le réseau principal (un bloc par minute pour tout le réseau), la pool en rend au plus un par minute.

**Série B : copie de laboratoire du nœud, trois lignes changées** pour pouvoir essayer RandomX et le changement de clé en une heure : difficulté de départ 1 500 au lieu de 100, RandomX dès le bloc 40, clé RandomX changée tous les 64 blocs au lieu de 2 048. **Les mineurs ont toujours calculé avec le code officiel non modifié.** La pool a utilisé la copie du nœud, obligatoire pour le portefeuille : un paiement signé avec les règles d'origine est refusé par un nœud dont le premier bloc diffère. 327 blocs en 50 minutes.

| Essai | Résultat |
| --- | --- |
| Parts et blocs en scrypt, puis passage à RandomX au bloc 40, mineurs et pool en marche | Passage sans arrêt ni erreur |
| Mineur RandomX rapide (2 Go) et mineur léger (256 Mo) | Les deux acceptés ; difficulté des parts suivie pour chacun |
| Changement de clé RandomX au bloc 129 | Mineurs et pools continuent, aucune part mal jugée |
| PPLNS à deux mineurs | Crédits au prorata des parts de la fenêtre |
| Solo | Le mineur touche le bloc moins 1 % |
| Confirmations, puis paiements réels par le portefeuille de la pool | Reçus sur la chaîne |
| **Rapprochement final** : ce que chaque mineur a reçu sur la chaîne contre les paiements du registre | Égal à l'unité près pour deux mineurs ; le troisième a 0,5 N de plus, le paiement que j'ai fait à la main pour un essai. Dans chaque registre : récompenses confirmées = dû + payé + frais de réseau + gardé, écart 0 |
| Bloc orphelin : un second nœud isolé a miné une branche plus longue, puis s'est reconnecté | Les deux blocs de la pool remplacés sont marqués orphelins, rien n'est crédité |
| Nœud arrêté puis relancé | Pause, puis reprise seule des pools et des mineurs |
| Pool arrêtée puis relancée, mineurs en marche | Registre et blocs en attente gardés, mineurs reconnectés seuls |
| Paiement perdu : nœud coupé juste après l'envoi | Renvoyé par la pool 10 secondes après la relance du nœud, entré dans un bloc |
| Paiement perdu dont le compteur est pris par un autre paiement | Annulé par la pool 21 blocs plus tard, remis au solde, payé de nouveau |
| Commande du portefeuille coupée en plein envoi | Adresse mise de côté, les autres mineurs payés ; réglé avec `register.mjs not-sent` |
| `register.mjs` : lecture ; écriture refusée pendant que la pool tourne ; `void`, `not-sent` ; erreurs de saisie | Conformes |
| Second serveur lancé sur le même registre | Refusé |
| Mauvais mot de passe ; portefeuille d'une autre adresse ; fichier absent ; pas de mot de passe | Paiements coupés, avec le motif ; le reste de la pool fonctionne |
| Nœud d'un autre réseau que celui demandé | Pause, avec le motif |
| Demandes fausses d'un mineur : adresse ou nom invalide, adresse de la pool, session inconnue, travail inconnu ou dépassé, nonce d'une autre plage, part trop faible, part en double, session du mauvais port, corps trop gros | Toutes refusées avec le motif ; 20 parts invalides ferment la session |
| Ligne PROXY : présente, absente, seule, trop longue | Adresse réelle du mineur lue ; les trois autres connexions fermées |
| `install-pool.sh` lancé pour de bon sur le laboratoire : première installation, portefeuille créé, pool démarrée par son lanceur sous le compte `nostra-pool`, blocs trouvés, paiement fait | Conforme |
| `install-pool.sh` : relance sans option ; un seul réglage changé ; mise à jour du code ; mauvais mot de passe ; mot de passe trop court ; pas de terminal ; fichier de mot de passe abîmé ; pas root ; options fausses ; script coupé ; code abîmé ; nœud non installé ; `ufw` actif (faux `ufw`) | Conformes |
| Fin de `install-pool.sh` (démarrage du service et contrôles), avec un faux `systemctl` qui lance réellement la pool par son lanceur : premier démarrage ; relance sans changement ; un réglage changé ; nœud arrêté ; pool qui ne démarre pas | Démarrée et contrôlée ; pas redémarrée ; redémarrée avec le nouveau réglage ; pause signalée avec le motif ; absence de réponse signalée avec le journal. Cet essai a fait corriger deux fausses alertes |
| `pool-miner.sh` sous un compte ordinaire, deux fils, nom de machine avec espaces | Conforme |
| 17 tests du registre ; `shellcheck` ; syntaxe de tous les fichiers ; `pool-miner.cmd` en ASCII et fins de ligne Windows | Rien à signaler |

**Deuxième temps, essais du 28/12/2026 au matin** (même laboratoire, la pool et son nœud dans un espace réseau séparé qui tient lieu de ta machine, joints par une adresse comme par le tunnel) :

| Essai | Résultat |
| --- | --- |
| La partie Nostra de `install.sh` jouée seule : première fois, relance, pool arrêtée, pool sans puis avec la ligne PROXY, mauvaise adresse, `--no-nostra`, options invalides | Conforme à chaque fois ; détail dans `installation/README.md`, « Nostra » |
| Trois mineurs (deux en PPLNS, un en solo) à travers le relais, 13 minutes | 27 blocs trouvés, aucun orphelin, 19 paiements. Avec la ligne PROXY la pool voit l'adresse du mineur, sans elle celle du relais. Pool arrêtée puis relancée, relais redémarré : les mineurs reprennent seuls |
| Connexions tenues par une machine de minage | 3, stables |
| Archive du mineur | Servie par nginx, contenu contrôlé, nom du site et ports écrits dans les lanceurs |
| Pages du site dans Chrome | 44 contrôles sur 44 (`outils-labo/ui_nostra_check.py`) |
| API publique | `/api/v1/pools` liste `n`, `/api/v1/pool/n` conforme |
| Administration | 131 tests sur 131 ; tableau de bord et page de la pool lus dans Chrome |
| Tests des programmes | `xtrapool-api` 19 sur 19, `xtrapool-admin` 131 sur 131, `xtrapool-relay` 10 sur 10 (inchangé) |

Le code de la pool (`pool.mjs`, `ledger.mjs`, `register.mjs`) n'a pas changé depuis le 27/12 : rien à réinstaller sur la machine de la pool. Le mineur est passé en 0.1.1 le 28/12 : seuls son message « Nostra is not installed » et sa notice ont changé.

**Non essayé.** Ces essais sont ceux du laboratoire. Ce que ton installation a montré depuis est dans « En service » : systemd, `ufw`, la passerelle, le tunnel, le VPS et le mineur sous Windows y ont fonctionné. Reste non vu :

- **Sur le réseau principal** : deux blocs trouvés, crédités et payés en PPLNS avec un seul mineur. Pas encore vu : le solo, le partage entre plusieurs mineurs, un bloc orphelin, un paiement perdu ou à vérifier.
- **systemd** : les services démarrent et redémarrent chez toi. L'arrêt de la pool pendant un paiement (`KillMode=mixed`, 90 secondes) n'a pas été vu.
- **Windows et Linux** : le mineur y tourne (tes essais du 28/12 ; sous Linux par `pool-miner.sh`, sous Windows je ne sais pas si c'est par `pool-miner.cmd` ou par la commande directe). macOS : non essayé.
- La saisie du mot de passe au clavier et la commande des 24 mots : sur le laboratoire, le mot de passe a toujours été donné par la variable prévue pour cela.
- La charge : trois mineurs au plus à la fois. Une heure de marche au plus.
- La fin de validité d'un paiement (environ un jour d'après le portefeuille).
- La ligne ajoutée à `update-node.sh`.

## Limites connues

- **Deux programmes maison de plus à tenir**, sur une porte du nœud prévue pour le minage depuis une page web. Une version de Nostra peut la changer. La pool lit les modules internes de Nostra (`block.js`, `randomx.js`, `address.js`, `wallet.js`) : à revérifier à chaque version.
- **HTTP en clair** entre mineurs et pool : le relais du VPS passe les connexions telles quelles, il ne chiffre pas. Le site le dit aux mineurs.
- **Pas de limite par adresse IP dans la pool elle-même** (le relais du VPS en pose une, voir « Sur le VPS ») : 5 000 sessions au plus en tout, 4 parts par seconde par session. Un contrôle de part RandomX a pris 26 millisecondes sur le laboratoire.
- **Un destinataire par paiement** (règle de Nostra) et 8 paiements par tour de 10 minutes : 48 mineurs payés par heure au plus. Avec beaucoup de mineurs, il faudra monter le paiement minimum.
- Le mineur ne mine pas pendant qu'il prépare la table RandomX.
- Le nœud limite à 120 par minute les demandes de travail et à 20 par minute les blocs rendus, et tout ce qui vient de la machine compte pour un seul visiteur. Sur le réseau principal la pool fait moins de dix demandes de travail par minute ; un autre programme qui demanderait du travail au même nœud prendrait sur cette part.

## À confirmer par toi

| Sujet | Ma proposition |
| --- | --- |
| Ports | 3349 (PPLNS), 3350 (solo), 8660 (chiffres) : en service tels quels depuis le 28/12/2026 |
| Confirmations | 31 : ton barème du 12/12 donne 30 pour un bloc de moins de 2 minutes, et le nœud refuse de revenir sur plus de 30 blocs |
| Paiement minimum | 1 N |
| Taille du conteneur | 4 Go de mémoire (en place depuis le 28/12) ; disque de 5 Go gardé par toi, 16 Go proposés |
| Frais | 1 % : remis par toi le 28/12 à 07:50 UTC, après un passage à 0 % le matin |
| Liens de la monnaie | À taper dans l'administration (les trois adresses sont dans « Sur le VPS ») |
