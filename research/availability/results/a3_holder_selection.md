# A3. Holder selection

A3. How should holders be chosen to meet an availability target at least cost?

Hypotheses:
  H1 Greedy cover by availability gain per unit cost, followed by a short local search (drop, swap), finds sets within
     a few percent of the optimum and usually the optimum itself. (Revised after the first run: plain greedy + 1-for-1
     swaps was optimal only 61 % of the time, worst 2.2x; starting greedy from several good single holders and adding
     2-for-1 swaps fixes most of the gap.)
  H2 Ignoring cost (most available first) or ignoring availability (cheapest first) costs much more; picking holders
     in arbitrary order, as the current policy effectively does, costs the most and often needs many holders.
  H3 An every-hour target picks complementary peers (different time zones and routines) rather than just more peers.
Profiles are each peer's true hour-of-week availability, so only the algorithm is tested. Prices: servers ~10 credits,
desktops ~3, phones ~1, with ±30 % noise.

## Algorithms on 200-candidate markets (mean of 6 seeds)

| target | algorithm | mean cost | cost ÷ best | holders | failures | ms |
|---|---|---|---|---|---|---|
| mixed, average ≥ 0.99 | multi-start greedy + pair swaps | 3.0 | 1.00 | 4.2 | 0 | 753.8 |
| mixed, average ≥ 0.99 | greedy cover + local search | 3.1 | 1.04 | 4.8 | 0 | 42.1 |
| mixed, average ≥ 0.99 | greedy cover only | 3.3 | 1.12 | 5.2 | 0 | 38.9 |
| mixed, average ≥ 0.99 | most available first | 8.6 | 2.90 | 1.0 | 0 | 0.1 |
| mixed, average ≥ 0.99 | cheapest first | 5.3 | 1.78 | 9.2 | 0 | 0.3 |
| mixed, average ≥ 0.99 | arbitrary order (current policy) | 17.6 | 5.90 | 6.7 | 0 | 0.2 |
| mixed, average ≥ 0.999 | multi-start greedy + pair swaps | 4.8 | 1.00 | 6.8 | 0 | 1693.8 |
| mixed, average ≥ 0.999 | greedy cover + local search | 5.0 | 1.05 | 7.8 | 0 | 64.9 |
| mixed, average ≥ 0.999 | greedy cover only | 5.1 | 1.06 | 7.8 | 0 | 61.2 |
| mixed, average ≥ 0.999 | most available first | 16.9 | 3.52 | 1.8 | 0 | 0.1 |
| mixed, average ≥ 0.999 | cheapest first | 8.3 | 1.73 | 13.7 | 0 | 0.3 |
| mixed, average ≥ 0.999 | arbitrary order (current policy) | 20.9 | 4.35 | 8.2 | 0 | 0.2 |
| mixed, every-hour ≥ 0.99 | multi-start greedy + pair swaps | 4.6 | 1.00 | 6.8 | 0 | 1133.4 |
| mixed, every-hour ≥ 0.99 | greedy cover + local search | 5.1 | 1.10 | 8.2 | 0 | 21.0 |
| mixed, every-hour ≥ 0.99 | greedy cover only | 5.1 | 1.11 | 8.2 | 0 | 19.2 |
| mixed, every-hour ≥ 0.99 | most available first | 18.1 | 3.93 | 2.0 | 0 | 0.1 |
| mixed, every-hour ≥ 0.99 | cheapest first | 8.9 | 1.92 | 14.5 | 0 | 0.3 |
| mixed, every-hour ≥ 0.99 | arbitrary order (current policy) | 24.4 | 5.30 | 9.7 | 0 | 0.2 |
| phones, average ≥ 0.99 | multi-start greedy + pair swaps | 2.8 | 1.00 | 4.2 | 0 | 924.3 |
| phones, average ≥ 0.99 | greedy cover + local search | 3.0 | 1.07 | 5.2 | 0 | 43.1 |
| phones, average ≥ 0.99 | greedy cover only | 3.2 | 1.13 | 5.3 | 0 | 40.5 |
| phones, average ≥ 0.99 | most available first | 4.8 | 1.69 | 4.8 | 0 | 0.2 |
| phones, average ≥ 0.99 | cheapest first | 5.4 | 1.93 | 9.8 | 0 | 0.3 |
| phones, average ≥ 0.99 | arbitrary order (current policy) | 11.3 | 4.02 | 10.7 | 0 | 0.3 |
| phones, every-hour ≥ 0.99 | multi-start greedy + pair swaps | 4.0 | 1.00 | 6.2 | 0 | 1395.0 |
| phones, every-hour ≥ 0.99 | greedy cover + local search | 4.3 | 1.08 | 7.3 | 0 | 19.6 |
| phones, every-hour ≥ 0.99 | greedy cover only | 4.5 | 1.11 | 7.5 | 0 | 16.7 |
| phones, every-hour ≥ 0.99 | most available first | 7.8 | 1.95 | 8.0 | 0 | 0.2 |
| phones, every-hour ≥ 0.99 | cheapest first | 7.7 | 1.93 | 13.5 | 0 | 0.3 |
| phones, every-hour ≥ 0.99 | arbitrary order (current policy) | 17.3 | 4.33 | 16.2 | 0 | 0.3 |

## Greedy against the exact optimum (12 candidates, random targets 0.9-0.99, both modes)

| algorithm | instances | optimal | mean cost ÷ optimum | 95th percentile | worst |
|---|---|---|---|---|---|
| multi-start greedy + pair swaps | 282 | 91% | 1.023 | 1.189 | 1.721 |
| greedy cover + local search | 282 | 76% | 1.044 | 1.230 | 2.156 |
| greedy cover only | 282 | 27% | 1.410 | 2.272 | 3.559 |

## Complementarity: phones only, target 0.99

| mode | holders | distinct time zones | average availability | worst hour |
|---|---|---|---|---|
| average | 5 | 4 | 0.9909 | 0.9491 |
| every-hour | 6 | 5 | 0.9974 | 0.9901 |

