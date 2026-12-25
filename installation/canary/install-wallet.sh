#!/usr/bin/env bash
# Canary (CANARY) wallet of the node for XtraPool: step 2, on the machine of the node
# (install-node.sh must have been run there first, and the node must be running).
#
# A Canary wallet lives inside the node: one file, wallet.json, in the node's data folder.
# It holds 24 recovery words, encrypted with a password (Argon2id, XChaCha20-Poly1305).
# The 24 words alone rebuild the wallet anywhere; the password only opens this file.
# The node starts with the wallet locked: it can receive and show its balance, not send.
#
# What it does:
#   /var/lib/canary/wallet.json     the wallet, made by the node itself (mode 0600, account
#                                   "canary" only)
#   /root/canary-wallet-backup/     a copy of that file, to take off this machine
#
# The 24 words are shown ONCE, on the terminal, and written nowhere. The password is not
# written anywhere either: nothing on this machine needs it until a pool has to pay.
# An existing wallet is never replaced: run again, the script only shows its address.
#
# Usage (as root):   ./install-wallet.sh             create the wallet
#                    ./install-wallet.sh --restore   rebuild it from its 24 words
#
# The password is asked on the terminal, or read from CANARY_WALLET_PASSWORD; the words of
# --restore are asked on the terminal, or read from CANARY_WALLET_WORDS.

set -euo pipefail
GIVEN_PASSWORD="${CANARY_WALLET_PASSWORD:-}"
GIVEN_WORDS="${CANARY_WALLET_WORDS:-}"
unset CANARY_WALLET_PASSWORD CANARY_WALLET_WORDS
export PATH=/usr/sbin:/usr/bin:/sbin:/bin

BIN=/usr/local/bin/canary
NODE_USER=canary
NODE_HOME=/var/lib/canary
WALLET="$NODE_HOME/wallet.json"
BACKUP_DIR=/root/canary-wallet-backup
RESTORE=0
WORK=""

usage() {
    cat <<'EOF'
Usage: install-wallet.sh [--restore]          (as root)

  --restore    Rebuild the wallet from its 24 words instead of creating a new one.
               A new password is chosen for the file
  -h, --help   This help

The password is asked on the terminal (10 characters at least), or read from the
CANARY_WALLET_PASSWORD environment variable.
EOF
}

say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }
cleanup() { [ -z "$WORK" ] || rm -rf "$WORK"; }
trap cleanup EXIT

while [ $# -gt 0 ]; do
    case "$1" in
        --restore)  RESTORE=1; shift ;;
        -h|--help)  usage; exit 0 ;;
        *)          usage >&2; die "option inconnue : $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || die "à lancer en root."
[ -x "$BIN" ] || die "$BIN absent : lancer d'abord install-node.sh."
id "$NODE_USER" >/dev/null 2>&1 || die "compte $NODE_USER absent : lancer d'abord install-node.sh."

# Every command goes to the node as the node's own account, without the caller's variables.
# Secrets go in on standard input or in a file of a private folder, never on a command line.
as_node() { (cd "$NODE_HOME" && runuser -u "$NODE_USER" -- env -i HOME="$NODE_HOME" PATH=/usr/bin:/bin "$@"); }
node_rpc() { as_node "$BIN" rpc "$@" --datadir "$NODE_HOME"; }

say "Nœud"
node_rpc getblockcount >/dev/null 2>&1 || die "le nœud ne répond pas (systemctl status canary-node). Le portefeuille est créé par le nœud : le démarrer d'abord."
STATUS="$(node_rpc walletstatus)"
info "le nœud répond, hauteur $(node_rpc getblockcount | tr -d ' \n')"

ask_password() {
    if [ -n "$GIVEN_PASSWORD" ]; then
        PASSWORD="$GIVEN_PASSWORD"
    else
        [ -t 0 ] || die "pas de terminal pour saisir le mot de passe (ou donner CANARY_WALLET_PASSWORD)."
        IFS= read -r -s -p "   Mot de passe du portefeuille : " PASSWORD; printf '\n'
        IFS= read -r -s -p "   Le même, une seconde fois   : " AGAIN; printf '\n'
        [ "$PASSWORD" = "$AGAIN" ] || die "les deux saisies diffèrent. Rien n'a été créé."
    fi
    [ "${#PASSWORD}" -ge 10 ] || die "mot de passe trop court : 10 caractères au moins."
    case "$PASSWORD" in *$'\n'*|*$'\r'*) die "le mot de passe ne peut pas contenir de retour à la ligne." ;; esac
}

show_address() {
    ADDRESS="$(as_node "$BIN" wallet address --datadir "$NODE_HOME" | tr -d ' \r\n')"
    [[ "$ADDRESS" =~ ^canary1[0-9a-z]{40,}$ ]] || die "adresse inattendue : ${ADDRESS:-aucune}"
    info "adresse : $ADDRESS"
}

backup_wallet() {
    local copy
    install -d -m 0700 -o root -g root "$BACKUP_DIR"
    copy="$BACKUP_DIR/wallet-${ADDRESS:0:19}-$(date +%Y%m%d-%H%M%S).json"
    install -m 0600 -o root -g root "$WALLET" "$copy"
    info "copie du portefeuille : $copy"
}

# The node leaves a wallet it has just made open. Lock it, check that the password opens
# it, read its address while it is open (a wallet rebuilt from its words has no address
# yet: the node can only make the first one then), and lock it again.
lock_and_check() {
    node_rpc lock >/dev/null
    printf '%s\n' "$PASSWORD" | as_node "$BIN" wallet unlock --datadir "$NODE_HOME" >/dev/null 2>"$WORK/err" \
        || { sed 's/^Wallet password: //; s/^/   /' "$WORK/err"; die "contrôle : le mot de passe n'ouvre pas le portefeuille qui vient d'être écrit."; }
    show_address
    node_rpc lock >/dev/null
    printf '%s\n' "$(node_rpc walletstatus)" | grep -q '"unlocked": false' || die "contrôle : le portefeuille n'est pas verrouillé."
    info "contrôle : le mot de passe ouvre le portefeuille ; il est de nouveau verrouillé"
}

if printf '%s\n' "$STATUS" | grep -q '"has_wallet": true'; then
    say "Portefeuille déjà en place"
    [ "$RESTORE" -eq 0 ] || die "$WALLET existe déjà : il n'est jamais remplacé. Le mettre de côté vous-même si c'est voulu (nœud arrêté)."
    show_address
    info "rien n'est changé. Copies déjà faites : $(find "$BACKUP_DIR" -name 'wallet-*.json' 2>/dev/null | wc -l) dans $BACKUP_DIR"
else
    [ ! -e "$WALLET" ] || die "$WALLET existe mais le nœud ne le connaît pas : redémarrer le nœud (systemctl restart canary-node), puis relancer."
    # A private folder in memory when there is one, for the short-lived files below.
    if [ -d /dev/shm ] && [ -w /dev/shm ]; then WORK="$(mktemp -d /dev/shm/canary-wallet.XXXXXX)"; else WORK="$(mktemp -d /tmp/canary-wallet.XXXXXX)"; fi
    chown "$NODE_USER:$NODE_USER" "$WORK"; chmod 0700 "$WORK"
    if [ "$RESTORE" -eq 1 ]; then
        say "Portefeuille rebâti depuis ses 24 mots"
        if [ -n "$GIVEN_WORDS" ]; then
            WORDS="$GIVEN_WORDS"
        else
            [ -t 0 ] || die "pas de terminal pour saisir les 24 mots (ou donner CANARY_WALLET_WORDS)."
            IFS= read -r -p "   Les 24 mots, séparés par des espaces : " WORDS
        fi
        WORDS="$(printf '%s' "$WORDS" | tr -s ' \t' ' ' | sed 's/^ //; s/ $//')"
        [[ "$WORDS" =~ ^[a-z]+( [a-z]+){23}$ ]] || die "il faut exactement 24 mots en minuscules, séparés par des espaces. Rien n'a été créé."
        info "Choisir le mot de passe qui protégera le fichier sur cette machine."
        ask_password
        ( umask 077; printf '%s\n' "$WORDS" > "$WORK/words" ); chown "$NODE_USER:$NODE_USER" "$WORK/words"
        printf '%s\n' "$PASSWORD" | as_node "$BIN" wallet restore --phrase-file "$WORK/words" --datadir "$NODE_HOME" >"$WORK/out" 2>"$WORK/err" \
            || { rm -f "$WORK/words"; sed 's/^Wallet password: //; s/^/   /' "$WORK/err"; die "le nœud refuse ces 24 mots. Rien n'a été créé."; }
        rm -f "$WORK/words"
        info "portefeuille rebâti : $WALLET"
    else
        say "Nouveau portefeuille"
        ask_password
        printf '\n'
        info "LES 24 MOTS CI-DESSOUS NE SERONT PLUS JAMAIS AFFICHÉS."
        info "Les noter sur papier, dans l'ordre. Ils suffisent à dépenser les pièces, sans mot de passe."
        printf '\n'
        # The words go straight from the node to the terminal: they are not kept in a variable
        # or a file by this script.
        printf '%s\n' "$PASSWORD" | as_node "$BIN" wallet create --datadir "$NODE_HOME" 2>"$WORK/err" \
            || { sed 's/^Wallet password: //; s/^/   /' "$WORK/err"; die "le nœud refuse de créer le portefeuille."; }
        printf '\n'
        if [ -t 0 ]; then
            IFS= read -r -p "   Appuyer sur Entrée quand les 24 mots sont notés… " _
        fi
        info "portefeuille créé : $WALLET"
    fi
    [ -f "$WALLET" ] || die "contrôle : $WALLET n'a pas été écrit."
    chown "$NODE_USER:$NODE_USER" "$WALLET"; chmod 0600 "$WALLET"
    lock_and_check
    backup_wallet
fi

say "État"
as_node "$BIN" wallet balance --datadir "$NODE_HOME" 2>&1 | sed 's/^/   /'
printf '%s\n' "$(node_rpc walletstatus)" | grep -q '"unlocked": false' && info "portefeuille verrouillé : il reçoit, il n'envoie pas" || info "ATTENTION : le portefeuille est déverrouillé (canaryctl rpc lock pour le verrouiller)."

say "Terminé"
info "Adresse du portefeuille du nœud : $ADDRESS"
info "À FAIRE MAINTENANT : ranger les 24 mots hors de cette machine, et sortir une copie de $BACKUP_DIR."
info "Les 24 mots seuls rebâtissent le portefeuille (./install-wallet.sh --restore). Le fichier ne sert qu'avec son mot de passe."
info "Le mot de passe n'est écrit nulle part sur cette machine."
