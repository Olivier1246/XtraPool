# Procédure du test regtest — commandes exécutées

Relevé des commandes passées le 07/12/2026 sur Ubuntu 24.04 (compte root, machine de test jetable). Ce n'est pas un script d'installation de production : il n'a pas été rejoué d'un seul tenant, les mots de passe sont ceux du laboratoire, et Miningcore y tourne en root.

Les chemins sont relatifs à un dossier de travail `~/pool`.

## 1. Paquets

```bash
apt-get update
apt-get -y install dotnet-sdk-10.0 git cmake ninja-build build-essential libssl-dev \
  pkg-config libboost-all-dev libsodium-dev libzmq5 libzmq3-dev libgmp-dev file \
  postgresql postgresql-contrib jq
```

## 2. Miningcore v0.4.0-rc.3

```bash
git clone --branch v0.4.0-rc.3 https://github.com/NINJAK1DD/miningcore mc4
cd mc4
git switch -c dev          # l'outil de version exige une branche nommée et l'historique complet
bash build-ubuntu-24.04.sh ~/pool/build4
cd ..
```

Note : le test avait commencé par un clone superficiel (`--depth 1`), complété ensuite par `git fetch --unshallow --tags origin`. Le clone complet ci-dessus est l'équivalent direct.

## 3. PostgreSQL

```bash
pg_ctlcluster 16 main start
su postgres -c "psql -v ON_ERROR_STOP=1 \
  -c \"CREATE ROLE miningcore WITH LOGIN ENCRYPTED PASSWORD 'test-only-regtest-pw';\" \
  -c \"CREATE DATABASE miningcore OWNER miningcore;\""

S=mc4/src/Miningcore/Persistence/Postgres/Scripts
su postgres -c "psql -v ON_ERROR_STOP=1 -d miningcore --single-transaction -f -" < $S/createdb.sql

# Contrôle des paiements, appliqué par l'administrateur de la base, compte applicatif = miningcore
cp $S/add_wallet_payout_control.sql /tmp/awpc.sql && chmod 644 /tmp/awpc.sql
su postgres -c "psql -X -v ON_ERROR_STOP=1 -d miningcore \
  -c \"SELECT set_config('miningcore.wallet_control_app_role','miningcore',false);\" \
  -f /tmp/awpc.sql"
```

## 4. Bitcoin Core 31.1 en regtest (deux nœuds)

```bash
mkdir dl-btc && cd dl-btc
curl -fLO https://bitcoincore.org/bin/bitcoin-core-31.1/bitcoin-31.1-x86_64-linux-gnu.tar.gz \
     -O   https://bitcoincore.org/bin/bitcoin-core-31.1/SHA256SUMS
sha256sum --ignore-missing --check SHA256SUMS      # doit afficher OK
mkdir ../btc && tar -xzf bitcoin-31.1-x86_64-linux-gnu.tar.gz -C ../btc --strip-components=1
cd ..

mkdir btcdata btcdata2
cp bitcoin.pool-node.conf btcdata/bitcoin.conf      # fichiers de ce dossier
cp bitcoin.peer-node.conf btcdata2/bitcoin.conf
btc/bin/bitcoind -datadir=$PWD/btcdata
btc/bin/bitcoind -datadir=$PWD/btcdata2

C1="btc/bin/bitcoin-cli -datadir=$PWD/btcdata"      # nœud de la pool
C2="btc/bin/bitcoin-cli -datadir=$PWD/btcdata2"     # nœud pair, portefeuille des mineurs
$C1 createwallet pool
$C2 createwallet miners
POOL=$($C1 getnewaddress pool bech32);  FEE=$($C1 getnewaddress fee bech32)
M1=$($C2 getnewaddress m1 bech32); M2=$($C2 getnewaddress m2 bech32); M3=$($C2 getnewaddress m3 bech32)
$C1 generatetoaddress 1 $POOL       # sort le nœud de l'état « synchronisation initiale »
```

## 5. Miningcore

Mettre les adresses `$POOL` et `$FEE` dans `config.regtest.json` (champs `address` et `rewardRecipients`), puis :

```bash
mkdir run && cp config.regtest.json run/config.json && cd run
openssl rand -hex 32 > admin.token && chmod 600 admin.token
export MININGCORE_ADMIN_API_TOKEN=$(cat admin.token)
~/pool/build4/Miningcore -c config.json
```

Attendu dans le journal : `Stratum ports 127.0.0.1:3032 online` et `Stratum ports 127.0.0.1:3042 online`.

## 6. Minage de test

```bash
# Solo : 4 parts pour M1
python3 regtest_miner.py 127.0.0.1 3032 $M1.rig1 4 0.3

# PPLNS : 10 tours, 3 / 2 / 1 parts
for r in $(seq 1 10); do
  python3 regtest_miner.py 127.0.0.1 3042 $M1.rig1 3 0.3
  python3 regtest_miner.py 127.0.0.1 3042 $M2.rig1 2 0.3
  python3 regtest_miner.py 127.0.0.1 3042 $M3.rig1 1 0.3
done
```

## 7. Maturité, reprise des paiements, contrôles

```bash
$C1 generatetoaddress 110 $($C2 getnewaddress other bech32)

# Après un cycle de paiement (30 s dans cette configuration) : blocs confirmés, soldes crédités
export PGPASSWORD=test-only-regtest-pw
psql -h 127.0.0.1 -U miningcore -d miningcore -c "select poolid,status,type,count(*) from blocks group by 1,2,3"
psql -h 127.0.0.1 -U miningcore -d miningcore -c "select poolid,address,amount from balances"

# Reprise des paiements (révision lue dans miningcore_payout_control.state)
su postgres -c "psql -X -d miningcore -c \"SELECT miningcore_payout_control.set_paused(false, 1, 'LAB-1 regtest resume');\""

# Après le cycle suivant
psql -h 127.0.0.1 -U miningcore -d miningcore -c "select poolid,address,amount,transactionconfirmationdata from payments"
$C1 generatetoaddress 1 $($C2 getnewaddress o2 bech32)
$C2 -rpcwallet=miners getreceivedbyaddress $M2 1

# API
curl -s http://127.0.0.1:4000/api/pools
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:4001/api/admin/stats/gc                                  # 401
curl -s -o /dev/null -w '%{http_code}\n' -H "Authorization: Bearer $(cat admin.token)" http://127.0.0.1:4001/api/admin/stats/gc   # 200
```

## Écarts entre ce relevé et le déroulé réel

- Le test solo a été fait en deux fois (2 parts à la difficulté 0,01, puis 2 parts à 0,000001) ; la difficulté des ports a été abaissée entre les deux pour accélérer le mineur de test.
- La configuration a été corrigée trois fois avant le démarrage complet (jeton d'administration, `addressType`, `bechPrefix`) ; `config.regtest.json` est la version finale.
