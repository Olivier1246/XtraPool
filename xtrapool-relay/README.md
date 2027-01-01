# xtrapool-relay : les ports des mineurs d'une pool qui tourne sur une autre machine

État au 24/12/2026. Écrit pour Canary (`installation/canary/`), dont la pool tourne chez l'exploitant, à côté de son nœud et de son portefeuille : la clé n'est jamais sur le serveur de la pool. Les mineurs de Canary parlent en TCP simple, pas en HTTP ; nginx ne les relaierait que par son proxy `stream`, que `nginx/xtrapool.conf` écarte volontairement. Ce programme tient donc les ports des mineurs sur le serveur et porte chaque connexion, octet pour octet, jusqu'à la pool, par le tunnel.

**Il ne lit rien** de ce que le mineur et la pool se disent, ne détient aucun secret et n'écrit aucun fichier.

## Ce qu'il fait

| Sujet | Détail |
| --- | --- |
| Routes | `--route ÉCOUTE=POOL[,proxy]`, une par port de mineurs |
| Limite par adresse | Connexions ouvertes en même temps depuis une adresse : 64 (`--max-per-address`). Une adresse IPv6 compte par bloc /64 |
| Nouvelles connexions | 120 par minute et par adresse (`--new-per-minute`) ; une tentative refusée compte aussi |
| Total | 2 000 connexions ouvertes (`--max-connections`), le plafond de la pool Canary |
| Silence | Une connexion sans un octet dans un sens ou l'autre pendant 600 s est fermée (`--idle`) |
| Pool injoignable | Le mineur est fermé tout de suite ; il se reconnecte seul. 5 s pour joindre la pool (`--connect-timeout`) |
| Vraie adresse du mineur | Avec `,proxy`, la première ligne envoyée à la pool est `PROXY TCP4 mineur relais port port` : le journal de la pool nomme le mineur. La pool doit l'attendre (`install-pool.sh --proxy-protocol`) |
| Journal | Une ligne par sujet et par minute au plus (refus, pool injoignable), un point toutes les dix minutes s'il a changé |

Pourquoi ici : la passerelle du réseau local remplace l'adresse des mineurs par la sienne. Seul le serveur de la pool voit les vraies adresses ; c'est donc lui qui compte.

Ce n'est pas le PROXY protocol de nginx (écarté lui aussi) : seulement cette ligne de texte, écrite par ce programme et lue par `xtrapool-canary`. La pool la croit sur parole : ses ports ne doivent être joignables que par la passerelle (`install-pool.sh` le règle quand `ufw` est actif).

## Installation

`installation/install.sh --canary-upstream IP` le compile, l'installe (`/usr/local/bin/xtrapool-relay`, compte `xtrapool-relay`) et écrit ses options dans `/etc/xtrapool/canary.env` ; l'unité est `xtrapool-relay-canary.service`. Les ports et l'usage de la ligne PROXY sont ceux que la pool annonce elle-même : rien n'est saisi deux fois.

`xtrapool-relay --check --route …` relit les options et s'arrête.

## Essais (24/12/2026, laboratoire)

| Essai | Résultat |
| --- | --- |
| Tests du programme : limites (par adresse, par minute, total, oubli des adresses parties), options, ligne PROXY, puis sur de vraies connexions locales (aller-retour, limite, cadence, silence, pool absente) | 10 sur 10 |
| Mineur officiel `canary pool-mine` → relais → pool, chaîne privée, PPLNS et solo, sans puis avec la ligne PROXY | Parts et blocs comme en direct ; aucun orphelin |
| Pool qui attend la ligne PROXY, jointe sans elle | Connexion fermée sans réponse |
| Troisième connexion avec `--max-per-address 2` | Refusée ; les deux premières continuent |
| La pool sur « une autre machine » (espace réseau séparé, `outils-labo/canary_lab_up.sh`) | Jointe par son adresse, comme par le tunnel |

**Non essayé** : le service sous systemd (unité contrôlée par `systemd-analyze verify` seulement), IPv6 (le laboratoire n'en a pas), plus de deux mineurs, des milliers de connexions, le tunnel et la passerelle réels, le serveur d'Olivier.

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `src/main.rs` | Options, écoute, relais, journal |
| `src/limits.rs` | Qui peut ouvrir une connexion de plus |
| `src/tests.rs` | Les essais ci-dessus |
| `../installation/systemd/xtrapool-relay-canary.service` | L'unité, pour Canary |
| `../installation/systemd/xtrapool-relay-shear.service` | L'unité, pour Shear (26/12/2026) : une route, sans `,proxy`, et `--new-per-minute` relevé (`installation/README.md`, « Shear ») |
| `../installation/systemd/xtrapool-relay-nostra.service` | L'unité, pour Nostra (28/12/2026) : deux routes, `,proxy` si la pool l'attend. Les mineurs y parlent HTTP et tiennent trois connexions par machine : `--max-per-address` 192 et `--new-per-minute` 384 par défaut (`installation/README.md`, « Nostra »). Le programme n'a pas changé |
| `../installation/systemd/xtrapool-relay-imoney.service` | L'unité, pour Internet Money (01/01/2027) : deux routes, sans `,proxy` (la pool est le programme du projet) |
