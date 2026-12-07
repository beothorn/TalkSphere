# Computation

Ask a provider to run a short piece of JavaScript and send back the result. You pay for the time it takes.

Continue from [Getting started](getting-started.md).

## Run something

```bash
alice compute --via "$SERVER" --source '[3, 1, 2].sort().join(" < ")' --max-ms 1000 --max-spend 10
```

Use `--file script.js` for longer code. By default it costs one credit per second, at least one.

## Check the result

Run the same code on your own node and compare. Add `--deterministic` if it always gives the same answer.

```bash
OPERATION=$(alice compute --via "$SERVER" --source '6 * 7' --max-ms 1000 --max-spend 10 | field operation)
alice compute-check --operation "$OPERATION" --deterministic
```

## Offering computation

Add `"computation":{}` to `node.json`. Your node then runs code **only** for peers you trust
(`trust --millionths 1` or more).

**Warning:** each run has its own limited process with no file or network access, but this is not a strong sandbox.
Trust only people you would let run code on your machine.
