# Installer Zecnero (ZMR) sur la pool du VPS : procédure complète

Pour miner et payer Zecnero sur la pool du VPS, avec le nœud dans le conteneur Proxmox `Zecnero` du réseau local. Quatre endroits sont à régler, dans cet ordre : le conteneur du nœud, la passerelle, le VPS, puis la page d'administration. Même chemin que dans `Ajouter_un_noeud.md` (document du projet, hors de ce dépôt), dont ce document reprend la forme.

État au 14/12/2026 : **rien de cette procédure n'a été joué sur les vraies machines.** Les commandes de `zecnerod` et de `zecnero-wallet` ont été lancées sur le laboratoire ; les unités systemd et les pare-feu n'ont pas pu l'être. Le détail est en fin de document.

**À lire avant de commencer :**

- **Le port RPC du nœud permet de l'arrêter**, et il est ouvert sans identifiant. Seul le pare-feu du conteneur le protège (point 1.9).
- **Le service de portefeuille peut dépenser les fonds de la pool.** Il est protégé par un jeton et par le même pare-feu.
- **Les 24 mots du portefeuille ne s'affichent qu'une fois**, à sa création. Ils sont la seule sauvegarde.
- La pool a été mise au point sur une chaîne privée. Sur le réseau principal, un bloc et un paiement ont été constatés en PPLNS le 15/12/2026 (section « Constats sur le réseau principal ») ; pas encore le mode solo, ni un changement de clé RandomX en cours de minage.
- **Les paiements sont suspendus à l'installation de la pool** : tant qu'ils ne sont pas repris (point 4 bis), les blocs sont crédités mais rien n'est payé.

## Le chemin d'une demande

```
Miningcore (VPS) --> tunnel WireGuard --> passerelle 192.168.0.38 --> conteneur Zecnero 192.168.0.40
   10.214.77.1                              (pare-feu nftables)        zecnerod       : 8732
                                                                       zecnero-wallet : 8735
```

Le nœud et le service de portefeuille voient des demandes venant de 192.168.0.38.

## 0. Fiche des valeurs

| Valeur | Ici |
| --- | --- |
| Adresse du conteneur du nœud | 192.168.0.40 |
| Port RPC du nœud (`zecnerod`) | 8732 |
| Port du réseau Zecnero (pairs, sortant et entrant) | 8733 |
| Port du service de portefeuille (`zecnero-wallet serve`) | 8735 |
| Passerelle | 192.168.0.38 |
| Port de minage PPLNS, sur le VPS | à choisir, par exemple 3351 |
| Port de minage solo, sur le VPS | à choisir, par exemple 3352 |

Les ports de minage ne doivent pas être déjà pris : `ss -ltn` sur le VPS montre ceux qui le sont.

Choix faits dans ce document, à adapter si vous préférez autre chose : compte système `zecnero`, programmes dans `/usr/local/bin`, réglages dans `/etc/zecnero`, données dans `/var/lib/zecnero`.

## 1. Dans le conteneur du nœud (192.168.0.40), en root

### 1.1 Télécharger et vérifier les programmes

Versions essayées avec la pool : `zecnerod` 1.0.0 (publication `mainnet-v1.0.0`) et `zecnero-wallet` 0.4.2 (publication `wallet-v0.4.2`). Adresses et empreintes relevées sur `https://zecnero.org/mainnet` le 13/12/2026.

```bash
apt update && apt install -y curl gnupg xz-utils
mkdir -p /root/zecnero-dl/node /root/zecnero-dl/wallet

cd /root/zecnero-dl/node
curl -fsSLO https://downloads.zecnero.org/mainnet-v1.0.0/SHA256SUMS
curl -fsSLO https://downloads.zecnero.org/mainnet-v1.0.0/SHA256SUMS.asc
curl -fsSLO https://downloads.zecnero.org/mainnet-v1.0.0/zecnerod-linux-x86_64.tar.xz

cd /root/zecnero-dl/wallet
curl -fsSLO https://downloads.zecnero.org/wallet-v0.4.2/SHA256SUMS
curl -fsSLO https://downloads.zecnero.org/wallet-v0.4.2/SHA256SUMS.asc
curl -fsSLO https://downloads.zecnero.org/wallet-v0.4.2/zecnero-wallet-linux-x86_64
```

Vérification de la signature, puis des sommes :

```bash
curl -fsSL https://zecnero.org/zecnero.asc | gpg --import
gpg --fingerprint FFFC8AC02BF7B4B450B43B1F653209A344E75767

cd /root/zecnero-dl/node   && gpg --verify SHA256SUMS.asc SHA256SUMS && sha256sum -c --ignore-missing SHA256SUMS
cd /root/zecnero-dl/wallet && gpg --verify SHA256SUMS.asc SHA256SUMS && sha256sum -c --ignore-missing SHA256SUMS
```

Attendu, et ne pas continuer sinon :

- `gpg` dit `Good signature` pour les deux fichiers, avec l'empreinte `FFFC 8AC0 2BF7 B4B4 50B4 3B1F 6532 09A3 44E7 5767` ;
- `sha256sum` dit `OK` pour `zecnerod-linux-x86_64.tar.xz` et pour `zecnero-wallet-linux-x86_64`.

Les sommes attendues sont :

| Fichier | SHA-256 |
| --- | --- |
| `zecnerod-linux-x86_64.tar.xz` | `0185b89d95ae50ee04a0218f01c7154c94b37c2bd7fa56d46ad9514e74f2d163` |
| `zecnero-wallet-linux-x86_64` | `bc00a4c4784cf7181ccecb337cf5c2265a5f4adcfdb5ddd899462cfd92c64eb6` |

### 1.2 Installer

```bash
cd /root/zecnero-dl/node && tar -xJf zecnerod-linux-x86_64.tar.xz
install -m 0755 -o root -g root /root/zecnero-dl/node/zecnerod /usr/local/bin/zecnerod
install -m 0755 -o root -g root /root/zecnero-dl/wallet/zecnero-wallet-linux-x86_64 /usr/local/bin/zecnero-wallet
zecnerod --version
zecnero-wallet --version

useradd --system --home-dir /var/lib/zecnero --shell /usr/sbin/nologin zecnero
install -d -m 0750 -o zecnero -g zecnero /var/lib/zecnero /var/lib/zecnero/state /var/lib/zecnero/wallet
install -d -m 0750 -o root -g zecnero /etc/zecnero
```

Attendu : `zecnerod 1.0.0` et la version 0.4.2 du portefeuille. L'archive de `zecnerod` ne contient qu'un fichier, `zecnerod`.

### 1.3 Créer le portefeuille de la pool

Choisissez une phrase de passe longue : elle chiffre le fichier du portefeuille, et le service en aura besoin à chaque démarrage (point 1.7).

```bash
runuser -u zecnero -- zecnero-wallet --network mainnet --wallet /var/lib/zecnero/wallet/pool.wallet \
     --rpc-url http://127.0.0.1:8732 --no-cookie new
```

- La commande demande la phrase de passe au clavier, deux fois (`Wallet passphrase:`, `Repeat passphrase:`).
- Elle affiche ensuite **les 24 mots, une seule fois** : recopiez-les sur papier, hors de toute machine. Qui les a peut dépenser les fonds ; sans eux, un fichier perdu est perdu.
- Elle affiche aussi les deux adresses du portefeuille :

| Ligne affichée | Forme | Où elle va |
| --- | --- | --- |
| `Unified address (give it to payers)` | `nu1…`, 107 caractères | Page d'administration : « Adresse de la pool » |
| `Transparent mining address (coinbase only)` | `N1…` | `zecnerod.toml` : `miner_address` (point 1.4) |

- `--rpc-url` et `--no-cookie` sont gardés dans le fichier du portefeuille : il joindra le nœud de ce conteneur, sans cookie. Le nœud n'a pas besoin de tourner pour cette commande.

Pour relire les adresses plus tard (la phrase de passe est demandée) :

```bash
runuser -u zecnero -- zecnero-wallet --network mainnet --wallet /var/lib/zecnero/wallet/pool.wallet unified-address
runuser -u zecnero -- zecnero-wallet --network mainnet --wallet /var/lib/zecnero/wallet/pool.wallet receive
```

Ces deux commandes sont refusées pendant que le service du point 1.7 tient le portefeuille ouvert (« wallet is open in another program ») : l'adresse de minage se lit alors dans `zecnerod.toml`, et l'adresse de la pool dans la page d'administration.

### 1.4 Régler le nœud

Fichier `/etc/zecnero/zecnerod.toml`, avec l'adresse `N1…` du point 1.3 :

```toml
[network]
network = "Mainnet"
listen_addr = "0.0.0.0:8733"

[rpc]
listen_addr = "0.0.0.0:8732"
enable_cookie_auth = false

[state]
cache_dir = "/var/lib/zecnero/state"

[mining]
miner_address = "N1…"
```

- `enable_cookie_auth = false` : décision du 13/12/2026. Avec le cookie, le mot de passe du nœud changerait à chaque démarrage et la pool ne pourrait pas le suivre.
- `listen_addr = "0.0.0.0:8732"` sous `[rpc]` : le nœud n'a qu'une adresse d'écoute RPC ; il doit répondre à la fois à la passerelle et, par 127.0.0.1, au portefeuille.
- `listen_addr = "0.0.0.0:8733"` sous `[network]` : la valeur par défaut, `[::]:8733`, empêche le nœud de démarrer sur une machine sans IPv6 (constaté sur le laboratoire).
- Chaque section ne s'écrit qu'une fois : deux tables `[rpc]` sont une erreur.
- Les autres réglages gardent leurs valeurs par défaut, dont les cinq nœuds de départ du réseau principal.

```bash
chown root:zecnero /etc/zecnero/zecnerod.toml && chmod 0640 /etc/zecnero/zecnerod.toml
runuser -u zecnero -- zecnerod -c /etc/zecnero/zecnerod.toml check-config
```

Attendu : `Config OK: Mainnet, RPC 0.0.0.0:8732, miner address set`.

### 1.5 Le nœud sous systemd

Fichier `/etc/systemd/system/zecnerod.service` :

```ini
[Unit]
Description=Zecnero node (zecnerod)
Wants=network-online.target
After=network-online.target

[Service]
User=zecnero
Group=zecnero
ExecStart=/usr/local/bin/zecnerod -c /etc/zecnero/zecnerod.toml start
Restart=on-failure
RestartSec=10
TimeoutStopSec=120
LimitNOFILE=65536

[Install]
WantedBy=multi-user.target
```

```bash
systemctl daemon-reload
systemctl enable --now zecnerod
systemctl is-active zecnerod
journalctl -u zecnerod -n 20 --no-pager
```

### 1.6 Contrôler le nœud et attendre sa synchronisation

```bash
rpc() { curl -s -m 8 -H 'content-type: application/json' \
  -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":$2}" http://127.0.0.1:8732/; echo; }

rpc getblockhash '[0]'
rpc getblockchaininfo '[]'
rpc getpeerinfo '[]'
rpc getblocktemplate '[]'
```

| Commande | Attendu |
| --- | --- |
| `getblockhash [0]` | `a958c0b223f80f8569abce5693a21f5c38ab5143bc49e169c8a1443ed6ee0195` : c'est le bloc d'origine du réseau principal. Une autre valeur : arrêter, ce n'est pas le bon réseau |
| `getblockchaininfo` | `"chain":"main"` ; `blocks` qui monte jusqu'à `estimatedheight` |
| `getpeerinfo` | Au moins un pair |
| `getblocktemplate` | Tant que le nœud n'est pas synchronisé : erreur −10, « Zebra has not synced to the chain tip… ». Ensuite : un modèle, avec `"algo":"rx/zecnero2"` |

**Ne passez à la suite que lorsque `getblocktemplate` donne un modèle.** La page d'administration refuse l'ajout avant.

### 1.7 Le service de portefeuille sous systemd

La phrase de passe du point 1.3 va dans un fichier que seul root lit ; systemd la transmet au service.

```bash
install -m 0600 -o root -g root /dev/null /etc/zecnero/wallet.env
nano /etc/zecnero/wallet.env
```

Contenu, sur une ligne :

```
ZWALLET_PASSPHRASE=VOTRE_PHRASE_DE_PASSE
```

Fichier `/etc/systemd/system/zecnero-wallet.service` :

```ini
[Unit]
Description=Zecnero wallet service for the pool (zecnero-wallet serve)
Wants=zecnerod.service
After=zecnerod.service

[Service]
User=zecnero
Group=zecnero
EnvironmentFile=/etc/zecnero/wallet.env
ExecStart=/usr/local/bin/zecnero-wallet --network mainnet --wallet /var/lib/zecnero/wallet/pool.wallet serve --listen 192.168.0.40:8735 --allow-non-loopback
Restart=on-failure
RestartSec=10

[Install]
WantedBy=multi-user.target
```

```bash
systemctl daemon-reload
systemctl enable --now zecnero-wallet
systemctl is-active zecnero-wallet
journalctl -u zecnero-wallet -n 20 --no-pager
ls -l /var/lib/zecnero/wallet/
```

- `--allow-non-loopback` est exigé par le programme pour écouter ailleurs que sur 127.0.0.1.
- Au premier démarrage, le service crée le jeton : `/var/lib/zecnero/wallet/pool.wallet.rpc-token`, droits `-rw-------`.
- **Phrase de passe avec des caractères spéciaux** : écrivez-la entre guillemets doubles, `ZWALLET_PASSPHRASE="…"`. Entre ces guillemets, chaque `\` de la phrase s'écrit `\\`, et `"`, `$` et l'accent grave se font précéder d'un `\` ; `'` `;` `*` `!` `?` s'écrivent tels quels. Sans guillemets, systemd supprime les `\` et lit un `'` en tête comme une citation. Règles lues dans la documentation de systemd (`EnvironmentFile=`), non essayées sur le laboratoire.
- Pour contrôler ce que systemd transmet, sans afficher la phrase, comparez les deux empreintes :
  ```bash
  systemd-run --wait --pipe -q -p EnvironmentFile=/etc/zecnero/wallet.env \
    sh -c 'printf %s "$ZWALLET_PASSPHRASE" | sha256sum'
  read -rs P; printf %s "$P" | sha256sum; unset P
  ```
  La seconde commande attend que vous tapiez la phrase (saisie masquée).

### 1.8 Contrôler le service de portefeuille et relever le jeton

```bash
TOKEN="$(cat /var/lib/zecnero/wallet/pool.wallet.rpc-token)"
w() { curl -s -m 8 -H 'content-type: application/json' -H "Authorization: Bearer $TOKEN" \
  -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":$2}" http://192.168.0.40:8735/; echo; }

w getinfo '{}'
w validate_address '{"address":"VOTRE_ADRESSE_nu1"}'
curl -s -o /dev/null -w '%{http_code}\n' -m 8 -H 'content-type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"getinfo","params":{}}' http://192.168.0.40:8735/
```

| Commande | Attendu |
| --- | --- |
| `getinfo` | `"network":"Mainnet"`, et `"caught_up":true` une fois la chaîne lue |
| `validate_address` avec l'adresse `nu1…` de la pool | `"can_withdraw_to":true` et un champ `own_index` : l'adresse est bien celle de ce portefeuille |
| La dernière, sans jeton | `401` |

Le jeton se saisit dans la page d'administration (point 4). Pour l'afficher : `cat /var/lib/zecnero/wallet/pool.wallet.rpc-token`. **Ne le collez nulle part ailleurs** : qui l'a, et peut joindre le port 8735, peut dépenser les fonds de la pool.

### 1.9 Pare-feu du conteneur

Obligatoire ici : sans lui, tout le réseau local peut arrêter le nœud et, avec le jeton, dépenser les fonds.

```bash
apt install -y ufw
ufw allow OpenSSH
ufw allow from 192.168.0.38 to any port 8732 proto tcp comment 'XtraPool - passerelle - zecnerod'
ufw allow from 192.168.0.38 to any port 8735 proto tcp comment 'XtraPool - passerelle - portefeuille'
ufw allow 8733/tcp comment 'Zecnero - pairs'
ufw enable
ufw status numbered
```

- `ufw allow OpenSSH` avant `ufw enable` : sinon une session SSH vers le conteneur est coupée. Sans SSH dans le conteneur (accès par la console Proxmox), cette ligne est inutile.
- La règle 8733 laisse entrer les pairs du réseau Zecnero ; elle ne sert que si votre box redirige ce port vers le conteneur. Sans elle le nœud fonctionne, avec des connexions sortantes seulement.
- Les demandes venant du conteneur lui-même (le portefeuille vers 127.0.0.1:8732) ne sont pas filtrées par `ufw`.
- **Ne jamais écrire `ufw allow 8732` ou `ufw allow 8735` sans `from`.**

### 1.10 Contrôle depuis le conteneur

```bash
ss -ltn | grep -E ':(8732|8733|8735)\b'
```

Attendu : `0.0.0.0:8732`, `0.0.0.0:8733` et `192.168.0.40:8735`.

## 2. Sur la passerelle (192.168.0.38)

### 2.1 Ajouter les deux couples

Dans `/etc/nftables.conf`, liste `noeuds` :

```
    set noeuds {
        type ipv4_addr . inet_service
        elements = {
            192.168.0.170 . 8332,     # Bitcoin : nœud
            192.168.0.40 . 8732,      # Zecnero : nœud
            192.168.0.40 . 8735       # Zecnero : service de portefeuille
        }
    }
```

La ligne Bitcoin est là pour l'exemple : gardez vos lignes en place. **Chaque ligne se termine par une virgule, sauf la dernière** : en ajoutant à la fin, il faut donner sa virgule à l'ancienne dernière ligne.

### 2.2 Contrôler, puis recharger

```bash
nft -c -f /etc/nftables.conf && nft -f /etc/nftables.conf
nft list set inet xtrapool_gw noeuds
```

`nft -c` vérifie sans rien changer ; en cas d'erreur rien n'est rechargé. La seconde commande doit lister tous les couples, anciens et nouveaux. Le rechargement ne coupe pas les connexions en cours vers les autres nœuds.

### 2.3 Contrôles de la passerelle

```bash
sysctl net.ipv4.ip_forward
systemctl is-active nftables wg-quick@wg-xtrapool
wg show wg-xtrapool | cat
```

Attendu : `net.ipv4.ip_forward = 1`, deux fois `active`, une ligne `latest handshake` récente.

## 3. Sur le VPS

### 3.1 Contrôler le nœud et le portefeuille à travers le tunnel

```bash
for p in 8732 8735; do
  timeout 5 bash -c "</dev/tcp/192.168.0.40/$p" && echo "$p ouvert" || echo "$p fermé ou filtré"
done

curl -s -m 8 -H 'content-type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"getblockchaininfo","params":[]}' http://192.168.0.40:8732/; echo

curl -s -o /dev/null -w '%{http_code}\n' -m 8 -H 'content-type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"getinfo","params":{}}' http://192.168.0.40:8735/
```

Attendu : les deux ports ouverts ; `"chain":"main"` ; `401` pour la dernière (le service répond et réclame son jeton). Le jeton n'est pas à saisir sur le VPS : la page le vérifie elle-même.

| Résultat | Où chercher |
| --- | --- |
| « fermé ou filtré », ou rien pendant le délai | Couple absent de la passerelle (2.1), pare-feu du conteneur (1.9), tunnel tombé (2.3) |
| `Connection refused` | Le programme ne tourne pas ou n'écoute pas sur cette adresse (1.5, 1.7, 1.10) |
| 401 sur le port 8732 | Le cookie est resté activé dans `zecnerod.toml` (1.4) |

### 3.2 Mettre à jour la pool et Miningcore

Zecnero demande la version `xtrapool-4` de Miningcore ou une suivante ; le script installe `xtrapool-6` (`xtrapool-5` a corrigé l'envoi des travaux, voir « Constats sur le réseau principal » ; `xtrapool-6` ajoute les frais de transaction payés par les mineurs, sur option) :

```bash
cd ~/XtraPool
git pull
sudo installation/install.sh --upgrade-miningcore
```

La compilation dure plusieurs minutes pendant que le Miningcore en place continue de tourner ; les mineurs ne sont déconnectés que pendant le redémarrage final. Si le nouveau Miningcore ne répond pas, le script remet le précédent (`installation/README.md`, « Mettre à jour Miningcore »).

```bash
cat /opt/miningcore/.xtrapool-source
systemctl is-active miningcore xtrapool-admin
```

Attendu : une ligne qui finit par `xtrapool-6`, et deux fois `active`.

Mémoire : Miningcore garde une clé RandomX par monnaie RandomX, 268 Mio mesurés pour celle de Zecnero, deux pendant un changement de clé. Le VPS avait 6 435 Mo disponibles le 13/12/2026.

### 3.3 Ouvrir les ports de minage

```bash
ufw allow 3351/tcp comment 'XtraPool ZMR PPLNS'
ufw allow 3352/tcp comment 'XtraPool ZMR solo'
ufw status | grep -i xtrapool
```

Avec vos propres numéros si vous en avez choisi d'autres. **Ne jamais ouvrir sur le VPS** : 4000, 4001, 4002, 4100, 8080, 5432.

## 4. Dans la page d'administration

1. Depuis votre PC : `ssh -L 8080:127.0.0.1:8080 root@169.58.50.62`, puis `http://localhost:8080/admin/`.
2. « Ajouter une monnaie », groupe « Zecnero », choisir Zecnero.
3. Remplir :

| Champ | Valeur |
| --- | --- |
| Adresse du nœud | `192.168.0.40` |
| Port RPC du nœud | `8732` |
| Adresse du service de portefeuille | `192.168.0.40` |
| Port du service de portefeuille | `8735` |
| Jeton du service de portefeuille | Le contenu de `pool.wallet.rpc-token` (point 1.8) |
| Adresse de la pool | L'adresse `nu1…` du point 1.3. **Pas l'adresse `N1…`** |
| Frais, adresse des frais | L'adresse des frais est aussi une adresse `nu1…`. Elle peut être celle d'un autre portefeuille |
| Adresse d'écoute | `*` |
| Modes | Port de minage (ceux du point 3.3), difficultés, paiement minimum |

4. « Vérifier et ajouter ».

À savoir :

- **Difficultés** : nombres entiers, comme pour Monero ; une difficulté de 1 vaut un hachage. **Ne pas saisir 1** : un mineur envoie alors plus de parts que Miningcore n'en traite et sa connexion est coupée. Valeurs de l'exemple Monero de Miningcore, RandomX aussi : 7 500 (minimale 1 000) pour de petites machines, 25 000 (10 000) pour des machines moyennes. Elles se changent ensuite dans « Difficultés ».
- **Confirmations** : un bloc est crédité après 30 confirmations (environ 38 minutes à 75 s par bloc). Réglable de 21 à 10 000 dans « Difficultés ».
- **Le solo fonctionne comme le PPLNS** : la récompense arrive au portefeuille de la pool, qui paie ensuite le mineur.
- **L'ajout redémarre Miningcore** : les mineurs des autres monnaies sont coupés de quelques secondes à une minute.
- Si un contrôle échoue, **rien n'est changé** et la page dit lequel : nœud injoignable, cookie resté activé, `miner_address` absente, nœud sans pair ou pas synchronisé, jeton refusé, adresse de la pool qui n'est pas celle du portefeuille.
- **Les paiements sont suspendus au départ** sur cette installation (réglage d'origine du fork) : voir le point 4 bis.

## 4 bis. Reprendre les paiements

À faire une seule fois par serveur, sur le VPS. Miningcore s'installe avec les paiements suspendus : les blocs sont trouvés, confirmés et crédités aux mineurs, mais aucun paiement ne part. Son journal le dit une fois après chaque démarrage : `Database wallet payout control is paused; new wallet batches are blocked`.

Lire l'état :

```bash
sudo -u postgres psql -X -d miningcore -c "select * from miningcore_payout_control.state"
```

`paused = t` : suspendus. Notez la valeur de `revision`, puis reprenez les paiements en la donnant à la place de `REVISION` :

```bash
sudo -u postgres psql -X -d miningcore -c "SELECT miningcore_payout_control.set_paused(false, REVISION, 'reprise des paiements');"
sudo -u postgres psql -X -d miningcore -c "select * from miningcore_payout_control.state"
```

Depuis le 17/12/2026, la même reprise se fait depuis l'administration, sans terminal : page « Miningcore », « Reprendre les paiements », avec un motif et le mot de passe administrateur. Essayé sur le laboratoire, pas encore sur un serveur.

Attendu : `paused = f`, et `revision` augmentée de 1.

- **La reprise vaut pour toutes les monnaies de la pool**, pas seulement Zecnero : c'est un réglage de la base, commun à toutes les pools.
- **Elle est durable** : elle est enregistrée dans la base et survit aux redémarrages de Miningcore et du serveur. Le script d'installation n'y touche qu'à la création de la base ; relancé, y compris avec `--upgrade-miningcore`, il la laisse telle quelle.
- Miningcore n'a pas à être redémarré : il s'en aperçoit au cycle de paiement suivant.
- Pour suspendre de nouveau : la même commande avec `true` et la `revision` du moment. Elle n'arrête pas un paiement déjà envoyé.
- Seul un administrateur de la base peut changer cet état : le compte qu'utilise Miningcore n'en a pas le droit (lu dans le script du fork).

Détail côté Miningcore : `docs/emergency-wallet-stop.md` de sa copie.

## 5. Contrôles de fin, avec un mineur

`xmrig-zecnero` (6.26.0, publication `mainnet-v1.0.0`) se télécharge et se vérifie comme au point 1.1 ; fichier `xmrig-zecnero-linux-x86_64.tar.xz`, somme `19c2fbb3b0de29a982b2f36d881851baffaa8f3c013360ff287e40f4d4d135bd`. Sur la machine du mineur :

```bash
./xmrig-zecnero -o xtrapool.ddns.net:3351 -a rx/zecnero2 -u ADRESSE_nu1_DU_MINEUR.rig1 -p x
```

Olivier a créé le 15/12/2026 un second nom pour la pool, `xtrapool.net`, gardé en parallèle de `xtrapool.ddns.net` : une fois son DNS et Caddy réglés, il s'emploie à la place dans ces commandes.

L'identifiant est l'adresse unifiée (`nu1…`) **du mineur**, pas celle de la pool, suivie d'un point et d'un nom de machine au choix.

| Où | Contrôle | Attendu |
| --- | --- | --- |
| Page d'administration | Message après l'ajout | « Miningcore redémarré : N pool(s) servie(s), N port(s) de minage ouvert(s) » |
| VPS | `ss -ltn \| grep -E ':(3351\|3352)\b'` | Les deux ports en écoute |
| Site | `https://xtrapool.ddns.net/` | La ligne Zecnero, avec la hauteur de bloc du nœud |
| Mineur | Son journal | Du travail reçu (`rx/zecnero2`), des parts acceptées |
| Site | « My miner », avec l'adresse du mineur | Sa puissance de calcul, après quelques minutes |
| VPS | `journalctl -u miningcore -n 40 --no-pager` | Pas d'erreur répétée sur `zmr-pplns` ni `zmr-solo` |

### Après un premier bloc

| Moment | Ce qui se passe |
| --- | --- |
| Bloc trouvé | Il apparaît « en attente » sur le site |
| 30 confirmations | Il est crédité aux mineurs, au cycle de paiement suivant (journal : `Unlocked block …`) |
| 100 blocs après lui | Ses pièces peuvent être protégées (`shield`), donc dépensées (journal : `Shielding mined coins`). D'ici là, les paiements partent de ce que le portefeuille peut déjà dépenser, et attendent sinon |
| Même cycle que la protection | Le paiement est tenté et reporté (`Payment of … deferred: InsufficientFunds`) : la protection n'est pas encore dans un bloc. C'est normal, rien n'est débité |
| Cycle suivant | Paiement envoyé (`Paying …`, `Payment request … transaction …`) |
| Paiement envoyé | Le solde du mineur reste affiché jusqu'à ce que la transaction soit finale (21 confirmations, environ 26 minutes), puis il est soldé (`Payment … is final`) |

Si rien de tout cela n'apparaît après `Unlocked block`, les paiements sont suspendus : point 4 bis.

Pour suivre : `journalctl -u miningcore -f --no-pager | grep -iE "payout control|Zecnero Payout|Admitted"`. Sur le VPS, le cycle de paiement passe toutes les 30 minutes (déduit des heures du journal du 15/12/2026).

Pour lire ce que le portefeuille de la pool peut dépenser, dans le conteneur du nœud (la commande n'affiche pas le jeton) :

```bash
TOKEN="$(cat /var/lib/zecnero/wallet/pool.wallet.rpc-token)"
curl -s -m 8 -H 'content-type: application/json' -H "Authorization: Bearer $TOKEN" \
  -d '{"jsonrpc":"2.0","id":1,"method":"balance","params":{}}' http://192.168.0.40:8735/; echo
```

`spendable_now` est ce qu'un paiement peut dépenser tout de suite, en plus petite unité (100 000 000 pour 1 ZMR). `unconfirmed` compte les pièces de moins de 21 confirmations ; il ne bloque pas la dépense.

**Un paiement à l'adresse des frais n'est pas listé.** Quand un mineur utilise comme identifiant l'adresse des frais de la pool, son solde reçoit ses parts et les frais, il est payé et soldé normalement (mouvement « Balance reset after payment »), mais Miningcore n'écrit pas de ligne dans la liste des paiements : sur le site, « Total paid » reste à 0 et le tableau des paiements reste vide pour cette adresse. C'est le comportement du fork pour toutes les monnaies (lu : `PayoutHandlerBase.PersistPaymentsAsync`). Le paiement se vérifie alors dans les mouvements du solde de la page « My miner » et dans le portefeuille qui le reçoit.

**En PPLNS, le premier bloc d'une pool ne paie qu'une petite part à ses mineurs.** La récompense se répartit sur une fenêtre de parts valant deux fois la difficulté du réseau (facteur 2) ; un bloc trouvé tôt n'en couvre qu'une partie, et le reste n'est attribué à personne : il reste dans le portefeuille de la pool. Constaté le 15/12/2026 : bloc trouvé à 13 % d'effort, 0,4026 ZMR au mineur pour ses parts sur 6,0625, soit 6,6 %. En solo, le mineur qui trouve le bloc reçoit la récompense moins les frais.

Les frais des transactions de paiement, et ceux des transactions qui protègent les pièces minées, sont payés par le portefeuille de la pool. Depuis `xtrapool-6`, la case « Faire payer aux mineurs les frais des transactions de paiement » de la page « Réglages d'une monnaie » les retient sur les mineurs, au prorata de ce qui est payé à chacun (détail et essais : `xtrapool-admin/README.md`, « Qui paie les frais des transactions de paiement »). Sans elle, des frais de pool à 0 % bloquent les paiements.

## 6. À sauvegarder, à ne pas toucher

| Quoi | Où | Pourquoi |
| --- | --- | --- |
| Les 24 mots | Sur papier | Seule sauvegarde des fonds |
| `pool.wallet`, la phrase de passe | Conteneur, `/var/lib/zecnero/wallet/` et `/etc/zecnero/wallet.env` | Évitent de restaurer depuis les 24 mots |
| `zecnero-payouts-zmr-pplns.json`, `zecnero-payouts-zmr-solo.json` | VPS, `/var/lib/miningcore/` | Journal des paiements en cours. **Ne jamais effacer un de ces fichiers tant qu'il liste un lot** : c'est lui qui empêche un double paiement |

## 7. Retirer Zecnero

Dans l'ordre inverse :

1. Page d'administration : retirer la monnaie (refusé tant qu'un bloc est en attente ou qu'un solde est dû).
2. VPS : `ufw status numbered`, puis `ufw delete NUMÉRO` pour chaque port de minage.
3. Passerelle : retirer les deux lignes de `/etc/nftables.conf` (attention à la virgule de la nouvelle dernière ligne), puis `nft -c -f /etc/nftables.conf && nft -f /etc/nftables.conf`.
4. Conteneur : `systemctl disable --now zecnero-wallet`, et retirer les deux règles `ufw` de la passerelle. **Ne supprimez ni le portefeuille ni les 24 mots** tant qu'il reste des fonds.

## Aide-mémoire

| N° | Où | Quoi |
| --- | --- | --- |
| 1 | Conteneur | Programmes téléchargés, signature et sommes vérifiées |
| 2 | Conteneur | Portefeuille créé, 24 mots recopiés, adresses `nu1…` et `N1…` notées |
| 3 | Conteneur | `zecnerod.toml` : cookie désactivé, `miner_address`, `check-config` |
| 4 | Conteneur | `zecnerod` sous systemd, bloc d'origine vérifié, synchronisé |
| 5 | Conteneur | `zecnero-wallet serve` sous systemd, jeton relevé |
| 6 | Conteneur | `ufw` : 8732 et 8735 depuis 192.168.0.38 seulement |
| 7 | Passerelle | Deux couples dans `noeuds`, virgules vérifiées, rechargement |
| 8 | VPS | Ports 8732 et 8735 joints à travers le tunnel |
| 9 | VPS | `git pull`, `install.sh --upgrade-miningcore`, `xtrapool-5` |
| 10 | VPS | `ufw allow` pour chaque port de minage |
| 11 | Page d'administration | « Ajouter une monnaie », Zecnero |
| 11 bis | VPS | Paiements repris, une fois pour toutes les monnaies (point 4 bis) |
| 12 | Partout | Un mineur `xmrig-zecnero` connecté, parts acceptées |

## Constats sur le réseau principal

D'après les messages d'Olivier ; je n'ai pas accès à ces machines.

| Date | Constat | Suite |
| --- | --- | --- |
| 14/12/2026 | Téléchargement : une des six commandes `curl` échoue (« Could not resolve host ») | Passager : relancer la ligne du fichier manquant ; la vérification des sommes rattrape un fichier incomplet |
| 14/12/2026 | Zecnero ajouté sur le VPS, port de minage 3339 ; un mineur y a 1 021 parts acceptées, aucune refusée, à la hauteur 3 046 | Premier minage sur le réseau principal. À cette hauteur la clé RandomX est celle du bloc 2 048 : la pool valide donc des parts avec une autre clé que la première. Le changement de clé lui-même n'a pas été observé |
| 14/12/2026 | La pool envoie un nouveau travail au mineur environ une fois par seconde, à hauteur constante | Cause : le nœud range les transactions en attente dans un ordre tiré au hasard à chaque `getblocktemplate`, ce qui change la racine de Merkle sans changer le travail. Corrigé dans Miningcore `xtrapool-5` : un travail quand le sommet change, et au plus un toutes les 20 secondes quand seules les transactions changent (`templateUpdateMinInterval`). Reproduit et vérifié sur le laboratoire : 51 travaux en 60 s avant, 1 après. À confirmer sur le VPS après mise à jour |

| 15/12/2026, 01:42 UTC | Bloc 3 329 trouvé sur le port PPLNS (effort 13 %, 6,0625 ZMR) | Premier bloc de la pool sur le réseau principal |
| 15/12/2026, 03:21 | Bloc crédité, puis `Database wallet payout control is paused` : aucun paiement | Les paiements étaient suspendus depuis l'installation (`paused = t`, `revision = 1`). Repris par Olivier avec la commande du point 4 bis ; état ensuite `paused = f`, `revision = 2` |
| 15/12/2026, 05:51 | Lot admis, pièces protégées, paiement de 0,46320902 ZMR reporté (`InsufficientFunds`) | Normal : protection et paiement dans le même cycle. Le portefeuille annonce ensuite 6,06235 ZMR dépensables (6,0625 moins 0,00015 de frais de protection) |
| 15/12/2026, cycle suivant | Paiement reçu par le portefeuille personnel d'Olivier ; le portefeuille de la pool passe à 5,59904098 ZMR | 0,46320902 payés et 0,0001 de frais : les comptes tombent juste. Premier paiement Zecnero de la pool |

| 15/12/2026, 05:31 UTC | Solde du mineur débité (« Balance reset after payment », −0,46320902 ZMR) ; le portefeuille de la pool annonce 5,59904098 ZMR, tout à plus de 21 confirmations | Le paiement est final, soldé une seule fois |
| 15/12/2026 | Le paiement n'apparaît pas dans la liste des paiements du site, « Total paid » reste à 0 | L'adresse du mineur est aussi l'adresse des frais de la pool : ses mouvements montrent 0,060625 ZMR de frais (1 % du bloc) et 0,402584 ZMR pour ses parts. Miningcore ne liste pas un paiement à une adresse de frais (voir « Après un premier bloc »). Olivier garde cette adresse de frais |

Non relevé : un paiement à un mineur dont l'adresse n'est pas celle des frais (sa ligne dans la liste des paiements) ; un bloc et un paiement en solo.

## Ce qui a été essayé, et ce qui ne l'a pas été

Essayé sur le laboratoire (programmes officiels `zecnerod` 1.0.0 et `zecnero-wallet` 0.4.2, sommes SHA-256 vérifiées) :

| Essai | Résultat |
| --- | --- |
| `zecnero-wallet --network mainnet … --rpc-url http://127.0.0.1:8732 --no-cookie new`, nœud éteint, dans un terminal simulé | Phrase de passe demandée deux fois ; portefeuille créé (fichier en 0600), 24 mots affichés, adresse unifiée `nu1…` de 107 caractères, adresse de minage `N1…` |
| `unified-address` et `receive` pendant que `serve` tient le portefeuille | Refusées : « wallet is open in another program » |
| Le réglage du point 1.4, `check-config` | `Config OK: Mainnet, RPC 0.0.0.0:8732, miner address set` |
| Nœud démarré 20 secondes avec ce réglage, sans accès au réseau Zecnero | Écoute sur `0.0.0.0:8732` et `0.0.0.0:8733` ; RPC sans identifiant ; `"chain":"main"` ; bloc d'origine `a958c0b2…0195` ; `getblocktemplate` : erreur −10 (pas synchronisé) |
| Même réglage avec `listen_addr = "[::]:8733"`, machine sans IPv6 | Le nœud refuse de démarrer |
| `zecnero-wallet status` contre ce nœud | `"reachable": true`, `"network_matches": true`, mode « OwnNode » |
| Sur une chaîne privée : `serve --listen ADRESSE_LOCALE:18735 --allow-non-loopback`, jeton, `getinfo`, `validate_address`, `shield`, `send` | Fonctionnent ; sans jeton : 401 ; jeton en 0600 |
| Sur une chaîne privée : la page d'administration, le minage avec `xmrig-zecnero`, un paiement | Voir `xtrapool-admin/README.md`, section « Zecnero » |
| Récupération et compilation de `xtrapool-4` comme le fait `install.sh` | 0 erreur ; le Miningcore obtenu sert les pools Zecnero |

Non essayé :

- **Tout ce qui passe par systemd** : les deux unités de ce document sont écrites d'après les options des programmes, sans avoir été lancées. La transmission de la phrase de passe par `EnvironmentFile` n'a été essayée que par une variable d'environnement posée à la main.
- `runuser -u zecnero --` devant les commandes : sur le laboratoire elles étaient lancées directement.
- La vérification de la signature GPG : les sommes SHA-256 ont été vérifiées, la signature non.
- `ufw` dans le conteneur, la passerelle et le tunnel avec ces deux couples.
- La synchronisation avec le réseau principal, un nœud qui a des pairs, `getblocktemplate` sur le réseau principal.
- `install.sh --upgrade-miningcore` de bout en bout vers `xtrapool-4` (remplacement et redémarrage par systemd).
- Le réseau de test public, que le plan prévoyait avant le réseau principal.
- Sur le réseau principal : plusieurs mineurs payés par un même lot, un changement de clé RandomX pendant le minage, le mode solo jusqu'au paiement, un paiement `rejected` ou `expired`. Un bloc et un paiement en PPLNS ont été constatés par Olivier (« Constats sur le réseau principal »).
- Le retrait (point 7).

Documents liés : `Ajouter_un_noeud.md` (le chemin pour les autres monnaies) et `Tunnel_WireGuard.md` (tunnel et passerelle), tous deux documents du projet ; `xtrapool-admin/README.md` section « Zecnero » (la page et ses contrôles), `docs/zecnero.md` de la copie de Miningcore.
