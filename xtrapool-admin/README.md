# xtrapool-admin

Service d'administration de la pool, en Rust. Une page protégée par mot de passe pour :

- cocher ou décocher une monnaie (elle disparaît du site et son minage s'arrête) ;
- changer le nom de la pool ;
- régler l'accès au nœud de chaque monnaie (adresse, port, identifiants, chiffrement).

Il ne parle jamais aux mineurs et n'envoie aucun ordre aux portefeuilles : sa seule demande à un nœud est une question de lecture (`getblockchaininfo`), pour vérifier un accès avant de l'appliquer. Il modifie le fichier de configuration de Miningcore, redémarre Miningcore, vérifie le résultat et revient en arrière si la vérification échoue.

État : version 0.1.0, testée les 07 et 08/12/2026 sur le laboratoire regtest (Miningcore fork NINJAK1DD v0.4.0-rc.3). **Pas encore installée sur un vrai serveur.**

Le site public (`site-public/`) lit le fichier `site.json` produit ici : la chaîne complète administration → `site.json` → site a été vérifiée dans un navigateur le 08/12/2026.

## Fonctionnement

```
config.base.json   fichier tenu par l'exploitant, toutes les monnaies activées
        │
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
- Au moins une monnaie doit rester cochée.

## Séquence d'application

1. Génération de la nouvelle configuration. Si elle est identique au fichier en place (changement de nom seul), rien n'est redémarré.
2. Sinon : copie du fichier en place vers `config.json.previous`, écriture du nouveau, lancement de la commande de redémarrage.
3. Contrôle, pendant `health_timeout_secs` au plus : l'API de Miningcore sert exactement les pools attendues et chaque port de minage attendu accepte une connexion.
4. En cas d'échec : remise en place du fichier précédent, nouveau redémarrage, nouveau contrôle. L'état enregistré n'est pas modifié.

## Accès aux nœuds des monnaies

Page « Accès aux nœuds » (`/admin/nodes`), ajoutée le 08/12/2026 : pour chaque monnaie, adresse du nœud, port RPC, identifiant, mot de passe, connexion chiffrée ou non, et annonce des blocs par ZMQ. Plus besoin de modifier un fichier pour pointer une monnaie vers un nœud du réseau local ou d'Internet.

- Le réglage vaut pour toutes les pools de la monnaie. Pour Bitcoin, Litecoin et Dogecoin, le portefeuille est celui du nœud : il suit le même réglage.
- La configuration de référence n'est pas modifiée. Les accès saisis sont gardés dans `nodes.json` (dossier d'état du service, lisible par lui seul) et appliqués par-dessus à chaque génération.
- Le mot de passe enregistré n'est jamais renvoyé dans la page. Champ laissé vide = mot de passe inchangé.
- **Avant tout redémarrage, le service interroge lui-même le nœud.** Adresse fausse, port faux, mot de passe refusé, serveur non autorisé par le nœud : le changement est refusé avec la raison, sans toucher à Miningcore ni aux mineurs.
- Ensuite : même séquence que pour les cases à cocher (écriture, redémarrage, contrôle, retour arrière automatique). En cas d'échec, l'accès précédent est rétabli dans `nodes.json`.
- **Connexion chiffrée** : le service n'a pas de client TLS, il ne peut donc pas interroger le nœud à l'avance. Une erreur n'est détectée qu'après le redémarrage, par le contrôle ; le retour arrière a alors coûté 157 s de coupure sur le laboratoire.

Essais sur le laboratoire, à travers nginx :

| Essai | Résultat |
| --- | --- |
| Mauvais port, mauvais mot de passe, port qui n'est pas un port RPC | Refusé en moins d'une seconde, Miningcore non redémarré, rien d'enregistré |
| Saisie invalide, monnaie inconnue, formulaire sans jeton, visiteur non connecté | Refusé |
| Accès valide par une autre adresse, 20 mineurs connectés | Appliqué en 64 s ; les deux pools Bitcoin pointent vers la nouvelle adresse ; 8 parts acceptées ensuite |
| Chiffrement demandé sur un nœud qui n'en a pas | Retour arrière automatique, accès précédent rétabli, minage de nouveau ouvert |
| Décocher puis recocher Dogecoin après un changement d'accès | L'accès saisi est conservé |
| Même saisie une seconde fois | « Aucun changement », pas de redémarrage |

Non couvert : la création d'une monnaie entièrement nouvelle depuis la page (ses pools, ports, adresse et mode de paiement restent dans la configuration de référence), et les monnaies à service de portefeuille séparé.

## Durée réelle d'un redémarrage

Mesuré le 08/12/2026 : le port de minage rouvre en **5,9 s sans mineur connecté, mais en 64 s avec 50 mineurs connectés**. Le fork réserve ses ports de façon exclusive et doit attendre que le système libère les anciennes connexions ; c'est voulu et documenté par lui (`docs/configuration.md`, « Stratum listener reservation »), sans réglage pour le raccourcir. Tout changement appliqué depuis cette page (case à cocher ou accès à un nœud) coupe donc le minage **environ une minute** en conditions réelles. Les 7 à 8 secondes indiquées dans `Specification_activation_monnaies.md` avaient été mesurées sans mineur.

Conséquence corrigée dans le service : le contrôle après redémarrage attendait 60 s au plus et aurait annulé à tort chaque changement ; il attend maintenant 150 s.

## Compilation

```bash
cargo test                # 27 tests
cargo build --release     # binaire : target/release/xtrapool-admin
```

Compilé et testé avec Rust 1.97. Dépendances directes : `argon2`, `axum`, `libc`, `serde`, `serde_json`, `subtle`, `tokio`, `tokio-postgres`.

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
| `miningcore_base_config` | Configuration Miningcore de référence, toutes monnaies activées. |
| `miningcore_config` | Fichier lu par Miningcore, écrit par ce service. |
| `restart_command` | Programme et arguments qui redémarrent Miningcore. |
| `miningcore_api` | API publique locale de Miningcore, de la forme `http://hôte:port`. |
| `health_timeout_secs` | Durée maximale du contrôle après redémarrage (150 par défaut : après un redémarrage avec des mineurs connectés, Miningcore met environ une minute à rouvrir ses ports de minage). |
| `nodes_file` | Fichier où sont gardés les accès aux nœuds saisis dans la page (facultatif ; par défaut `nodes.json` à côté de `state_file`). Contient des mots de passe RPC. |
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

- Jamais lancé avec `systemctl` : dans le laboratoire, la commande de redémarrage est un script. L'unité systemd et la règle polkit fournies dans `installation/` n'ont pas pu être essayées (le laboratoire n'a pas systemd) ; seules leur syntaxe et la logique de la règle ont été vérifiées.
- Sessions en mémoire : redémarrer le service déconnecte l'administrateur.
- Un seul compte administrateur.
- Les commentaires de `config.base.json` ne sont pas recopiés dans `config.json`.
- Un solde inférieur au paiement minimum ne bloque pas l'extinction d'une monnaie ; il est signalé comme « reliquat » sur la page. Ce reliquat reste dû aux mineurs concernés.
- Les pages ont été vues dans un navigateur (captures du 08/12/2026), mais pilotées en test par requêtes HTTP, pas par des clics.
- Les dépendances n'ont pas été passées à un outil d'audit (`cargo audit`).

## Mesures (laboratoire)

| Mesure | Valeur |
| --- | --- |
| Taille du binaire | 1,5 Mo |
| Mémoire au démarrage | 1,6 Mo (PSS) |
| Mémoire après connexions et applications | 1,6 à 2,2 Mo (PSS) |
| Vérification d'un mot de passe | environ 50 ms |
| Application avec redémarrage de Miningcore | 5,7 à 7,0 s sans mineur connecté ; 64 s avec des mineurs connectés |
| Application suivie d'un retour arrière | 46 s, avec un contrôle réglé à 40 s |

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `src/rules.rs` | Règles pures : états des monnaies → configuration Miningcore. Tests unitaires. |
| `src/ops.rs` | Fichiers, lectures en base, redémarrage, contrôle, retour arrière. |
| `src/nodes.rs` | Accès aux nœuds : fichier `nodes.json`, contrôle de la saisie, interrogation du nœud. Tests unitaires. |
| `src/main.rs` | Serveur web, sessions, pages. |
| `admin.example.json` | Modèle de réglages. |
| `lab/` | Scripts utilisés pour le test sur le laboratoire. |
