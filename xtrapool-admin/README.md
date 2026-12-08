# xtrapool-admin

Service d'administration de la pool, en Rust. Une page protégée par mot de passe pour :

- ajouter une monnaie (ses pools solo et PPLNS, son nœud, ses adresses, ses frais), ou en retirer une ;
- cocher ou décocher une monnaie (elle disparaît du site et son minage s'arrête) ;
- changer le nom de la pool ;
- régler l'accès au nœud de chaque monnaie (adresse, port, identifiants, chiffrement).

Aucune de ces opérations ne demande de modifier un fichier.

Il ne parle jamais aux mineurs et n'envoie aucun ordre aux portefeuilles : ses seules demandes à un nœud sont des questions de lecture (`getblockchaininfo`, `getnetworkinfo`, `validateaddress`, `getaddressinfo`), pour vérifier un accès et des adresses avant de les appliquer. Il modifie le fichier de configuration de Miningcore, redémarre Miningcore, vérifie le résultat et revient en arrière si la vérification échoue.

État : version 0.1.0, testée les 07 et 08/12/2026 sur le laboratoire regtest (Miningcore fork NINJAK1DD v0.4.0-rc.3). Installée le 08/12/2026 sur un premier serveur réel (Ubuntu 26.04.1, réseau local) : Bitcoin y a été ajouté depuis la page et Miningcore redémarré par le service ; aucun mineur n'y a encore été connecté. Détail : `installation/README.md`, point 8 bis.

Le site public (`site-public/`) lit le fichier `site.json` produit ici : la chaîne complète administration → `site.json` → site a été vérifiée dans un navigateur le 08/12/2026.

## Fonctionnement

```
config.base.json   configuration de référence : réglages généraux de Miningcore et,
        │          s'il y en a, pools écrites à la main. Jamais modifiée par ce service.
        │  + pools.json   pools des monnaies ajoutées depuis la page
        │  + nodes.json   accès aux nœuds saisis depuis la page
        ▼  règles (src/rules.rs) + état de chaque monnaie
config.json        fichier réellement utilisé par Miningcore, généré par ce service
state.json         nom de la pool et état de chaque monnaie (mémoire du service)
site.json          fichier public lu par le site : nom de la pool, monnaies affichées,
                   mode de minage de chaque pool, nom d'hôte de connexion
```

États d'une monnaie :

| État | Site | Minage | Paiements |
| --- | --- | --- | --- |
| `on` — active | affichée | ouvert | oui |
| `drain` — en extinction | masquée | arrêté | oui, jusqu'au dernier solde |
| `off` — éteinte | masquée | arrêté | non |

Décocher une monnaie active la passe en extinction. Quand il ne reste ni bloc en attente ni solde payable, la page l'indique, et la monnaie passe à « éteinte » au prochain changement appliqué. Le service ne redémarre jamais Miningcore de lui-même : un redémarrage n'a lieu que sur un clic de l'administrateur.

Règles particulières (établies par test, voir `Specification_activation_monnaies.md`) :

- Bitcoin solo direct : la pool n'y doit rien ; elle s'éteint directement.
- Minage fusionné : actif seulement si la monnaie mère et la monnaie auxiliaire sont toutes deux actives.
- Dès qu'une monnaie est déclarée, au moins une doit rester cochée. Sans aucune monnaie (installation neuve), Miningcore n'est pas lancé.

## Séquence d'application

1. Génération de la nouvelle configuration. Si elle est identique au fichier en place (changement de nom seul), rien n'est redémarré.
2. Sinon : copie du fichier en place vers `config.json.previous`, écriture du nouveau, lancement de la commande de redémarrage.
3. Contrôle, pendant `health_timeout_secs` au plus : l'API de Miningcore sert exactement les pools attendues et chaque port de minage attendu accepte une connexion.
4. En cas d'échec : remise en place du fichier précédent, nouveau redémarrage, nouveau contrôle. L'état enregistré n'est pas modifié.

## Ajouter une monnaie

Page « Ajouter une monnaie » (`/admin/coins/new`), ajoutée le 08/12/2026. Le formulaire demande : la monnaie (liste tirée de `coins.json` de Miningcore), l'accès à son nœud, l'adresse de la pool, les frais et leur adresse, l'adresse d'écoute, puis pour chaque mode coché (solo, PPLNS) le port de minage, les difficultés et le paiement minimum.

- **Monnaies proposées** : celles de la famille « bitcoin » de Miningcore (149 des 225 définitions du fork : Bitcoin, Litecoin, Dogecoin et leurs dérivés), minées séparément. C'est la famille dont la disposition des pools a été essayée sur le laboratoire.
- **Rien n'est écrit dans la configuration de référence.** Les pools créées sont gardées dans `pools.json` (dossier d'état du service) avec le nom d'affichage de la monnaie, et ajoutées à la suite à chaque génération.
- **Avant tout redémarrage**, le service interroge le nœud : il doit répondre, reconnaître l'adresse de la pool et celle des frais. Le nœud indique aussi la forme de l'adresse de la pool : seules une adresse classique d'une clé (P2PKH) et une adresse bech32 d'une clé (P2WPKH) sont acceptées, parce que ce sont les deux que Miningcore décode correctement pour cette famille (lu dans son code : `BitcoinUtils.cs`). Pour une adresse bech32, `addressType` et `bechPrefix` sont renseignés automatiquement.
- **L'adresse de la pool doit appartenir au portefeuille du nœud** dès qu'un mode où la pool détient les récompenses est coché (PPLNS, ou solo non direct). Miningcore se contente d'un avertissement dans ce cas ; le service refuse, parce que la pool ne pourrait pas payer.
- Un port de minage déjà utilisé par une autre pool ou par un autre programme du serveur est refusé.
- Pour Bitcoin, la case « solo direct » écrit `soloCoinbasePayout` à `true` ou à `false` : sans ce réglage, le fork paie par défaut le mineur directement.
- Les réglages techniques non demandés (délais, bannissement, ajustement de la difficulté) reprennent les valeurs de `config.example.json` du fork.
- Ensuite : même séquence que pour les autres changements. En cas d'échec, la monnaie n'est pas ajoutée et `pools.json` retrouve son contenu précédent. Si c'était la première monnaie, la configuration refusée est retirée et Miningcore reste à l'arrêt.
- Identifiants des pools : symbole en minuscules (`btc-solo`, `ltc-pplns`) ; identifiant de la monnaie quand plusieurs monnaies partagent le symbole (variantes multi-algorithmes).

Essais sur le laboratoire, à travers nginx, sur une installation neuve (configuration de référence sans aucune pool, base vide) :

| Essai | Résultat |
| --- | --- |
| Mauvais mot de passe RPC, nœud éteint, port qui n'est pas le port RPC | Refusé, rien d'enregistré, Miningcore non touché ; la saisie est conservée dans le formulaire, sauf le mot de passe |
| Adresse d'un autre portefeuille, adresse de script (P2SH), adresse taproot, adresse d'un autre réseau, adresse des frais invalide | Refusé avec la raison |
| Port déjà pris, aucun mode coché, solo direct pour une autre monnaie que Bitcoin | Refusé |
| Première monnaie : Bitcoin, adresse classique, solo direct + PPLNS, 1 % de frais | Ajoutée en 7,9 s ; Miningcore démarré, 2 pools servies |
| Minage sur les deux ports | PPLNS : 3 blocs, récompense à l'adresse de la pool. Solo direct : 2 blocs, 49,5 au mineur et 0,5 à l'adresse des frais |
| Seconde monnaie : Litecoin, adresse bech32 | Ajoutée en 7,3 s ; `BechSegwit` et préfixe `rltc` renseignés ; 2 blocs, récompense à l'adresse de la pool |
| Litecoin ajouté pendant que 20 mineurs sont connectés | Ajouté en 5,8 s ; minage Bitcoin et Litecoin vérifié ensuite |
| Bitcoin ajouté avec un accès chiffré (TLS) | Ajouté en 5,1 s ; contrôles préalables faits à travers TLS |
| Troisième monnaie : Dogecoin, nœud d'ancienne génération (1.14.9) | Adresse d'un autre portefeuille refusée ; ajoutée en 5,3 s avec la bonne ; 2 blocs, récompense à l'adresse de la pool |
| Nœud joignable mais pas prêt (isolé, sans pair) | Contrôle en échec après 150 s, retour arrière : les 4 pools précédentes de nouveau servies, monnaie non ajoutée |
| Même cas pour une première monnaie (contrôle réglé à 30 s pour l'essai) | Configuration retirée, Miningcore à l'arrêt, rien d'enregistré |

**Constat : rien ne vérifie que le nœud est bien celui de la monnaie choisie.** Sur le laboratoire, « Dogecoin » pointé sur le nœud Bitcoin a été accepté, par le service comme par Miningcore. La page affiche le nom que le nœud se donne (« Satoshi », « LitecoinCore »…) pour aider à le remarquer ; une monnaie ajoutée par erreur se retire par la page ci-dessous.

## Retirer une monnaie

Page « Retirer une monnaie » (`/admin/coins/remove`). Seules les monnaies ajoutées depuis la page y figurent ; celles écrites dans la configuration de référence se désactivent par leur case à cocher.

- Le retrait est refusé tant que la pool doit quelque chose pour cette monnaie (bloc en attente de maturité ou solde payable), et aussi quand la base n'a pas pu être lue.
- Une case de confirmation est exigée.
- Les pools sont retirées de `pools.json`, l'accès au nœud de `nodes.json`, puis la séquence habituelle s'applique. L'historique (parts, blocs, paiements) reste dans la base.
- Retirer la dernière monnaie retire la configuration de Miningcore et l'arrête.
- **Il n'y a pas d'écran pour modifier une monnaie ajoutée** (frais, ports, paiement minimum) : il faut la retirer puis l'ajouter de nouveau, ce qui n'est possible que lorsque la pool ne lui doit plus rien.

Essais sur le laboratoire :

| Essai | Résultat |
| --- | --- |
| Monnaie avec 5 blocs en attente | Refusé |
| Sans la case de confirmation, sans jeton, sans session | Refusé |
| Monnaie ajoutée par erreur, un mineur connecté sur une autre pool | Retirée en 7,2 s ; les autres pools de nouveau servies |
| Dernière monnaie | Configuration retirée, Miningcore arrêté, tableau de bord et `site.json` sans monnaie |
| Changer le nom de la pool sans aucune monnaie | Accepté, sans redémarrage |

## Accès aux nœuds des monnaies

Page « Accès aux nœuds » (`/admin/nodes`), ajoutée le 08/12/2026 : pour chaque monnaie, adresse du nœud, port RPC, identifiant, mot de passe, connexion chiffrée ou non, et annonce des blocs par ZMQ. Plus besoin de modifier un fichier pour pointer une monnaie vers un nœud du réseau local ou d'Internet.

- Le réglage vaut pour toutes les pools de la monnaie. Pour Bitcoin, Litecoin et Dogecoin, le portefeuille est celui du nœud : il suit le même réglage.
- La configuration de référence n'est pas modifiée. Les accès saisis sont gardés dans `nodes.json` (dossier d'état du service, lisible par lui seul) et appliqués par-dessus à chaque génération.
- Le mot de passe enregistré n'est jamais renvoyé dans la page. Champ laissé vide = mot de passe inchangé.
- **Avant tout redémarrage, le service interroge lui-même le nœud.** Adresse fausse, port faux, mot de passe refusé, serveur non autorisé par le nœud : le changement est refusé avec la raison, sans toucher à Miningcore ni aux mineurs.
- Ensuite : même séquence que pour les cases à cocher (écriture, redémarrage, contrôle, retour arrière automatique). En cas d'échec, l'accès précédent est rétabli dans `nodes.json`.
- **Connexion chiffrée** : depuis le 08/12/2026 le service a un client TLS et interroge aussi le nœud à l'avance dans ce cas. Le certificat est vérifié avec les autorités de certification du serveur, comme le fait Miningcore.

Essais sur le laboratoire, à travers nginx :

| Essai | Résultat |
| --- | --- |
| Mauvais port, mauvais mot de passe, port qui n'est pas un port RPC | Refusé en moins d'une seconde, Miningcore non redémarré, rien d'enregistré |
| Saisie invalide, monnaie inconnue, formulaire sans jeton, visiteur non connecté | Refusé |
| Accès valide par une autre adresse, 20 mineurs connectés | Appliqué en 64 s ; les deux pools Bitcoin pointent vers la nouvelle adresse ; 8 parts acceptées ensuite |
| Chiffrement demandé sur un nœud qui n'en a pas ; certificat non reconnu ; nom absent du certificat | Refusé avant tout redémarrage, avec la raison |
| Accès chiffré avec un certificat reconnu | Appliqué en 5,7 s ; un bloc miné ensuite à travers cet accès |
| Décocher puis recocher Dogecoin après un changement d'accès | L'accès saisi est conservé |
| Même saisie une seconde fois | « Aucun changement », pas de redémarrage |

Non couvert : les monnaies à service de portefeuille séparé.

## Durée réelle d'un redémarrage

Mesuré le 08/12/2026 : le port de minage rouvre en **5,9 s sans mineur connecté, mais en 64 s avec 50 mineurs connectés**. Le fork réserve ses ports de façon exclusive et doit attendre que le système libère les anciennes connexions ; c'est voulu et documenté par lui (`docs/configuration.md`, « Stratum listener reservation »), sans réglage pour le raccourcir. Tout changement appliqué depuis cette page (case à cocher ou accès à un nœud) coupe donc le minage **environ une minute** en conditions réelles. Les 7 à 8 secondes indiquées dans `Specification_activation_monnaies.md` avaient été mesurées sans mineur.

Conséquence corrigée dans le service : le contrôle après redémarrage attendait 60 s au plus et aurait annulé à tort chaque changement ; il attend maintenant 150 s.

Mesures complémentaires du même jour, pendant les essais d'ajout de monnaie : **la durée varie d'un essai à l'autre.** Avec un mineur connecté : 7,2 et 7,4 s. Avec 20 mineurs connectés : une fois plus de 60 s (un contrôle réglé à 30 s pour un autre essai a alors annulé le changement à tort, ce qui confirme l'utilité des 150 s), une fois 5,8 s. La raison de cet écart n'a pas été établie. Les pages annoncent donc « de quelques secondes à une minute environ ».

## Compilation

```bash
cargo test                # 36 tests
cargo build --release     # binaire : target/release/xtrapool-admin
```

Compilé et testé avec Rust 1.97. Dépendances directes : `argon2`, `axum`, `libc`, `rustls-native-certs`, `serde`, `serde_json`, `subtle`, `tokio`, `tokio-postgres`, `tokio-rustls`. La bibliothèque de chiffrement de TLS (`aws-lc-rs`) se compile en C : un compilateur C est nécessaire (le script d'installation l'installe).

## Réglages

Créer le mot de passe (12 caractères au minimum), puis le fichier de réglages à partir de `admin.example.json` :

```bash
printf '%s\n' 'votre mot de passe' | ./xtrapool-admin hash-password
./xtrapool-admin serve /chemin/vers/admin.json
```

| Clé | Rôle |
| --- | --- |
| `listen` | Adresse d'écoute. À laisser sur `127.0.0.1`, derrière un proxy HTTPS. |
| `password_hash` | Hachage Argon2id produit par `hash-password`. |
| `cookie_secure` | `true` derrière HTTPS : le cookie de session ne circule jamais en clair. |
| `miningcore_base_config` | Configuration Miningcore de référence. Son tableau `pools` peut être vide : les monnaies s'ajoutent alors depuis la page. |
| `miningcore_config` | Fichier lu par Miningcore, écrit par ce service. |
| `restart_command` | Programme et arguments qui redémarrent Miningcore. |
| `miningcore_api` | API publique locale de Miningcore, de la forme `http://hôte:port`. |
| `health_timeout_secs` | Durée maximale du contrôle après redémarrage (150 par défaut : après un redémarrage avec des mineurs connectés, Miningcore met environ une minute à rouvrir ses ports de minage). |
| `nodes_file` | Fichier où sont gardés les accès aux nœuds saisis dans la page (facultatif ; par défaut `nodes.json` à côté de `state_file`). Contient des mots de passe RPC. |
| `pools_file` | Fichier où sont gardées les pools des monnaies ajoutées depuis la page (facultatif ; par défaut `pools.json` à côté de `state_file`). Contient des mots de passe RPC. |
| `coins_file` | Liste des monnaies connues de Miningcore (facultatif ; par défaut `/opt/miningcore/coins.json`). |
| `state_file` | Fichier d'état du service. |
| `site_file` | Fichier public pour le site. |
| `coin_labels` | Noms affichés des monnaies (facultatif). |
| `default_pool_name` | Nom utilisé tant qu'aucun état n'est enregistré (`XtraPool` par défaut). |
| `stratum_host` | Nom d'hôte public auquel les mineurs se connectent, affiché par le site (facultatif). |
| `database` | Compte PostgreSQL propre au service (facultatif) : `host`, `port`, `user`, `password`, `database`. Absent, le service reprend le compte présent dans la configuration de Miningcore. |

La page est servie sous `/admin/`.

## Sécurité

Vérifié en test :

- Sans session : redirection vers la connexion. Cookie inventé : idem.
- Formulaire sans jeton ou avec un faux jeton : refus (403).
- 5 échecs de connexion en 5 minutes : connexion bloquée (429), même avec le bon mot de passe.
- Déconnexion : l'ancien cookie ne donne plus accès.
- Deux applications simultanées : la seconde est refusée (409).
- Nom de pool contenant du HTML : refusé. Tout texte affiché est échappé.
- En-têtes : `Cache-Control: no-store`, `X-Frame-Options: DENY`, `Content-Security-Policy` sans script.

Par construction :

- La commande de redémarrage vient uniquement du fichier de réglages ; rien de ce que saisit l'administrateur n'y entre.
- Le service n'utilise ni le jeton d'administration de Miningcore ni son API d'administration.
- Les requêtes sur la base sont des lectures (`SELECT`) sur les tables `blocks` et `balances`.
- Le mot de passe n'est stocké que haché (Argon2id).

À l'installation (détail et commandes dans `installation/README.md`) :

- Proxy HTTPS avec accès restreint par adresse : configuration nginx fournie et testée. Le blocage après 5 échecs peut être déclenché par quiconque atteint la page, d'où la restriction.
- Compte système dédié `xtrapool-admin` : testé en laboratoire. Le service n'écrit que dans trois dossiers ; il ne peut modifier ni la configuration de référence, ni les fichiers du site.
- Compte PostgreSQL en lecture seule (`database`) : script fourni et testé. Ce compte ne lit que `blocks` et `balances` et ne peut rien écrire.

## Limites connues

- Redémarrage de Miningcore par `systemctl` : constaté une fois sur le premier serveur réel (Ubuntu 26.04.1, 08/12/2026), à l'ajout de Bitcoin depuis la page, après installation de polkit (4,3 s, d'après la page de résultat envoyée par Olivier). Dans le laboratoire, la commande de redémarrage est un script (pas de systemd). Détail : `installation/README.md`, point 8 bis.
- Quand la commande de redémarrage échoue, la page affiche son message (par exemple `Failed to restart miningcore.service: Access denied`).
- Sessions en mémoire : redémarrer le service déconnecte l'administrateur.
- Un seul compte administrateur.
- Ajout de monnaie : famille « bitcoin » seulement, minage séparé seulement. Le minage fusionné et les autres familles (Cryptonote, Ethereum…) se déclarent encore dans la configuration de référence, à la main.
- Ajout de monnaie essayé avec Bitcoin, Litecoin et Dogecoin sur regtest ; les 146 autres monnaies de la liste ne l'ont pas été. Les adresses au format « cashaddr » de Bitcoin Cash ne sont pas prises en charge par le formulaire.
- Pas d'écran de modification d'une monnaie ajoutée, et pas de contrôle que le nœud est celui de la monnaie choisie (voir plus haut).
- Sous systemd, le service doit pouvoir lire les autorités de certification du système et `coins.json` : l'unité fournie ne l'empêche pas, mais ce n'a pas été essayé (pas de systemd sur le laboratoire).
- Les commentaires de `config.base.json` ne sont pas recopiés dans `config.json`.
- Un solde inférieur au paiement minimum ne bloque pas l'extinction d'une monnaie ; il est signalé comme « reliquat » sur la page. Ce reliquat reste dû aux mineurs concernés.
- Les pages ont été vues dans un navigateur (captures du 08/12/2026), mais pilotées en test par requêtes HTTP, pas par des clics.
- Les dépendances n'ont pas été passées à un outil d'audit (`cargo audit`).

## Mesures (laboratoire)

| Mesure | Valeur |
| --- | --- |
| Taille du binaire | 3,4 Mo (1,5 Mo avant l'ajout du client TLS) |
| Mémoire après connexions, ajouts et retraits de monnaies | 4,6 Mo (PSS) ; 1,6 à 2,2 Mo avant l'ajout du client TLS |
| Vérification d'un mot de passe | environ 50 ms |
| Application avec redémarrage de Miningcore | 5 à 8 s le plus souvent ; plus de 60 s constatés deux fois avec 20 à 50 mineurs connectés |
| Application suivie d'un retour arrière | 46 s, avec un contrôle réglé à 40 s |

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `src/rules.rs` | Règles pures : états des monnaies → configuration Miningcore. Tests unitaires. |
| `src/ops.rs` | Fichiers, lectures en base, redémarrage, contrôle, retour arrière. |
| `src/nodes.rs` | Accès aux nœuds : fichier `nodes.json`, contrôle de la saisie, interrogation du nœud (avec ou sans TLS), forme des adresses. Tests unitaires. |
| `src/coins.rs` | Monnaies ajoutées depuis la page : fichier `pools.json`, contrôle du formulaire, construction des pools. Tests unitaires. |
| `src/main.rs` | Serveur web, sessions, pages. |
| `admin.example.json` | Modèle de réglages. |
| `lab/` | Scripts utilisés pour le test sur le laboratoire. |
