#!/bin/sh
# Container entry point. With arguments, run them (for example a backup). Without, create the node in /data/node on
# first start and serve it. The node.json is only read at creation: /config/node.json when mounted, otherwise a server
# that offers Storage, Messaging, hosted pages and posts, Discovery and public file sharing. Computation runs other
# people's code, so it is added only with TALKSPHERE_COMPUTATION=yes.
set -eu

if [ "$#" -gt 0 ]; then
    exec "$@"
fi

root=/data/node
if [ ! -f "$root/public-id" ]; then
    config=/config/node.json
    if [ ! -f "$config" ]; then
        config=/tmp/node.json
        computation=""
        if [ "${TALKSPHERE_COMPUTATION:-no}" = "yes" ]; then
            computation=',"computation":{}'
        fi
        # The built-in budgets are demonstration sized (1 MiB stored, one million credits ever issued).
        budgets='"credits":{"issuance":1000000000000},"capacity":{"bytes":268435456,"leases":4096,"operations":4096,"perOwner":512}'
        printf '{"version":1,%s,"messaging":{},"hostedPublications":{},"discovery":{},"files":{}%s}\n' \
            "$budgets" "$computation" > "$config"
    fi
    talksphere node-init --node-root "$root" --config "$config" > /dev/null
fi

id=$(talksphere node-show --node-root "$root" | grep -o 'cr2se:[A-Za-z0-9_=-]*' | head -n 1)
echo "TalkSphere node ID: $id"
echo "Clients connect with: $id?address=YOUR_SERVER_IP&port=YOUR_PUBLISHED_PORT"
exec talksphere serve --node-root "$root" --listen 0.0.0.0:7000
