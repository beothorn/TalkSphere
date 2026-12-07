# T6. Detecting one machine behind several identities

T6. Can a node tell that several identities are one machine (or one failure domain) from presence alone?

One attacker machine runs several identities, so they connect and disconnect together (up to one 5-minute slot of
jitter, and 1 % of slots differing). The hard negatives are independent phones in the same time zone with the same
routine, and household pairs that share a router outage once a week.
Measures, from 5-minute presence bitmaps:
  coincidence   share of one identity's on/off transitions within ±1 slot of a transition of the other (min of both ways)
  phi           correlation of the two presence bitmaps
Hypotheses:
  H1 Coincidence separates clones from independent peers almost perfectly within a day or two, because independent
     people rarely flip within the same five minutes even when their routines match; phi alone does not, because
     matching routines already correlate presence.
  H2 Household pairs are not flagged as clones (they share only rare outages), which is right: A2 showed that treating
     them as one unit would be far too pessimistic.

## Share of pairs flagged (clones should be flagged; the others should not)

| days observed | rule | clones flagged | independent same-zone pairs flagged | household pairs flagged |
|---|---|---|---|---|
| 1 | coincidence ≥ 0.5 | 90.7% | 0.33% | 0.7% |
| 1 | coincidence ≥ 0.8 | 39.0% | 0.00% | 0.0% |
| 1 | coincidence ≥ 0.5 and phi ≥ 0.6 | 90.0% | 0.00% | 0.0% |
| 1 | phi ≥ 0.8 | 79.0% | 0.33% | 0.0% |
| 1 | phi ≥ 0.95 | 7.7% | 0.00% | 0.0% |
| 3 | coincidence ≥ 0.5 | 95.7% | 0.00% | 0.0% |
| 3 | coincidence ≥ 0.8 | 27.3% | 0.00% | 0.0% |
| 3 | coincidence ≥ 0.5 and phi ≥ 0.6 | 95.7% | 0.00% | 0.0% |
| 3 | phi ≥ 0.8 | 82.3% | 0.00% | 0.0% |
| 3 | phi ≥ 0.95 | 6.0% | 0.00% | 0.0% |
| 7 | coincidence ≥ 0.5 | 99.0% | 0.00% | 0.0% |
| 7 | coincidence ≥ 0.8 | 29.3% | 0.00% | 0.0% |
| 7 | coincidence ≥ 0.5 and phi ≥ 0.6 | 99.0% | 0.00% | 0.0% |
| 7 | phi ≥ 0.8 | 82.7% | 0.00% | 0.0% |
| 7 | phi ≥ 0.95 | 4.0% | 0.00% | 0.0% |

