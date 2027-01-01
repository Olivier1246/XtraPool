# Installation sur un serveur — XtraPool

Fichiers et commandes pour installer le site public, l'administration et le proxy HTTPS autour de Miningcore.

État au 08/12/2026 : **essayé sur le laboratoire regtest (Ubuntu 24.04, nginx 1.24, PostgreSQL 16).** Le laboratoire n'a ni systemd, ni IPv6, ni nom de domaine : ce qui en dépend est listé au point 9. Une première installation réelle a été faite le même jour sur un serveur Ubuntu 26.04.1 du réseau local d'Olivier ; ce qu'elle a montré est noté au point 8 bis.

Choix faits ici, à confirmer :

- **nginx** comme proxy HTTPS (le cadrage ne nommait pas de logiciel). Mesuré : environ 19 Mo de mémoire. Comparaison avec les alternatives sous l'angle sécurité : `Choix_proxy_securite.md`.
- **polkit** pour autoriser le service d'administration à redémarrer Miningcore.

## Script d'installation

`installation/install.sh` fait d'un seul tenant ce que ce guide décrit, prérequis compris. À lancer en root depuis une copie du dépôt :

```bash
sudo installation/install.sh --host pool.lan --self-signed --admin-allow 192.168.1.0/24
```

| Étape | Ce que fait le script |
| --- | --- |
| Paquets | nginx, PostgreSQL, .NET 10, git, polkit (`polkitd`), `acl`, outils de compilation et bibliothèques nécessaires à Miningcore (`apt`) |
| Rust | Installe rustup et cargo dans `/opt/rust` si cargo est absent, puis compile `xtrapool-admin` |
| Miningcore | Récupère la copie de Miningcore propre à XtraPool (`Olivier1246/miningcore`, version `xtrapool-6` : le fork NINJAK1DD v0.4.0-rc.3, sa mise à jour de sécurité .NET de décembre 2026 et les ajouts de la pool, dont depuis `xtrapool-3` le crédit d'un bloc avant sa maturité depuis `xtrapool-4` la famille Zecnero, depuis `xtrapool-5` la correction de l'envoi des travaux Zecnero, et depuis `xtrapool-6` les frais de transaction de Zecnero payés par les mineurs, sur option), la compile dans `/opt/miningcore`, installe son unité systemd et crée son jeton d'administration |
| Base de données | Crée le compte et la base `miningcore`, applique le schéma et le contrôle des paiements du fork (paiements suspendus au départ) |
| Configuration de référence | Écrit `/etc/xtrapool-admin/config.base.json` : réglages généraux de Miningcore (valeurs de l'exemple du fork, journaux et état dans les dossiers de l'unité systemd, accès à la base créée) et **aucune monnaie** |
| Comptes et dossiers | Ceux du point 2 |
| Administration | Programme, réglages (`admin.json`), compte PostgreSQL en lecture seule, unité systemd, règle polkit, puis contrôle auprès de polkit que le compte du service a bien le droit de redémarrer Miningcore (rien n'est redémarré par ce contrôle) |
| Compte des paiements | Crée une fois le compte PostgreSQL `xtrapool_admin_pay`, qui ne peut que suspendre et reprendre les paiements, et l'ajoute à `admin.json` (`payout_database`). Aussi lors d'une mise à jour, sur une installation qui ne l'a pas |
| Journal de Miningcore | Donne au compte du service la lecture de `/var/log/miningcore` et de ses fichiers `.log` (entrée de contrôle d'accès, paquet `acl`), pour la page « Miningcore ». À chaque passage |
| Certificat des ports chiffrés | Crée une fois, s'il manque, le certificat privé des ports de minage chiffrés (`/var/lib/xtrapool-admin/miningcore/stratum-tls.pfx`, valable 10 ans) et son empreinte. Aussi lors d'une mise à jour. Les ports chiffrés s'ouvrent ensuite par monnaie depuis la page |
| Site et nginx | Fichiers du site, configuration nginx adaptée au nom donné, certificat privé avec `--self-signed` |

Options : `--host` (obligatoire), `--self-signed`, `--behind-proxy` (voir « Derrière un autre serveur web »), `--admin-allow` (répétable), `--adopt-config`, `--binary`, `--db`, `--skip-packages`, `--skip-miningcore`, `--miningcore-tag`, `--upgrade-miningcore`, `--no-lataris` (voir « Lataris »), `--fizzy-upstream`, `--fizzy-port`, `--no-fizzy`, `--fizzy-node-port`, `--no-fizzy-node` (voir « FIZZY »). Détail : `install.sh --help`.

- Le mot de passe administrateur est demandé au clavier, avant toute modification de la machine.
- Le script peut être relancé : ce qui existe est gardé, aucun fichier de réglages n'est écrasé. Relancé sans option, il sert de mise à jour (voir plus bas).
- Le site activé par défaut par Ubuntu dans nginx est désactivé (son fichier reste dans `/etc/nginx/sites-available`). Sans cela, il répondrait à la place de la pool sur le port 80 pour tout nom que la configuration ne liste pas, par exemple l'adresse IP du serveur.
- Si `/etc/miningcore/config.json` existe déjà, il faut `--adopt-config` : son contenu devient la configuration de référence et une copie de l'original est gardée.

**Ce que le script ne fait pas :**

- **Les nœuds des monnaies** : à installer à part, sur cette machine ou une autre.
- Pare-feu (dont l'ouverture des ports de minage, chiffrés ou non), sauvegardes, supervision, certificat public. Seule exception : avec `--fizzy-upstream`, il ouvre le port des mineurs FIZZY dans `ufw` si celui-ci est actif (voir « FIZZY »).

**Les paiements sont suspendus à l'installation** (réglage d'origine du fork) : les blocs sont crédités aux mineurs, mais rien n'est payé tant qu'un administrateur ne les a pas repris. La reprise se fait une fois, vaut pour toutes les monnaies et reste en place après un redémarrage ou une mise à jour. **Depuis le 17/12/2026 elle se fait depuis l'administration** : page « Miningcore », « Reprendre les paiements », avec un motif et le mot de passe administrateur (essayé sur le laboratoire, pas encore sur un serveur). Au terminal, comme avant :

```bash
sudo -u postgres psql -X -d miningcore -c "select * from miningcore_payout_control.state"
sudo -u postgres psql -X -d miningcore -c "SELECT miningcore_payout_control.set_paused(false, REVISION, 'reprise des paiements');"
```

`REVISION` est la valeur de la colonne `revision` lue par la première commande. Constaté le 15/12/2026 sur le VPS d'Olivier : avant, le journal de Miningcore disait `Database wallet payout control is paused` ; après, le paiement en attente est parti sans redémarrage. Détail : `Installer_Zecnero.md`, point 4 bis.

**Après le script, il n'y a plus de fichier à modifier** : ouvrir l'administration, « Ajouter une monnaie », saisir l'accès au nœud, les adresses et les ports. Miningcore démarre à l'ajout de la première monnaie. Détail : `Ajouter_une_monnaie.md`.

Deux cas où la configuration de référence n'est pas écrite par le script : elle existe déjà (elle n'est jamais écrasée), ou le compte PostgreSQL `miningcore` existait avant le script (son mot de passe n'est alors pas connu du script ; le fichier est à écrire à la main).

## Derrière un autre serveur web (Caddy)

Pour une machine où un autre serveur web tient déjà les ports 80 et 443 : nginx ne peut pas s'y installer tel quel. Avec `--behind-proxy`, nginx se place derrière ce serveur (le « proxy frontal »), sur un port local :

```bash
sudo installation/install.sh --host pool.example.org --behind-proxy 8080 --admin-allow 203.0.113.7
```

| | Installation habituelle | Avec `--behind-proxy PORT` |
| --- | --- | --- |
| Ports 80 et 443 | nginx | Le proxy frontal, inchangé |
| HTTPS et certificat | nginx | Le proxy frontal ; nginx n'a pas de certificat |
| nginx écoute sur | 80 et 443 | `127.0.0.1:PORT` seulement, sans HTTPS |
| Adresse du visiteur (limite par adresse, lignes `allow` de `/admin/`) | Celle de la connexion | Celle que le proxy frontal écrit dans l'en-tête `X-Forwarded-For` |
| Limite par adresse, copie courte, plafond de requêtes, filtrage de `/admin/`, en-têtes de sécurité | nginx | nginx, sans changement : c'est le même gabarit |

Pourquoi garder nginx derrière Caddy plutôt que Caddy seul : le Caddy standard n'a ni la limite par adresse ni la copie courte des réponses (`Choix_proxy_securite.md`), et sans elles l'API peut épuiser les connexions PostgreSQL (point 10).

Ce que fait le script en plus :

- Si nginx n'est pas encore installé, il l'installe **sans le démarrer** : le paquet Ubuntu active un site par défaut sur le port 80, celui du proxy frontal. Ce site est désactivé aussitôt, avant les étapes longues : si l'une d'elles échoue, un redémarrage de la machine ne peut pas mettre nginx en concurrence avec le proxy frontal. nginx n'est démarré qu'à la fin.
- Il refuse un port déjà utilisé, les ports de la pool (4000, 4001, 4002, 4100) et l'association avec `--self-signed`.
- Il affiche à la fin les lignes à ajouter à la configuration de Caddy :

```
pool.example.org {
    reverse_proxy 127.0.0.1:8080
}
```

Ces lignes vont dans le Caddyfile, ou dans un fichier qu'il importe (`import`) quand le Caddyfile est réécrit par un autre projet. Caddy obtient alors lui-même le certificat du nom. Le nom doit pointer vers la machine avant de recharger Caddy.

**Point de sécurité à connaître.** Derrière le proxy frontal, toutes les requêtes arrivent à nginx depuis 127.0.0.1. Sans la lecture de `X-Forwarded-For`, `/admin/` serait donc ouvert à tout Internet (essayé : code 200 depuis une adresse non autorisée) et la limite par adresse deviendrait une limite commune à tous. La configuration produite repose sur deux conditions :

1. le proxy frontal écrit lui-même cet en-tête ; Caddy le fait par défaut ;
2. nginx prend la **dernière** adresse de l'en-tête, celle que le proxy frontal a ajoutée ; un en-tête envoyé par le visiteur ne suffit donc pas, même si Caddy est réglé pour le transmettre (`trusted_proxies`).

Après l'installation, à contrôler depuis une adresse qui n'est pas autorisée : `curl -s -o /dev/null -w '%{http_code}\n' https://pool.example.org/admin/` doit répondre 403.

Accès à l'administration, deux façons :

- **par les adresses données à `--admin-allow`**, vues à travers le proxy frontal. Cela suppose une adresse publique fixe ;
- **sans `--admin-allow`, par un tunnel SSH** : `/admin/` répond alors 403 à tout Internet, et ne répond qu'aux requêtes faites directement sur le port local. Depuis son poste : `ssh -L 8080:127.0.0.1:8080 root@SERVEUR`, puis `http://localhost:8080/admin/` dans le navigateur tant que la session SSH est ouverte. L'adresse publique de l'administrateur n'entre pas en jeu.

Sur une machine partagée, les autres programmes de la machine peuvent joindre les ports locaux de la pool, comme dans l'installation habituelle : le port local de nginx et le service d'administration (protégé par son mot de passe), l'API d'administration de Miningcore (protégée par son jeton).

### Essais (11/12/2026)

Sur le laboratoire : Ubuntu 24.04, nginx 1.24, Caddy 2.6.2 (paquets Ubuntu), sans systemd. Caddy tenait les ports 80 et 443 avec un autre site ; le script a été lancé avec `--behind-proxy 8080`. L'API de Miningcore était remplacée par un programme de laboratoire ; le service d'administration aussi, sauf pour l'essai dans Chrome.

| Essai | Résultat |
| --- | --- |
| Installation de nginx pendant que Caddy tient le port 80 | nginx installé sans être démarré ; Caddy garde 80 et 443 ; l'interdiction temporaire de démarrage est retirée |
| `outils-labo/behind_proxy_check.sh`, 28 contrôles à travers Caddy, le bloc de la pool placé dans un fichier importé : site, `site.json`, API, routes interdites, en-têtes de sécurité, compression, copie partagée de `/api/pools`, redirections, port local | 28 réussis |
| `/admin/` depuis une adresse non autorisée, y compris avec des en-têtes `X-Forwarded-For` et `X-Real-IP` forgés | 403 |
| `/admin/` depuis l'adresse autorisée | 200 |
| Mêmes en-têtes forgés, Caddy réglé pour faire confiance aux en-têtes des clients (`trusted_proxies`) | 403 |
| 200 demandes d'un coup depuis une adresse | 50 servies, 150 refusées (429) ; une autre adresse servie au même moment |
| Contre-essai : les deux lignes de lecture de l'en-tête retirées | `/admin/` répond 200 à l'adresse non autorisée |
| Demande portant un en-tête `Via`, comme celles que transmet Caddy 2.11 | Site compressé ; sans la ligne `gzip_proxied any`, il ne l'est plus |
| Second passage, mise à jour sans `--host` | Configuration nginx inchangée |
| Le vrai service d'administration dans Chrome (`outils-labo/behind_proxy_admin_check.py`, 18 contrôles) : par un port local transféré comme le fait un tunnel SSH, et à travers Caddy en HTTPS | 18 réussis : connexion, cookie de session `Secure` gardé par le navigateur, pages ouvertes avec la session |
| Installation sans `--admin-allow` | `/admin/` répond 403 à travers Caddy, le site et l'API restent ouverts |
| Installation habituelle (`--self-signed`) avec le script modifié | Configuration nginx identique, octet pour octet, à celle du script précédent |

Lu dans les paquets d'Ubuntu 26.04 (nginx 1.28.3), sans les installer : le module de lecture de l'en-tête (`realip`) est présent ; un démarrage de nginx qui échoue à l'installation n'arrête pas l'installation.

Lu dans le code de Caddy 2.11.9 (`modules/caddyhttp/reverseproxy/reverseproxy.go`), sans l'exécuter — l'environnement de travail refuse son exécution, comme le 08/12 :

- un visiteur qui n'est pas un proxy de confiance : son en-tête `X-Forwarded-For` est remplacé par son adresse ;
- un proxy de confiance : son adresse est ajoutée à la fin de l'en-tête. Dans les deux cas la dernière adresse est celle de la connexion, ce sur quoi repose la configuration ;
- un en-tête `Via` est ajouté à chaque demande transmise.

Non essayé :

- tout ce qui passe par systemd, dont le démarrage de nginx en fin de script ;
- Ubuntu 26.04 et une version de Caddy plus récente que 2.6.2 (2.11.9 : lecture du code seulement) ;
- l'obtention d'un vrai certificat par Caddy ;
- un vrai tunnel SSH (l'essai utilise un transfert de port de laboratoire à sa place), un autre navigateur que Chrome ;
- le vrai Miningcore derrière les deux serveurs.

## Mettre à jour depuis GitHub

Sur le serveur, dans la copie du dépôt qui a servi à l'installation :

```bash
git pull
sudo installation/install.sh
```

Sans `--host` sur une machine déjà installée, le script fait une mise à jour : il reprend le nom du site dans la configuration nginx en place et le nom de la base dans `admin.json`, recompile `xtrapool-admin`, remplace le programme et les fichiers du site, puis redémarre le service d'administration et vérifie qu'il répond. S'il ne répond pas, les dernières lignes de son journal sont affichées.

- Aucun réglage n'est touché, à deux exceptions près : le compte des paiements est ajouté à `admin.json` s'il n'y est pas (voir le tableau du script) ; sur une machine où tourne `ltr-pool`, une ligne `include` est ajoutée une fois à la configuration nginx (voir « Lataris »). `admin.json`, la configuration de référence, le reste de la configuration nginx, le certificat, les monnaies ajoutées depuis la page et la base restent tels quels.
- **Miningcore n'est ni recompilé ni redémarré** : les mineurs ne sont pas déconnectés. Seule la session de l'administrateur est fermée (il faut se reconnecter à `/admin/`).
- Si la configuration de référence manque (installation faite avec une version du script antérieure au 08/12/2026 au soir), elle est créée à ce moment-là, sans monnaie.
- Le Miningcore déjà installé est gardé tel quel. S'il ne vient pas de la version que le script propose, le script le signale et indique l'option pour le remplacer (voir ci-dessous).

Essayé sur le laboratoire : le nom et la base en place sont bien repris (aucune base créée par erreur), le programme est réinstallé quand les sources ont changé et laissé tel quel sinon. **Non essayé : le redémarrage du service par systemd et le contrôle qui le suit** (pas de systemd sur le laboratoire).

### Lataris : relais nginx et affichage sur le site (18/12/2026)

Lataris est servie par `ltr-pool`, à côté de Miningcore (`Installer_pool_Lataris.md`). À chaque lancement, première installation ou mise à jour, le script regarde si le service existe sur la machine (`/etc/systemd/system/lataris-pool.service` et `/etc/lataris/pool.env`) :

| Machine | Ce que fait le script |
| --- | --- |
| Sans `ltr-pool` | Rien : la configuration nginx en place n'est pas touchée, `external.json` reste vide |
| Avec `ltr-pool` | 1. Ajoute une fois, dans `xtrapool.conf`, la ligne `include /etc/nginx/xtrapool-locations/*.conf;` (l'ancien fichier est gardé à côté, `xtrapool.conf.before-lataris`). 2. Écrit `/etc/nginx/xtrapool-locations/lataris.conf`, le relais de `/lataris/stats`. 3. Écrit `/var/www/xtrapool/external.json`. 4. Recharge nginx |
| Avec `ltr-pool`, option `--no-lataris` | Retire le relais et vide `external.json` |

C'est la seule modification que le script fait à un `xtrapool.conf` déjà en place. Garde-fous :

- `nginx -t` après chaque changement. Refus : le fichier précédent est remis, Lataris n'est pas affichée, le script continue.
- Si le repère d'insertion n'est pas trouvé une fois exactement (fichier modifié à la main), le fichier n'est pas touché.
- nginx n'est rechargé que si `nginx -t` réussit ; il est rechargé, pas redémarré : les connexions en cours ne sont pas coupées.
- Le script ne touche ni au proxy frontal (Caddy), ni à un autre fichier de nginx que `xtrapool.conf` et le dossier `xtrapool-locations`.

Le relais : `GET` et `HEAD` seulement, sur `/lataris/stats` et rien d'autre (ni la page de `ltr-pool`, ni ses métriques) ; même limite par adresse que l'API (10 par seconde, rafale de 40) ; une copie gardée 5 secondes, la même pour tous ; paramètres de l'adresse ignorés ; en-tête `Host` réécrit en `localhost` (sans cela `ltr-pool` répond 421) ; en-têtes de sécurité du site.

Essayé sur le laboratoire, avec un `xtrapool.conf` produit comme celui du serveur d'Olivier (variante `--behind-proxy 8080`, même nom de site) et de la même taille que le sien (8 351 octets ; son contenu n'a pas été comparé), un second site dans nginx et une vraie `ltr-pool` 0.1.1 :

| Cas | Résultat |
| --- | --- |
| Machine sans `ltr-pool` | `xtrapool.conf` inchangé (même empreinte), pas de dossier créé, `/lataris/stats` : 404 |
| Machine avec `ltr-pool` | Quatre lignes ajoutées, rien d'autre de changé (`diff`) ; `/lataris/stats` : 200, le document de `ltr-pool`, une seule série d'en-têtes de sécurité |
| Pendant la mise à jour, 60 demandes à chacun des deux sites | 60 réponses 200 pour chacun : aucune coupure |
| Relance du script | Rien d'ajouté une seconde fois |
| `POST` ; `/lataris/`, `/lataris/metrics`, `/lataris/dashboard.js`, `/lataris/stats/x` | 403 ; 404 |
| Deux demandes à 2 secondes, paramètres différents ; une troisième 6 secondes après | Même copie ; puis une nouvelle |
| 120 demandes d'un coup | 43 servies, 77 refusées (429) |
| `ltr-pool` arrêtée | `/lataris/stats` : 502 ; le site : 200 |
| `--no-lataris` | Relais retiré, `external.json` vide, `/lataris/stats` : 404 |
| Repère absent de `xtrapool.conf` | Fichier inchangé, message, Lataris non affichée |
| nginx refuse le relais (fichier faussé exprès) | Relais retiré, `external.json` vide, nginx valide, les deux sites répondent |
| nginx refuse la ligne ajoutée (dossier contenant un fichier faux) | `xtrapool.conf` remis identique à l'octet près |
| Première installation avec le nouveau gabarit | La ligne `include` y est ; nginx l'accepte avec le dossier absent ou vide |

Ces essais ont joué cette partie du script seule, par le petit lanceur du laboratoire, et le rechargement par `nginx -s reload`. **Non essayé : le script entier, `systemctl reload nginx`, le serveur d'Olivier, Caddy devant nginx pour cette route.**

### Lataris : page « My miner » et paiements (18/12/2026)

Sur une machine où tourne `ltr-pool` (réseau principal), le script installe aussi `xtrapool-ltr`, le service en lecture seule qui donne les chiffres par mineur (`xtrapool-ltr/README.md`) :

| Étape | Détail |
| --- | --- |
| Programme | Compilé par `cargo`, installé dans `/usr/local/bin/xtrapool-ltr` |
| Compte | `xtrapool-ltr`, sans dossier personnel ni shell ; l'unité lui ajoute le groupe `lataris-pool` pour lire le registre |
| Unité | `/etc/systemd/system/xtrapool-ltr.service` : écoute sur `127.0.0.1:4102`, adresse du nœud lue dans `/etc/lataris/pool.env`, identifiant du nœud chargé par systemd depuis `/etc/lataris/rpc/pool` (celui de `ltr-pool`, rôle `mining`) |
| Copie des paiements | Dossier `/var/lib/lataris-payouts`, où le payeur dépose sa copie du journal |
| Clé SSH du registre | Sa commande imposée, `cat /var/lib/lataris-pool/ledger.jsonl`, devient `/usr/local/libexec/xtrapool-ltr-gate` (ancien fichier gardé : `authorized_keys.before-gate`) |
| nginx | `/lataris/pool` et `/lataris/miner/ADRESSE`, dans le même fichier que `/lataris/stats`, avec les mêmes limites |
| Site | `external.json` reçoit les deux adresses, seulement si le service répond |

**La clé SSH du registre reste limitée.** Le script `xtrapool-ltr-gate` ne fait que deux choses, quoi que demande le détenteur de la clé : écrire le registre sur la sortie (comme avant), ou, à la demande `put-payouts`, remplacer la copie du journal des paiements par ce qu'il reçoit (16 Mio au plus, refusé si vide). Cette copie ne contient que des lots, des adresses, des montants et des identifiants de transaction : le payeur en retire les transactions signées avant l'envoi. La ligne de `authorized_keys` n'est modifiée que si elle est exactement celle de `Paiements_pool_Lataris.md` ; sinon le fichier n'est pas touché et les paiements ne sont simplement pas affichés.

Chaque échec (compilation, compte absent, service muet) laisse le reste en place : Lataris reste affichée, sans sa page « My miner ».

Essayé sur le laboratoire, par le lanceur de cette partie du script, sans systemd :

| Cas | Résultat |
| --- | --- |
| `/etc/lataris/rpc/pool` absent | « service non installé », Lataris affichée sans page mineur |
| Service installé mais pas démarré | « ne répond pas », `external.json` sans les deux adresses |
| Service démarré sous son compte | « il répond », « proposée dans My miner » |
| Ligne de la clé | Remplacée une fois, propriétaire et mode du fichier inchangés ; relance : « passe déjà par… » |
| `xtrapool-ltr-gate` lancé sous le compte `ltr-ledger` | Sans demande, ou avec une commande quelconque : le registre. `put-payouts` vide : refusé, copie en place gardée |
| `ltr-payout.sh` réel (deux lots payés), registre lu et journal envoyé par ce script | Copie reçue, 0 transaction signée dedans, lisible par le service, paiements affichés sur le site |
| `/lataris/miner/…` et `/lataris/pool` par nginx | 200 ; `POST` : 403 ; adresse mal formée : 400 ; autres chemins : 404 ; 120 demandes d'un coup : 43 servies, 77 en 429 ; copie de 5 secondes |

Sur le laboratoire, n'avaient pas été essayés : l'unité systemd et son chargement de l'identifiant (`LoadCredential`), la clé à travers un vrai serveur SSH (le script a été lancé directement sous le compte), le script entier.

**Constaté sur le serveur d'Olivier le 18/12/2026**, d'après ses sorties : après `git pull` et `sudo installation/install.sh`, `/lataris/stats` et `external.json` sont servis par `https://xtrapool.net/` ; le service `xtrapool-ltr` répond, lit le registre et joint le nœud (`"nodeAnswers":true`) ; depuis le conteneur du nœud, la clé SSH lit toujours le registre et dépose la copie du journal des paiements. Détail : `xtrapool-ltr/README.md`.

### FIZZY : port des mineurs, relais et affichage sur le site (21/12/2026)

FIZZY est servie par la pool de son projet (`fizzy_pool.py`), qui tourne avec son nœud et son portefeuille sur une machine du réseau local : `Installer_Fizzy.md`, scripts dans `installation/fizzy/`. Ce serveur ne détient rien de cette pool ; il relaie.

| Lancement | Ce que fait le script |
| --- | --- |
| `--fizzy-upstream IP:PORT` (le relais de la machine de la pool), une fois | 1. Note l'adresse et le port des mineurs dans `/etc/xtrapool/fizzy.env`. 2. Écrit `/etc/nginx/conf.d/xtrapool-fizzy.conf` : le port des mineurs (3343, ou `--fizzy-port`), un bloc `server` HTTP relayé vers ce relais. 3. Écrit `/etc/nginx/xtrapool-locations/fizzy.conf` : `/fizzy/stats`, `/fizzy/node`, `/fizzy/miner/ADRESSE`, en lecture seule. 4. Ajoute FIZZY à `external.json`. 5. Si `ufw` est actif, ouvre le port des mineurs. 6. Interroge le relais et dit s'il répond |
| Sans option, ensuite | Refait la même chose avec les valeurs de `/etc/xtrapool/fizzy.env` |
| `--no-fizzy` | Retire les deux fichiers nginx, `fizzy.env` et l'entrée de `external.json`. La règle `ufw` reste à retirer à la main |
| `--fizzy-node-port PORT` (23/12/2026) | Offre le nœud FIZZY de la pool aux autres nœuds FIZZY sur ce port (`/etc/nginx/conf.d/xtrapool-fizzy-node.conf`, lecture de la chaîne, un bloc, un transfert ; le reste 404), l'ouvre dans `ufw` s'il est actif, et l'annonce au réseau chaque minute (`xtrapool-fizzy-hello`). Pourquoi et ce que cela expose : `Installer_Fizzy.md`, « Nœud seul sur sa chaîne » |
| `--no-fizzy-node` | Ferme ce port et arrête l'annonce |
| Jamais d'option `--fizzy-upstream` sur la machine | Rien |

- Port des mineurs : limite par adresse de 40 demandes par seconde (réserve de 80), 64 connexions ; seules les adresses de la pool utiles aux mineurs sont relayées, le reste répond 404.
- Relais du site : mêmes limites que l'API, une copie gardée 5 secondes, 2 secondes au plus pour joindre le relais.
- `nginx -t` après l'écriture des deux fichiers. Refus : ce qui était en place est remis et reste en service ; sans fichiers d'avant, FIZZY n'est pas servie. Le script continue.
- Un port des mineurs déjà pris par un autre programme que nginx : rien n'est fait, le script le dit.
- `external.json` est désormais écrit une seule fois, à partir des pools réellement servies (Lataris, FIZZY, les deux ou aucune).

Essais du 21/12/2026 (laboratoire, cette partie du script jouée seule par `outils-labo/fzy_install_part.sh`, pool FIZZY réelle sur chaîne privée) : `Installer_Fizzy.md`, « Essayé, non essayé ». **Non essayé : le script entier avec ces options, `ufw` actif, le serveur d'Olivier, Caddy devant nginx.**

### Canary : relais des mineurs (xtrapool-relay) et affichage sur le site (24/12/2026)

Canary est servie par la pool écrite pour XtraPool (`xtrapool-canary`), qui tourne avec son nœud et son portefeuille sur une machine du réseau local (`Installer_Canary.md`). Ses mineurs parlent en TCP simple : leurs ports sont tenus ici par `xtrapool-relay` (`../xtrapool-relay/README.md`), pas par nginx, dont le proxy `stream` reste écarté.

| Lancement | Ce que fait le script |
| --- | --- |
| `--canary-upstream IP` (la machine de la pool), une fois | 1. Lit `http://IP:8657/pool/stats` par le tunnel : la pool dit ses ports (PPLNS, solo) et si elle attend la ligne PROXY. 2. Compile et installe `xtrapool-relay`, compte `xtrapool-relay`, unité `xtrapool-relay-canary.service`, réglages dans `/etc/xtrapool/canary.env`. 3. Pose `/etc/nginx/xtrapool-locations/canary.conf` (`/canary/stats`, `/canary/miner/ADRESSE`, lecture seule), gardé si `nginx -t` l'accepte. 4. Ajoute Canary à `external.json` et à `/etc/xtrapool/api.json`. 5. Si `ufw` est actif : ouvre les ports des mineurs. 6. Pose à la pool la première question d'un mineur, par le relais, et dit si elle répond |
| Sans option, ensuite | Refait la même chose : les ports et la ligne PROXY sont relus auprès de la pool à chaque passage |
| Pool injoignable | Premier passage : rien n'est servi, l'adresse est notée. Ensuite : les valeurs du dernier passage sont gardées |
| `--canary-stats-port PORT`, `--canary-max-per-address N` | Port des chiffres de la pool (8657) ; connexions par adresse de mineur (64) |
| `--no-canary` | Arrête et retire le service, le relais du site, `canary.env` et l'entrée de `external.json`. Les règles `ufw` restent à retirer à la main |
| Jamais d'option `--canary-upstream` sur la machine | Rien |

- Les ports des mineurs sur ce serveur sont ceux de la pool (3344 et 3345 par défaut) : ils se changent sur la machine de la pool, puis ce script est relancé.
- nginx refuse le relais du site : les mineurs restent servis, le site n'affiche pas Canary.
- Premier passage et port des mineurs déjà pris par un autre programme : rien n'est fait, le script le dit.
- `cargo` absent (installation avec `--binary`) : le relais ne peut pas être compilé, rien n'est servi.

Essais du 24/12/2026 (laboratoire, cette partie du script jouée seule par `outils-labo/fzy_install_part.sh --canary-upstream`, la pool sur une chaîne privée dans un espace réseau séparé, `outils-labo/canary_lab_up.sh`) : `Installer_Canary.md`, « Essais du serveur de la pool ». **Non essayé : le script entier, systemd, `ufw` actif, IPv6, le serveur d'Olivier, Caddy devant nginx.**

### Covenant Standard (CVN) : relais des mineurs et affichage sur le site (29/12/2026, pool de XtraPool le 31/12/2026)

Covenant Standard est servie par la pool de XtraPool, `xtrapool-covenant` (`covenant/pool/`, Rust), qui tourne à côté du nœud CVN sur une machine du réseau local (`Installer_pool_CovenantStandard.md`). Deux modes, PPLNS et solo, un port chacun ; frais réglables sur la machine de la pool. **Réseau d'essai pour l'instant : le site, l'API et l'administration le disent d'après le nom du réseau que la pool annonce.**

Jusqu'au 31/12/2026 c'était la pool du programme CVN lui-même, derrière un front de XtraPool : un seul port, pas de frais possibles, les blocs payaient les mineurs. `install.sh` lit encore sa réponse (port solo à 0), le temps de la bascule.

| Option | Effet |
| --- | --- |
| `--covenant-upstream IP` (la machine de la pool), une fois | Lit `http://IP:8661/pool/stats` par le tunnel (version, réseau, ports des mineurs, frais) ; installe `xtrapool-relay-covenant.service` (ports de la pool, 3347 PPLNS et 3348 solo par défaut) ; pose `locations/covenant.conf` ; ajoute la monnaie à `external.json` (`pplnsPort`, `soloPort`) et à `api.json` ; ouvre les ports dans `ufw` ; pose la première question d'un mineur sur chaque port, par le relais |
| `--covenant-stats-port PORT`, `--covenant-max-per-address N` | Port des chiffres (8661) ; connexions par adresse de mineur (64) |
| `--no-covenant` | Arrête et retire le service, le relais du site, `covenant.env` et l'entrée de `external.json`. Les règles `ufw` restent à retirer à la main |
| Jamais d'option `--covenant-upstream` sur la machine | Rien |

Pas de ligne PROXY demandée à la pool : les limites par adresse sont celles de `xtrapool-relay`. La première question posée par le relais porte un nom qui n'est pas une adresse CVN : la pool répond par son refus, et ne compte rien.

Essais (laboratoire, `outils-labo/covenant_lab_up.sh` et `api_install_part.sh --covenant-upstream`, chaîne privée) : voir `Installer_pool_CovenantStandard.md`, « Essayé, non essayé ».

### Internet Money (IMN) : relais des mineurs et affichage sur le site (01/01/2027)

Internet Money est servie par la pool du projet lui-même, `imoney-stratum --pool`, qui tourne à côté du nœud sur une machine du réseau local (`imoney/`). À côté d'elle, `xtrapool-imoney-front` (Python, lecture seule) publie ses chiffres dans la forme que le site lit déjà pour Canary et Covenant Standard. La clé de la pool n'est jamais sur ce serveur. Procédure complète : `Installer_InternetMoney.md`.

| Option de `install.sh` | Effet |
| --- | --- |
| `--imoney-upstream IP` (la machine de la pool), une fois | Lit `http://IP:8662/pool/stats` par le tunnel (réseau, ports des mineurs, frais) ; installe `xtrapool-relay` pour ces ports (`xtrapool-relay-imoney.service`), ouvre les ports dans `ufw`, pose les relais `/imoney/stats` et `/imoney/miner/`, inscrit la monnaie dans `external.json` et dans les sources de l'API publique. Noté dans `/etc/xtrapool/imoney.env` |
| `--imoney-stats-port PORT`, `--imoney-max-per-address N` | Port des chiffres (8662) ; connexions par adresse de mineur (64) |
| `--no-imoney` | Arrête et retire le service, le relais du site, `imoney.env` et l'entrée de `external.json`. Les règles `ufw` restent à retirer à la main |
| Jamais d'option `--imoney-upstream` sur la machine | Rien |

Ports par défaut : 3351 (PPLNS), 3352 (solo, même programme sans `--pool` : chaque mineur mine vers sa propre adresse, sans frais et sans chiffres), 8662 (chiffres).

Essais (laboratoire, `outils-labo/imoney_lab_up.sh` et `api_install_part.sh --imoney-upstream`, chaîne privée, version 1.0.0 du projet) : voir `Installer_InternetMoney.md`.

### Shear : relais des mineurs (xtrapool-relay) et affichage sur le site (26/12/2026)

Shear est servie par le serveur de pool du projet Shear lui-même, qui tourne avec son nœud sur une machine du réseau local (`Installer_Shear.md`). Cette pool ne détient aucun fonds et ne paie personne : la chaîne répartit chaque bloc entre les parts récentes de tout le réseau, et chaque mineur réclame avec son propre portefeuille. Un seul port de mineurs, tenu ici par `xtrapool-relay`.

| Lancement | Ce que fait le script |
| --- | --- |
| `--shear-upstream IP` (la machine de la pool), une fois | 1. Lit `http://IP:8658/pool/stats` par le tunnel : le relais local de la pool (`xtrapool-shear-front`) dit son port de mineurs, ses frais et son réseau. 2. Compile et installe `xtrapool-relay`, compte `xtrapool-relay`, unité `xtrapool-relay-shear.service`, réglages dans `/etc/xtrapool/shear.env`. 3. Pose `/etc/nginx/xtrapool-locations/shear.conf` (`/shear/stats`, `/shear/miner/NOM`, lecture seule), gardé si `nginx -t` l'accepte. 4. Ajoute Shear à `external.json` et à `/etc/xtrapool/api.json`. 5. Si `ufw` est actif : ouvre le port des mineurs. 6. Envoie la première ligne d'un mineur à la pool par le relais et dit ce qu'elle répond |
| Sans option, ensuite | Refait la même chose : le port est relu auprès de la pool à chaque passage |
| Pool injoignable | Premier passage : rien n'est servi, l'adresse est notée. Ensuite : le port du dernier passage est gardé |
| `--shear-stats-port PORT`, `--shear-max-per-address N` | Port des chiffres de la pool (8658) ; connexions par adresse de mineur (64). Le nombre de nouvelles connexions par minute et par adresse est quatre fois ce chiffre, 120 au moins : le mineur du projet demande chaque travail sur une connexion neuve |
| `--no-shear` | Arrête et retire le service, le relais du site, `shear.env` et l'entrée de `external.json`. La règle `ufw` reste à retirer à la main |
| Jamais d'option `--shear-upstream` sur la machine | Rien |

- Le port des mineurs sur ce serveur est celui de la pool (3346 par défaut) : il se change sur la machine de la pool, puis ce script est relancé.
- Le contrôle de fin se présente à la pool sous le nom de machine `xtrapool-check` : elle le compte comme une machine vue une fois.
- Pas de ligne PROXY : la pool de Shear ne la lit pas.
- Après chaque démarrage, cette pool reprend toute sa chaîne auprès de son nœud, pendant des heures (4 h 18 le 26/12/2026). Son relais local le dit (`"state": "syncing"`, depuis sa version 0.2.0) : le script l'écrit, le site affiche « syncing its chain » au lieu de « offline », l'administration « synchronisation en cours ». L'API publique ne liste pas la pool pendant ce temps.
- Le nombre de blocs que le site, l'API et l'administration affichent pour Shear est celui des blocs que la chaîne a gardés : le relais local (0.3.0) le met à la place du compteur de la pool, qui compte aussi les blocs devancés. Rien à changer sur ce serveur.

Essais du 26/12/2026 (laboratoire, cette partie du script jouée seule par `outils-labo/api_install_part.sh --shear-upstream`, la pool installée par `shear/install-pool.sh` sur une chaîne privée dans un espace réseau séparé, `outils-labo/shear_lab_up.sh`) : `Installer_Shear.md`, « Essais ». **Non essayé : le script entier, systemd, `ufw` actif, IPv6, le serveur d'Olivier, Caddy devant nginx.**

### Nostra : relais des mineurs (xtrapool-relay), mineur à télécharger et affichage sur le site (28/12/2026)

Nostra est servie par la pool écrite pour XtraPool (`xtrapool-nostra`, `Installer_pool_Nostra.md`), qui tourne avec son nœud et son portefeuille sur une machine du réseau local. Le projet Nostra ne fournit ni pool ni mineur de pool : les mineurs utilisent le programme de XtraPool (`nostra/miner/`), qui parle HTTP. Leurs deux ports sont relayés par `xtrapool-relay`, comme ceux de Canary ; ce serveur ne reçoit ni clé ni chaîne.

| Option | Effet |
| --- | --- |
| `--nostra-upstream IP` (la machine de la pool), une fois | 1. Lit `http://IP:8660/pool/stats` par le tunnel : la pool dit ses ports (PPLNS, solo) et si elle attend la ligne PROXY. 2. Installe `xtrapool-relay` s'il manque ou a changé, écrit `/etc/xtrapool/nostra.env`, pose et démarre `xtrapool-relay-nostra.service`. 3. Fabrique `/var/www/xtrapool/downloads/xtrapool-nostra-miner.zip`. 4. Pose le relais du site (`/nostra/stats`, `/nostra/miner/ADRESSE`), l'entrée de `external.json` (genre `nostra-pool`) et la source de l'API publique. 5. Ouvre les ports dans `ufw` s'il est actif. 6. Pose la première question d'un mineur (`GET /v1/info`) à travers le relais, sur chaque port |
| Aucune option, aux passages suivants | Relit `nostra.env`, redemande ses ports à la pool. Pool injoignable : les ports du dernier passage sont gardés, avec un avertissement |
| `--nostra-stats-port PORT`, `--nostra-max-per-address N` | Port des chiffres de la pool (8660) ; connexions par adresse de mineur (192) |
| `--no-nostra` | Arrête et retire le service, le relais du site, l'archive, `nostra.env` et l'entrée de `external.json`. Les règles `ufw` restent à retirer à la main |
| Jamais d'option `--nostra-upstream` sur la machine | Rien |

- **L'archive du mineur** : les quatre fichiers de `nostra/miner/` (`xtrapool-nostra-miner.mjs`, `pool-miner.cmd`, `pool-miner.sh`, `README.txt`), dates fixes : les mêmes fichiers donnent la même archive. Les lanceurs et la notice sont écrits dans le dépôt pour `xtrapool.net` et les ports 3349 et 3350 ; dans l'archive ils portent le nom que le site donne aux mineurs (`stratumHost` de `site.json`, sinon le nom du site) et les ports que la pool vient d'annoncer. Un mode fermé n'y figure pas. Le site ne propose le téléchargement que si l'archive existe.
- **Limite par adresse** : le mineur tient trois connexions HTTP à la fois (mesuré). 192 par défaut, soit 64 machines derrière une même adresse ; le relais reçoit aussi `--new-per-minute` au double de cette limite (120 au moins).
- Pool injoignable au premier passage : rien n'est servi, l'adresse est notée, le script dit quoi vérifier.
- nginx refuse le relais du site : les mineurs restent servis, le site n'affiche pas Nostra.
- La pool annonce un autre réseau que `nostra-mainnet-1` : avertissement, et le site le dit en rouge.

Essais du 28/12/2026 (laboratoire, cette partie du script jouée seule par `outils-labo/fzy_install_part.sh --nostra-upstream`, la pool et son nœud sur le réseau privé « local » de Nostra dans un espace réseau séparé, `outils-labo/nostra_lab_up.sh`) :

| Essai | Résultat |
| --- | --- |
| Premier passage, pool avec ligne PROXY | Relais réglé avec `,proxy`, archive, relais du site, `external.json` ; `GET /v1/info` par le relais : 200 ; en direct sans la ligne : connexion fermée |
| Deuxième passage sans option | Rien ne change, même archive (même empreinte) |
| Pool arrêtée | Avertissement, ports gardés, site toujours servi |
| Pool relancée sans ligne PROXY | Relais réglé sans `,proxy` ; les trois mineurs reprennent seuls après le redémarrage du relais |
| `--no-nostra`, puis première fois avec une mauvaise adresse, puis la bonne | Tout retiré (`/nostra/stats` : 404, archive : 404) ; rien de servi et adresse notée ; remis en place avec la limite par défaut |
| Options invalides (adresse avec port, port 80, limite 0, `--nostra-upstream` avec `--no-nostra`) | Refusées avant toute action |
| Mineur de XtraPool → relais → pool, deux machines en PPLNS et une en solo, 13 minutes | 27 blocs trouvés, aucun orphelin, 19 paiements ; 1 part refusée sur 346 pour la machine la plus active ; 3 connexions par machine |
| Archive avec d'autres ports, un seul mode ouvert, un nom de site invalide | Lanceurs et notice conformes ; nom invalide : `xtrapool.net` gardé |
| API publique (`outils-labo/api_install_part.sh`) | `/api/v1/pools` liste `n` ; `/api/v1/pool/n` : deux adresses de connexion, puissances en H/s |

**Non essayé sur le laboratoire** : un vrai systemd (relais lancé à la main avec les mêmes options), un vrai `ufw`, Caddy devant nginx, le tunnel WireGuard, le réseau principal de Nostra, plus de trois machines de minage.

**Sur le serveur d'Olivier, le 28/12/2026** (sortie de `install.sh --nostra-upstream 192.168.0.48` qu'il a envoyée) : la pool répond par le tunnel, `xtrapool-relay-nostra` démarré par systemd, archive écrite, ports ouverts dans `ufw`, réponse de la pool à un mineur par le relais sur les deux ports, aucun avertissement ; puis un mineur Windows connecté par `xtrapool.net:3349`, parts acceptées. Détail dans `Installer_pool_Nostra.md`, « En service ».

### API publique : service xtrapool-api et lecture depuis d'autres sites (21/12/2026)

À chaque passage, sauf avec `--no-public-api`, le script :

1. écrit `/etc/nginx/xtrapool-public-headers.inc` : les en-têtes du bloc `server` de `xtrapool.conf` en place, plus `Access-Control-Allow-Origin: *`, et le masquage de l'en-tête que Miningcore envoie de lui-même. Les routes de lecture incluent ce fichier ; le site, `site.json` et l'administration ne l'incluent pas ;
2. compile et installe `xtrapool-api` (compte système `xtrapool-api`, unité `xtrapool-api.service`, écoute sur 127.0.0.1:4103) et écrit ses réglages dans `/etc/xtrapool/api.json` ;
3. pose le relais `/etc/nginx/xtrapool-locations/api-v1.conf` (`/api/v1/…`), gardé seulement si nginx l'accepte ;
4. dans une configuration écrite avant cette version, ajoute une fois la ligne `include` du dossier des relais, et une ligne dans chacune des deux routes de l'API de Miningcore. L'ancien fichier est gardé à côté (`xtrapool.conf.before-lataris`, `xtrapool.conf.before-public-headers`) et remis si nginx refuse.

Le script ne touche ni au proxy frontal (Caddy), ni à un autre fichier de nginx que ceux-là.

Depuis le 22/12/2026, `/etc/xtrapool/api.json` est écrit à chaque passage, y compris avec `--no-public-api` ou quand `xtrapool-api` ne peut pas être compilé : l'administration y lit où interroger Lataris et FIZZY (`xtrapool-admin/README.md`, « Pools à côté de Miningcore »). Ce fichier ne contient aucun secret et n'ouvre rien : sans le service `xtrapool-api`, personne d'autre ne le lit. Essayé seul sur le laboratoire (les lignes déplacées, avec et sans ces deux pools) ; le script entier n'a pas été rejoué.

Contrôle après la mise à jour :

```bash
systemctl is-active xtrapool-api
curl -s http://127.0.0.1:4103/api/v1/pools | head -c 300; echo
curl -s -D - -o /dev/null -H 'Origin: https://example.org' https://xtrapool.net/api/v1/pools | grep -i -E '^HTTP|access-control'
```

Attendu : `active` ; un document qui commence par `{"spec":"miningboard-pool-index-v1"` ; un code 200 et une seule ligne `access-control-allow-origin: *`.

`--no-public-api` retire le relais, arrête le service et ferme la lecture depuis les autres sites. Détail, règles et essais : `xtrapool-api/README.md`.

### Mettre à jour Miningcore

Miningcore n'est remplacé que sur demande, parce que cela coupe le minage :

```bash
git pull
sudo installation/install.sh --upgrade-miningcore
```

1. La nouvelle version est récupérée et compilée à part (plusieurs minutes) ; le Miningcore en place continue de tourner.
2. Miningcore est arrêté, remplacé, puis redémarré : **les mineurs sont déconnectés pendant ce redémarrage seulement**.
3. Le script attend que Miningcore réponde (150 s au plus). Sinon il remet la version précédente en place, la relance, et garde la nouvelle dans `/opt/miningcore.failed`.
4. La version précédente reste dans `/opt/miningcore.previous`.

Le script note à côté du programme de quelle version il vient (`/opt/miningcore/.xtrapool-source`). Un Miningcore installé avant cette note est traité comme « version d'origine du fork NINJAK1DD ».

Pourquoi une copie de Miningcore : ajouter un algorithme de minage modifie Miningcore lui-même. La copie `Olivier1246/miningcore` garde le dépôt d'origine dans sa branche `dev` et empile les ajouts de la pool sur sa branche `xtrapool`, qui part de la version v0.4.0-rc.3. Chaque version publiée est une branche figée, `xtrapool-1`, `xtrapool-2`… : c'est ce nom que le script compile et note. Liste des algorithmes et état des ajouts : `Algorithmes_de_minage.md`.

Essayé sur le laboratoire le 09/12/2026, deux fois (d'abord la branche de travail, puis la version `xtrapool-1` alors proposée par défaut) : nouvelle version récupérée, compilée à part et mise en place, ancienne gardée ; le Miningcore obtenu sert les 6 pools du laboratoire et accepte des parts ; relancé ensuite, le script ne trouve plus rien à faire. **Non essayé : l'arrêt et le redémarrage par systemd, l'attente de la réponse et le retour à la version précédente** (pas de systemd sur le laboratoire).

### Mises à jour de .NET et version de Miningcore

Chaque version de Miningcore est préparée pour un niveau de mise à jour de .NET (`MiningcoreRuntimeMinimum`, dans `src/Miningcore/RuntimeDependencyPolicy.props` du fork). Quand Ubuntu publie un .NET plus récent, **une version de Miningcore plus ancienne ne se compile plus** : elle demande à NuGet des fichiers de compilation de son propre niveau, qui n'y existent pas.

Constaté le 11/12/2026, sur un serveur Ubuntu 26.04 neuf puis sur le laboratoire (Ubuntu 24.04) : avec le SDK 10.0.116 (.NET 10.0.16, mise à jour de sécurité de décembre), la compilation de `xtrapool-1`, préparée pour .NET 10.0.15, s'arrête au bout de quelques secondes sur

```
error NU1101: Unable to find package Microsoft.NETCore.App.Host.ubuntu.26.04-x64
```

Ce qui a été fait, et qui sera à refaire à chaque mise à jour de .NET qui produit cette erreur :

1. Reprendre dans la copie `Olivier1246/miningcore` la correction publiée par le dépôt d'origine (ici son commit du 10/12/2026, « apply December .NET and ASP.NET Core security servicing », repris tel quel ; seuls deux fichiers Docker, que la pool n'utilise pas, étaient en conflit).
2. Publier la version suivante (`xtrapool-2`) et la proposer par défaut dans le script.
3. Sur le serveur : `git pull`, puis relancer le script.

Le script reconnaît cette erreur et l'explique. Relancé après une compilation en échec, il remplace les sources laissées sur place si elles ne sont pas celles de la version demandée.

Essayé sur le laboratoire le 11/12/2026 : l'échec reproduit avec `xtrapool-1` ; puis, sur l'état laissé par cet échec, le script relancé avec la version corrigée — sources remplacées, Miningcore compilé en 9 minutes sans avertissement, installation menée à son terme. `xtrapool-2` exige le SDK 10.0.116 ou plus récent.

Non essayé : un Miningcore déjà installé, compilé pour .NET 10.0.15, sur une machine passée à .NET 10.0.16. D'après le fonctionnement de .NET, il continue de tourner (il accepte un .NET plus récent du même niveau 10.0) ; seule sa recompilation échoue.

## Miningcore refuse de démarrer : marque de paiement restée dans la base (22/12/2026)

### Ce qui est arrivé sur le serveur

Le 22/12/2026 à 06:01, la mise à jour automatique de sécurité d'Ubuntu (`unattended-upgrade`) a remplacé les bibliothèques Kerberos. Dans la seconde qui a suivi, cinq services qui les utilisent ont été redémarrés ensemble, dont `miningcore` et `postgresql@18-main` (l'outil `needrestart` est installé sur ce serveur ; son nom n'apparaît pas dans le journal, mais c'est son rôle). PostgreSQL s'est arrêté à 06:01:34, Miningcore à 06:01:35 : Miningcore n'avait plus de base pour effacer sa marque « un processeur de paiements est en marche ». À son redémarrage il a trouvé cette marque et s'est arrêté (code 78), comme le fork le prévoit pour éviter un double paiement. Les huit pools de Miningcore sont restées arrêtées jusqu'à la remise en route à la main ; Lataris et FIZZY, qui ne passent pas par Miningcore, ont continué.

Dans le journal de Miningcore :

```
[E] [PostgresPayoutManagerLease] RPC consumer diagnostic {"operation":"PostgresPayoutManagerLease.DisposeAsync","failure":"other",…}
[W] [PostgresPayoutManagerLease] A durable payout-manager ownership marker remains without the advisory lock. Recorded owner: generation …, process …, token …
```

### Ce que le script fait maintenant

1. **Ordre d'arrêt.** Il lance l'outil du fork (`packaging/systemd/configure-postgresql-ordering.sh`, dans `/opt/miningcore-src`) : PostgreSQL démarre avant Miningcore et s'arrête après lui. Un fichier, `/etc/systemd/system/miningcore.service.d/postgresql-ordering.conf` ; rien n'est redémarré. La documentation du fork demandait cette étape (`docs/systemd-postgresql-ordering.md`) ; le script ne la faisait pas avant le 22/12/2026. À refaire (relancer le script) après un changement de version majeure de PostgreSQL.
2. **`needrestart`.** Il écrit `/etc/needrestart/conf.d/xtrapool.conf` : `miningcore.service` et les services `postgresql` ne sont plus redémarrés automatiquement après une mise à jour du système. Les mises à jour de sécurité sont toujours installées ; ces deux services les prennent à leur prochain redémarrage. Le reste de `needrestart`, et les autres services de la machine, ne sont pas touchés.

Ce que cela couvre : un redémarrage de la machine, et un arrêt simultané des deux services. Ce que cela ne couvre pas : une coupure de courant, un arrêt forcé, un PostgreSQL arrêté ou redémarré à la main pendant que Miningcore tourne. Dans ces cas, la procédure ci-dessous reste nécessaire.

**Redémarrer PostgreSQL à la main** (par exemple après une mise à jour de sécurité) se fait donc toujours dans cet ordre : `sudo systemctl stop miningcore`, puis `sudo systemctl restart postgresql@18-main`, puis `sudo systemctl start miningcore`.

### Remise en route

Procédure du fork (`docs/database.md`, « Recover payout-manager ownership safely »), telle qu'elle a été suivie le 22/12/2026.

1. Arrêter le service et vérifier que l'ancien processus est mort (aucune ligne attendue) :

```bash
sudo systemctl stop miningcore
pgrep -af Miningcore.dll
```

2. Vérifier qu'aucun paiement n'était en cours au moment de l'arrêt :

```bash
grep -iE "payout|payment|paid" /var/log/miningcore/*.log | tail -n 30
```

Le dernier cycle avant l'arrêt doit dire, pour chaque pool, qu'il n'y avait rien à payer ou que le paiement est terminé. **Si un paiement était en cours ou en erreur, ne pas continuer** : comparer d'abord le portefeuille de la monnaie et la base.

3. Lancer l'assistant du fork. Il ne démarre ni minage ni portefeuille :

```bash
sudo bash -c 'set -a; . /etc/miningcore/miningcore.env; set +a; cd /opt/miningcore; exec runuser -u miningcore -- env LD_LIBRARY_PATH=/opt/miningcore STATE_DIRECTORY=/var/lib/miningcore /usr/bin/dotnet /opt/miningcore/Miningcore.dll -c /etc/miningcore/config.json --recover-payout-ownership'
```

Il affiche l'ancien propriétaire et les dix derniers lots de paiement. Choisir **3**, puis taper `STOPPED`, `CHECKED`, une référence d'incident, et `RELEASE` suivi du jeton que le journal donne après « token ». Garder le reçu affiché à la fin.

4. Redémarrer et contrôler :

```bash
sudo systemctl start miningcore
sleep 60; systemctl is-active miningcore; curl -s http://127.0.0.1:4000/api/pools | grep -o '"id": *"[a-z-]*"'
```

### Ce qui a été essayé

| Essai | Résultat |
| --- | --- |
| Serveur, 22/12/2026 : les quatre étapes ci-dessus | Miningcore `active`, les huit pools servies |
| Serveur, 22/12/2026 : l'outil du fork, en aperçu (`--dry-run`) puis pour de bon | Une seule base trouvée, `postgresql@18-main.service` ; fichier écrit ; `Wants` et `After` de `miningcore` la nomment ; Miningcore resté `active` |
| Laboratoire : tests de l'outil fournis par le fork (`scripts/release/test-systemd-postgresql-ordering.sh`) | Réussis |
| Laboratoire : le fichier de `needrestart` écrit par les lignes du script, lu par le vrai programme (`needrestart` 3.6, mode liste) | Lu sans erreur ; ses deux règles nomment `miningcore.service`, `postgresql@18-main.service` et `postgresql.service`, pas `nginx.service` ni `xtrapool-admin.service` |

**Non essayé** : `install.sh` en entier avec ces deux étapes ; un second passage de l'outil du fork sur une machine déjà réglée, lancé par le script ; `needrestart` qui laisse réellement ces deux services en marche après une mise à jour (le laboratoire n'a pas systemd) ; un redémarrage de la machine après le réglage.

## Essais du script

Essayé le 08/12/2026 sur le laboratoire (Ubuntu 24.04), sur un état remis à neuf :

| Essai | Résultat |
| --- | --- |
| Installation complète, y compris rustup et la compilation de Miningcore | Réussie en 13 minutes, dont l'essentiel pour compiler Miningcore |
| Résultat : site, connexion à l'administration avec le mot de passe choisi, page des nœuds, compte en lecture seule | Fonctionnent |
| Base créée par le script | 20 tables, comme la base du laboratoire ; paiements suspendus |
| Miningcore installé, lancé par la commande de l'unité systemd | Démarre (version 0.4.0-rc.3) et se connecte à la base |
| Second et troisième passages | Rien de modifié, 4 secondes |
| Mot de passe trop court, `--host` absent, configuration existante sans `--adopt-config` | Refusés ; avec un mot de passe refusé, rien n'est modifié |
| Installation sur une base neuve, puis ajout de Bitcoin, de Litecoin et de Dogecoin depuis la page, sans toucher à un fichier | Configuration de référence créée sans monnaie ; Miningcore démarré à la première monnaie ; blocs minés sur chaque port |

Non essayé sur le laboratoire : tout ce qui passe par systemd (démarrage des services, activation), la création du compte PostgreSQL `miningcore` (il existait déjà sur le laboratoire). Ces deux points ont servi sur le serveur réel du point 8 bis (Ubuntu 26.04.1). Non essayé du tout : Ubuntu 22.04, Debian, une machine avec IPv6.

## 1. Vue d'ensemble

| Élément | Compte | Écoute | Exposé à Internet |
| --- | --- | --- | --- |
| nginx | `www-data` | 80 et 443 | Oui |
| Site public (3 fichiers) | — | servi par nginx | Oui |
| API publique Miningcore | `miningcore` | 127.0.0.1:4000 | Par nginx, sous `/api/`, lecture seule |
| API d'administration Miningcore | `miningcore` | 127.0.0.1:4001 | Non |
| Métriques Miningcore | `miningcore` | 127.0.0.1:4002 | Non |
| xtrapool-admin | `xtrapool-admin` | 127.0.0.1:4100 | Par nginx, sous `/admin/`, adresses autorisées seulement |
| PostgreSQL | `postgres` | local | Non |
| Ports de minage (stratum) | `miningcore` | un par pool | Oui, directement |

## 2. Comptes et dossiers

| Chemin | Propriétaire:groupe | Droits | Contenu |
| --- | --- | --- | --- |
| `/etc/miningcore/` | `root:miningcore` | 0750 | Disposition du fork, inchangée |
| `/etc/miningcore/config.json` | lien | — | Lien vers le fichier écrit par l'administration |
| `/var/lib/miningcore/`, `/var/log/miningcore/` | `miningcore:miningcore` | 0750 | État et journaux de Miningcore. Le compte `xtrapool-admin` a en plus la lecture du dossier des journaux et de ses fichiers `.log` (entrée de contrôle d'accès) |
| `/etc/xtrapool-admin/` | `root:xtrapool-admin` | 0750 | Réglages du service |
| `/etc/xtrapool-admin/admin.json` | `root:xtrapool-admin` | 0640 | Réglages, hachage du mot de passe, compte de base en lecture seule |
| `/etc/xtrapool-admin/config.base.json` | `root:xtrapool-admin` | 0640 | Configuration Miningcore de référence (contient des mots de passe) |
| `/var/lib/xtrapool-admin/state/` | `xtrapool-admin:xtrapool-admin` | 0750 | `state.json`, et les saisies de la page : `pools.json` (monnaies ajoutées) et `nodes.json` (accès aux nœuds), qui contiennent des mots de passe RPC |
| `/var/lib/xtrapool-admin/miningcore/` | `xtrapool-admin:miningcore` | 2750 | `config.json` lu par Miningcore, et sa copie précédente ; `coins.custom.json`, les monnaies définies depuis la page (non régénérable : à sauvegarder) |
| `/var/lib/xtrapool-admin/public/` | `xtrapool-admin:www-data` | 2750 | `site.json` lu par nginx |
| `/var/www/xtrapool/` | `root:root` | 0755 | `index.html`, `style.css`, `app.js`, `masthead.svg` |
| `/usr/local/bin/xtrapool-admin` | `root:root` | 0755 | Programme |

Le « 2 » de 2750 fait hériter le groupe du dossier aux fichiers créés : le service écrit ses fichiers en 0640, Miningcore lit `config.json` par le groupe `miningcore`, nginx lit `site.json` par le groupe `www-data`.

Vérifié sur le laboratoire, compte par compte :

| Compte | `config.json` | Configuration de référence | `admin.json` | `site.json` |
| --- | --- | --- | --- | --- |
| `miningcore` | lit | refusé | refusé | refusé |
| `xtrapool-admin` | écrit | lit, ne peut pas modifier | lit | écrit |
| `www-data` (nginx) | refusé | refusé | refusé | lit |
| autre compte | refusé | refusé | refusé | refusé |

Le compte `xtrapool-admin` ne peut pas modifier les fichiers du site. Pendant deux changements appliqués, il n'a écrit que dans ses trois dossiers.

Conséquence à connaître : `config.json` n'est plus un fichier de `root` comme dans la disposition du fork. C'est inhérent à la case à cocher : le service d'administration doit pouvoir le réécrire.

```bash
# Comptes (miningcore : commande du README du fork)
sudo useradd --system --home-dir /var/lib/miningcore --shell /usr/sbin/nologin miningcore
sudo useradd --system --home-dir /var/lib/xtrapool-admin --shell /usr/sbin/nologin xtrapool-admin

# Disposition du fork
sudo install -d -m 0750 -o root -g miningcore /etc/miningcore
sudo install -d -m 0750 -o miningcore -g miningcore /var/lib/miningcore /var/log/miningcore

# Administration
sudo install -d -m 0750 -o root -g xtrapool-admin /etc/xtrapool-admin
sudo install -d -m 0755 -o root -g root /var/lib/xtrapool-admin
sudo install -d -m 0750 -o xtrapool-admin -g xtrapool-admin /var/lib/xtrapool-admin/state
sudo install -d -m 2750 -o xtrapool-admin -g miningcore /var/lib/xtrapool-admin/miningcore
sudo install -d -m 2750 -o xtrapool-admin -g www-data /var/lib/xtrapool-admin/public
sudo ln -sfn /var/lib/xtrapool-admin/miningcore/config.json /etc/miningcore/config.json

# Programme et site
sudo install -m 0755 -o root -g root xtrapool-admin /usr/local/bin/xtrapool-admin
sudo install -d -m 0755 -o root -g root /var/www/xtrapool
sudo install -m 0644 -o root -g root index.html style.css app.js masthead.svg /var/www/xtrapool/
```

## 3. Miningcore

Installation et unité systemd : celles du fork (`packaging/systemd/miningcore.service`, `README.md`, `docs/systemd-postgresql-ordering.md`). Rien n'est réécrit ici.

Quatre points constatés en lançant Miningcore sous le compte `miningcore` :

1. **`shareRecoveryFile`** (journal de secours des parts) doit pointer vers un dossier où `miningcore` peut écrire, par exemple `/var/lib/miningcore/recovered-shares.txt`. Sinon Miningcore s'arrête au démarrage **sans message d'erreur** (code de sortie 1).
2. **Variable `STATE_DIRECTORY`** : sans elle, Miningcore cherche à écrire son état à côté du programme et s'arrête (code 74). L'unité du fork la fournit (`StateDirectory=miningcore`) ; à ne pas retirer.
3. Miningcore accepte un `config.json` qui est un lien. L'assistant d'installation du fork pour l'exemple « solo direct » refuse en revanche un lien : il ne s'utilise pas avec cette disposition.

4. **Après un arrêt brutal, ou après toute coupure de PostgreSQL (même un simple redémarrage de 2 secondes), Miningcore s'arrête et ne repart pas seul** : code de sortie 78, message `A durable payout-manager ownership marker remains`. C'est une protection voulue du fork contre un double paiement. La reprise est manuelle (import du journal de secours, puis assistant du fork) ; elle a été essayée quatre fois avec succès. Procédure et mesures : `Rapport_test_pannes_charge.md`.

La configuration de référence est `/etc/xtrapool-admin/config.base.json`. Le script d'installation l'écrit sans aucune monnaie ; les monnaies ajoutées depuis la page sont gardées à part (`/var/lib/xtrapool-admin/state/pools.json`) et ce fichier n'est jamais réécrit par le service. `/etc/miningcore/config.json` n'existe qu'une fois la première monnaie ajoutée ; l'unité du fork ne lance pas Miningcore sans lui (`ConditionPathExists`).

Le texte inscrit par Miningcore dans les blocs trouvés (`paymentProcessing.coinbaseString`) n'est pas réglé par le script : c'est la valeur par défaut du fork, « Miningcore ».

## 4. Compte PostgreSQL en lecture seule

```bash
sudo -u postgres psql -d miningcore -v ON_ERROR_STOP=1 \
     -v role_password='MOT_DE_PASSE_LONG_ET_ALÉATOIRE' \
     -f postgres/admin_readonly_role.sql
```

Le même mot de passe se reporte dans `admin.json`, bloc `database`. Le script peut être relancé sans dommage.

Un second compte, `xtrapool_admin_pay` (`postgres/admin_payout_role.sql`), sert à suspendre et reprendre les paiements depuis la page. Vérifié sur le laboratoire le 17/12/2026 : il lit le contrôle des paiements et appelle `set_paused` ; lecture de `balances`, clôture d'un lot (`reconcile_batch`) et écriture directe de l'état refusées.

Vérifié pour le compte en lecture seule : le compte lit `blocks` et `balances` ; lecture refusée sur `shares`, `payments`, `minerstats`, `poolstats`, `miner_settings` ; écriture, création de table et accès au contrôle des paiements refusés, y compris après avoir levé le mode lecture seule de la session. Le tableau de bord affiche bien l'état d'extinction d'une monnaie avec ce compte.

## 5. xtrapool-admin

```bash
printf '%s\n' 'mot de passe administrateur' | /usr/local/bin/xtrapool-admin hash-password
sudo install -m 0640 -o root -g xtrapool-admin admin.example.json /etc/xtrapool-admin/admin.json
sudo nano /etc/xtrapool-admin/admin.json        # password_hash, stratum_host, database.password

sudo install -m 0644 systemd/xtrapool-admin.service /etc/systemd/system/
sudo install -m 0644 polkit/50-xtrapool-admin.rules /etc/polkit-1/rules.d/
sudo systemctl daemon-reload
sudo systemctl enable --now xtrapool-admin
```

La règle polkit autorise le compte `xtrapool-admin` à faire une seule chose : `restart` de `miningcore.service`. **Le paquet `polkitd` doit être installé** (`sudo apt install polkitd`) : sans lui, systemd refuse la demande (`Access denied`, code 4) et tout changement appliqué depuis la page échoue.

## 6. nginx

```bash
sudo install -m 0644 nginx/xtrapool.conf /etc/nginx/conf.d/xtrapool.conf
sudo rm /etc/nginx/sites-enabled/default     # site par défaut d'Ubuntu
sudo nginx -t && sudo systemctl reload nginx
```

À adapter dans le fichier : le nom `pool.example.org`, les deux fichiers du certificat, et les lignes `allow` de `/admin/`. **Par défaut l'administration n'est joignable que depuis le serveur lui-même** (par exemple par un tunnel SSH) ; ajouter l'adresse fixe ou la plage VPN de l'administrateur.

Ce que fait la configuration :

| Chemin | Traitement |
| --- | --- |
| `/` | Fichiers du site |
| `/site.json` | Fichier écrit par l'administration ; le navigateur le revérifie à chaque lecture |
| `/api/pools` | Une seule copie pour tous, renouvelée toutes les 5 s |
| `/api/...` | Transmis à Miningcore : lecture seule, 10 requêtes/s par adresse (rafale de 40), 16 requêtes en cours au plus, réponses gardées 5 s |
| `/api/admin`, `/metrics` | Toujours 404 (règle donnée par le fork) |
| `/admin/` | Transmis à xtrapool-admin pour les adresses autorisées, 403 pour les autres |
| port 80 | Redirigé vers HTTPS |

Réduction de la surface exposée : HTTP/2, HTTP/3, résolveur DNS, tickets de session TLS, `alias`, `map` et les modules annexes ne sont pas utilisés. La plupart des avis de sécurité nginx de 2026 portent sur ces fonctions ; la liste est en tête du fichier. **Les mises à jour de sécurité automatiques d'Ubuntu doivent être actives** sur le serveur. Depuis le 22/12/2026, l'installateur règle `needrestart` pour qu'il ne redémarre de lui-même ni Miningcore ni PostgreSQL à la suite d'une de ces mises à jour, et lie les deux services dans systemd : voir « Miningcore refuse de démarrer : marque de paiement restée dans la base ». Un redémarrage de PostgreSQL fait à la main se fait toujours Miningcore arrêté avant.

Un message `gzip filter failed to use preallocated memory` apparaît une fois par processus dans le journal d'erreurs de nginx 1.24 : sans effet constaté sur les réponses.

## 7. Ordre du premier démarrage

1. PostgreSQL, schéma Miningcore, contrôle des paiements (documentation du fork), compte en lecture seule.
2. Nœuds des monnaies, synchronisés.
3. `xtrapool-admin`, puis nginx.
4. Connexion à `/admin/`, « Ajouter une monnaie » : le service écrit `config.json`, démarre Miningcore et contrôle qu'il répond. (Avec une configuration de référence qui déclare déjà des pools : vérifier les changements, puis appliquer.)

## 8. Tests réalisés

Tous sur le laboratoire, à travers nginx en HTTPS (certificat auto-signé), Miningcore lancé sous le compte `miningcore`, l'administration sous `xtrapool-admin`.

| Test | Résultat |
| --- | --- |
| Site public, 19 contrôles dans Chrome (script `ui_check.py`), en-têtes de sécurité actifs | 19 réussis, aucune erreur de console |
| Site public avec courbes, page mineur et calculateur, 21 contrôles dans Chrome (script `ui_charts_check.py`), en-têtes de sécurité actifs | 21 réussis, aucune erreur de console (la politique de sécurité de contenu n'a rien bloqué) |
| Connexion à l'administration, cookie `Secure`, application d'un changement, retour | Réussi ; Miningcore redémarré en 5 à 8 s le plus souvent, plus de 60 s constatés avec 20 à 50 mineurs connectés, voir `xtrapool-admin/README.md` |
| Décocher puis recocher Dogecoin depuis l'administration | Réussi ; site mis à jour |
| Administration depuis une adresse non autorisée | 403 sur toutes les pages ; site et API restent accessibles |
| `/api/admin`, `/metrics`, variantes de casse | 404 |
| `POST`, `PUT`, `DELETE` sur l'API | 403 |
| 200 requêtes d'un coup depuis une adresse | 58 servies, 142 refusées (429) ; une autre adresse servie normalement au même moment |
| 30 clients × 30 requêtes identiques | 900 servies, une seule transmise à Miningcore |
| 30 clients × 30 requêtes toutes différentes, sur 9 familles de routes | Pic de 7 à 15 connexions PostgreSQL sur 100, au plus 7 refus (503) sur 900, aucune erreur Miningcore |
| Redirection du port 80 | Réussi |
| Mineur de test sur le port Litecoin PPLNS, Miningcore sous le compte `miningcore` | 40 parts acceptées |
| Syntaxe de l'unité systemd (`systemd-analyze verify`) | Aucune remarque |
| Logique de la règle polkit (9 cas simulés) | Seul `restart miningcore.service` par `xtrapool-admin` est accepté |
| Règle polkit interrogée auprès du vrai polkit (version 124, `pkcheck`), 7 cas | Accordé pour `restart miningcore.service` par `xtrapool-admin` ; refusé pour `stop`, `start`, une autre unité, un autre compte ; refusé aussi quand la règle est retirée |

## 8 bis. Première installation réelle (08/12/2026, Ubuntu 26.04.1, réseau local)

Constats tirés des sorties envoyées par Olivier ; je n'ai pas accès à ce serveur.

| Constat | Suite donnée |
| --- | --- |
| Le service d'administration ne démarrait pas : configuration de référence absente (installation faite avec la version du script qui ne l'écrivait pas encore) | Le script l'écrit ; relancé sans option, il sert de mise à jour |
| Relancé après `git pull`, le script réinstallait l'ancien programme sans le recompiler | Compilation à chaque passage |
| Le site par défaut d'Ubuntu répondait sur le port 80 à l'adresse IP du serveur | Désactivé par le script |
| Après mise à jour : le service tourne sous systemd avec les protections de l'unité, la page d'administration s'ouvre, les contrôles préalables d'un ajout de Bitcoin réussissent sur un nœud réel (chaîne « main », Bitcoin Core 32.1.0) | — |
| Le redémarrage de Miningcore est refusé (`Access denied`, code 4) : polkit n'était pas installé sur ce serveur | Le script installe `polkitd` et vérifie le droit auprès de polkit ; la page affiche désormais le message de la commande |
| Après installation de polkit par le script : Bitcoin ajouté depuis la page (« Miningcore redémarré : 2 pool(s) servie(s), 2 port(s) de minage ouvert(s) », durée 4,3 s) ; `systemctl status miningcore` indique le service actif et son journal montre des travaux diffusés | — |

Suite du 09/12/2026, d'après les journaux envoyés par Olivier et l'API publique du serveur : Monero ajouté depuis la page sur le réseau principal ; un mineur XMRig a reçu du travail et a eu 479 parts acceptées, aucune refusée, mais sa connexion était coupée chaque seconde parce que les ports avaient été créés avec une difficulté de départ de 1. Détail et cause : `xtrapool-admin/README.md`, section « Monero et sa famille ». La page « Difficultés » a été ajoutée pour corriger ce réglage sans retirer la monnaie.

Suite, d'après les messages d'Olivier du même jour (aucun journal relu) : difficulté de départ portée à 10 000 pour toutes les pools (Bitcoin et Monero) depuis la page « Difficultés » ; un mineur Monero tourne, sa difficulté a augmenté, et la page « Mon mineur » du site affiche sa puissance de calcul, sa courbe et le nombre de machines.

Reste à constater sur ce serveur : un bloc trouvé et les paiements, pour chaque monnaie ; un mineur Bitcoin.

## 9. Non testé

- Lignes IPv6 de nginx (`listen [::]`).
- Le compte des paiements et le droit de lecture du journal, posés par le script sur un serveur réel : essayés le 17/12/2026 sur le laboratoire, ces deux étapes jouées seules (pas le script entier). Non constaté : que le droit de lecture reste en place quand systemd redémarre Miningcore.
- Obtention et renouvellement d'un vrai certificat ; l'emplacement prévu pour le défi HTTP n'a pas été essayé.
- Ubuntu 26.04 : nginx et polkit y fonctionnent avec ces fichiers d'après l'installation du point 8 bis, mais leurs versions n'ont pas été relevées. polkit 124 est présent sur Ubuntu 24.04.
- Pare-feu, sauvegardes, supervision : non traités, ils dépendent de l'hébergement.
- `--behind-proxy` sur un vrai serveur : voir « Derrière un autre serveur web ».
- Les limites de débit sont des valeurs de départ ; les mesures viennent d'une base presque vide et d'un réseau local.

## 10. Constat : l'API publique peut épuiser les connexions PostgreSQL

Sans protection, 40 requêtes simultanées sur `/api/pools` ont consommé les 100 connexions de PostgreSQL : l'API a répondu par des erreurs 500 (`ConnectionLimit` dans le journal de Miningcore). Chaque requête de cette route en cours tient 5 à 6 connexions, et le fork n'a pas de réglage pour plafonner les siennes (vérifié dans son code). Miningcore utilise ces mêmes connexions pour enregistrer les parts et payer.

La configuration nginx traite ce point : une seule copie de `/api/pools` pour tous, et un plafond de requêtes en cours pour les autres routes. Avec elle, le pic mesuré est de 15 connexions. L'API ne doit donc jamais être exposée sans ce proxy.

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `nginx/xtrapool.conf` | Configuration nginx (gabarit ; `--behind-proxy` en dérive la variante locale) |
| `nginx/locations/lataris.conf` | Relais de `/lataris/stats` vers `ltr-pool`, de `/lataris/pool` et `/lataris/miner/` vers `xtrapool-ltr`, posé seulement là où `ltr-pool` existe |
| `nginx/fizzy-miners.conf` | Port des mineurs FIZZY, relayé vers la machine de la pool ; posé seulement avec `--fizzy-upstream` |
| `nginx/locations/fizzy.conf` | Relais de `/fizzy/stats`, `/fizzy/node` et `/fizzy/miner/`, posé de même |
| `nginx/locations/canary.conf` | Relais de `/canary/stats` et `/canary/miner/` ; posé seulement avec `--canary-upstream` |
| `systemd/xtrapool-relay-canary.service` | Unité du relais des mineurs Canary (`../xtrapool-relay/`) |
| `canary/install-node.sh`, `canary/install-wallet.sh`, `canary/install-pool.sh`, `canary/pool/`, `canary/labo/` | Pour la machine du nœud Canary, pas pour ce serveur : `Installer_Canary.md` |
| `../outils-labo/canary_lab_up.sh` | Laboratoire Canary côté serveur : la pool dans un espace réseau séparé, nginx, le relais, des mineurs |
| `../outils-labo/ui_canary_check.py` | Les pages Canary du site dans Chrome |
| `nginx/locations/shear.conf` | Relais de `/shear/stats` et `/shear/miner/` ; posé seulement avec `--shear-upstream` |
| `nginx/locations/covenant.conf` | Relais de `/covenant/stats` et `/covenant/miner/` ; posé seulement avec `--covenant-upstream` |
| `systemd/xtrapool-relay-covenant.service` | Unité du relais des mineurs Covenant Standard (`../xtrapool-relay/`) |
| `nginx/locations/imoney.conf` | Relais de `/imoney/stats` et `/imoney/miner/` ; posé seulement avec `--imoney-upstream` |
| `systemd/xtrapool-relay-imoney.service` | Unité du relais des mineurs Internet Money (`../xtrapool-relay/`) |
| `imoney/install-node.sh`, `imoney/install-pool.sh`, `imoney/front/`, `imoney/labo/` | Pour la machine du nœud Internet Money, pas pour ce serveur (`Installer_InternetMoney.md`). `install-pool.sh` est assemblé par `imoney/labo/pack.sh` |
| `../outils-labo/imoney_lab_up.sh`, `../outils-labo/ui_imoney_check.py` | Laboratoire Internet Money côté serveur, et ses pages du site dans Chrome |
| `covenant/linux/`, `covenant/pool/`, `covenant/pack-pool.sh`, `covenant/windows/` | Pour la machine du nœud CVN et pour le PC du mineur, pas pour ce serveur : `Installer_pool_CovenantStandard.md`. `pool/` est le code de `xtrapool-covenant` ; `pack-pool.sh` le recopie à la fin de `linux/install-pool.sh`, à relancer après tout changement sous `pool/` |
| `../outils-labo/covenant_lab_up.sh`, `../outils-labo/ui_covenant_check.py` | Laboratoire Covenant Standard côté serveur, et ses pages du site dans Chrome |
| `systemd/xtrapool-relay-shear.service` | Unité du relais des mineurs Shear (`../xtrapool-relay/`) |
| `shear/install-node.sh`, `shear/install-pool.sh`, `shear/front/`, `shear/labo/` | Pour la machine du nœud Shear, pas pour ce serveur : `Installer_Shear.md` |
| `../outils-labo/shear_lab_up.sh` | Laboratoire Shear côté serveur : la pool dans un espace réseau séparé, nginx, le relais, un mineur |
| `../outils-labo/ui_shear_check.py` | Les pages Shear du site dans Chrome |
| `nginx/locations/nostra.conf` | Relais de `/nostra/stats` et `/nostra/miner/` ; posé seulement avec `--nostra-upstream` |
| `systemd/xtrapool-relay-nostra.service` | Unité du relais des mineurs Nostra (`../xtrapool-relay/`) |
| `nostra/miner/` | Le mineur de XtraPool pour Nostra et ses lanceurs : `install.sh` en fait l'archive que le site sert |
| `nostra/linux/`, `nostra/pool/`, `nostra/windows/` | Pour la machine du nœud Nostra et les PC, pas pour ce serveur : `Installer_Nostra.md`, `Installer_pool_Nostra.md` |
| `../outils-labo/nostra_lab_up.sh` | Laboratoire Nostra côté serveur : le nœud et la pool dans un espace réseau séparé, nginx, le relais, des mineurs |
| `../outils-labo/ui_nostra_check.py` | Les pages Nostra du site dans Chrome |
| `../outils-labo/ui_shear_sync_check.py` | Les mêmes pages quand la pool reprend sa chaîne |
| `fizzy/install-node.sh`, `fizzy/install-wallet.sh`, `fizzy/install-pool.sh` | Pour la machine du nœud FIZZY, pas pour ce serveur : `Installer_Fizzy.md` |
| `../outils-labo/fzy_lab_up.sh`, `../outils-labo/fzy_install_part.sh` | Laboratoire FIZZY : chaîne privée, pool et relais ; partie FIZZY de `install.sh` jouée seule |
| `../outils-labo/ui_fizzy_check.py` | Les pages FIZZY du site dans Chrome |
| `systemd/xtrapool-ltr.service` | Unité du service des mineurs Lataris |
| `lataris/xtrapool-ltr-gate` | Commande imposée de la clé SSH du registre |
| `../outils-labo/ltr_lab_up.sh` | Laboratoire Lataris : nœud regtest, `ltr-pool`, un mineur |
| `../outils-labo/ui_lataris_check.py` | Les pages Lataris du site dans Chrome |
| `../outils-labo/behind_proxy_check.sh` | Contrôles du montage derrière Caddy |
| `../outils-labo/behind_proxy_admin_check.py` | L'administration dans Chrome, derrière Caddy et par un port local |
| `systemd/xtrapool-admin.service` | Unité du service d'administration |
| `polkit/50-xtrapool-admin.rules` | Droit de redémarrer Miningcore |
| `postgres/admin_readonly_role.sql` | Compte PostgreSQL en lecture seule |
| `postgres/admin_payout_role.sql` | Compte PostgreSQL qui suspend et reprend les paiements |
