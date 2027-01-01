# xtrapool-admin

Service d'administration de la pool, en Rust. Une page protégée par mot de passe pour :

- ajouter une monnaie (ses pools solo et PPLNS, son nœud, ses adresses, ses frais), ou en retirer une ;
- définir une monnaie absente de la liste de Miningcore, d'après une monnaie de cette liste ;
- cocher ou décocher une monnaie (elle disparaît du site et son minage s'arrête) ;
- changer le nom de la pool, et l'adresse de connexion que le site donne aux mineurs ;
- régler l'accès au nœud de chaque monnaie (adresse, port, identifiants, chiffrement) ;
- régler une monnaie ajoutée sans la retirer : frais, paiements minimums, ports de minage, difficultés, ports de minage chiffrés (TLS) ;
- suivre la pool en direct (mineurs, puissance, blocs, soldes des portefeuilles, alertes) ;
- suspendre ou reprendre les paiements, redémarrer Miningcore, lire la fin de son journal.

Aucune de ces opérations ne demande de modifier un fichier.

Il ne parle jamais aux mineurs et n'envoie aucun ordre aux portefeuilles : ses seules demandes à un nœud ou à un portefeuille sont des questions de lecture, dont depuis le 17/12/2026 le solde de chaque portefeuille (`getblockchaininfo`, `getnetworkinfo`, `validateaddress`, `getaddressinfo` ; pour la famille Monero `get_info` au nœud, `get_address` et `validate_address` au service de portefeuille ; pour la famille Kaspa `GetInfo`, `GetCurrentNetwork` et `GetConnectedPeerInfo` au nœud, `ShowAddresses` et `GetVersion` au service de portefeuille), pour vérifier un accès et des adresses avant de les appliquer. Une seule demande n'est pas une lecture : pour la famille Kaspa, le mot de passe du portefeuille est vérifié par une demande de signature qui ne porte aucune transaction (voir la section Kaspa) ; rien n'est signé ni envoyé. Il modifie le fichier de configuration de Miningcore, redémarre Miningcore, vérifie le résultat et revient en arrière si la vérification échoue.

État : version 0.1.0, testée les 07 et 08/12/2026 sur le laboratoire regtest (Miningcore fork NINJAK1DD v0.4.0-rc.3). Installée le 08/12/2026 sur un premier serveur réel (Ubuntu 26.04.1, réseau local) : Bitcoin y a été ajouté depuis la page et Miningcore redémarré par le service ; Monero y a été ajouté le 09/12/2026 et un premier mineur Monero y a eu ses parts acceptées (section Monero). Détail : `installation/README.md`, point 8 bis. La page « Définir une monnaie » a été ajoutée et essayée sur le laboratoire le 09/12/2026, avec la copie de Miningcore de la pool (`xtrapool-1`). La page « Difficultés » a été ajoutée le même jour, après le premier essai d'un vrai mineur sur ce serveur ; elle a été essayée sur un banc sans Miningcore, puis utilisée par Olivier sur ce serveur (voir sa section). La famille Kaspa a été ajoutée le 09/12/2026 et essayée sur le laboratoire avec les programmes officiels de Kaspa, sur une chaîne privée.

Le site public (`site-public/`) lit le fichier `site.json` produit ici : la chaîne complète administration → `site.json` → site a été vérifiée dans un navigateur le 08/12/2026.

## Fonctionnement

```
config.base.json   configuration de référence : réglages généraux de Miningcore et,
        │          s'il y en a, pools écrites à la main. Jamais modifiée par ce service.
        │  + pools.json   pools des monnaies ajoutées depuis la page
        │  + nodes.json   accès aux nœuds saisis depuis la page
        ▼  règles (src/rules.rs) + état de chaque monnaie
config.json        fichier réellement utilisé par Miningcore, généré par ce service
coins.custom.json  monnaies définies depuis la page, au format de Miningcore ; à côté de
                   config.json, qui ne le nomme que si une pool mine l'une d'elles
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

## Nouvelle présentation, tableau de bord, réglages d'une monnaie, Miningcore et paiements (17/12/2026)

Ajouté à la demande d'Olivier, d'après une maquette qu'il a validée. Ses choix : le style sombre du site public ; un tableau de bord en direct ; la suspension et la reprise des paiements depuis la page ; les frais, les paiements minimums et les ports modifiables sans retirer la monnaie ; l'état et le journal de Miningcore ; un bouton pour redémarrer Miningcore.

### Présentation

- Un seul thème, sombre, aux couleurs du site. Un menu à gauche sur toutes les pages : Tableau de bord, Monnaies, Paiements, Accès aux nœuds, Miningcore, Réglages de la pool.
- **Toujours aucun script** : les pages restent des formulaires, et la politique de sécurité de contenu interdit tout script. Le tableau de bord se relit seul toutes les 30 secondes (une instruction de la page elle-même, `meta refresh`).
- Le nom de la pool et l'adresse de connexion des mineurs sont passés du tableau de bord à la page « Réglages de la pool ». Les pages « Ajouter », « Retirer », « Définir une monnaie » et « Accès aux nœuds » gardent leur contenu.
- L'ancienne page « Difficultés et ports chiffrés » est remplacée par une page de réglages par monnaie ; son adresse renvoie à « Monnaies ». Un formulaire de l'ancienne page resté ouvert est encore accepté.

### Tableau de bord

| Zone | Contenu | D'où vient la valeur |
| --- | --- | --- |
| Miningcore | Actif ou non, version de la copie, nombre de pools servies | API locale de Miningcore, note laissée par le script d'installation |
| Paiements | En marche ou suspendus | Contrôle des paiements, dans la base |
| Mineurs connectés | Somme sur toutes les pools | API de Miningcore |
| Blocs en attente | Blocs trouvés qui attendent leurs confirmations | Base (`blocks`) |
| Monnaies | Par monnaie : case « active », pairs du nœud et hauteur, mineurs, puissance, dû aux mineurs, ports chiffrés, lien « Régler » | API de Miningcore, base (`balances`), fichiers du service |
| Derniers blocs | Les 8 derniers, toutes pools confondues | Base (`blocks`) |
| Portefeuilles de la pool | Ce que chaque portefeuille peut dépenser, à côté de ce qui est dû | Question de lecture au portefeuille de chaque monnaie |

- **Les pairs et la hauteur sont ceux que Miningcore annonce** pour le nœud : le service ne pose pas de question de plus au nœud pour cela.
- **Solde des portefeuilles** : une question de lecture par monnaie dont une pool détient les récompenses, toutes posées en même temps, 4 secondes au plus chacune. Rien n'est signé ni envoyé.

| Famille | Question | Valeur affichée |
| --- | --- | --- |
| Bitcoin, progpow, equihash | `getbalance` au nœud | Solde du portefeuille du nœud. Pour la famille equihash, c'est le solde transparent : l'adresse protégée n'est pas interrogée |
| Monero | `get_balance` au service de portefeuille | `unlocked_balance`, divisé par l'unité de la monnaie lue dans `coins.json` |
| Kaspa | `GetBalance` au service de portefeuille | `available` (ce qui attend des confirmations n'est pas compté) |
| Zecnero | `balance` au service de portefeuille | `spendable_now` |

- **Alertes**, en tête de page : Miningcore ne répond pas ; configuration différente de l'état enregistré ; paiements suspendus ; lot de paiements non clos ; base illisible ; pool non servie ; nœud sans pair (un seul pair pour la famille Monero, dont les paiements en demandent deux) ; portefeuille illisible ; portefeuille qui ne couvre pas ce qui est dû.
- **Relecture automatique et cases à cocher** : une page relue perd une case cochée ou décochée qui n'a pas encore été envoyée. Le lien « arrêter », en haut de page, suspend la relecture ; à utiliser avant de cocher ou décocher une monnaie.

### Réglages d'une monnaie

Page « Monnaies », puis « Régler » (`/admin/coins/edit?coin=…`), pour une monnaie ajoutée depuis la page. Tout se règle sans retirer la monnaie :

| Réglage | Contrôle avant tout redémarrage |
| --- | --- |
| Frais de la pool, en % | De 0 à moins de 100 |
| Adresse des frais | Forme de l'adresse, puis question au nœud (et au portefeuille pour Zecnero), comme à l'ajout. Posée seulement quand l'adresse change |
| Paiement minimum, par pool | Nombre positif. Pour la famille Monero, le minimum des adresses à identifiant de paiement suit |
| Port de minage, par pool | De 1024 à 65535 ; pas le port d'une autre pool, ni deux fois le même ; pas un port déjà pris par un autre programme du serveur |
| Difficultés, confirmations, ports chiffrés | Comme avant (sections plus bas) |

- Les frais s'écrivent sur toutes les pools de la monnaie. Une monnaie dont les frais ont été écrits à la main avec plusieurs destinataires, ou différents d'une pool à l'autre, garde ses frais : la page le dit et ne les propose pas.
- **Changer un port coupe les mineurs réglés sur l'ancien** : il n'y a pas de redirection. Le nouveau port est à ouvrir dans le pare-feu du serveur. Un port chiffré suit son port (numéro plus 20000).
- Les frais changés valent pour les blocs crédités ensuite (lu dans le fonctionnement de Miningcore, non constaté sur un bloc).
- « Vérifier et appliquer » redémarre Miningcore, comme pour les difficultés ; en cas d'échec, les réglages précédents sont rétablis. Saisie identique : « Aucun changement », rien n'est redémarré.

### Miningcore et paiements

Page « Miningcore » (`/admin/miningcore`).

**Service.** Version de la copie, pools servies sur pools attendues, ports de minage ouverts sur ports attendus. Quand Miningcore est redémarré par `systemctl` (réglage `restart_command`), la page demande aussi à systemd l'état de l'unité, l'heure de démarrage et la mémoire (`systemctl show`, une lecture).

**Redémarrer Miningcore.** Un bouton, avec une case de confirmation. La configuration n'est pas modifiée ; le service attend ensuite que Miningcore serve ce qui est attendu, 150 s au plus. Les mineurs sont déconnectés.

**Paiements aux mineurs.** État (en marche ou suspendus), motif et date du dernier changement, révision. Un bouton suspend ou reprend les paiements de toutes les monnaies, avec un motif (gardé dans la base) et **le mot de passe administrateur, redemandé** : c'est le seul changement de la page qui laisse l'argent sortir des portefeuilles de la pool.

- Le changement passe par la fonction que Miningcore prévoit pour un opérateur (`miningcore_payout_control.set_paused`), sans redémarrage. La base refuse si l'état a changé depuis la lecture de la page, ou si un lot de paiements n'est pas clos.
- **Un compte PostgreSQL à part**, `xtrapool_admin_pay`, créé par le script d'installation (réglage `payout_database`). Il lit le contrôle des paiements et appelle cette fonction ; il ne lit ni n'écrit aucune autre table, et ne peut pas clore un lot de paiements. Ce n'est pas le compte de Miningcore : Miningcore refuse de démarrer si son propre compte pouvait changer cet état. Sans ce compte, la page montre l'état sans pouvoir le changer.
- Les échecs de mot de passe comptent avec ceux de la connexion (5 en 5 minutes).
- Clore un lot de paiements resté ouvert après un arrêt de Miningcore reste une procédure au terminal (section Kaspa).

**Journal.** Les 200 dernières lignes au plus du fichier journal de Miningcore, la plus récente en haut, avec un filtre par monnaie et par niveau (tout, avertissements et erreurs, erreurs).

- Le fichier est celui que nomme la configuration de référence (`logging.logBaseDirectory` et `logging.logFile`), ou le réglage `miningcore_log`. Seuls les 512 derniers Kio sont lus.
- **Droit de lecture** : le dossier `/var/log/miningcore` n'est lisible que par le compte de Miningcore. Le script d'installation y pose une entrée de contrôle d'accès (paquet `acl`) qui donne au compte du service la lecture de ce dossier et de ses fichiers `.log`, rien d'autre.
- Les demandes reçues par l'API de Miningcore ne sont pas affichées : ce service et le site en font en permanence.
- **Masquage** : tout texte que la configuration garde sous une clé nommée mot de passe, jeton ou secret est remplacé par « ••• » s'il apparaît dans une ligne. Rien de tel n'a été trouvé dans le journal du laboratoire.

### Essais du 17/12/2026

Tests du service : 113 (16 nouveaux), plus deux essais réservés au laboratoire.

Sur le laboratoire : Miningcore `xtrapool-5`, Zecnero sur une chaîne privée, `xmrig-zecnero` 6.26.0, service lancé seul. Pages regardées dans Chrome sans affichage (largeur d'un ordinateur et d'un téléphone, aucune erreur de console, pas de défilement horizontal) ; formulaires envoyés par requêtes HTTP.

| Essai | Résultat |
| --- | --- |
| Tableau de bord | Pools servies, mineurs, blocs en attente, dû aux mineurs, derniers blocs, solde du portefeuille ; alerte « le nœud n'a aucun pair » (vrai sur une chaîne privée) |
| Réglages : saisie identique | « Aucun changement », rien de redémarré |
| Réglages refusés : frais à 100 % ; frais sans adresse ; adresse de minage ; adresse unifiée d'un autre réseau ; paiement minimum nul ; port 80 ; port de l'autre pool ; port occupé par un autre programme ; monnaie non ajoutée depuis la page | Refusés avec la raison ; `pools.json` et la configuration inchangés |
| Frais 1 → 1,5 % avec une autre adresse, paiement minimum 0,5 → 0,4, port 3352 → 3353, ports chiffrés ouverts, en une fois | Appliqué en 5,7 s ; valeurs annoncées par l'API de Miningcore ; ports 3353, 23351 et 23353 ouverts, 3352 fermé |
| Minage sur le port déplacé | 84 parts acceptées en 45 s |
| Retour aux réglages d'avant | Appliqué ; `pools.json` identique, octet pour octet, à celui d'avant l'essai |
| Formulaire de l'ancienne page (difficultés seules) | Accepté : « Aucun changement » |
| Paiements : mauvais mot de passe ; motif vide ; révision périmée | Refusés, rien de changé |
| Paiements : suspendre, puis reprendre | État changé dans la base (révisions 3 puis 4), par le compte `xtrapool_admin_pay`, motif gardé ; le tableau de bord affiche « Suspendus » et l'alerte |
| Compte `xtrapool_admin_pay` interrogé directement | Lit l'état ; refusé sur `balances`, sur la clôture d'un lot et sur une écriture directe de l'état |
| Redémarrer Miningcore : sans la case ; avec | Refusé ; redémarré en 38 s, 2 pools et 4 ports contrôlés |
| Journal : tout ; avertissements et erreurs ; erreurs d'une monnaie | Lignes filtrées, les suites d'une erreur dans leur ordre ; aucune demande de l'API |
| Journal : fichier introuvable | « Journal illisible », avec la raison |
| État selon systemd, avec un programme de laboratoire à la place de `systemctl` | État, heure de démarrage et mémoire affichés |
| Solde des portefeuilles du laboratoire, comparé à ce que dit leur propre programme | Bitcoin 500 (`bitcoin-cli getbalance` : 500) ; Monero 0 dépensable (son portefeuille : 0 dépensable, 598 en attente) ; Kaspa 149,956308 (`kaspawallet balance` : 149,956308) ; Zecnero 1 234,106 |
| Sans session ; formulaire sans jeton | Renvoi à la connexion ; refus (403) |
| Passage du script d'installation qui crée le compte des paiements et le droit de lecture du journal, deux fois | Compte créé et ajouté aux réglages, puis « laissé tel quel ». Journal lisible par le compte du service, pas par celui de nginx ; un fichier créé ensuite par Miningcore l'est aussi ; le service ne peut pas y écrire |

Non essayé :

- un serveur réel : systemd (le vrai `systemctl show`, l'unité du service avec ses protections), le droit de lecture du journal après un redémarrage de Miningcore par systemd, le script d'installation en entier ;
- les réglages d'une monnaie pour une autre famille que Zecnero (les contrôles de l'adresse des frais des familles Bitcoin, Monero et Kaspa reprennent ceux de l'ajout, mais n'ont pas été joués depuis cette page) ;
- le tableau de bord avec plusieurs monnaies, une monnaie en extinction, la famille equihash ;
- des frais changés, constatés sur un bloc crédité ensuite ;
- un journal de plusieurs centaines de Mo (seule la fin est lue) ;
- un autre navigateur que Chrome ; les pages pilotées par des clics.

Constaté pendant ces essais, dans le journal de Miningcore : une erreur de son API (`NullReferenceException` dans `ToPoolInfo`) pendant qu'il redémarre, quand ce service lui demande ses pools avant qu'elles soient prêtes. Le contrôle attend simplement la réponse suivante. Non corrigé : c'est dans Miningcore.

## Ajouter une monnaie

Page « Ajouter une monnaie » (`/admin/coins/new`), ajoutée le 08/12/2026. Elle demande d'abord la monnaie (liste tirée de `coins.json` de Miningcore, rangée par famille), puis affiche le formulaire de sa famille. Pour la famille Bitcoin, décrite ici, le formulaire demande : l'accès à son nœud, l'adresse de la pool, les frais et leur adresse, l'adresse d'écoute, puis pour chaque mode coché (solo, PPLNS) le port de minage, les difficultés et le paiement minimum.

- **Monnaies proposées** : celles des familles « bitcoin » (149 des 225 définitions du fork : Bitcoin, Litecoin, Dogecoin et leurs dérivés), « progpow » (19 définitions : Ravencoin, Firo et leurs dérivés, voir plus bas), « equihash » (10 définitions : Zcash et sa famille, voir plus bas), « cryptonote » (7 définitions : Monero et six autres), « kaspa » (18 définitions : Kaspa et ses dérivés, voir plus bas) et, à partir de la version `xtrapool-4` de la copie de Miningcore, « zecnero » (Zecnero, voir plus bas) de Miningcore, minées séparément, et les monnaies définies depuis la page « Définir une monnaie » (voir plus bas), rangées en tête de liste. Ce sont les cinq familles dont la disposition des pools a été essayée sur le laboratoire (pour equihash : sans part ni bloc, voir sa section). Les 22 autres définitions (famille Ethereum et douze familles d'une seule monnaie) ne sont pas proposées.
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

### Ravencoin et sa famille (progpow)

Ajouté le 09/12/2026. Les 19 monnaies de la famille « progpow » de Miningcore (Ravencoin, Firo, Neurai, Clore, Meowcoin…) figurent dans la liste, dans leur propre groupe.

- **Même formulaire, mêmes contrôles et mêmes pools que pour la famille Bitcoin.** Dans Miningcore, une pool progpow parle à son nœud comme une pool de la famille Bitcoin (lu : `ProgpowJobManager` hérite de `BitcoinJobManagerBase`, la définition de `BitcoinTemplate`) : un nœud qui est aussi le portefeuille, identifiant et mot de passe RPC, mêmes formes d'adresse. Le service ne fait donc aucune différence, sauf le groupe où la monnaie est rangée.
- Pas de solo direct : en solo, la récompense arrive à la pool, qui la reverse au mineur (constaté sur le laboratoire).
- Identifiants des pools : `rvn-solo`, `rvn-pplns`.
- Le calculateur du site propose ces monnaies avec le même calcul que pour Bitcoin (une difficulté de 1 vaut 2³² hachages).

Essais sur le laboratoire, à travers nginx (Ravencoin 4.6.1, chaîne de test privée en KawPow, Miningcore `xtrapool-1`) :

| Essai | Résultat |
| --- | --- |
| Mauvais mot de passe RPC ; adresse de la pool hors du portefeuille du nœud ; solo direct demandé | Refusé avec la raison, rien de changé |
| Ajout de Ravencoin, solo + PPLNS, 1 % de frais | Ajouté en 8,6 s ; nœud reconnu (« Ravencoin:4.6.1 », chaîne « regtest ») ; l'API annonce la famille progpow et l'algorithme KawPow |
| Minage sur les deux ports (mineur de test KawPow) | 5 parts acceptées par port, aucune refusée. 4 blocs par pool acceptés par le nœud sous les identifiants enregistrés par la pool, récompense à l'adresse de la pool. Sur chaque port, un candidat de trop : la pool travaillait encore sur la hauteur précédente (« block was not found after submission ») |
| Après maturité | 8 blocs confirmés. Paiements reçus par le portefeuille des mineurs : 19 800 RVN en solo (99 % des 4 blocs), 19 787,6766 RVN en PPLNS (effet de démarrage du PPLNS déjà relevé) ; 400 RVN à l'adresse des frais |
| Retrait de Ravencoin (rien de dû), puis nouvel ajout | Retiré en 9,9 s, ajouté de nouveau |
| Pages « Accès aux nœuds » et « Difficultés » | Ravencoin y figure, avec le formulaire de la famille Bitcoin |
| Site public dans Chrome sans affichage (`outils-labo/ui_progpow_check.py`) | 7 contrôles passés : carte, page de la monnaie, page mineur, calculateur égal au calcul refait à part |

Ce que le laboratoire ne reproduit pas, et limites :

- **La chaîne de test de Ravencoin ne passe à KawPow qu'à une date de 2083** (lu dans son code : `nKAAAWWWPOWActivationTime`). Les deux nœuds du laboratoire tournent donc avec une horloge décalée de 58 ans (`outils-labo/rvn_lab_up.sh`). Miningcore, lui, garde l'heure réelle.
- Le nœud refuse de fournir du travail sans pair (« Raven is not connected! ») : un second nœud lui sert de pair. Sur un vrai réseau, le nœud doit être connecté et synchronisé.
- Le mineur de test calcule KawPow avec la bibliothèque de Miningcore (`outils-labo/kawpow_miner.py`) ; c'est le nœud Ravencoin, programme indépendant, qui a validé les blocs.
- **Seul Ravencoin a été essayé.** Les 18 autres monnaies sont proposées sans essai. Certaines utilisent une autre variante (FiroPoW, Meraki, PhiHash, MeowPoW, SccPoW) ou ont des particularités (masternodes de Firo) que cet essai ne couvre pas.
- Aucun essai sur un vrai réseau, ni avec un vrai logiciel de minage (carte graphique).
- L'annonce des blocs par ZMQ n'a pas été essayée pour cette famille : le laboratoire interroge le nœud chaque seconde, d'où le candidat de trop relevé ci-dessus.

### Kaspa et sa famille

Ajouté le 09/12/2026. Les 18 monnaies de la famille « kaspa » de Miningcore (Kaspa, Karlsencoin, Pyrin, Spectre Network…) figurent dans la liste, dans leur propre groupe. Seule Kaspa a été essayée.

Ce que Miningcore exige pour cette famille (lu dans son code : `KaspaJobManager`, `KaspaPayoutHandler`, `KaspaClientFactory`) :

- **Deux programmes** : le nœud et un service de portefeuille séparé. Miningcore les joint tous deux en gRPC, **sans identifiant ni mot de passe**. Ils ne doivent être joignables que par le serveur de la pool.
- **Le nœud** doit avoir son index UTXO (pour Kaspa : option `--utxoindex` ; sinon Miningcore refuse : « UTXO index is disabled »), être synchronisé et avoir au moins un pair.
- **Le service de portefeuille** doit tenir l'adresse de la pool parmi ses adresses.
- **Le mot de passe du portefeuille** est écrit dans la configuration de la pool : Miningcore l'envoie au service de portefeuille à chaque signature de paiement.

Les programmes actuels de Kaspa, constatés le 09/12/2026 : le nœud est rusty-kaspa (v2.1.0 du 22/09/2026). Son code source ne contient aucun service de portefeuille parlant le protocole qu'attend Miningcore. Ce service est `kaspawallet start-daemon`, du dépôt en Go `kaspanet/kaspad` (v0.12.23 du 05/06/2026), dont le fichier de protocole porte le même service et les mêmes méthodes que celui de Miningcore.

Le formulaire demande : l'adresse et le port gRPC du nœud ; l'adresse et le port du service de portefeuille ; le mot de passe du portefeuille ; les noms des deux services gRPC ; l'adresse de la pool ; les frais et leur adresse ; puis les modes.

- **Noms des services gRPC** : préremplis avec ceux de Kaspa (`protowire.RPC`, `kaspawalletd.kaspawalletd`). Une monnaie dérivée dont les programmes ont été renommés en a d'autres, à lire dans ses fichiers de protocole (`.proto`). Avec un mauvais nom, le programme répond qu'il ne connaît pas le service, et la page le dit.
- **Mot de passe du portefeuille** : jamais réaffiché. Il est gardé dans `pools.json` (lisible par le service seul), dans `nodes.json` quand il est changé depuis « Accès aux nœuds », et écrit dans `config.json` (lisible par le service et par Miningcore seulement). Retirer la monnaie l'efface de ces fichiers (constaté).
- **Modes** : solo et PPLNS. Pas de solo direct : en solo, la récompense arrive à la pool, qui la reverse au mineur (constaté).
- Les réglages non demandés reprennent ceux de l'exemple `examples/kaspa_pool.json` du fork, sauf `maxDelta` (variation maximale de la difficulté par ajustement), laissé sans limite comme pour les autres familles : l'exemple le fixe à la difficulté de départ, que la page « Difficultés » peut changer ensuite. La fenêtre PPLNS de l'exemple est 0,5 ; ses difficultés sont 4 (minimale 2) et, sur un port à haute difficulté, 256 (minimale 128).
- Les deux réglages de l'exemple sur le plafond des frais d'un paiement (`versionEnablingMaxFee`, `maxFee`) sont liés à une version du service de portefeuille de Kaspa : ils ne sont écrits que pour Kaspa elle-même.
- **Connexion chiffrée** : non proposée pour cette famille (non essayée).
- Identifiants des pools : `kas-solo`, `kas-pplns`.

Le service parle gRPC lui-même (`src/kaspa.rs`) : les quelques messages nécessaires sont écrits et lus à la main, d'après les fichiers de protocole du nœud et du portefeuille.

Contrôles faits avant tout redémarrage :

| Contrôle | Refus si |
| --- | --- |
| Le nœud répond (`GetInfo`) | injoignable, port qui ne parle pas gRPC, service inconnu de ce programme |
| Index UTXO | désactivé |
| Synchronisation | le nœud ne se dit pas synchronisé |
| Pairs (`GetConnectedPeerInfo`) | aucun pair |
| Adresse de la pool, adresse des frais | somme de contrôle fausse, préfixe qui n'est pas celui du réseau du nœud (`GetCurrentNetwork` et préfixes de la définition de la monnaie), type d'adresse inconnu de Miningcore. Contrôle fait par le service, avec la même lecture que Miningcore (`KaspaBech32`) |
| Le service de portefeuille répond (`ShowAddresses`) | injoignable, service inconnu, adresse de la pool absente de ses adresses |
| Mot de passe du portefeuille | refusé par le service de portefeuille |

**La vérification du mot de passe** est une demande de signature (`Sign`) qui ne porte aucune transaction. Le service de portefeuille ouvre alors ses clés avec le mot de passe, n'a rien à signer et répond ; avec un mauvais mot de passe il refuse (lu dans son code, `daemon/server/sign.go`, et constaté). Aucune transaction n'est créée, signée ni envoyée.

Essais sur le laboratoire, à travers nginx (rusty-kaspa 2.1.0 et `kaspawallet` 0.12.23, programmes officiels ; chaîne privée « simnet » ; Miningcore `xtrapool-1`) :

| Essai | Résultat |
| --- | --- |
| 18 saisies refusées à l'ajout : nœud non synchronisé ; port du portefeuille donné comme nœud ; port fermé ; port RPC de Bitcoin ; port du nœud donné comme portefeuille ; même port pour les deux ; mauvais mot de passe du portefeuille ; mot de passe absent ; adresse de la pool tenue par un autre portefeuille ; faute de frappe dans l'adresse de la pool ; adresse du réseau principal ; faute de frappe dans l'adresse des frais ; adresse de la famille Bitcoin ; mauvais nom de service du nœud, puis du portefeuille ; solo direct ; port déjà pris ; aucun mode | Refusées avec la raison, rien de changé, Miningcore non redémarré |
| Ajout de Kaspa, solo + PPLNS, 1 % de frais | Ajouté en 11,7 s ; nœud reconnu (« 2.1.0 », réseau « simnet », 1 pair) ; portefeuille « 0.12.23 » ; l'API annonce la famille kaspa et l'algorithme kHeavyHash |
| Minage sur les deux ports (mineur de test qui calcule kHeavyHash lui-même, `outils-labo/kas_miner.py`) | 5 parts acceptées par port, aucune refusée. Sur cette chaîne chaque part est un bloc : 10 blocs acceptés par le nœud, tous connus de lui sous les identifiants enregistrés par la pool, dont un relu sur le second nœud |
| Maturité | Blocs confirmés après 110 blocs (lu : 110 hors réseau principal, 120 sur le réseau principal), 50 KAS chacun |
| Paiements | Reçus par le portefeuille des mineurs, sur le second nœud : 247,5 KAS en solo (99 % des 5 blocs), 247,5 KAS en PPLNS, 2,5 KAS de frais par pool. Après deux blocs de plus par pool : 346,5 KAS par mineur et 7 KAS de frais au total, soit 700 KAS pour 14 blocs. Les frais de transaction sont pris sur le portefeuille de la pool (0,019 KAS pour trois paiements) |
| Page « Difficultés » | 4 / 2 → 256 / 128 appliqué en 14,5 s, puis retour en 11,2 s ; l'API annonce les nouvelles valeurs |
| Page « Accès aux nœuds » | Saisie identique, mot de passe vide ou retapé : « Aucun changement ». Mauvais mot de passe, service d'un autre portefeuille, nœud sans index UTXO, nœud seul sur son réseau, port fermé : refusés avant tout redémarrage. Passage au second nœud : appliqué en 13,7 s, 2 parts acceptées ensuite ; retour en 14,1 s. Le mot de passe n'apparaît pas dans la page |
| Retrait | Refusé tant qu'un solde est dû, et sans la case de confirmation ; ensuite retiré en 10,7 s, mot de passe du portefeuille effacé de `pools.json`, `nodes.json` et `config.json` ; nouvel ajout réussi |
| Site public dans Chrome sans affichage (`outils-labo/ui_kaspa_check.py`) | 7 contrôles passés : carte, page de la monnaie, page mineur avec une adresse à préfixe, calculateur égal au calcul refait à part |

Ce que le laboratoire ne reproduit pas, et limites :

- **Seule Kaspa a été essayée**, sur une chaîne privée. Les 17 autres monnaies sont proposées sans essai ; certaines ont un autre algorithme (FishHash pour Karlsencoin, AstroBWTv3 pour Spectre…) et d'autres programmes.
- Aucun essai sur le réseau principal ni sur le réseau de test public, ni avec un vrai logiciel ou une vraie machine de minage.
- La chaîne privée a une difficulté fixe et minimale : toute part y est un bloc. Les parts qui ne sont pas des blocs n'ont donc pas été essayées, et le hashrate affiché pour le mineur de test n'a pas de sens.
- La chaîne privée n'avance que lorsqu'on y mine. Un nœud dont le dernier bloc est ancien ne se dit plus synchronisé (constaté) ; un nœud sans pair non plus, ce qui masque le refus « aucun pair ».
- Le mineur de test a reçu la moitié de la difficulté de départ du port (2 pour 4, 128 pour 256). Non expliqué.

**Constaté sur Miningcore pendant ces essais, à savoir avant d'ouvrir une pool Kaspa :**

- **Un paiement peut être reporté au cycle suivant.** Quand une pool paie plusieurs adresses dans le même cycle, Miningcore envoie les paiements l'un après l'autre ; deux fois, le second n'a pas pu être préparé (erreur sans détail dans son journal) et a été payé au cycle suivant.
- **Miningcore s'est arrêté de lui-même une fois, toutes monnaies comprises, et a refusé de redémarrer.** Un paiement de 99 KAS a été refusé à la diffusion ; Miningcore a jugé son résultat inconnu (« Payout processing stopped with an unknown wallet outcome ») et s'est arrêté. C'est une protection voulue du fork contre un double paiement. La remise en route demande un terminal : vérifier le portefeuille, puis suivre `docs/emergency-wallet-stop.md` et `docs/database.md` du fork (clôture du lot de paiement dans la base par un administrateur PostgreSQL, puis `Miningcore --recover-payout-ownership`, qui pose quatre questions). **Aucune page de ce service ne permet cette remise en route**, et tout changement appliqué entre-temps échoue. Sur le laboratoire, le paiement n'avait pas été envoyé (soldes des deux portefeuilles vérifiés) ; après la procédure, il est parti au cycle suivant.
- Cause sur le laboratoire : aucun bloc n'avait été miné depuis le paiement précédent, et le service de portefeuille a proposé des fonds déjà dépensés par ce paiement encore en attente. Sur un réseau réel les blocs se suivent sans intervention ; ce cas précis n'y a pas été observé, mais la protection s'applique à tout refus de diffusion.
- **Lu dans le code, non essayé : la difficulté d'une part n'est pas comptée comme le fait le programme officiel.** Miningcore accepte une part de difficulté d si son hachage est inférieur à 0xFFFF × 2²³² ÷ d (`KaspaConstants.Diff1b`), soit environ 256 × d hachages. Le pont stratum officiel de rusty-kaspa (`bridge/src/hasher.rs`) demande un hachage inférieur à 2²²⁴ ÷ d, soit 2³² × d hachages, et Miningcore calcule le hashrate avec ce même 2³². Un logiciel de minage modifié pourrait donc faire valider des parts environ 17 millions de fois (2²⁴) plus faciles que celles d'un mineur honnête, et prendre une part indue des récompenses en PPLNS. Le laboratoire ne permet pas de le vérifier (toute part y est un bloc). À vérifier avec un vrai mineur sur un réseau à difficulté réelle avant d'ouvrir un mode PPLNS au public.

### Zcash et sa famille (equihash)

Ajouté le 10/12/2026. Les 10 monnaies de la famille « equihash » de Miningcore (ZCash, ZClassic, Zencash, Pirate Chain, Bitcoin Private, Bitcoin Gold, Flux, Bithereum, Minexcoin, Veruscoin) figurent dans la liste, dans leur propre groupe.

- **Même formulaire, mêmes contrôles et mêmes pools que pour la famille Bitcoin.** Dans Miningcore, une pool equihash parle à son nœud comme une pool de la famille Bitcoin (lu : `EquihashJobManager` hérite de `BitcoinJobManagerBase`) : un nœud qui est aussi le portefeuille, identifiant et mot de passe RPC.
- **Adresse protégée de la pool**, demandée en plus pour les cinq monnaies au format d'adresse de Zcash (`zcash`, `zclassic`, `zencash`, `piratechain`, `bitcoin-private`) : Miningcore refuse de démarrer leurs pools sans elle (« Pool z-address is not configured ») et y fait passer les récompenses avant de payer les mineurs (lu : `EquihashPayoutHandler`). Avant tout redémarrage, le service demande au nœud (`z_validateaddress`) qu'elle soit valide, d'un type protégé et tenue par son portefeuille. Elle est écrite dans la pool sous `z-address`, avec `blockRefreshInterval` à 500 comme dans l'exemple du fork (`examples/zcash_pool.json`).
- Les cinq autres (`bitcoin-gold`, `flux`, `bithereum`, `minexcoin`, `veruscoin`) n'ont pas ce champ : leur définition ne le demande pas.
- Pas de solo direct.
- Le formulaire rappelle les difficultés de l'exemple Zcash du fork : départ 0,1 (minimale 0,01) sur un port, 12,8 (minimale 6,4) sur un port à haute difficulté.
- Identifiants des pools : `zec-solo`, `zec-pplns`.
- Site public : le hashrate de ces pools est affiché en Sol/s (solutions par seconde), l'unité des valeurs publiées par Miningcore et par le nœud pour cette famille. Le calculateur ne propose pas ces monnaies.

Essais sur le laboratoire, à travers nginx (programme officiel `zcashd` 6.20.0, deux nœuds sur une chaîne privée, Miningcore `xtrapool-1`) :

| Essai | Résultat |
| --- | --- |
| Adresse protégée absente ; adresse protégée mal saisie ; adresse transparente donnée comme adresse protégée ; mauvais mot de passe RPC | Refusé avec la raison, rien de changé |
| Ajout de Zcash, solo + PPLNS, 1 % de frais, nœud sans pair | Échec après 150 s, retour arrière : Miningcore attend que le nœud ait un pair avant d'ouvrir les ports |
| Même ajout, le nœud ayant un pair | Ajouté en 11,5 s ; nœud reconnu (« MagicBean:6.20.0 », chaîne « regtest ») ; 15 pools servies ; l'API annonce la famille equihash |
| Connexion d'un mineur de test sur le port solo | Abonnement et identification acceptés, cible et travail reçus |
| Premier cycle de paiement de Miningcore | Passé sans erreur (rien à payer) |
| Page « Difficultés » | Départ 0,1 → 0,2 et minimale 0,01 → 0,02 sur le port solo, appliqué en 9,9 s ; l'adresse protégée est conservée |
| Page « Accès aux nœuds » | Mauvais mot de passe refusé ; second nœud, dont le portefeuille ne tient pas les adresses de la pool, refusé (contrôle ajouté ce jour, voir « Accès aux nœuds des monnaies ») |
| Retrait de Zcash, puis nouvel ajout | Retiré en 12,2 s, plus aucune trace de l'adresse protégée ni de l'accès dans les fichiers ; ajouté de nouveau en 11,8 s |
| Site public dans Chrome sans affichage (`outils-labo/ui_equihash_check.py`) | 6 contrôles passés, aucune erreur de console : carte et page de la monnaie en Sol/s, les autres monnaies en H/s, calculateur sans Zcash |

**Ce qui n'a pas pu être essayé, et pourquoi :**

- **Aucune part, aucun bloc, aucun paiement.** La chaîne privée de Zcash utilise Equihash 48,5 (lu dans son code : `chainparams.cpp`). La bibliothèque de Miningcore ne vérifie que les variantes 200,9, 144,5 et 96,5, et sa définition de Zcash annonce 200,9 pour ce réseau : une part calculée sur la chaîne privée ne peut pas être reconnue. L'essai s'arrête donc au démarrage des pools et à l'envoi du travail. Un essai complet demande un réseau en 200,9 (réseau de test public ou réseau principal) et un vrai logiciel de minage.
- **Aucun nœud public gratuit n'a été trouvé pour cette famille** (recherche du 10/12/2026 : les services qui en proposent demandent un compte et une clé). De toute façon, une pool a besoin du portefeuille du nœud, qu'un nœud public ne donne pas.
- **Zcash lui-même : avenir incertain avec ce Miningcore.** `zcashd` annonce à son démarrage qu'il est remplacé par `zebrad` et `zallet`, et ne démarre qu'avec un réglage qui en prend acte. Miningcore paie par les commandes de portefeuille de `zcashd` (`z_shieldcoinbase`, `z_sendmany`, `z_getoperationresult`). Rien n'a été vérifié avec les programmes qui le remplacent.
- **Seul Zcash a été essayé.** Les neuf autres monnaies sont proposées sans essai ; d'après leurs définitions dans `coins.json`, Veruscoin utilise un autre calcul (Verushash) et Bitcoin Gold, Flux, Bithereum et Minexcoin d'autres variantes d'Equihash (144,5 ou 96,5).

### Monero et sa famille (cryptonote)

Ajouté le 08/12/2026. La page demande d'abord la monnaie, puis affiche le formulaire de sa famille. Pour Monero :

- **Deux programmes au lieu d'un** : le nœud (`monerod`) et un service de portefeuille séparé (`monero-wallet-rpc`) qui tient ouvert le portefeuille de la pool. Le formulaire demande l'adresse et le port de chacun.
- **Ni identifiant ni mot de passe.** L'option `--rpc-login` de ces programmes utilise une identification (« digest ») que Miningcore ne sait pas faire : son code n'envoie qu'une identification « basic », et le service de portefeuille l'a refusée sur le laboratoire (401). Le nœud et le service de portefeuille se lancent donc sans cette option, et ne doivent être joignables que par le serveur de la pool. **Le service de portefeuille peut dépenser les fonds de la pool : ne jamais l'exposer à un réseau ouvert.**
- **L'adresse de la pool est l'adresse principale du portefeuille ouvert par le service** : Miningcore exige exactement celle-là (ni sous-adresse, ni adresse intégrée). Si l'adresse saisie est différente, la page refuse et affiche celle du portefeuille.
- **Modes** : solo et PPLNS. Il n'y a pas de solo direct : en solo, la récompense arrive à la pool, qui la reverse au mineur.
- **Difficultés** : des nombres entiers, de 1 à 42 524 428 (bornes lues dans le code du fork).
- Les réglages non demandés reprennent ceux de l'exemple `examples/monero_pool.json` du fork. Les deux pools de la monnaie partagent leurs machines RandomX (`randomXRealm`). Le minimum de paiement vaut aussi pour les adresses portant un identifiant de paiement (`minimumPaymentToPaymentId`) : sans ce réglage, Miningcore leur paierait n'importe quel montant.
- Identifiants des pools : `xmr-solo`, `xmr-pplns`.

Contrôles faits avant tout redémarrage (questions de lecture uniquement) :

| Contrôle | Refus si |
| --- | --- |
| Le nœud répond (`get_info`) | injoignable, port qui n'est pas celui d'un nœud, identifiant demandé |
| Réseau du nœud | autre que mainnet, stagenet ou testnet (Miningcore s'arrête sinon) |
| Synchronisation | le nœud n'a pas fini de se synchroniser |
| Pairs | le nœud n'est connecté à aucun autre nœud : Miningcore attend qu'il le soit avant d'ouvrir le minage |
| Le service de portefeuille répond (`get_address`) | injoignable, port qui n'est pas celui du service, aucun portefeuille ouvert |
| Adresse de la pool | différente de l'adresse principale du portefeuille |
| Adresses de la pool et des frais (`validate_address`) | invalide, ou d'un autre réseau que celui du nœud |

Essais sur le laboratoire, à travers nginx (Monero 0.18.3.1, paquet Ubuntu ; chaîne de test privée) :

| Essai | Résultat |
| --- | --- |
| Port du portefeuille donné comme nœud ; port fermé donné comme portefeuille ; même port pour les deux | Refusé avec la raison, rien de changé |
| Adresse de la pool qui n'est pas celle du portefeuille | Refusé ; l'adresse du portefeuille est affichée |
| Adresse des frais d'un autre réseau | Refusé |
| Difficulté non entière | Refusé |
| Nœud éteint ; nœud sans pair ; réseau de test privé interrogé directement | Refusé avant tout redémarrage |
| Sans le contrôle des pairs (version d'essai), nœud sans pair | Miningcore attend ; échec après 150 s, retour arrière, les 4 pools précédentes de nouveau servies |
| Ajout de Monero, solo + PPLNS, 1 % de frais | Ajouté en 5,9 s ; 6 pools servies |
| Minage sur les deux ports (mineur de test, bibliothèque RandomX du système) | Parts acceptées ; 12 blocs en PPLNS et 5 en solo confirmés après 60 confirmations, 3 blocs orphelins (deux candidats à la même hauteur) |
| Soldes | 99 % au mineur, 1 % à l'adresse des frais, après une retenue de 0,03 XMR par bloc que Miningcore garde pour les frais de transaction |
| Paiements (reprise des paiements ordonnée dans la base du laboratoire) | Envoyés par le service de portefeuille : 417,56 et 173,98 XMR reçus par le portefeuille du mineur, 4,22 et 1,76 XMR par celui des frais, mêmes transactions que dans la base |
| Retrait de Monero avec des blocs en attente | Refusé |
| Page « Accès aux nœuds » : saisie identique ; service de portefeuille d'un autre portefeuille ; changement valide | « Aucun changement » ; refusé ; appliqué en 5,8 s |
| Après ces changements : ajout puis retrait d'une monnaie de la famille Bitcoin | Ajoutée en 6,0 s, retirée en 6,5 s |

**Ce que le laboratoire ne reproduit pas.** Miningcore refuse le réseau de test privé de Monero (« fakechain »), n'ouvre le minage que si le nœud a un pair, et ne paie que s'il en a au moins deux. Le nœud du laboratoire est seul sur un réseau privé : un relais (`outils-labo/xmr_relay.py`) placé devant lui présente ce réseau comme « mainnet » et annonce deux pairs. Tout le reste passe sans modification. Ces trois contrôles de Miningcore n'ont donc pas été franchis avec un vrai réseau.

À savoir pour l'exploitation :

- **Les paiements Monero ne partent que si le nœud a au moins deux pairs** (lu dans le code du fork ; son message d'erreur dit « 4 required »).
- Un bloc est confirmé après 60 confirmations.
- Miningcore utilisait 559 Mo de mémoire sur le laboratoire avec 6 pools dont les 2 pools Monero. La part de Monero n'a pas été isolée.
- Les six autres monnaies de la famille (7 définitions dans le fork, Monero compris) sont proposées mais n'ont pas été essayées.
- **Une difficulté de 1 vaut un seul hachage.** La difficulté de départ d'un port Monero doit donc être choisie d'après les machines attendues : voir le premier essai réel ci-dessous. Valeurs de l'exemple du fork (`examples/monero_pool.json`, trois ports) : 7 500 (minimale 1 000), 25 000 (10 000), 200 000 (100 000).

**Premier essai réel (09/12/2026, serveur d'Olivier, réseau principal de Monero).** Constats tirés du journal du mineur et du journal de Miningcore envoyés par Olivier, et de l'API publique du serveur.

- Monero ajouté depuis la page, les deux ports avec une difficulté de départ et une difficulté minimale de 1. L'API annonce le réseau principal, 42 pairs, la hauteur du réseau.
- Mineur XMRig 6.26.0 (processeur 16 cœurs, 32 fils) sur le port PPLNS : travail reçu, **479 parts acceptées, aucune refusée**. C'est la première fois que les contrôles de Miningcore sur le réseau et sur les pairs sont franchis sans le relais du laboratoire.
- **Connexion coupée environ une seconde après chaque connexion**, neuf fois de suite ; le mineur se reconnecte cinq secondes plus tard et retrouve la difficulté 1. Les réponses de la pool arrivent de plus en plus tard : 32 ms pour la première part, 1 091 ms pour la 83ᵉ, soit environ 75 parts traitées par seconde.
- Journal de Miningcore : une ligne `ConnectionError`, `"failure":"invalid-data"`, sur `xmr-pplns`, pour sept de ces neuf coupures (les deux horloges sont décalées de 2,5 s). Pour les deux autres, le mineur signale une erreur d'écriture et le journal n'a pas de ligne.
- Lu dans le code de Miningcore (`xtrapool-1`) : une connexion est fermée par cette erreur quand plus de 32 768 octets de demandes y attendent (`StratumConnection.cs`, « Incoming data exceeds maximum ») ; le journal n'en garde que la catégorie. L'ajustement automatique de la difficulté ne fait rien avant `retargetTime` (90 s) : une connexion coupée après une seconde ne l'atteint jamais.
- **Suite du même jour, d'après les messages d'Olivier (aucun journal relu)** : difficulté de départ portée à 10 000 depuis la page « Difficultés ». Un mineur Monero tourne, sa difficulté a augmenté, et la page « Mon mineur » du site affiche sa puissance de calcul, sa courbe et le nombre de machines connectées. L'ajustement automatique n'agit qu'après 90 s de connexion : une difficulté qui augmente suppose donc une connexion tenue au moins ce temps. Non précisé : le port utilisé, la difficulté atteinte, la difficulté minimale réglée.
- Non constaté à ce jour sur ce serveur : un bloc Monero, un paiement, le mode solo.

### Zecnero

Ajouté le 13/12/2026. Zecnero (ZMR) a sa propre famille, « zecnero », dans la copie de Miningcore de la pool **à partir de la version `xtrapool-4`** ; avec une version antérieure, la monnaie n'est pas dans la liste. Détail côté Miningcore : `docs/zecnero.md` de sa copie.

Ce que la pool exige, et pourquoi :

- **Deux programmes** : le nœud `zecnerod` (sans portefeuille) et le service de portefeuille `zecnero-wallet serve`, qui tient ouvert le portefeuille de la pool, protège les pièces minées (`shield`) et paie les mineurs (`send`).
- **Le nœud est joint sans identifiant.** `zecnerod` n'a pas d'identifiant fixe : soit un cookie qui change à chaque démarrage, soit rien. La pool le joint donc avec `enable_cookie_auth = false` sous `[rpc]`. **Ce port permet d'arrêter le nœud** : il ne doit être joignable que par le serveur de la pool (pare-feu de la machine du nœud).
- **Le service de portefeuille est joint avec son jeton** (fichier `.rpc-token` créé à côté du portefeuille). **Qui détient ce jeton peut dépenser les fonds de la pool.** Il est écrit dans la configuration de Miningcore, sur l'entrée du service (`daemons`, catégorie `wallet`, champ `password`), et gardé dans `pools.json` et `nodes.json` comme les autres secrets ; il n'est jamais affiché.
- **Deux adresses à ne pas confondre** : l'adresse de minage (« N1… » sur le réseau principal, donnée par `zecnero-wallet receive`) se règle dans le nœud (`miner_address` sous `[mining]`) : chaque bloc la paie. L'adresse de la pool demandée par le formulaire est l'adresse unifiée du même portefeuille (« nu1… », donnée par `zecnero-wallet unified-address`). Les mineurs se connectent avec leur propre adresse unifiée ; l'adresse des frais en est une aussi.
- **Le solo fonctionne comme le PPLNS** : la récompense arrive au portefeuille de la pool, qui paie ensuite le mineur. Le solo direct n'est pas proposé.

Le formulaire demande : adresse et port RPC du nœud (8732 sur le réseau principal), adresse et port du service de portefeuille (8735), jeton, adresse de la pool, frais et leur adresse, adresse d'écoute, puis pour chaque mode le port de minage, les difficultés et le paiement minimum. Les difficultés suivent la règle de la famille Monero (nombres entiers de 1 à 42 524 428 ; une difficulté de 1 vaut un hachage). Les autres réglages des pools (délais, bannissement, ajustement automatique) reprennent ceux écrits pour la famille Monero ; `randomXRealm` reçoit le préfixe des pools (`zmr`), pour que le solo et le PPLNS partagent leurs machines RandomX ; `blockRefreshInterval` vaut 1000 ms.

**Contrôles avant tout redémarrage** (`src/zecnero.rs`), tous essayés sur le laboratoire sauf mention :

| Contrôle | Refus affiché |
| --- | --- |
| Jeton : 16 à 256 lettres ou chiffres | « Jeton du service de portefeuille invalide… » |
| Adresses : forme d'une adresse unifiée (commence par « nu », minuscules et chiffres) | « Adresse de la pool invalide. » (une adresse de minage est refusée ici) |
| Le nœud répond (`getblockchaininfo`) | « injoignable… » ; avec le cookie activé : « le nœud demande son cookie… » ; si le port est celui du service de portefeuille : « ce port est celui du service de portefeuille… » |
| Le nœud a au moins un pair (sauf chaîne privée Regtest) | « le nœud n'a aucun pair… » (non essayé : le laboratoire est en Regtest) |
| Le nœud donne du travail en `rx/zecnero2` (`getblocktemplate`) | sans `miner_address` : « le nœud n'a pas d'adresse de minage… » ; autre refus (synchronisation…) : message du nœud (non essayé) |
| L'adresse de la pool et celle des frais sont des adresses unifiées du réseau du nœud (`z_validateaddress`) | « …n'est pas une adresse unifiée du réseau de ce nœud » |
| Le service de portefeuille accepte le jeton (`getinfo`) | « le service de portefeuille refuse le jeton… » |
| Nœud et service de portefeuille sur le même réseau ; portefeuille capable de dépenser | messages correspondants (non essayés) |
| L'adresse de la pool est l'une de celles du portefeuille (`validate_address`, `own_index`) | « l'adresse de la pool n'est pas une adresse du portefeuille… » |
| Le portefeuille peut payer l'adresse des frais (`can_withdraw_to`) | raison donnée par le portefeuille (non essayé) |

**Confirmations avant de créditer un bloc** : écrites à l'ajout à 30 (`paymentProcessing.minimumConfirmations`), modifiables dans la page « Difficultés », de 21 à 10 000. Jamais moins de 21 : le réseau peut défaire un bloc qui a 20 confirmations, et Miningcore remonterait de lui-même une valeur plus basse à 21. Ce réglage est propre à Zecnero : il ne dépend pas de celui des monnaies de la famille Bitcoin (section « Confirmations avant de créditer un bloc »). Les pièces d'un bloc ne peuvent être protégées, donc dépensées, que 100 blocs après lui : entre-temps les paiements partent de ce que le portefeuille peut déjà dépenser, et attendent sinon.

**Essais sur le laboratoire le 13/12/2026** (programmes officiels `zecnerod` 1.0.0, `zecnero-wallet` 0.4.2, `xmrig-zecnero` 6.26.0 ; chaîne privée Regtest aux règles du réseau principal ; Miningcore construit depuis la branche `zecnero-family` ; service lancé seul, sans nginx) :

| Essai | Résultat |
| --- | --- |
| Refus avant redémarrage : jeton faux, jeton trop court, adresse de minage à la place de l'adresse de la pool, adresse unifiée d'un autre portefeuille, adresse des frais invalide, port du nœud fermé, ports échangés, nœud sans `miner_address`, nœud avec cookie, difficulté non entière | Refusés avec le message attendu ; rien d'écrit, Miningcore non redémarré |
| Ajout, solo + PPLNS, 1 % de frais | Ajouté en 6,2 s ; l'API de Miningcore annonce les deux pools (famille `zecnero`, algorithme « RandomX-Zecnero v2 ») |
| Minage sur le port PPLNS créé par la page, avec `xmrig-zecnero` | Blocs acceptés par le nœud |
| « Accès aux nœuds » : jeton laissé vide, jeton faux, nœud joint par une autre adresse, jeton ressaisi | « Aucun changement » ; refusé ; appliqué en gardant le jeton (en 58 s cette fois-là, durée non expliquée) ; appliqué en 5,7 s |
| « Difficultés » : 20 confirmations ; 30 (inchangé) ; difficulté 2,5 ; 25 confirmations avec une difficulté de 2 | Refusé ; « Aucun changement » ; refusé ; appliqué en 5,5 s, l'API annonce 25 |
| Paiement avec la configuration écrite par la page | Blocs crédités à 25 confirmations, pièces protégées, paiement envoyé puis soldé une fois final |
| Retrait de la monnaie pendant que la pool doit des récompenses | Refusé |

**Réseau principal (14/12/2026, messages d'Olivier)** : Zecnero ajouté sur le VPS (port 3339), un mineur avec 1 021 parts acceptées et aucune refusée à la hauteur 3 046. Le 15/12/2026 : un bloc trouvé en PPLNS, crédité, puis payé et soldé une fois les paiements repris dans la base (ils sont suspendus à l'installation ; depuis le 17/12/2026 la page « Miningcore » les reprend). Ce paiement n'est pas listé sur le site parce que l'adresse du mineur est aussi l'adresse des frais de la pool. La pool envoyait un travail par seconde à hauteur constante : corrigé dans Miningcore `xtrapool-5` (détail : `installation/Installer_Zecnero.md`, « Constats sur le réseau principal »).

Non essayé : le réseau de test public ; sur le réseau principal, un bloc et un paiement en solo ; un nœud en cours de synchronisation ; un nœud et un portefeuille sur des réseaux différents ; un portefeuille en lecture seule ; le retrait de la monnaie une fois tout payé ; le passage par nginx ; la mise à jour d'un serveur par `install.sh --upgrade-miningcore` vers `xtrapool-4`. Essayé à la place, le 13/12/2026 : la branche `xtrapool-4` récupérée comme le fait `install.sh` et compilée par son script `build-ubuntu-24.04.sh` (0 erreur), puis ce Miningcore démarré sur la configuration écrite par la page : les deux pools Zecnero servies.

## Définir une monnaie

Page « Définir une monnaie » (`/admin/coins/define`), ajoutée le 09/12/2026. Elle sert pour une monnaie absente de la liste de Miningcore (`coins.json`) mais qui fonctionne comme une monnaie de cette liste : une dérivée. Une fois définie, la monnaie figure en tête de la liste de « Ajouter une monnaie ».

Une monnaie dont l'algorithme n'existe pas dans Miningcore ne se définit pas ici : l'algorithme doit d'abord être ajouté au programme (copie `Olivier1246/miningcore`, voir `Algorithmes_de_minage.md`).

### Fonctionnement

- Miningcore lit sa propre liste, puis chaque fichier nommé par le réglage `coinTemplates` de sa configuration ; la définition lue en dernier l'emporte (lu dans son code : `Program.LoadCoinTemplates`, `CoinTemplateLoader.Load`).
- Le service écrit les définitions dans `coins.custom.json`, dans le dossier de `config.json` (le seul dossier du service que Miningcore peut lire), au format exact de Miningcore.
- **`config.json` ne nomme ce fichier que lorsqu'une pool mine une monnaie définie ici.** Définir une monnaie, ou supprimer une définition, ne change donc pas la configuration de Miningcore et ne redémarre rien. Sur un serveur sans monnaie définie, la configuration générée reste identique à celle d'avant cette version.
- `coins.custom.json` n'est pas régénérable : il est à sauvegarder avec le dossier d'état du service.

### Ce que contient une définition

- **Un modèle** : une monnaie de la famille « bitcoin » de la liste de Miningcore (149 monnaies). Tous ses réglages techniques sont repris et affichés tels quels dans le formulaire : algorithmes de hachage, multiplicateur de parts, et les particularités que Miningcore gère par réglage (masternodes, MWEB, version de la transaction de récompense, etc.). Ils doivent être aussi ceux de la nouvelle monnaie.
- **Une identité propre** : identifiant, nom, symbole, et, facultatifs, le site et les liens vers un explorateur de blocs. Le site, les réseaux sociaux et les liens du modèle ne sont pas repris.
- **L'identifiant, le nom et le symbole ne doivent pas être ceux d'une monnaie de la liste de Miningcore ni d'une autre définition.** Pour le symbole, c'est une protection : Miningcore change de comportement sur certains symboles (BTC, LTC, DOGE, HNS, KCN, SCASH… relevés dans son code), qui appartiennent tous à des monnaies de sa liste.
- Une copie de Bitcoin n'est pas « Bitcoin » pour Miningcore : le solo direct et les règles réservées à Bitcoin lui-même ne s'appliquent qu'à l'identité `bitcoin` / BTC (lu : `BitcoinJob.IsCanonicalBitcoin`).
- **Liens** : celui d'un bloc doit contenir `$hash$` ou `$height$` ; ceux d'une transaction et d'une adresse doivent contenir `{0}` une seule fois et aucune autre accolade, parce que Miningcore les remplit avec `string.Format` et échouerait sur une autre accolade.

### Changer l'algorithme

Le formulaire permet de garder l'algorithme de preuve de travail du modèle, ou d'en choisir un autre parmi :

- ceux qu'utilisent les monnaies de la famille « bitcoin » de la liste de Miningcore, écrits comme ils le sont dans cette liste, paramètres compris (44 sur le laboratoire, par exemple `scrypt (1024, 1)`) ;
- ceux que la copie de Miningcore de la pool ajoute et qu'aucune monnaie de la liste n'utilise : `quark`, `c11`, `nist5`, `x15` à partir de la version `xtrapool-1`. Le service lit la version installée dans la note que le script d'installation laisse à côté du programme (`.xtrapool-source`) ; avec un autre Miningcore, ces quatre algorithmes ne sont pas proposés. La correspondance version → algorithmes est écrite dans le code du service (`src/define.rs`) et sera complétée à chaque version de la copie.

`odocrypt` n'est pas proposé : Miningcore le lie à d'autres réglages de la définition (hauteurs d'activation par réseau) et refuse de démarrer sinon. Pour une monnaie odocrypt, prendre pour modèle une monnaie qui l'utilise, sans changer l'algorithme.

Quand l'algorithme est changé, deux réglages sont à donner :

- **L'identifiant de bloc** : SHA-256d de l'en-tête, ou le même algorithme que la preuve de travail. Aucune valeur par défaut : c'est une règle de la monnaie, et les deux se rencontrent dans la liste de Miningcore (74 et 67 monnaies de la famille). Après avoir soumis un bloc, Miningcore le recherche auprès du nœud sous cet identifiant ; avec le mauvais choix, il compte comme échoués des blocs que le nœud a acceptés (constaté, voir les essais). Le réglage `posBlockHasher` du modèle n'est alors pas repris : Miningcore utilise l'identifiant choisi (lu : `PoSBlockHasherValue ?? BlockHasherValue`).
- **Le multiplicateur de parts** : convention entre la pool et les logiciels de minage d'un algorithme. Le champ est rempli avec la valeur du modèle ; un tableau dans la page donne, pour chaque algorithme, les valeurs des monnaies de la liste. Pour `quark`, `c11`, `nist5` et `x15`, la liste ne donne aucune valeur.

### Supprimer une définition

Depuis la même page, tant que la monnaie n'est pas minée. Sinon, il faut d'abord retirer la monnaie (« Retirer une monnaie »). Il n'y a pas d'écran de modification : supprimer puis définir de nouveau.

### Ce qui est vérifié, et quand

Le formulaire contrôle la forme de la saisie. **Il ne peut pas vérifier que la définition correspond à la monnaie** : elle n'est mise à l'épreuve qu'à « Ajouter une monnaie », quand Miningcore démarre la pool sur le nœud. Si Miningcore ne démarre pas avec elle, l'ajout échoue et l'état précédent est rétabli, comme pour tout autre ajout ; les mineurs sont déconnectés pendant ce temps.

### Essais sur le laboratoire (09/12/2026)

Miningcore `xtrapool-1`, nœud Bitcoin de la chaîne de test privée (regtest). Aucune monnaie réelle n'a été définie : les monnaies d'essai sont des copies de Bitcoin pointées sur ce nœud.

| Essai | Résultat |
| --- | --- |
| 15 saisies refusées : identifiant, nom ou symbole déjà pris, identifiant mal formé, modèle d'une autre famille, liens mal formés, adresse `javascript:`, algorithme changé sans identifiant de bloc et l'inverse, algorithme inconnu, multiplicateur nul, modèle odocrypt avec changement d'algorithme, jeton faux, pas de session | Refusées, aucun fichier écrit |
| « Labcoin », copie de Bitcoin avec site et liens | Fichier écrit (0640, `xtrapool-admin:miningcore`), lisible par le compte de Miningcore ; `config.json` inchangé ; aucune alerte au tableau de bord |
| Ajout de Labcoin, solo et PPLNS | 7,0 s. Journal de Miningcore : 226 monnaies chargées depuis les deux fichiers. Pools `lab-solo` et `lab-pplns` servies |
| Minage de Labcoin | 3 parts par port, 6 blocs acceptés par le nœud sous les identifiants enregistrés par la pool, confirmés après maturité. Paiements : 148,5003 au mineur du solo (99 % des 3 blocs) ; 123,75 au mineur du PPLNS (une partie des premiers blocs n'est attribuée à personne au démarrage d'une pool PPLNS : effet déjà relevé dans `Rapport_test_regtest.md`). Liens de l'API construits avec ceux de la définition |
| Algorithme `quark`, identifiant de bloc SHA-256d | La pool démarre, l'API annonce « Quark ». Mineur de test en quark : 6 parts acceptées, 0 refusée. Les 5 blocs que le nœud a acceptés pendant cet essai et le suivant sont enregistrés sous l'identifiant que le nœud leur donne |
| Même pool, mineur en SHA-256d | Sur 3 parts, 1 refusée (« low difficulty », difficulté calculée 2,3 × 10⁻¹⁰) et 2 acceptées. Sur cette chaîne de test, un hachage quelconque satisfait la cible du réseau une fois sur deux, et Miningcore traite à part une part candidate au bloc. Sur la pool SHA-256d, le même mineur n'a aucun refus |
| Algorithme `quark`, identifiant de bloc quark (faux pour ce nœud) | 8 parts acceptées. Le nœud a accepté 4 blocs, payés à l'adresse de la pool ; la pool en a enregistré 0 (« block was not found after submission ») |
| Suppression d'une définition minée, ou inconnue | Refusée |
| Retrait d'une monnaie définie qui doit encore des blocs | Refusé |
| Retrait d'une monnaie définie, puis suppression de sa définition | Retirée en 6,0 s ; `coinTemplates` reste dans `config.json` tant qu'une autre monnaie définie est minée |
| Définition que Miningcore ne peut pas faire tourner (`verthash`, sans son fichier de données) | Ajout en échec après le délai de contrôle, retour arrière : `config.json` identique à celui d'avant, les 9 pools de nouveau servies. Interruption : 158 s |
| Pages pilotées dans Chrome sans affichage (`outils-labo/ui_define_check.py`) | 16 contrôles passés, aucune erreur de console ; un nom contenant des balises est affiché comme du texte |

Limites de ces essais :

- Le mineur de test calcule quark avec la bibliothèque de Miningcore : l'essai montre que Miningcore valide les parts avec l'algorithme de la définition, pas que la fonction est juste. Sa justesse a été établie à part, contre les blocs d'origine de Dimecoin et de Quark (voir `Algorithmes_de_minage.md`).
- **Aucun nœud d'une monnaie quark, c11, nist5 ou x15 n'a été utilisé** : une pool complète sur une telle monnaie reste à essayer. `c11`, `nist5` et `x15` n'ont pas été essayés en pool du tout.
- Seul le modèle Bitcoin a servi à miner. Les modèles à masternodes, MWEB, etc. sont copiés tels quels, sans essai.
- `verthash` demande un fichier de données que les pages ne règlent pas : une pool sur cet algorithme ne démarre pas (constaté ci-dessus ; vrai aussi pour Vertcoin dans « Ajouter une monnaie »).

## Adresse de connexion des mineurs

Ajouté le 15/12/2026, à la demande d'Olivier, pour donner à la pool un second nom (`xtrapool.net`) sans modifier de fichier. Sur la page « Réglages de la pool » depuis le 17/12/2026 (auparavant sur le tableau de bord), sous le nom de la pool : le nom d'hôte ou l'adresse IPv4 que le site affiche devant chaque port de minage (`stratum+tcp://NOM:PORT`).

- **C'est un affichage.** Le changer ne redémarre pas Miningcore et ne coupe aucun mineur ; les mineurs déjà réglés sur un autre nom qui pointe vers le serveur continuent de fonctionner. Les ports de minage vont droit à Miningcore, sans certificat.
- **Le service ne vérifie pas que le nom pointe vers le serveur** : c'est à contrôler dans le DNS avant de le saisir.
- Passe par « Vérifier les changements », comme le nom de la pool. La valeur est gardée dans `state.json` (`stratumHost`) et écrite dans `site.json`.
- Champ vidé, ou nom donné à l'installation : retour au réglage `stratum_host` de `admin.json`, et rien n'est gardé dans `state.json`.
- Refusé : une adresse avec « http:// », un port, un espace, un caractère autre que lettres sans accent, chiffres, tirets et points.
- Le nom sous lequel le site lui-même répond (HTTPS) ne se règle pas ici : c'est le serveur web placé devant (Caddy sur le VPS, ou la configuration nginx) qui le décide.

Essayé le 15/12/2026 sur le laboratoire, par requêtes HTTP sur le service lancé seul :

| Essai | Résultat |
| --- | --- |
| « https://xtrapool.net », « xtrapool.net:3339 » | Refusés, rien de changé |
| Le nom déjà en place | « Aucun changement » |
| `xtrapool.net` | « Adresse de connexion des mineurs : « pool.lan » → « xtrapool.net » », « Aucun redémarrage nécessaire » ; appliqué : `site.json` et `state.json` portent le nouveau nom, la configuration de Miningcore est inchangée, Miningcore n'est pas touché |
| Formulaire sans ce champ (page ouverte avant la mise à jour) | Le nom en place est gardé |
| Champ vidé | Retour au nom de l'installation ; `state.json` ne porte plus le champ |
| Redémarrage du service | Le nom saisi est toujours dans `site.json` et dans la page |

Non essayé : la page dans un navigateur ; le site public lisant ce `site.json` (il affichait déjà la valeur de ce champ, inchangé) ; un serveur réel.

## Retirer une monnaie

Page « Retirer une monnaie » (`/admin/coins/remove`). Seules les monnaies ajoutées depuis la page y figurent ; celles écrites dans la configuration de référence se désactivent par leur case à cocher.

- Le retrait est refusé tant que la pool doit quelque chose pour cette monnaie (bloc en attente de maturité ou solde payable), et aussi quand la base n'a pas pu être lue.
- Une case de confirmation est exigée.
- Les pools sont retirées de `pools.json`, l'accès au nœud de `nodes.json`, puis la séquence habituelle s'applique. L'historique (parts, blocs, paiements) reste dans la base.
- Retirer la dernière monnaie retire la configuration de Miningcore et l'arrête.
- Depuis le 17/12/2026, les frais, les paiements minimums, les ports, les difficultés et les ports chiffrés d'une monnaie ajoutée se modifient sans la retirer (« Réglages d'une monnaie », plus haut). Pour le reste (adresse de la pool, modes solo et PPLNS, adresse d'écoute), il faut la retirer puis l'ajouter de nouveau, ce qui n'est possible que lorsque la pool ne lui doit plus rien.

Essais sur le laboratoire :

| Essai | Résultat |
| --- | --- |
| Monnaie avec 5 blocs en attente | Refusé |
| Sans la case de confirmation, sans jeton, sans session | Refusé |
| Monnaie ajoutée par erreur, un mineur connecté sur une autre pool | Retirée en 7,2 s ; les autres pools de nouveau servies |
| Dernière monnaie | Configuration retirée, Miningcore arrêté, tableau de bord et `site.json` sans monnaie |
| Changer le nom de la pool sans aucune monnaie | Accepté, sans redémarrage |

## Modifier les difficultés

Page « Difficultés » (`/admin/coins/difficulty`), ajoutée le 09/12/2026 ; **depuis le 17/12/2026 ces champs sont dans la page de réglages de chaque monnaie** (« Monnaies », puis « Régler »), avec les mêmes contrôles. Pour chaque monnaie ajoutée depuis la page et chacun de ses ports de minage : la difficulté de départ (celle qu'un mineur reçoit à sa connexion) et la difficulté minimale de l'ajustement automatique. Les monnaies écrites dans la configuration de référence n'y figurent pas.

- Mêmes contrôles qu'à l'ajout : nombres positifs, minimale au plus égale à celle de départ ; pour la famille Monero, nombres entiers de 1 à 42 524 428. Une difficulté de départ au-dessus de la difficulté maximale du port (`maxDiff`, quand le fichier en porte une) est refusée : Miningcore ne démarrerait pas.
- Seuls `difficulty` et `varDiff.minDiff` des ports sont réécrits dans `pools.json`. Le reste de la pool n'est pas touché.
- Saisie identique aux valeurs en place : « Aucun changement », rien n'est redémarré.
- Sinon, séquence habituelle : écriture, redémarrage de Miningcore, contrôle, retour arrière automatique. En cas d'échec, les difficultés précédentes sont rétablies dans `pools.json`.
- **Appliquer redémarre Miningcore : tous les mineurs sont déconnectés**, de quelques secondes à une minute environ. C'est aussi le cas pour une monnaie décochée : ses pools restent déclarées tant qu'elles doivent quelque chose, et le fichier de Miningcore change.
- La page ne refuse pas une difficulté de départ basse : elle rappelle seulement, pour la famille Monero, ce qu'une difficulté trop basse provoque (essai réel de la section Monero) et les valeurs de l'exemple du fork.

Essais du 09/12/2026, sur un banc sans nœud ni Miningcore (`outils-labo/difficulty_bench.sh`) : le vrai service, les pools d'un serveur où Bitcoin et Monero ont été ajoutés avec toutes les difficultés à 1, et un programme qui tient la place de Miningcore (`outils-labo/fake_miningcore.py` : il liste les pools activées et ouvre leurs ports, rien de plus). Pages pilotées dans Chrome sans affichage (`outils-labo/ui_difficulty_check.py`), 29 contrôles passés :

| Essai | Résultat |
| --- | --- |
| Page | Un formulaire par monnaie ajoutée, un bloc par port, valeurs en place affichées |
| Saisie identique | « Aucun changement », aucun redémarrage |
| Monero : nombre à virgule, au-dessus de 42 524 428, minimale au-dessus du départ, zéro, texte | Refusé avec la raison, `pools.json` inchangé, aucun redémarrage |
| Champ vide ou absent, monnaie non ajoutée depuis la page, monnaie absente, jeton faux, pas de session | Refusé |
| Monero, les deux ports de 1 / 1 à 25 000 / 1 000 | Appliqué, un redémarrage ; valeurs dans `pools.json`, dans `config.json` et annoncées par le programme de remplacement ; configuration précédente gardée dans `config.json.previous` ; rien d'autre de changé dans `pools.json` ; aucune alerte au tableau de bord |
| Le programme de remplacement refuse de démarrer avec la nouvelle valeur | Échec après le délai de contrôle, retour arrière : valeurs précédentes dans `pools.json` et `config.json`, pools de nouveau servies |
| Bitcoin, un port à 0,5 / 0,25 (saisi avec une virgule) | Appliqué |
| Monnaie décochée au tableau de bord | Valeurs enregistrées et écrites ; ses ports de minage restent fermés |

**Non essayé : avec Miningcore.** Ce banc montre que la page écrit les valeurs là où « Ajouter une monnaie » les écrit, et que la séquence de redémarrage et de retour arrière fonctionne ; il ne montre pas que Miningcore redémarre avec elles ni qu'un mineur reçoit la nouvelle difficulté. Les réglages modifiés sont ceux que Miningcore a déjà lus sur le laboratoire à chaque ajout de monnaie, et les contrôles de la page reprennent ceux de son code (`VarDiffConfigValidator`, `CryptonoteDifficulty.ValidatePool`). Reste à constater sur un serveur réel.

**Essayée avec Miningcore sur le laboratoire le 09/12/2026**, avec Kaspa : port solo passé de 4 / 2 à 256 / 128 en 14,5 s, valeurs annoncées par l'API de Miningcore, parts acceptées ensuite ; retour à 4 / 2 en 11,2 s.

**Utilisée sur le serveur d'Olivier le 09/12/2026**, d'après ses messages (aucun journal ni page de résultat relu) : difficulté de départ portée à 10 000 pour toutes les pools créées, Bitcoin et Monero. Le mineur Monero connecté ensuite a vu sa difficulté augmenter. C'est le premier constat que Miningcore redémarre avec des valeurs écrites par cette page et qu'un mineur les reçoit. Non précisé : les difficultés minimales, la durée du redémarrage. Aucun mineur Bitcoin n'a été signalé.

## Ports de minage chiffrés (TLS)

Ajouté le 16/12/2026, à la demande d'Olivier. Choix d'Olivier : un certificat privé de longue durée, et des ports chiffrés séparés des ports actuels, au numéro du port de minage plus 20000 (3333 → 23333, 3334 → 23334…).

### Fonctionnement

- **Miningcore chiffre lui-même** : un port qui porte `tls` et le chemin d'un fichier PKCS#12 (`tlsPfxFile`) n'accepte que des connexions chiffrées (lu dans son code : `StratumServer`, `PoolEndpoint`). Rien n'est placé devant lui.
- **Le certificat** est créé une fois par le script d'installation : `stratum-tls.pfx`, dans le dossier de la configuration que lit Miningcore (`/var/lib/xtrapool-admin/miningcore/`), sans mot de passe, lisible par le service et par Miningcore seulement, valable 10 ans. Son empreinte SHA-256 est écrite à côté (`stratum-tls.fingerprint`). Le script ne le remplace jamais : des mineurs peuvent avoir enregistré son empreinte.
- **Un port chiffré est le jumeau d'un port de minage** : mêmes réglages, numéro plus 20000, nom suivi de « TLS ». Il est reconstruit à partir de son port à chaque changement : ses difficultés suivent toujours celles du port, et il ne figure pas dans la liste des difficultés.
- **Les ports actuels restent ouverts** : rien ne change pour les mineurs en place, ni pour les machines qui ne savent pas chiffrer.
- Ouvrir ou fermer des ports chiffrés redémarre Miningcore, comme un changement de difficulté.

### Dans les pages

- Page de réglages de la monnaie (« Difficultés et ports chiffrés » jusqu'au 16/12/2026) : pour chaque monnaie ajoutée depuis la page, une case « Ouvrir un port chiffré à côté de chaque port de minage ». Elle vaut pour toutes les pools de la monnaie.
- « Ajouter une monnaie » : la même case, pour ouvrir les ports chiffrés dès l'ajout.
- Sans le certificat, la page le dit et donne la commande qui le crée (`sudo installation/install.sh`) ; cocher la case est alors refusé.
- Refusé aussi, avant tout redémarrage : un port chiffré dont le numéro dépasserait 65535, ou déjà pris par une autre pool ou par un autre programme du serveur.
- **Le pare-feu du serveur n'est pas réglé par le service** : chaque port chiffré est à ouvrir à la main (`ufw allow 23333/tcp`).

### Côté mineur

- XMRig et ses dérivés : option `--tls`, sur le port chiffré. Le site affiche l'adresse en `stratum+ssl://`.
- Le certificat est privé : par défaut le mineur chiffre sans vérifier à qui il parle. Pour le vérifier, il exige l'empreinte : `--tls-fingerprint EMPREINTE`. L'empreinte est affichée dans la page d'administration et sur le site, sous l'adresse chiffrée.
- Une connexion non chiffrée sur un port chiffré, ou chiffrée sur un port ordinaire, est coupée par Miningcore.

### Essais du 16/12/2026

Sur le laboratoire : Miningcore `xtrapool-5`, Zecnero sur une chaîne privée, `xmrig-zecnero` 6.26.0, service lancé seul et piloté par requêtes HTTP.

| Essai | Résultat |
| --- | --- |
| Le passage du script d'installation qui crée le certificat, deux fois | Créé la première fois (fichiers en 0640, `xtrapool-admin:miningcore`, lisibles par le compte de Miningcore, pas par celui de nginx ; valable jusqu'en 2036) ; « non modifié » la seconde |
| Case cochée sans certificat | Refusé, rien de changé |
| Case cochée, le port 23352 étant occupé par un autre programme | Refusé, rien de changé |
| Case non cochée, rien d'autre de changé | « Aucun changement » |
| Case cochée | Appliqué en 6,2 s : ports 23351 et 23352 ouverts, annoncés chiffrés par l'API de Miningcore, empreinte dans `site.json` |
| `xmrig-zecnero --tls` sur le port chiffré | Connexion en TLS 1.3, parts acceptées |
| Idem avec l'empreinte publiée ; avec une empreinte fausse | Parts acceptées ; connexion refusée par le mineur |
| Sans `--tls` sur le port chiffré ; avec `--tls` sur le port ordinaire | Aucune connexion utilisable |
| Minage sur le port ordinaire, ports chiffrés ouverts | Parts acceptées |
| Difficulté du port ordinaire changée, depuis un formulaire sans la case (page ouverte avant cette version) | Le port chiffré prend la même difficulté et reste ouvert |
| Page « Difficultés et ports chiffrés » | Seuls les ports ordinaires ont des champs de difficulté ; la case est cochée |
| Case décochée | Appliqué en 6,8 s : ports chiffrés fermés, plus aucune trace dans `pools.json` ni dans `config.json` |
| Site public dans Chrome sans affichage, avec un `site.json` portant les ports chiffrés et l'empreinte | Page de la monnaie : « Pool address » en `stratum+tcp://…:3352`, « Pool address (TLS) » en `stratum+ssl://…:23352`, puis « TLS fingerprint » avec l'empreinte ; aucune erreur de console |

Non essayé :

- la case de « Ajouter une monnaie » (elle utilise la même fonction que la page des difficultés ; aucune monnaie n'a été ajoutée avec elle) ;
- les pages d'administration dans un navigateur (pilotées par requêtes HTTP seulement) ;
- une autre famille que Zecnero, un autre logiciel de minage que `xmrig-zecnero`, une machine de minage Bitcoin ;
- un serveur réel, le pare-feu, la charge avec beaucoup de mineurs chiffrés.

Un des redémarrages de cet essai a pris 55 s au lieu de 6 : un mineur venait d'être connecté (voir « Durée réelle d'un redémarrage »).

## Confirmations avant de créditer un bloc

Ajouté le 12/12/2026, à la demande d'Olivier : pouvoir créditer et payer les mineurs après quelques confirmations (6 sur Bitcoin), comme le font les grandes pools, au lieu d'attendre la maturité du bloc.

### Ce que c'est, et ce que cela engage

- **La règle du réseau ne change pas.** La récompense d'un bloc n'est dépensable qu'après sa maturité (100 blocs sur Bitcoin : `COINBASE_MATURITY` dans le code de Bitcoin Core ; vérifié le 12/12/2026 sur un nœud de test, qui refuse la dépense à 1, 6 et 99 confirmations et l'accepte à 100). Par défaut, Miningcore attend cette maturité avant de créditer le bloc aux mineurs (102 confirmations pour Bitcoin et Litecoin, 251 pour Dogecoin).
- **Avec ce réglage, le bloc est crédité plus tôt et les mineurs sont payés avec d'autres fonds** : ceux que le portefeuille de la pool peut déjà dépenser (récompenses de blocs plus anciens, ou réserve déposée par l'exploitant). S'il n'y en a pas assez, le portefeuille refuse le paiement, les soldes sont conservés et Miningcore réessaie au cycle suivant.
- **Le risque est pour la pool** : si un bloc déjà crédité devient orphelin, ce qui a été payé pour lui est perdu.

### Dans Miningcore (copie de la pool, version `xtrapool-3`)

Réglage de pool `creditImmatureRewards`, absent par défaut, à côté de `minimumConfirmations`. Quand il est à `true`, le bloc est crédité dès que le portefeuille lui donne `minimumConfirmations` confirmations, même si le portefeuille dit encore sa récompense « immature ». Le reste est inchangé : contrôles sur la réponse du portefeuille, et vérification séparée auprès du nœud que le bloc est bien dans la chaîne, à la bonne hauteur et à la bonne profondeur. Le montant crédité est ce que le bloc paie à l'adresse de la pool (le portefeuille n'annonce aucun crédit avant la maturité). Familles concernées : celles que Miningcore traite par ce même code (bitcoin, progpow, equihash). Détail : `docs/custodial-confirmation-policy.md` de la copie.

### Dans la page « Difficultés »

Pour chaque monnaie de ces familles ajoutée depuis la page et ayant une pool qui détient les récompenses (toutes sauf le solo direct) : un champ « Confirmations avant de créditer un bloc ».

- Vide : comportement de Miningcore (maturité du réseau). Un nombre entier de 1 à 10 000 : écrit `minimumConfirmations` et `creditImmatureRewards` dans les pools de la monnaie qui détiennent les récompenses ; vider le champ retire les deux.
- Le champ n'est proposé que si le Miningcore installé est en version `xtrapool-3` ou suivante ; sinon la page dit comment le mettre à jour.
- Repères d'Olivier, rappelés dans la page : 6 pour des blocs de 10 minutes ou plus, 15 entre 5 et 10 minutes, 20 entre 2 et 5 minutes, 30 en dessous de 2 minutes. La page ne connaît pas la durée d'un bloc de chaque monnaie : le nombre est à saisir.
- Appliquer redémarre Miningcore, comme pour les difficultés.

### Essais du 12/12/2026

Tests de Miningcore : 15 cas ajoutés à sa suite (`CustodialConfirmation_CreditImmatureRewards_*`) ; les 245 tests du gestionnaire de paiement de la famille Bitcoin réussissent. L'essai du laboratoire ci-dessous a été fait avec la modification compilée sur la base `xtrapool-1` ; reportée ensuite sur la base `xtrapool-2` pour devenir `xtrapool-3`, elle y passe les mêmes 245 tests mais n'a pas été rejouée sur le laboratoire.

Sur le laboratoire, à travers nginx, Litecoin sur une chaîne privée, pool PPLNS, Miningcore compilé avec la modification :

| Essai | Résultat |
| --- | --- |
| Saisies 0, 6.5, « abc », 10001 ; champ envoyé pour Monero | Refusées, rien de changé |
| Champ vide | « Aucun changement » |
| 6 pour Litecoin | Appliqué en 13,9 s ; `minimumConfirmations` 6 et `creditImmatureRewards` dans la pool PPLNS de Litecoin, rien dans les pools Bitcoin |
| 3 blocs trouvés par deux mineurs, puis 8 à 10 blocs de plus sur la chaîne | Les 3 blocs passent à « confirmé » avec 9, 10 et 11 confirmations, leur récompense étant encore « immature » pour le portefeuille ; 25 LTC chacun |
| Soldes | 24,75 LTC par bloc aux mineurs et 0,25 LTC aux frais (1 %), mêmes règles qu'à la maturité |
| Paiement | Une transaction, envoyée au même cycle depuis les fonds dépensables du portefeuille : 61,875 et 12,375 LTC aux mineurs, 0,75 LTC aux frais, total 74,25 LTC, lus dans le portefeuille du nœud |
| Portefeuille sans fonds dépensables (pool Bitcoin du laboratoire, sans ce réglage) | Paiement refusé par le portefeuille (code −6) à chaque cycle, soldes conservés, Miningcore continue |

**Non essayé** : un bloc qui devient orphelin après avoir été crédité ; Bitcoin, Dogecoin et les familles progpow et equihash avec ce réglage (même code, non joué) ; le minage fusionné ; un vrai réseau ; la page pilotée par des clics. Le premier Miningcore compilé avec la modification lisait la récompense dans la fiche du bloc, vide tant qu'il est en attente : l'essai sur le laboratoire l'a montré, et le montant est maintenant lu dans ce que le bloc paie à l'adresse de la pool.

**Incident du laboratoire pendant l'essai** : après le remplacement du programme de Miningcore pendant qu'il tournait, son redémarrage a été refusé (« A durable payout-manager ownership marker remains ») ; remise en route par la procédure du fork (`--recover-payout-ownership`). Sur un serveur, le script d'installation arrête Miningcore avant de remplacer son programme.

## Qui paie les frais des transactions de paiement (18/12/2026)

### Ce que c'est

Payer un mineur est une transaction, et une transaction a des frais de réseau. Ce ne sont pas les frais de la pool : les frais de la pool sont la part que l'exploitant garde sur chaque bloc.

Constat par famille, lu dans le code de la copie de Miningcore et dans `ltr-pool` :

| Monnaie | Qui paie les frais de transaction | Réglable |
| --- | --- | --- |
| Famille « bitcoin » de Miningcore (Bitcoin, Bitcoin Cash, Litecoin…) | La pool par défaut ; les mineurs avec `minersPayTxFees` | Oui, case de la page « Réglages d'une monnaie » |
| Bitcoin en solo direct | Personne : le bloc paie le mineur, sans transaction de paiement | Sans objet |
| Monero et sa famille | Les mineurs : 0,03 XMR retenus sur chaque bloc avant le partage (valeur fixe du code) | Non |
| Zecnero | La pool par défaut ; les mineurs avec `minersPayTxFees` (version `xtrapool-6` de Miningcore) | Oui, même case |
| Lataris | La pool avec le programme officiel ; les mineurs avec le payeur modifié (`Olivier1246/lataris`, branche `xtrapool`) | Dans `payout.conf` du conteneur, pas dans cette page |

Quand la pool paie et que ses frais sont à 0 %, son portefeuille ne contient que ce qu'il doit aux mineurs : le paiement est refusé faute de fonds.

### Dans la page « Réglages d'une monnaie »

Case « Faire payer aux mineurs les frais des transactions de paiement », dans le bloc des frais. Elle est proposée pour une monnaie que Miningcore range dans sa famille « bitcoin », et pour Zecnero quand le Miningcore installé est en version `xtrapool-6` ou plus (sinon la page dit quelle mise à jour lancer) ; dans les deux cas il faut une pool détenant les récompenses.

- Cochée : `minersPayTxFees` est écrit dans `paymentProcessing` de chaque pool de la monnaie qui détient les récompenses. Miningcore demande alors au portefeuille (`sendmany`) de retirer les frais des montants envoyés, à parts égales entre les destinataires de la transaction.
- Décochée : le réglage est retiré (comportement par défaut de Miningcore : la pool paie).
- Une pool en solo direct n'est pas touchée.
- Le changement redémarre Miningcore, comme les autres réglages de cette page.

Le mineur reçoit son solde moins sa part des frais ; le site et la base affichent comme payé le solde entier.

**Zecnero, case cochée** (détail dans `docs/zecnero.md` de la copie de Miningcore) :

- Sont retenus : les frais réels de la transaction de paiement, et ceux des transactions qui ont protégé (« shield ») les pièces minées depuis le paiement précédent de la pool.
- Répartition : au prorata du solde payé à chacun dans la transaction.
- Le portefeuille de Zecnero n'a pas d'envoi « frais déduits » et n'annonce ses frais qu'après avoir construit la transaction. Les montants sont donc calculés sur les frais attendus (5 000 unités par action : une par paiement, une pour la monnaie rendue), puis ajustés quand la transaction est définitive : un trop-perçu reste dans le solde du mineur, un manque est reporté sur le paiement suivant.
- Si le portefeuille répond qu'il manque de fonds, le lot est redemandé une fois avec les frais maximum du portefeuille (0,01 ZMR) ; le trop-perçu revient aux mêmes mineurs.
- Les deux pools d'une monnaie partagent un portefeuille : les frais de protection sont retenus sur les mineurs de la pool dont le cycle a fait la protection.
- Le fichier `zecnero-payouts-<pool>.json` change de format (il garde en plus les frais restant à retenir). L'ancien format est relu tel quel ; un Miningcore plus ancien ne sait pas lire le nouveau et arrête ses paiements dessus : ne pas revenir en arrière avec un lot en cours.

### Essais du 18/12/2026 (laboratoire)

Laboratoire à part (`/home/claude/feelab`) : Bitcoin Core 31.1 et Bitcoin Cash Node 29.1.0 (téléchargé sur download.bitcoincashnode.org, somme de contrôle égale à celle des deux listes signées ; signatures non vérifiées), chaînes privées, Miningcore `xtrapool-5`, monnaies ajoutées par la page avec 0 % de frais de pool, solo par la pool et PPLNS.

| Essai | Résultat |
| --- | --- |
| Bitcoin, case décochée, bloc solo de 50 BTC mûr | Paiement refusé à chaque cycle : `sendmany` code −6 (fonds insuffisants) |
| Case cochée depuis la page | « Frais des transactions de paiement : payés par les mineurs. » ; `minersPayTxFees: true` écrit dans les deux pools ; Miningcore redémarré en 5,0 s |
| Cycle suivant, solo | Paiement parti : frais 0,000022 BTC, le mineur reçoit 49,999978 BTC, portefeuille de la pool à 0 ; l'API affiche 50 BTC payés |
| PPLNS, deux mineurs dans la même transaction (100 et 25 BTC dus) | Frais 0,0000614 BTC, 0,0000307 retirés à chacun : 99,9999693 et 24,9999693 BTC reçus |
| Case décochée | « … payés par la pool. » ; réglage retiré des deux pools |
| Même formulaire renvoyé sans changement | « Aucun changement » |
| Bitcoin Cash, case décochée, bloc solo mûr | Refusé, code −6 |
| Bitcoin Cash, case cochée | Solo : frais 0,00000191 BCH retirés au mineur. PPLNS à deux mineurs : frais 0,00000406 BCH, 0,00000203 retirés à chacun |
| Tests du service | 115 réussis, dont 2 nouveaux (réglage écrit et retiré ; case proposée à la seule famille « bitcoin ») |

Constats annexes :

- La page refuse une adresse de pool Bitcoin Cash au format « cashaddr » avec son préfixe (`bchreg:…`), et Miningcore ne démarre pas avec ce format sans préfixe : la pool Bitcoin Cash demande une adresse à l'ancien format. Sur le laboratoire, le nœud a été lancé avec `usecashaddr=0`.
- En PPLNS, sur le laboratoire, 25 BTC d'un bloc n'ont été attribués à personne et sont restés dans le portefeuille (effet de la fenêtre au démarrage d'une pool).

**Non essayé** : le réseau principal ; une autre monnaie de la famille que Bitcoin et Bitcoin Cash ; un paiement dont la part de frais dépasserait le montant dû à un mineur ; les familles equihash et progpow (la case ne leur est pas proposée).

### Essais du 18/12/2026, Zecnero (laboratoire)

Regtest aux règles du réseau principal, `zecnerod` 1.0.0, `zecnero-wallet` 0.4.2, Miningcore de la branche `zecnero-miners-pay-fees`, deux pools, portefeuille qui détenait plus que ce qu'il devait.

| Essai | Résultat |
| --- | --- |
| Page, Miningcore marqué `xtrapool-6` : frais de pool 1 % → 0 %, case cochée | « Frais de la pool : 1 % → 0 %. », « Frais des transactions de paiement : payés par les mineurs. » ; `minersPayTxFees: true` dans les deux pools ; redémarrage en 6,2 s |
| Lot d'avant la mise à jour, encore en cours | Relu dans l'ancien format et soldé tel quel |
| Réponses du portefeuille | `fee` présent pour `send` et `shield` : 0,00015 ZMR pour deux paiements, 0,0001 pour un, comme attendu |
| Trois protections (0,0003, 0,0002 et 0,00165 ZMR) puis un paiement à deux mineurs | 0,0023 ZMR retenus : 131 429 et 98 571 unités pour des soldes de 6,25015 et 4,68764981 ZMR |
| Lot construit pendant que le précédent était en cours | Ne retient que ses propres frais |
| Bilan | Reçu par le portefeuille des mineurs : 20,31062613 ZMR ; frais retenus : 0,00232368 ; débité : 20,31294981, soit la somme des deux |
| Tests de la famille dans Miningcore | 84 réussis ; 13 fonctions de test nouvelles |

**Non essayé avec un vrai portefeuille** (essayé avec un portefeuille simulé seulement) : un portefeuille qui détient exactement ce qu'il doit ; la seconde demande aux frais maximum ; des frais réels inférieurs ou supérieurs aux frais attendus ; une transaction refusée ou expirée. **Non essayé** : le réseau principal.

## Accès aux nœuds des monnaies

Page « Accès aux nœuds » (`/admin/nodes`), ajoutée le 08/12/2026 : pour chaque monnaie, adresse du nœud, port RPC, identifiant, mot de passe, connexion chiffrée ou non, et annonce des blocs par ZMQ. Plus besoin de modifier un fichier pour pointer une monnaie vers un nœud du réseau local ou d'Internet.

**Depuis le 17/12/2026 la page est une liste**, à la demande d'Olivier : une ligne par monnaie, modifiable sur place, avec son propre bouton « Appliquer ». Colonnes : monnaie (avec les pairs et la hauteur que Miningcore annonce), nœud (adresse, port), identification (identifiant et mot de passe RPC, ou « sans identifiant »), portefeuille (adresse, port, jeton ou mot de passe du portefeuille, ou « celui du nœud »), options (connexion chiffrée, annonce des blocs par ZMQ). Ce sont les mêmes champs et les mêmes contrôles qu'avant ; les explications par famille sont repliées sous la liste. Chaque ligne est son propre formulaire (attribut `form` des champs), toujours sans script.

Essayé le 17/12/2026 sur le laboratoire, par des clics dans Chrome sans affichage, avec trois lignes (Bitcoin, Monero, Zecnero) : ligne Zecnero inchangée, « Aucun changement » ; port du nœud Zecnero faux, mauvais mot de passe RPC de Bitcoin, port du nœud Bitcoin faux, nœud Monero éteint : refusés avant tout redémarrage, chacun avec les seules valeurs de sa ligne. Par requêtes HTTP : jeton Zecnero faux refusé ; nœud Zecnero joint par une autre adresse, appliqué avec redémarrage, puis retour. Page regardée à la largeur d'un ordinateur et d'un téléphone. Non essayé : un changement appliqué pour Bitcoin ou Monero depuis la liste (leurs pools du laboratoire étaient des lignes d'affichage, sans Miningcore derrière) ; la famille Kaspa dans la liste ; un serveur réel.

- Le réglage vaut pour toutes les pools de la monnaie. Pour Bitcoin, Litecoin et Dogecoin, le portefeuille est celui du nœud : il suit le même réglage.
- La configuration de référence n'est pas modifiée. Les accès saisis sont gardés dans `nodes.json` (dossier d'état du service, lisible par lui seul) et appliqués par-dessus à chaque génération.
- Le mot de passe enregistré n'est jamais renvoyé dans la page. Champ laissé vide = mot de passe inchangé.
- **Avant tout redémarrage, le service interroge lui-même le nœud.** Adresse fausse, port faux, mot de passe refusé, serveur non autorisé par le nœud : le changement est refusé avec la raison, sans toucher à Miningcore ni aux mineurs.
- Ensuite : même séquence que pour les cases à cocher (écriture, redémarrage, contrôle, retour arrière automatique). En cas d'échec, l'accès précédent est rétabli dans `nodes.json`.
- **Connexion chiffrée** : depuis le 08/12/2026 le service a un client TLS et interroge aussi le nœud à l'avance dans ce cas. Le certificat est vérifié avec les autorités de certification du serveur, comme le fait Miningcore.
- **Le portefeuille du nouveau nœud doit tenir les adresses de la pool** (familles Bitcoin, progpow et equihash ; ajouté le 10/12/2026) : l'adresse de chaque pool qui détient les récompenses avant de les payer (toutes sauf le solo direct), et l'adresse protégée s'il y en a une. Sinon le changement est refusé avant tout redémarrage. Miningcore, lui, démarre quand même dans ce cas, avec un simple avertissement dans son journal, et les paiements échoueraient.
- **Monero et sa famille** : le formulaire demande l'adresse et le port du nœud et ceux du service de portefeuille, sans identifiant. Avant d'appliquer, le service vérifie que le nœud répond et que le portefeuille ouvert par le service de portefeuille est bien celui de la pool. La connexion chiffrée n'est proposée que vers le nœud et n'a pas été essayée pour cette famille.
- **Kaspa et sa famille** : le formulaire demande l'adresse et le port du nœud, ceux du service de portefeuille, et le mot de passe du portefeuille (champ laissé vide = inchangé). Avant d'appliquer, le service refait les contrôles de l'ajout : nœud prêt, adresse de la pool tenue par le service de portefeuille, mot de passe accepté. Les noms des services gRPC ne se changent pas ici. Essais : section « Kaspa et sa famille ».
- **Zecnero** (ajouté le 13/12/2026) : le formulaire demande l'adresse et le port du nœud (sans identifiant), ceux du service de portefeuille, et son jeton (champ laissé vide = inchangé). Avant d'appliquer, le service refait les contrôles de l'ajout : nœud qui donne du travail, jeton accepté, adresse de la pool tenue par le portefeuille. Essais : section « Zecnero ».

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
| 10/12/2026 — Zcash pointé vers un second nœud dont le portefeuille ne tient pas les adresses de la pool | Avant le contrôle : accepté, Miningcore démarré sans erreur. Après : refusé en moins d'une seconde, rien de changé |
| 10/12/2026 — Litecoin pointé vers le nœud Bitcoin | Refusé, rien de changé |
| 10/12/2026 — Litecoin (pool PPLNS) vers son propre nœud par un autre nom, puis retour | Appliqué en 12,9 s puis 13,4 s |

Non couvert : les monnaies à service de portefeuille séparé autres que les familles Monero et Kaspa (Beam, Conceal).

## Pools à côté de Miningcore : Lataris, FIZZY (22/12/2026)

Demande d'Olivier du 21/12/2026 : voir dans l'administration les monnaies qui ne passent pas par Miningcore. Ses choix : voir, et afficher ou masquer sur le site ; dans la liste « Monnaies » ; leurs mineurs comptés dans la tuile, pas leur puissance ; leurs ports dans « Accès aux nœuds », pour information.

### Ce que le service fait, et ce qu'il ne fait pas

Il **lit**. La liste de ces pools est celle que l'installation écrit pour le site (`external.json`) ; l'adresse locale où lire chacune est celle que l'installation écrit pour l'API publique (`/etc/xtrapool/api.json`, clé `sources`). Le service interroge ces adresses comme le font le site et l'API publique : la pool elle-même (`ltr-pool`, ou le relais de la pool FIZZY), et le second document quand il existe (service `xtrapool-ltr`, ou nœud FIZZY). Sans ces deux fichiers, rien n'apparaît et les pages sont celles d'avant.

Il **ne peut pas** changer ces pools : leurs frais, leurs paiements, leur nœud et leur portefeuille se règlent où elles tournent. Chaque page le dit dans un encadré « Se règle ailleurs ». Il ne peut ni arrêter ni redémarrer leurs services : aucune permission n'a été ajoutée.

Ce qu'il **change** ne touche que ce que le site et l'API publique disent :

| Choix | Où | Effet |
| --- | --- | --- |
| Afficher ou masquer la pool | case de la liste « Monnaies » (puis « Vérifier les changements »), ou page de la pool | Masquée : la pool disparaît du site et de l'API publique. Le port des mineurs reste ouvert, la pool continue de tourner, et l'administration continue de la lire |
| Rythme des paiements, paiement minimum, maturité annoncés | page de la pool, Lataris seulement | Remplacent les valeurs écrites par l'installation. Elles ne changent rien aux paiements réels |

Ces choix sont gardés dans `state.json` (clé `external`, absente tant qu'aucun choix n'est fait) et écrits dans `site.json` sous la même clé. Une valeur égale à celle de l'installation n'est pas gardée : une installation ultérieure qui la change est alors suivie. Un champ vidé reprend la valeur de l'installation. Miningcore n'est jamais redémarré pour un tel choix.

### Dans les pages

- **Tableau de bord** : une ligne par pool dans « Monnaies », marquée « à côté de Miningcore », avec « La pool répond » ou « Le relais répond », la hauteur, les mineurs et la puissance. FIZZY donne une puissance par algorithme miné, et ce qui est dû et en attente. Pour Lataris, ce qui est dû « se lit dans le conteneur » : `ltr-pool` ne tient pas le portefeuille. Une pool qui ne répond pas est signalée en tête de page. La tuile « Mineurs connectés » ajoute leurs mineurs et dit combien.
- **Page d'une pool** (`/admin/external/<id>`, lien « Voir ») : quatre tuiles, puis « Pool », « Réseau », « Paiements », tels que les programmes de la pool les donnent ; pour Lataris, l'état des services `lataris-pool` et `xtrapool-ltr` lu auprès de systemd ; le formulaire « Affichage sur le site » ; « Se règle ailleurs ».
- **Accès aux nœuds** : un tableau « Pools à côté de Miningcore », pour information : port des mineurs, adresses locales lues et si elles répondent, où la pool tourne, ce qui la règle, et l'adresse locale de l'API publique, avec « répond » ou « ne répond pas (non servie ?) ».
- **Ajouter une monnaie, réglages d'une monnaie** : un port de minage (ou un port chiffré) égal à celui d'une de ces pools est refusé en nommant la pool, même pendant qu'elle est arrêtée. Avant cette version il était refusé seulement si un programme l'écoutait à ce moment.

### Écart avec la maquette validée

Le bouton de la page d'une pool s'appelle « Enregistrer » et non « Vérifier les changements » : rien n'est redémarré, il n'y a donc pas d'étape de vérification. La page ajoute l'état des services de Lataris et une tuile « Hauteur ».

### Essais du 22/12/2026 (laboratoire)

Bitcoin Core 31.1 et Bitcoin Cash Node 29.1.0 en chaînes privées, Miningcore `xtrapool-6`, vraie `ltr-pool` (regtest) avec son nœud et le service `xtrapool-ltr`, relais FIZZY joué par `outils-labo/ext_fizzy_stub.py` (les deux documents que la vraie pool et son nœud donnaient sur le serveur le 21/12/2026), site joué par `outils-labo/ext_lab_site.py`, vraie `xtrapool-api`. Contrôle dans Chrome sans affichage : `outils-labo/ui_admin_external_check.py`, 44 contrôles réussis.

| Essai | Résultat |
| --- | --- |
| Liste « Monnaies » | Lataris et FIZZY après les monnaies de Miningcore, marquées, cochées ; tuile : mineurs additionnés, avec leur part |
| Page Lataris renvoyée telle quelle | « Aucun changement », `state.json` identique |
| Rythme « Once A Day » | Refusé (400), rien d'enregistré |
| « twice a day », 12,5 LTR, 1 200 blocs | Appliqué sans redémarrage ; `state.json` et `site.json` portent les trois valeurs ; la page Lataris du site les annonce ; le document `ltr` de l'API publique suit en moins d'une minute |
| FIZZY décochée dans la liste | Aperçu : « affichée sur le site → masquée sur le site », « Aucun redémarrage nécessaire » ; appliqué ; FIZZY disparaît de l'accueil du site, son adresse `#fizzy` n'affiche plus de page, elle quitte la liste de l'API publique en moins d'une minute ; son relais répond toujours ; l'administration l'affiche toujours, case décochée |
| Formulaire « Réglages de la pool » renvoyé tel quel | « Aucun changement », FIZZY reste masquée : un formulaire qui ne liste pas ces pools ne change pas leur état |
| Port de minage de Bitcoin mis à 3341, puis 3343 | Refusé : « celui de la pool Lataris », « celui de la pool FIZZY » (3343 n'était écouté par aucun programme du laboratoire) ; le port de Bitcoin est inchangé |
| Retour : FIZZY recochée depuis sa page, champs de Lataris vidés | `state.json` redevient identique, octet pour octet, à celui du départ ; l'API publique relit les deux pools et le minimum de l'installation |
| Relais FIZZY arrêté | Tableau de bord : « À voir · FIZZY : la pool ne répond pas » ; page : « Ne répond pas » avec la raison, les autres tuiles à « — » ; rien d'autre n'est gêné |
| Pool FIZZY qui annonce ses paiements suspendus (`paused`) | « Paiements : suspendus », avec la note de la pool |
| Réglages sans les deux fichiers | Aucune ligne, aucun tableau, aucune case ; `/admin/external/lataris` : 404 |
| Pool inconnue ; écran de 390 px | 404 « Pool inconnue » ; pas de défilement horizontal |
| Tests du service | 122 réussis |

**Non essayé** : le serveur d'Olivier ; `install.sh` en entier après le déplacement de l'écriture de `/etc/xtrapool/api.json` (ces lignes ont été jouées seules) ; l'état des services lu auprès de systemd (le laboratoire n'a pas systemd : la page y affiche « absent de ce serveur, ou état illisible ») ; la lecture du relais FIZZY à travers le tunnel par le compte `xtrapool-admin` ; une vraie pool FIZZY (jouée par ses deux documents réels) ; nginx et Caddy devant ces pages.


### Canary (24/12/2026)

Canary (`canary-pool` dans `external.json`) s'affiche comme les deux autres : ligne du tableau de bord, page de la pool, case « affichée sur le site », tableau des ports.

- **Tableau de bord** : « La pool répond », hauteur, mineurs des deux modes, puissance en tickets par seconde, dû et en attente.
- **Page de la pool** : programme et version, un mode par ligne (port, puissance, mineurs, machines), frais, blocs, « Travail donné aux mineurs » (en alerte avec la raison quand la pool est en pause), ligne PROXY attendue ou non ; réseau ; paiements, dont « Paiements à vérifier » en rouge s'il y en a. Le service `xtrapool-relay-canary` figure dans « Services sur ce serveur ».
- **Accès aux nœuds** : les deux ports des mineurs. Le second (solo) est réservé lui aussi : un port de minage de Miningcore mis sur l'un ou l'autre est refusé.

Essais : les tests du programme (126 sur 126, dont celui de Canary : lecture, résumé, page, pool en difficulté, second port). **Non essayé : ces pages dans un navigateur** (le laboratoire de l'administration n'a pas été remonté), le serveur d'Olivier.

### Nostra (28/12/2026)

Nostra (`nostra-pool` dans `external.json`) s'affiche comme Canary, dont sa pool publie le même document : ligne du tableau de bord, page de la pool, case « affichée sur le site », tableau des ports (les deux ports des mineurs sont réservés).

- **Tableau de bord** : « La pool répond », « xtrapool-nostra, sur une autre machine », hauteur, mineurs des deux modes, puissance en H/s, dû et en attente.
- **Page de la pool** : programme et version ; « Réseau » seulement s'il n'est pas `nostra-mainnet-1` (en rouge), ou « inconnu » tant que le nœud n'a pas répondu à la pool ; « Preuve de travail » (celle que la pool annonce) ; un mode par ligne ; frais, blocs, « Travail donné aux mineurs », ligne PROXY ; réseau : hauteur, difficulté, pairs du nœud (pas de récompense du prochain bloc, que la pool ne publie pas) ; paiements, dont « Paiements à vérifier », qui renvoie à `register.mjs`.
- **Se règle ailleurs** : frais, paiement minimum, confirmations et ports par `install-pool.sh` sur la machine de la pool ; relais, limite par adresse et mineur à télécharger par `install.sh` ; registre par `register.mjs`.
- **Liens de la monnaie** : « Réglages de la pool », tableau « Liens des monnaies », ligne Nostra, comme pour les autres.

Essais du 28/12/2026 : les tests du programme (131 sur 131, dont celui de Nostra : lecture, résumé, page, réseau inconnu ou autre, pool en pause, paiements coupés, paiement à vérifier, second port). Dans Chrome, sur le laboratoire, le service lancé à la main avec des réglages d'essai et la pool du laboratoire : tableau de bord, page de la pool et ligne des liens, lus et conformes aux chiffres de la pool. **Non essayé** : l'enregistrement de la case et des liens depuis ces pages, le tableau des ports, le serveur d'Olivier.

## Bandeau du site : message et paiements suspendus (23/12/2026)

Le site public a un bandeau d'informations (voir `site-public/README.md`). Deux de ses informations viennent de ce service, par `site.json`.

### Le message de l'opérateur

Page « Réglages de la pool », bloc « Bandeau du site » : une case « Afficher un message », le message (une ligne, 200 caractères au plus), son importance (information ou avertissement) et une date de fin facultative, `JJ/MM/AAAA HH:MM` en heure UTC. La page rappelle l'heure UTC du moment.

- Le changement passe par « Vérifier les changements » puis « Appliquer », comme le nom de la pool. Miningcore n'est pas redémarré.
- Enregistré dans le fichier d'état (`notice` : `shown`, `text`, `level`, `until`). `site.json` ne reçoit `notice` que si la case est cochée et la date non passée.
- Case décochée : le texte reste dans la page pour une prochaine fois, le site ne l'a plus. Champ vidé et case décochée : le message est supprimé.
- Refusés, sans rien enregistrer : case cochée sans texte, texte de plus de 200 caractères, date illisible ou inexistante (31/02), date déjà passée au moment où elle est saisie.
- Seul le formulaire de cette page change le message. Celui du tableau de bord (la liste des monnaies) le laisse tel quel.
- Passé la date de fin, c'est le site qui cesse de l'afficher ; la page le signale par « date passée : il n'est plus affiché ».

### Les paiements suspendus

`site.json` porte `payoutsPaused` (vrai ou faux) : l'interrupteur des paiements de Miningcore, qui vaut pour toutes ses monnaies. Absent tant qu'il n'a pas pu être lu.

- Suspendre ou reprendre depuis la page « Miningcore » récrit `site.json` aussitôt.
- Le service relit l'interrupteur dans la base toutes les 60 secondes (première lecture 5 secondes après son démarrage) et récrit `site.json` s'il dit autre chose : le site suit donc aussi une suspension faite hors de ce service, par Miningcore lui-même sur un incident ou à la main dans la base.
- Une lecture qui échoue ne change rien. Une application de changements en cours repousse l'écriture au tour suivant.
- Cette lecture est une requête par minute sur la base de Miningcore, avec le compte déjà utilisé par le tableau de bord. Rien d'autre n'est écrit que `site.json`.

### Essais du 23/12/2026 (laboratoire)

Tests du service : 125 passés (3 nouveaux : lecture d'une date, formulaire du message, contenu de `site.json`). `cargo clippy` et `cargo fmt --check` sans remarque. Contrôle au navigateur `outils-labo/ui_news_check.py base` : 42 vérifications passées deux fois, état retrouvé identique ; le détail est dans `site-public/README.md`. Suspension faite dans la base hors du service : `site.json` l'a dit environ 25 secondes après.

Non essayé : le serveur réel ; une suspension décidée par Miningcore lui-même (seul l'appel direct à la fonction de la base l'a été).

## Adresse e-mail de contact (25/12/2026)

Page « Réglages de la pool », champ « Adresse e-mail de contact » : l'adresse que le site affiche au pied de chaque page, avec un lien pour écrire. Elle passe par « Vérifier les changements » puis « Appliquer », sans redémarrer Miningcore ; elle est gardée dans le fichier d'état et écrite dans `site.json` (`contactEmail`). Champ vidé : plus d'adresse. Refusée : une saisie qui n'a pas la forme `nom@domaine.tld` (lettres sans accent, chiffres, `. _ % + -` avant le `@`). Le service ne vérifie pas que la boîte existe. Seul le formulaire de cette page la change.

Tests du service : 127 passés (1 nouveau). Contrôle au navigateur : `site-public/README.md`, « Pied de page ».

## Liens des monnaies (27/12/2026)

Page « Réglages de la pool », tableau « Liens des monnaies » : une ligne par monnaie qui a une page sur le site (celles de Miningcore, puis les pools à côté), trois champs — site du projet, explorateur, code source. Le site les affiche sous le titre de la page de la monnaie.

- Passe par « Vérifier les changements » puis « Appliquer », sans redémarrer Miningcore. Gardé dans le fichier d'état (`links`) et écrit dans `site.json` pour les seules monnaies qui ont au moins un lien.
- Une adresse doit être en `https://`, avec un nom d'hôte, 200 caractères au plus, sans espace ; sinon le changement est refusé en nommant la monnaie et le champ. Champ vide : pas de lien.
- **« proposé »** : tant que rien n'a été appliqué pour une monnaie, les champs sont remplis avec ce que le service trouve — pour une monnaie de Miningcore, `website`, `github` et le site de `explorerBlockLink` de sa liste (`coins.json`) ; pour une pool à côté, le dépôt GitHub du mineur que l'installation a écrit dans `external.json`. Ces adresses ne sont pas sur le site tant que le formulaire n'est pas appliqué, et sont à vérifier : l'explorateur proposé est la page d'accueil du site, pas celle de la monnaie (pour Bitcoin, `https://www.blockchain.com/`).
- Appliquer le formulaire enregistre la réponse pour chaque monnaie listée, ligne vidée comprise : une monnaie vidée n'est plus proposée.
- Seul le formulaire de cette page change les liens.

Tests du service : 130 passés (2 nouveaux). Contrôle au navigateur : `site-public/README.md`, « Liens d'une monnaie ». Non essayé : le serveur réel ; une monnaie définie depuis la page ; Canary et Shear dans le tableau.

## Durée réelle d'un redémarrage

Mesuré le 08/12/2026 : le port de minage rouvre en **5,9 s sans mineur connecté, mais en 64 s avec 50 mineurs connectés**. Le fork réserve ses ports de façon exclusive et doit attendre que le système libère les anciennes connexions ; c'est voulu et documenté par lui (`docs/configuration.md`, « Stratum listener reservation »), sans réglage pour le raccourcir. Tout changement appliqué depuis cette page (case à cocher ou accès à un nœud) coupe donc le minage **environ une minute** en conditions réelles. Les 7 à 8 secondes indiquées dans `Specification_activation_monnaies.md` avaient été mesurées sans mineur.

Conséquence corrigée dans le service : le contrôle après redémarrage attendait 60 s au plus et aurait annulé à tort chaque changement ; il attend maintenant 150 s.

Mesures complémentaires du même jour, pendant les essais d'ajout de monnaie : **la durée varie d'un essai à l'autre.** Avec un mineur connecté : 7,2 et 7,4 s. Avec 20 mineurs connectés : une fois plus de 60 s (un contrôle réglé à 30 s pour un autre essai a alors annulé le changement à tort, ce qui confirme l'utilité des 150 s), une fois 5,8 s. La raison de cet écart n'a pas été établie. Les pages annoncent donc « de quelques secondes à une minute environ ».

## Compilation

```bash
cargo test                # 130 tests au 27/12/2026, plus deux essais réservés au laboratoire (`-- --ignored live`)
cargo build --release     # binaire : target/release/xtrapool-admin
```

Compilé et testé avec Rust 1.97. Dépendances directes : `argon2`, `axum`, `bytes`, `h2`, `http`, `libc`, `rustls-native-certs`, `serde`, `serde_json`, `subtle`, `tokio`, `tokio-postgres`, `tokio-rustls`. `h2` (HTTP/2) a été ajoutée pour parler gRPC aux programmes de la famille Kaspa ; `bytes` et `http` étaient déjà utilisées par les autres. La bibliothèque de chiffrement de TLS (`aws-lc-rs`) se compile en C : un compilateur C est nécessaire (le script d'installation l'installe).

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
| `nodes_file` | Fichier où sont gardés les accès aux nœuds saisis dans la page (facultatif ; par défaut `nodes.json` à côté de `state_file`). Contient des mots de passe RPC et, pour la famille Kaspa, le mot de passe du portefeuille. |
| `pools_file` | Fichier où sont gardées les pools des monnaies ajoutées depuis la page (facultatif ; par défaut `pools.json` à côté de `state_file`). Contient des mots de passe RPC et, pour la famille Kaspa, le mot de passe du portefeuille. |
| `coins_file` | Liste des monnaies connues de Miningcore (facultatif ; par défaut `/opt/miningcore/coins.json`). La version de la copie de Miningcore est lue dans `.xtrapool-source`, dans le même dossier. |
| `custom_coins_file` | Fichier des monnaies définies depuis la page (facultatif ; par défaut `coins.custom.json` dans le dossier de `miningcore_config`). Miningcore doit pouvoir le lire. |
| `stratum_tls_pfx` | Fichier PKCS#12 (certificat et clé privée) des ports de minage chiffrés (facultatif ; par défaut `stratum-tls.pfx` dans le dossier de `miningcore_config`). Son empreinte se lit dans le fichier voisin `stratum-tls.fingerprint`. Miningcore doit pouvoir lire le premier. |
| `payout_database` | Compte PostgreSQL qui peut suspendre et reprendre les paiements, et rien d'autre (facultatif) : `host`, `port`, `user`, `password`, `database`. Le script d'installation le crée (`xtrapool_admin_pay`) et l'ajoute aux réglages, y compris sur une installation existante. Absent, la page montre l'état des paiements sans pouvoir le changer. |
| `miningcore_log` | Fichier journal de Miningcore (facultatif ; par défaut celui que nomme la configuration de référence, `logging.logBaseDirectory` et `logging.logFile`). Le compte du service doit pouvoir le lire. |
| `external_file` | Liste des pools à côté de Miningcore, écrite par l'installation pour le site (facultatif ; par défaut `/var/www/xtrapool/external.json`). Lue seulement. |
| `api_settings` | Réglages de l'API publique, écrits par l'installation (facultatif ; par défaut `/etc/xtrapool/api.json`) : le service y lit où interroger chacune de ces pools. Lus seulement. |
| `state_file` | Fichier d'état du service. |
| `site_file` | Fichier public pour le site. |
| `coin_labels` | Noms affichés des monnaies (facultatif). |
| `default_pool_name` | Nom utilisé tant qu'aucun état n'est enregistré (`XtraPool` par défaut). |
| `stratum_host` | Nom d'hôte public auquel les mineurs se connectent, affiché par le site (facultatif). Depuis le 15/12/2026 il se change depuis la page (« Adresse de connexion des mineurs ») : la valeur saisie est gardée dans `state.json` et l'emporte sur celle-ci. |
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
- Suspendre ou reprendre les paiements : mot de passe administrateur redemandé ; refusé avec un mauvais mot de passe, sans motif ou sur un état périmé (17/12/2026).
- Redémarrer Miningcore : refusé sans la case de confirmation.

Par construction :

- La commande de redémarrage vient uniquement du fichier de réglages ; rien de ce que saisit l'administrateur n'y entre.
- Le service n'utilise ni le jeton d'administration de Miningcore ni son API d'administration.
- Les requêtes sur la base sont des lectures (`SELECT`) sur les tables `blocks` et `balances`, et sur le contrôle des paiements. Une seule écriture existe : l'appel de la fonction qui suspend ou reprend les paiements, par un compte à part qui ne peut rien d'autre (`payout_database`).
- Le journal de Miningcore est lu, jamais écrit ; ce que la configuration garde sous une clé de mot de passe ou de jeton y est masqué.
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
- Ajout de monnaie : familles « bitcoin », « progpow », « equihash », « cryptonote », « kaspa » et « zecnero » (celle-ci avec la version `xtrapool-4` de Miningcore) seulement, minage séparé seulement. Le minage fusionné et les autres familles (Ethereum…) se déclarent encore dans la configuration de référence, à la main.
- Zecnero : essayé sur une chaîne privée seulement (section « Zecnero ») ; ni réseau de test public, ni réseau principal.
- Kaspa : essayée sur une chaîne privée seulement ; voir dans sa section ce qui a été constaté sur Miningcore (paiement reporté, arrêt de Miningcore après un paiement au résultat inconnu, comptage des parts).
- Quand Miningcore s'arrête sur un paiement au résultat inconnu, quelle que soit la monnaie, il ne redémarre qu'après une procédure faite dans un terminal (section Kaspa) : les pages de ce service ne la remplacent pas.
- Une monnaie absente de `coins.json` de Miningcore doit d'abord être définie (« Définir une monnaie ») : famille « bitcoin » seulement, d'après un modèle, avec un algorithme que Miningcore possède. Aucune monnaie réelle n'a été définie ainsi ; limites des essais dans cette section.
- Monero : essayé sur une chaîne de test privée derrière un relais de laboratoire. Sur le vrai réseau, seuls le travail et les parts ont été constatés (premier essai réel, section Monero) : ni bloc, ni paiement. Réseau de test public et connexion chiffrée vers le nœud non essayés.
- Ajout de monnaie essayé avec Bitcoin, Litecoin, Dogecoin, Ravencoin, Monero et Kaspa sur des chaînes de test ; les autres monnaies de la liste ne l'ont pas été (une monnaie Bitcoin de la liste a servi à vérifier le formulaire, pointée sur le nœud Bitcoin du laboratoire). Les adresses au format « cashaddr » de Bitcoin Cash ne sont pas prises en charge par le formulaire.
- Une monnaie ajoutée se règle sans la retirer pour ses frais, ses paiements minimums, ses ports, ses difficultés et ses ports chiffrés ; pas pour l'adresse de la pool ni ses modes. Pas de contrôle que le nœud est celui de la monnaie choisie (voir plus haut).
- Tableau de bord, réglages d'une monnaie, paiements et journal : essayés sur le laboratoire seulement ; ce qui ne l'a pas été est listé dans leur section.
- Sous systemd, le service doit pouvoir lire les autorités de certification du système et `coins.json` : l'unité fournie ne l'empêche pas, mais ce n'a pas été essayé (pas de systemd sur le laboratoire).
- Les commentaires de `config.base.json` ne sont pas recopiés dans `config.json`.
- Un solde inférieur au paiement minimum ne bloque pas l'extinction d'une monnaie ; il est signalé comme « reliquat » sur la page. Ce reliquat reste dû aux mineurs concernés.
- Les pages ont été vues dans un navigateur (captures du 08/12/2026), mais pilotées en test par requêtes HTTP, pas par des clics ; seules « Définir une monnaie » et « Difficultés » ont été pilotées par des clics (09/12/2026).
- Les dépendances n'ont pas été passées à un outil d'audit (`cargo audit`).

## Mesures (laboratoire)

| Mesure | Valeur |
| --- | --- |
| Taille du binaire | 3,8 Mo (3,4 Mo avant l'ajout du client gRPC, 1,5 Mo avant celui du client TLS) |
| Mémoire après connexions, ajouts et retraits de monnaies | 4,6 Mo (PSS) ; 1,6 à 2,2 Mo avant l'ajout du client TLS |
| Vérification d'un mot de passe | environ 50 ms |
| Application avec redémarrage de Miningcore | 5 à 8 s le plus souvent ; plus de 60 s constatés deux fois avec 20 à 50 mineurs connectés |
| Application suivie d'un retour arrière | 46 s, avec un contrôle réglé à 40 s |

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `src/rules.rs` | Règles pures : états des monnaies → configuration Miningcore. Tests unitaires. |
| `src/ops.rs` | Fichiers, lectures en base, redémarrage, contrôle, retour arrière. |
| `src/nodes.rs` | Accès aux nœuds : fichier `nodes.json`, contrôle de la saisie, interrogation du nœud (avec ou sans TLS), forme des adresses ; pour la famille Monero, interrogation du nœud et du service de portefeuille. Tests unitaires. |
| `src/zecnero.rs` | Zecnero : questions au nœud `zecnerod` et au service `zecnero-wallet serve`, forme du jeton et des adresses. Tests unitaires. |
| `src/kaspa.rs` | Famille Kaspa : client gRPC, questions au nœud et au service de portefeuille, contrôle des adresses. Tests unitaires. |
| `src/coins.rs` | Monnaies ajoutées depuis la page : fichier `pools.json`, famille de chaque monnaie, contrôle du formulaire, construction des pools, modification des difficultés d'un port. Tests unitaires. |
| `src/define.rs` | Monnaies définies depuis la page : fichier `coins.custom.json`, modèle, algorithmes proposés, contrôle du formulaire, réglage `coinTemplates`. Tests unitaires. |
| `src/live.rs` | Ce que le tableau de bord lit : chiffres de l'API de Miningcore et de la base, solde des portefeuilles, contrôle des paiements, état du service, fin du journal. Tests unitaires. |
| `src/external.rs` | Pools à côté de Miningcore : liste de l'installation, adresses locales, lecture de leurs programmes, lignes des pages. Tests unitaires sur des réponses réelles. |
| `src/tls.rs` | Ports de minage chiffrés : certificat, jumeaux des ports. Tests unitaires. |
| `src/main.rs` | Serveur web, sessions, pages et leur style. |
| `admin.example.json` | Modèle de réglages. |
| `lab/` | Scripts utilisés pour le test sur le laboratoire. |

### Covenant Standard (29/12/2026, refait le 31/12/2026)

Covenant Standard (`covenant-pool` dans `external.json`) est lue comme la pool de XtraPool qu'elle est devenue (`xtrapool-covenant`) : le document de Canary, deux modes, puissances en H/s.

- **Tableau de bord** : « La pool répond », « xtrapool-covenant, sur une autre machine », hauteur, mineurs, puissance en H/s, dû aux mineurs et montant en attente de confirmations.
- **Page de la pool** : programme et version, réseau (en orange avec « réseau d'essai : ces pièces n'ont aucune valeur » tant que c'en est un), un rang par mode (port, puissance, mineurs, machines), frais, blocs, travail donné aux mineurs (ou pause, avec sa raison), adresse de la pool ; réseau ; paiements (activés ou suspendus, minimum, passage du payeur, frais du réseau par paiement, confirmations, dû, en attente, payé, gardé par la pool, paiements à vérifier).
- **Ailleurs** : où se règlent les frais, le minimum, le rythme du payeur et les ports (`install-pool.sh` sur la machine de la pool) ; la clé de la pool n'est jamais sur ce serveur.
- **Unité** : `xtrapool-relay-covenant.service`.

Essais : tests unitaires seulement (`covenant_is_read_as_its_pool_answers`). La page n'a pas été vue dans un navigateur.

### Internet Money (01/01/2027)

Internet Money (`imoney-pool` dans `external.json`) est la pool du projet (`imoney-stratum`), lue par `xtrapool-imoney-front` : le document a la forme de celui de Canary.

- **Tableau de bord** : « La pool répond », « pool du projet et xtrapool-imoney-front, sur une autre machine », hauteur, mineurs, puissance en H/s.
- **Page de la pool** : programme, réseau, un mode par port (le solo reste à 0 : il ne publie rien), frais, blocs, adresse de la pool ; paiements : activés tant que la pool répond, paiement minimum, dû, payé. Les frais du réseau des paiements sont payés par la pool.
- **Où cela se règle** : `installation/imoney/install-pool.sh` sur la machine de la pool ; `installation/install.sh --imoney-upstream` ici.
- **Unité** : `xtrapool-relay-imoney.service`.

Essais : tests unitaires seulement (`imoney_is_read_as_its_front_answers`). La page n'a pas été vue dans un navigateur.
