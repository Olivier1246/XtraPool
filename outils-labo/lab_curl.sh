#!/bin/bash
# curl towards the lab site as installed by install.sh (name pool.lan, private certificate).
exec curl -sk --noproxy '*' --resolve pool.lan:443:127.0.0.1 "$@"
