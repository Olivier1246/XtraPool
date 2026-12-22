#!/usr/bin/env bash
# FIZZY (FZY) pool wallet for XtraPool: step 2 of 3, on the machine of the node
# (install-node.sh must have been run there first).
#
# A FIZZY wallet is one file, wallet.json: one key, one address, the key encrypted with a
# password (ChaCha20-Poly1305, scrypt). There are no recovery words: the only backup is the
# file AND its password. The node holds no key; the pool program opens this file itself to
# pay the miners.
#
# What it does:
#   account "fizzy-pool"                  owns the wallet and, later, runs the pool
#   /var/lib/fizzy-pool/wallet.json       the wallet (mode 0600, that account only)
#   /etc/fizzy/pool.pass                  its password (mode 0600, root only): the pool
#                                         service reads it at each start, so that payouts
#                                         resume without anyone typing it (Olivier's choice)
#   /root/fizzy-wallet-backup/            a copy of the wallet file, to take off this machine
#
# An existing wallet is never replaced. Run again, the script only checks that the password
# file opens the wallet, and offers to write it again.
#
# Usage (as root):   ./install-wallet.sh              create the pool wallet
#                    ./install-wallet.sh --import F   use a wallet.json made elsewhere
#
# The password is asked on the terminal, or read from FIZZY_WALLET_PASSWORD.

set -euo pipefail
# The system's own programs only: the Python that runs the checks below is then the very
# one the services will run (/usr/bin/python3).
export PATH=/usr/sbin:/usr/bin:/sbin:/bin

APP=/opt/fizzy/app
POOL_USER=fizzy-pool
POOL_HOME=/var/lib/fizzy-pool
WALLET="$POOL_HOME/wallet.json"
PASS_DIR=/etc/fizzy
PASS_FILE="$PASS_DIR/pool.pass"
BACKUP_DIR=/root/fizzy-wallet-backup
IMPORT=""

usage() {
    cat <<'EOF'
Usage: install-wallet.sh [--import FILE]          (as root)

  --import FILE   Use this wallet.json (made on another machine with the FIZZY programs)
                  instead of creating one. It must be encrypted; its password is asked
  -h, --help      This help

The password is asked on the terminal (10 characters at least for a new wallet, the rule of the FIZZY
wallet), or read from the FIZZY_WALLET_PASSWORD environment variable.
EOF
}

say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
    case "$1" in
        --import)   IMPORT="${2:-}"; shift 2 ;;
        -h|--help)  usage; exit 0 ;;
        *)          usage >&2; die "option inconnue : $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || die "à lancer en root."
for needed in fizzy_wallet.py fizzy_crypto.py libfizzyhash.so libfizzyrx.so; do
    [ -f "$APP/$needed" ] || die "$APP/$needed absent : lancer d'abord install-node.sh."
done
[ -z "$IMPORT" ] || [ -f "$IMPORT" ] || die "--import : fichier introuvable : $IMPORT"

say "Compte et dossiers"
if id "$POOL_USER" >/dev/null 2>&1; then
    info "compte $POOL_USER : déjà là"
else
    useradd --system --home-dir "$POOL_HOME" --shell /usr/sbin/nologin "$POOL_USER"
    info "compte $POOL_USER créé"
fi
install -d -m 0700 -o "$POOL_USER" -g "$POOL_USER" "$POOL_HOME"
install -d -m 0700 -o root -g root "$PASS_DIR" "$BACKUP_DIR"

# The project's wallet code, without root rights and without any variable of the caller.
# The password goes in on standard input, never on a command line.
as_pool() { (cd "$APP" && runuser -u "$POOL_USER" -- env -i PATH=/usr/bin:/bin HOME="$POOL_HOME" PYTHONDONTWRITEBYTECODE=1 PYTHONUTF8=1 "$@"); }

# Prints the address when the password read on standard input opens the wallet.
open_wallet() {
    as_pool python3 -c '
import sys
import fizzy_wallet as W
password = sys.stdin.readline().rstrip("\r\n")
try:
    print(W.load_wallet(sys.argv[1], password)["address"])
except Exception as error:
    sys.exit("refused: %s" % error)' "$WALLET"
}

ask_password() {   # $1: 1 = ask twice (new password)
    if [ -n "${FIZZY_WALLET_PASSWORD:-}" ]; then
        PASSWORD="$FIZZY_WALLET_PASSWORD"
    else
        [ -t 0 ] || die "pas de terminal pour saisir le mot de passe (ou donner FIZZY_WALLET_PASSWORD)."
        IFS= read -r -s -p "   Mot de passe du portefeuille : " PASSWORD; printf '\n'
        if [ "$1" -eq 1 ]; then
            IFS= read -r -s -p "   Le même, une seconde fois   : " AGAIN; printf '\n'
            [ "$PASSWORD" = "$AGAIN" ] || die "les deux saisies diffèrent. Rien n'a été créé."
        fi
    fi
    # FIZZY 2.2.0 asks 10 characters for a new wallet (8 before). A wallet made earlier keeps
    # its password: only the creation is held to the new length.
    if [ "$1" -eq 1 ]; then
        [ "${#PASSWORD}" -ge 10 ] || die "mot de passe trop court : 10 caractères au moins pour un nouveau portefeuille."
    else
        [ "${#PASSWORD}" -ge 8 ] || die "mot de passe trop court : 8 caractères au moins."
    fi
    case "$PASSWORD" in *$'\n'*|*$'\r'*) die "le mot de passe ne peut pas contenir de retour à la ligne." ;; esac
}

write_pass_file() {
    ( umask 077; printf '%s\n' "$PASSWORD" > "$PASS_FILE.tmp" )
    chown root:root "$PASS_FILE.tmp"; chmod 0600 "$PASS_FILE.tmp"
    mv "$PASS_FILE.tmp" "$PASS_FILE"
    info "mot de passe écrit dans $PASS_FILE (root seul, mode 0600)"
}

backup_wallet() {
    local copy
    copy="$BACKUP_DIR/wallet-$1-$(date +%Y%m%d-%H%M%S).json"
    install -m 0600 -o root -g root "$WALLET" "$copy"
    info "copie du portefeuille : $copy"
}

if [ -e "$WALLET" ]; then
    say "Portefeuille déjà en place"
    [ -z "$IMPORT" ] || die "$WALLET existe déjà : il n'est jamais remplacé. Le mettre de côté vous-même si c'est voulu."
    ADDRESS="$(as_pool python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["address"])' "$WALLET")"
    info "adresse : $ADDRESS"
    if [ -s "$PASS_FILE" ] && [ "$(open_wallet < "$PASS_FILE" 2>/dev/null || true)" = "$ADDRESS" ]; then
        info "le mot de passe de $PASS_FILE ouvre ce portefeuille : rien à faire"
    else
        info "$PASS_FILE est absent ou n'ouvre pas ce portefeuille : saisir son mot de passe."
        ask_password 0
        [ "$(printf '%s\n' "$PASSWORD" | open_wallet 2>/dev/null || true)" = "$ADDRESS" ] || die "ce mot de passe n'ouvre pas le portefeuille. $PASS_FILE n'a pas été modifié."
        write_pass_file
    fi
else
    if [ -n "$IMPORT" ]; then
        say "Portefeuille apporté"
        python3 - "$IMPORT" <<'PY' || die "--import : ce fichier n'est pas un portefeuille FIZZY chiffré (adresse, clé publique et bloc « enc » attendus)."
import json, re, sys
w = json.load(open(sys.argv[1]))
assert re.fullmatch(r"FZY[0-9a-f]{40}", w["address"]) and re.fullmatch(r"[0-9a-f]{64}", w["pubkey"])
assert isinstance(w.get("enc"), dict) and "secret" not in w
PY
        ask_password 0
        install -m 0600 -o "$POOL_USER" -g "$POOL_USER" "$IMPORT" "$WALLET"
        ADDRESS="$(printf '%s\n' "$PASSWORD" | open_wallet 2>/dev/null || true)"
        if [ -z "$ADDRESS" ]; then
            rm -f "$WALLET"
            die "ce mot de passe n'ouvre pas le fichier apporté. Rien n'a été installé."
        fi
        info "portefeuille installé : $WALLET"
    else
        say "Nouveau portefeuille"
        info "Il n'existe pas de mots de secours : sans le fichier ET ce mot de passe, les pièces sont perdues."
        ask_password 1
        ADDRESS="$(printf '%s\n' "$PASSWORD" | as_pool python3 -c '
import sys
import fizzy_wallet as W
password = sys.stdin.readline().rstrip("\r\n")
print(W.new_wallet(sys.argv[1], password)["address"])' "$WALLET")"
        chmod 0600 "$WALLET"
        info "portefeuille créé : $WALLET"
    fi
    info "adresse : $ADDRESS"
    write_pass_file
    [ "$(open_wallet < "$PASS_FILE" 2>/dev/null || true)" = "$ADDRESS" ] || die "contrôle : $PASS_FILE n'ouvre pas le portefeuille."
    info "contrôle : le mot de passe du fichier ouvre bien le portefeuille"
    backup_wallet "$ADDRESS"
fi

say "État"
as_pool python3 fizzy_wallet.py status --wallet "$WALLET" | sed 's/^/   /'
if curl -s -m 3 -o /dev/null http://127.0.0.1:8645/tip 2>/dev/null; then
    as_pool python3 fizzy_wallet.py balance --wallet "$WALLET" --node http://127.0.0.1:8645 | sed 's/^/   /'
else
    info "solde : le nœud ne répond pas sur 127.0.0.1:8645 (non lu)"
fi

say "Terminé"
info "Adresse de la pool : $ADDRESS"
info "À FAIRE MAINTENANT : sortir de cette machine une copie de $BACKUP_DIR"
info "et noter le mot de passe ailleurs. L'un sans l'autre ne sert à rien, et rien ne les remplace."
info "Étape suivante     : ./install-pool.sh"
