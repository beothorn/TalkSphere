# Earning credits

Instead of being given credits, hold something for a server. It pays you in its own credits, which you spend on its
services. The server uses this to keep encrypted copies of its data in several places.

The setup's server already asks for this, with the `credit.wanted` part of its `policy.json`.

Continue from [Getting started](getting-started.md).

## Earn

```bash
echo "something the server wants kept" > ~/ts/wanted.txt
server wanted-add --file ~/ts/wanted.txt
alice fulfil --contact "$SERVER"
alice balance --peer "$SERVER"
```

`fulfil` costs nothing. Alice's balance goes up by `creditsPerObject`. You must `trust` the server first (done in the
setup). Stay connected: the server checks that you still hold the copy.

## Protect a server's own data

The server operator adds an item, and users who run `fulfil` receive sealed copies until enough exist.

```bash
echo "important server data" > ~/ts/item.txt
server replica-add --file ~/ts/item.txt
bob fulfil --contact "$SERVER"
sleep 5
server replicas
```

`confirmed` counts the copies held now; `target` is how many the server wants (2 by default). `underfunded` means the
server needs some of that holder's credits to keep paying for checks of the copy.

All policy settings (how many copies, how often they are checked, starting credits for newcomers) are listed in the
[parameter reference](../docs_technical/policy/PARAMETERS.md). Restart the node after editing `policy.json`.
