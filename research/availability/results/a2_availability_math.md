# A2. Availability of an item at several peers

A2. How should the availability of an item stored at several peers be computed?

Hypotheses:
  H1 Computing per hour and then averaging is accurate; averaging each peer's availability first and then combining
     them as if independent is wrong, because peers share daily rhythms. The error grows when peers share a time zone.
  H2 The exact Poisson-binomial tail per hour is accurate for k-of-n coded items too.
  H3 Identities on one machine (clones: identical presence) make the independent formula grossly overconfident;
     treating such a group as one unit (online with the probability of its best member, holding all its pieces)
     removes the error.
  H4 Mild shared outages (a household router down a few hours a week) barely matter, and merging such peers as if
     they were one machine is far too pessimistic. So only near-identical presence should be merged.
Predictions use each peer's true long-run hour-of-week profile (an oracle), so only the combination formula is tested.
Realized availability is measured on a fresh 4-week run. Errors are shown as bias / mean absolute error of
availability, and as the ratio of predicted to realized unavailability (1 - A), which is what "nines" measure.

## Mixed fleet, ten time zones, independent peers

Each cell: bias / mean absolute error / predicted÷realized unavailability (1.00 is perfect).

| fleet | k of n | mean realized | per hour | average first | groups merged |
|---|---|---|---|---|---|
| mixed | 1 of 3 | 0.8709 | -0.0003 / 0.0071 / 1.00 | +0.0070 / 0.0203 / 0.95 | -0.0003 / 0.0071 / 1.00 |
| mixed | 1 of 6 | 0.9743 | +0.0003 / 0.0027 / 0.99 | +0.0077 / 0.0098 / 0.70 | +0.0003 / 0.0027 / 0.99 |
| mixed | 2 of 6 | 0.8559 | -0.0004 / 0.0075 / 1.00 | +0.0181 / 0.0252 / 0.87 | -0.0004 / 0.0075 / 1.00 |
| mixed | 4 of 12 | 0.8942 | -0.0014 / 0.0061 / 1.01 | +0.0244 / 0.0269 / 0.77 | -0.0014 / 0.0061 / 1.01 |

## Phones only, one time zone (a local community)

Each cell: bias / mean absolute error / predicted÷realized unavailability (1.00 is perfect).

| fleet | k of n | mean realized | per hour | average first | groups merged |
|---|---|---|---|---|---|
| phones, 1 zone | 1 of 3 | 0.7166 | +0.0010 / 0.0081 / 1.00 | +0.0783 / 0.0783 / 0.72 | +0.0010 / 0.0081 / 1.00 |
| phones, 1 zone | 1 of 6 | 0.8375 | +0.0016 / 0.0054 / 0.99 | +0.1197 / 0.1197 / 0.26 | +0.0016 / 0.0054 / 0.99 |
| phones, 1 zone | 2 of 6 | 0.6754 | +0.0002 / 0.0065 / 1.00 | +0.0944 / 0.0944 / 0.71 | +0.0002 / 0.0065 / 1.00 |
| phones, 1 zone | 4 of 12 | 0.6688 | +0.0005 / 0.0041 / 1.00 | +0.1079 / 0.1085 / 0.67 | +0.0005 / 0.0041 / 1.00 |

## Mixed fleet where half the identities are clones on one machine

Each cell: bias / mean absolute error / predicted÷realized unavailability (1.00 is perfect).

| fleet | k of n | mean realized | per hour | average first | groups merged |
|---|---|---|---|---|---|
| clones | 1 of 3 | 0.7175 | +0.0710 / 0.0712 / 0.75 | +0.1050 / 0.1052 / 0.63 | -0.0018 / 0.0119 / 1.01 |
| clones | 1 of 6 | 0.8436 | +0.0875 / 0.0875 / 0.44 | +0.1191 / 0.1191 / 0.24 | -0.0018 / 0.0081 / 1.01 |
| clones | 2 of 6 | 0.8464 | -0.0399 / 0.0403 / 1.26 | -0.0116 / 0.0292 / 1.08 | -0.0011 / 0.0085 / 1.01 |
| clones | 4 of 12 | 0.8599 | -0.0183 / 0.0218 / 1.13 | +0.0175 / 0.0273 / 0.88 | -0.0017 / 0.0079 / 1.01 |

## Household pairs sharing router outages (weekly, ~3 h)

Each cell: bias / mean absolute error / predicted÷realized unavailability (1.00 is perfect).

| fleet | k of n | mean realized | per hour | average first | groups merged |
|---|---|---|---|---|---|
| households | 1 of 3 | 0.8626 | +0.0033 / 0.0098 / 0.98 | +0.0103 / 0.0204 / 0.93 | -0.0254 / 0.0284 / 1.18 |
| households | 1 of 6 | 0.9693 | +0.0009 / 0.0038 / 0.97 | +0.0097 / 0.0117 / 0.68 | -0.0180 / 0.0186 / 1.59 |
| households | 2 of 6 | 0.8501 | +0.0030 / 0.0098 / 0.98 | +0.0187 / 0.0249 / 0.88 | +0.1045 / 0.1045 / 0.30 |
| households | 4 of 12 | 0.8666 | +0.0028 / 0.0087 / 0.98 | +0.0350 / 0.0364 / 0.74 | +0.1054 / 0.1054 / 0.21 |

