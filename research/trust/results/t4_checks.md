# T4. Checks that deter, and the outsourcing problem

T4. How often must copies be checked so that dropping data does not pay, and does it work if copies are identical?

A holder is paid g = 1 credit per day for L = 60 days to keep a copy that costs it s = 0.5 per day. A cheater deletes
the copy at once, saves s per day, and keeps being paid until a check catches it; then it loses the rest of the
contract (and, with a standing penalty F, the value of future business). Checks come at random times at rate ν per day;
each catches a missing copy with probability d.
Hypotheses:
  H1 Cheating stops paying when ν ≥ ν* where the exact condition is
       g·(1 - e^{-νdL})/(νd) - F·(1 - e^{-νdL})  ≤  L·(g - s)
     (expected pay until caught, minus penalty if caught, versus honest profit); the plan's simple form
     ν ≥ g/(d·(V+F)) with V the contract value is close when the contract is long.
  H2 If every holder stores identical bytes, a cheater can answer a check by fetching the byte from another holder
     that is online; with a well-replicated item that is almost always possible, so d collapses and no check rate
     deters. Sealing each holder's copy differently restores d = 1.

## Deterrence: expected credits of a cheater versus an honest holder (d = 1, 200,000 runs)

| penalty F | checks per day ν | days between checks | cheater earns | honest earns | better | exact threshold ν* | simple ν ≥ g/(d(V+F)) |
|---|---|---|---|---|---|---|---|
| 0.0 | 0.005 | 200 | 51.9 | 30.0 | cheat | 0.0266 | 0.0167 |
| 0.0 | 0.01 | 100 | 45.2 | 30.0 | cheat | 0.0266 | 0.0167 |
| 0.0 | 0.02 | 50 | 35.0 | 30.0 | cheat | 0.0266 | 0.0167 |
| 0.0 | 0.05 | 20 | 19.0 | 30.0 | honest | 0.0266 | 0.0167 |
| 0.0 | 0.1 | 10 | 10.0 | 30.0 | honest | 0.0266 | 0.0167 |
| 0.0 | 0.5 | 2 | 2.0 | 30.0 | honest | 0.0266 | 0.0167 |
| 20.0 | 0.005 | 200 | 46.6 | 30.0 | cheat | 0.0135 | 0.0125 |
| 20.0 | 0.01 | 100 | 36.3 | 30.0 | cheat | 0.0135 | 0.0125 |
| 20.0 | 0.02 | 50 | 20.9 | 30.0 | honest | 0.0135 | 0.0125 |
| 20.0 | 0.05 | 20 | 0.1 | 30.0 | honest | 0.0135 | 0.0125 |
| 20.0 | 0.1 | 10 | -10.0 | 30.0 | honest | 0.0135 | 0.0125 |
| 20.0 | 0.5 | 2 | -18.0 | 30.0 | honest | 0.0135 | 0.0125 |

## Outsourcing: detection per check with identical copies versus per-holder sealed copies

| other holders | each online | d, identical copies | d, sealed per holder | ν* identical | ν* sealed |
|---|---|---|---|---|---|
| 1 | 0.4 | 0.600 | 1.000 | 0.044 /day | 0.027 /day |
| 3 | 0.4 | 0.217 | 1.000 | 0.122 /day | 0.027 /day |
| 6 | 0.4 | 0.046 | 1.000 | 0.574 /day | 0.027 /day |
| 3 | 0.9 | 0.001 | 1.000 | 31.248 /day | 0.027 /day |

