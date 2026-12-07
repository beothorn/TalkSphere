# A4. Coding versus replication

A4. When does Reed-Solomon coding beat whole replicas?

Hypotheses:
  H1 On phones (online about a third of the time) k-of-n coding needs several times less storage than replicas for
     the same availability, as Blake and Rodrigues predict (replication ~15/a, coding ~3/a).
  H2 On reliable servers replicas are as cheap as coding, and simpler: coding gains little.
  H3 A fixed cost per agreement (minimum price, checks, renewals) limits how large k should be; moderate k (2-4)
     captures most of the saving.
Pieces are priced by size: a piece of a k-coded item costs (holder price)/k plus a fixed cost per agreement.
Selection is greedy cover + local search over 200 candidates with true profiles; target: average availability 0.99.

## Phones only, fixed cost per agreement 0.0

| k | pieces n | storage overhead n/k | cost | cost ÷ replicas | failures |
|---|---|---|---|---|---|
| 1 | 4.7 | 4.67x | 2.77 | 1.00 | 0 |
| 2 | 8.0 | 4.00x | 2.47 | 0.89 | 0 |
| 3 | 11.3 | 3.78x | 2.37 | 0.86 | 0 |
| 4 | 13.7 | 3.42x | 2.26 | 0.82 | 0 |
| 6 | 19.0 | 3.17x | 2.21 | 0.80 | 0 |
| 8 | 25.0 | 3.12x | 2.21 | 0.80 | 0 |

## Phones only, fixed cost per agreement 0.3

| k | pieces n | storage overhead n/k | cost | cost ÷ replicas | failures |
|---|---|---|---|---|---|
| 1 | 4.7 | 4.67x | 4.17 | 1.00 | 0 |
| 2 | 7.3 | 3.67x | 4.62 | 1.11 | 0 |
| 3 | 10.0 | 3.33x | 5.32 | 1.28 | 0 |
| 4 | 12.3 | 3.08x | 5.98 | 1.43 | 0 |
| 6 | 17.0 | 2.83x | 7.32 | 1.75 | 0 |
| 8 | 21.7 | 2.71x | 8.72 | 2.09 | 0 |

## Mixed fleet, fixed cost per agreement 0.0

| k | pieces n | storage overhead n/k | cost | cost ÷ replicas | failures |
|---|---|---|---|---|---|
| 1 | 5.3 | 5.33x | 3.35 | 1.00 | 0 |
| 2 | 8.0 | 4.00x | 2.82 | 0.84 | 0 |
| 3 | 10.3 | 3.44x | 2.61 | 0.78 | 0 |
| 4 | 14.0 | 3.50x | 2.59 | 0.77 | 0 |
| 6 | 19.7 | 3.28x | 2.50 | 0.75 | 0 |
| 8 | 26.0 | 3.25x | 2.52 | 0.75 | 0 |

## Mixed fleet, fixed cost per agreement 0.3

| k | pieces n | storage overhead n/k | cost | cost ÷ replicas | failures |
|---|---|---|---|---|---|
| 1 | 4.7 | 4.67x | 4.60 | 1.00 | 0 |
| 2 | 7.3 | 3.67x | 5.00 | 1.09 | 0 |
| 3 | 10.0 | 3.33x | 5.63 | 1.22 | 0 |
| 4 | 12.7 | 3.17x | 6.36 | 1.38 | 0 |
| 6 | 18.0 | 3.00x | 7.90 | 1.72 | 0 |
| 8 | 22.7 | 2.83x | 9.36 | 2.04 | 0 |

## Servers only, fixed cost per agreement 0.0

| k | pieces n | storage overhead n/k | cost | cost ÷ replicas | failures |
|---|---|---|---|---|---|
| 1 | 1.0 | 1.00x | 4.29 | 1.00 | 0 |
| 2 | 2.3 | 1.17x | 5.26 | 1.23 | 0 |
| 3 | 4.0 | 1.33x | 6.40 | 1.49 | 0 |
| 4 | 5.0 | 1.25x | 6.16 | 1.44 | 0 |
| 6 | 7.0 | 1.17x | 5.98 | 1.39 | 0 |
| 8 | 9.0 | 1.12x | 5.95 | 1.39 | 0 |

## Servers only, fixed cost per agreement 0.3

| k | pieces n | storage overhead n/k | cost | cost ÷ replicas | failures |
|---|---|---|---|---|---|
| 1 | 1.0 | 1.00x | 4.59 | 1.00 | 0 |
| 2 | 2.0 | 1.00x | 5.37 | 1.17 | 0 |
| 3 | 4.0 | 1.33x | 7.60 | 1.66 | 0 |
| 4 | 5.0 | 1.25x | 7.66 | 1.67 | 0 |
| 6 | 7.0 | 1.17x | 8.08 | 1.76 | 0 |
| 8 | 9.0 | 1.12x | 8.65 | 1.88 | 0 |

## Phones only, target 0.999, fixed cost per agreement 0.0

| k | pieces n | storage overhead n/k | cost | cost ÷ replicas | failures |
|---|---|---|---|---|---|
| 1 | 7.3 | 7.33x | 4.54 | 1.00 | 0 |
| 2 | 11.0 | 5.50x | 3.58 | 0.79 | 0 |
| 3 | 14.3 | 4.78x | 3.20 | 0.70 | 0 |
| 4 | 16.7 | 4.17x | 2.93 | 0.64 | 0 |
| 6 | 23.0 | 3.83x | 2.77 | 0.61 | 0 |
| 8 | 29.3 | 3.67x | 2.68 | 0.59 | 0 |

## Phones only, target 0.999, fixed cost per agreement 0.1

| k | pieces n | storage overhead n/k | cost | cost ÷ replicas | failures |
|---|---|---|---|---|---|
| 1 | 7.3 | 7.33x | 5.28 | 1.00 | 0 |
| 2 | 10.3 | 5.17x | 4.54 | 0.86 | 0 |
| 3 | 13.3 | 4.44x | 4.46 | 0.85 | 0 |
| 4 | 16.0 | 4.00x | 4.51 | 0.85 | 0 |
| 6 | 21.3 | 3.56x | 4.87 | 0.92 | 0 |
| 8 | 27.0 | 3.38x | 5.36 | 1.02 | 0 |

## Phones with the same availability (no heterogeneity to exploit), target 0.99, no fixed cost

| k | pieces n | storage overhead n/k | cost | cost ÷ replicas | failures |
|---|---|---|---|---|---|
| 1 | 7.0 | 7.00x | 7.00 | 1.00 | 0 |
| 2 | 11.0 | 5.50x | 5.50 | 0.79 | 0 |
| 4 | 18.3 | 4.58x | 4.58 | 0.65 | 0 |
| 8 | 32.7 | 4.08x | 4.08 | 0.58 | 0 |

