# Research

Simplified simulations that test the algorithms of the
[trust and availability engine plan](../plans/23_Trust_and_availability/PLAN.md) before any of them is built into
TalkSphere. They do not run TalkSphere. Each one models only what the algorithm needs, so a result can be traced to
an assumption.

| Folder | Question | Report |
| --- | --- | --- |
| [availability](availability/README.md) | How to predict when peers are online, compute an item's availability, choose holders and repair | [Availability report](availability/README.md) |
| [trust](trust/README.md) | How to score peers, forget, treat newcomers, limit credit, check copies, explore and spot one machine behind many identities | [Trust report](trust/README.md) |

## How to run

The simulations need `python3` and `numpy`, nothing else. Every run is seeded, so the same command writes the same
numbers.

```bash
python3 research/availability/sims/a2_availability_math.py
```

Each script prints its tables and writes them to the matching `results/` file. To rerun everything, which takes
about 40 minutes:

```bash
research/run_all.sh
```

## Layout

- `lib/fleet.py`: the synthetic fleet. It includes:
  - phones, desktops and servers with local daily routines in ten time zones;
  - sessions that tend to continue once they have lasted a while;
  - permanent departures and data loss;
  - optional household pairs that share router outages.
- `lib/presence.py`: the presence estimators.
- `lib/holders.py`: the holder selection algorithms.
- `lib/stats.py`: Beta quantiles, exact k-of-n tails and scoring rules.
- `availability/sims/a*.py`, `trust/sims/t*.py`: one question each. The hypotheses are at the top of each file.
- `availability/results/`, `trust/results/`: the tables each script writes.

## What the models can and cannot show

The fleet is invented. Its routines, session lengths, lifetimes and loss rates are plausible guesses, not
measurements of real people. The conclusions that compare algorithms on the same fleet are robust, for example
"greedy with swaps is optimal 91 % of the time" or "averaging first overstates availability". The absolute numbers,
such as "7 holders for 99 %", depend on the fleet. The node will measure the real values itself.
