# XtraPool

Pool de minage de cryptomonnaies, multi-monnaies, en minage solo et partagé (PPLNS).

Le moteur est [Miningcore](https://github.com/NINJAK1DD/miningcore), fork NINJAK1DD, ligne v0.4.0 ; il n'est pas copié dans ce dépôt. Ce dépôt contient ce qui a été écrit autour de lui : le service d'administration, le site public, les fichiers d'installation, les outils et les rapports de test.

## État du projet

**En cours de mise au point. Rien n'est en production.**

- Les essais ont été faits sur un laboratoire privé (chaînes de test « regtest » de Bitcoin, Litecoin et Dogecoin), jamais avec de l'argent réel.
- Une première installation sur un serveur réel du réseau local a été faite le 08/12/2026 : Bitcoin y est ajouté, Monero y a été ajouté le 09/12/2026 et un mineur y a eu ses parts acceptées ; ni bloc ni paiement à ce jour (voir `installation/README.md`, point 8 bis, et `xtrapool-admin/README.md`, section Monero).
- Chaque document indique ce qui a été vérifié et ce qui ne l'a pas été.
- Le volet légal (garde des fonds des mineurs en mode partagé) n'est pas traité : voir le point 9 bis du dossier de cadrage avant toute ouverture au public.
- Les mots de passe présents dans les dossiers de test sont des valeurs de laboratoire, sans usage ailleurs.

## Contenu

| Dossier ou fichier | Contenu |
| --- | --- |
| [`Cadrage_Pool_de_minage.md`](Cadrage_Pool_de_minage.md) | Besoin, projets existants examinés, choix, architecture, risques |
| [`xtrapool-admin/`](xtrapool-admin/) | Service d'administration en Rust : ajouter ou retirer une monnaie, l'activer ou la désactiver, nom de la pool, accès aux nœuds |
| [`xtrapool-api/`](xtrapool-api/) | API publique en lecture seule : toutes les monnaies dans un seul format (`/api/v1/`), pour les sites de suivi de pools et les outils des mineurs |
| [`site-public/`](site-public/) | Site public : trois fichiers statiques, sans dépendance |
| [`installation/`](installation/) | Script d'installation (`install.sh`), guide, configuration nginx, unité systemd, règle polkit, compte PostgreSQL en lecture seule |
| [`Specification_activation_monnaies.md`](Specification_activation_monnaies.md) | Comment une monnaie s'active et se désactive, règles constatées |
| [`installation/Installer_Zecnero.md`](installation/Installer_Zecnero.md) | Zecnero de bout en bout : nœud et portefeuille dans leur conteneur, passerelle, VPS, page d'administration, contrôles avec un mineur |
| [`installation/Ajouter_une_monnaie.md`](installation/Ajouter_une_monnaie.md) | Ajouter une monnaie depuis la page d'administration ; réglages du nœud et du portefeuille, nœud local ou distant |
| [`installation/Choix_proxy_securite.md`](installation/Choix_proxy_securite.md) | Comparaison des proxys HTTPS sous l'angle sécurité |
| [`test-regtest/`](test-regtest/), [`test-multi-monnaies/`](test-multi-monnaies/) | Rapports et fichiers des tests de minage et de paiement |
| [`tests-pannes-charge/`](tests-pannes-charge/) | Rapport des tests de panne et de charge |
| [`outils-labo/`](outils-labo/) | Scripts du laboratoire : mineur de test, charge, relance, contrôles du site |

## Architecture

```
Internet ── 443 ──> nginx ──┬─ site public (fichiers statiques)
                            ├─ /api/   -> API publique de Miningcore (lecture seule, limitée)
                            └─ /admin/ -> xtrapool-admin (adresses autorisées, mot de passe)

Mineurs ── ports de minage ──> Miningcore ──┬─ PostgreSQL
                                            └─ nœud de chaque monnaie
```

## Installer

Sur un serveur Ubuntu, depuis une copie du dépôt :

```bash
sudo installation/install.sh --host pool.lan --self-signed --admin-allow 192.168.1.0/24
```

Le script installe les prérequis (nginx, PostgreSQL, .NET, Rust), compile Miningcore et le service d'administration, crée la base et met le site en place. Il n'installe pas les nœuds des monnaies. Détail, options et limites : [`installation/README.md`](installation/README.md).

Pour mettre à jour une pool installée : `git pull`, puis `sudo installation/install.sh` sans option (Miningcore et les mineurs ne sont pas touchés).

Ensuite, tout se fait dans la page d'administration, sans fichier à modifier : « Ajouter une monnaie » (accès au nœud, adresses, frais, ports de minage en solo et en PPLNS). Miningcore démarre à l'ajout de la première monnaie. Une monnaie absente de la liste de Miningcore mais dérivée d'une monnaie de cette liste se déclare d'abord dans « Définir une monnaie ». Les difficultés d'une monnaie ajoutée se modifient dans « Difficultés ».

## Compiler le service d'administration

```bash
cd xtrapool-admin
cargo test
cargo build --release
```

## Points à connaître avant d'installer

- Appliquer un changement depuis l'administration redémarre Miningcore : de quelques secondes à une minute environ de coupure pour les mineurs.
- L'ajout d'une monnaie depuis la page couvre les familles « bitcoin », « progpow », « equihash » (Zcash ; essai partiel, sans part ni bloc), « cryptonote » (Monero), « kaspa » et, avec la version `xtrapool-4` de Miningcore, « zecnero » de Miningcore en minage séparé ; le minage fusionné et les autres familles se déclarent encore à la main.
- Miningcore s'arrête de lui-même quand un paiement a un résultat qu'il ne peut pas établir, et ne redémarre qu'après une procédure faite dans un terminal (constaté une fois sur le laboratoire, avec Kaspa : `xtrapool-admin/README.md`, section « Kaspa et sa famille »).
- Après une coupure de PostgreSQL ou un arrêt brutal, Miningcore ne repart pas seul : reprise manuelle décrite dans le rapport des tests de panne.
- L'API publique ne doit pas être exposée sans le proxy fourni : sans lui, elle peut épuiser les connexions de la base.

## Licence

Aucune licence n'est encore choisie pour ce dépôt.
