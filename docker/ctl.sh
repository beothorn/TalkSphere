#!/bin/sh
# Shorthand for controlling the node of this container:  docker exec talksphere ctl status
exec talksphere node-ctl --node-root /data/node "$@"
