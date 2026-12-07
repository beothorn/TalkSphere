"""Small statistics used by the simulations: Beta quantiles, Poisson-binomial tails, scoring rules.

Only the standard library and numpy are used, so the same functions can be ported to Rust one for one.
"""
import math
import numpy as np


def _betacf(a, b, x):
    # Continued fraction for the incomplete beta function (modified Lentz), as in Numerical Recipes.
    tiny = 1e-300
    qab, qap, qam = a + b, a + 1, a - 1
    c, d = 1.0, 1 - qab * x / qap
    d = 1 / (d if abs(d) > tiny else tiny)
    h = d
    for m in range(1, 300):
        m2 = 2 * m
        aa = m * (b - m) * x / ((qam + m2) * (a + m2))
        d = 1 + aa * d; d = 1 / (d if abs(d) > tiny else tiny)
        c = 1 + aa / c; c = c if abs(c) > tiny else tiny
        h *= d * c
        aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2))
        d = 1 + aa * d; d = 1 / (d if abs(d) > tiny else tiny)
        c = 1 + aa / c; c = c if abs(c) > tiny else tiny
        delta = d * c
        h *= delta
        if abs(delta - 1) < 1e-14:
            break
    return h


def betainc(a, b, x):
    """Regularized incomplete beta I_x(a, b)."""
    if x <= 0:
        return 0.0
    if x >= 1:
        return 1.0
    lbt = math.lgamma(a + b) - math.lgamma(a) - math.lgamma(b) + a * math.log(x) + b * math.log1p(-x)
    if x < (a + 1) / (a + b + 2):
        return math.exp(lbt) * _betacf(a, b, x) / a
    return 1 - math.exp(lbt) * _betacf(b, a, 1 - x) / b


def beta_quantile(q, a, b):
    """x such that I_x(a, b) = q, by bisection (always terminates inside (0, 1))."""
    lo, hi = 0.0, 1.0
    for _ in range(60):
        mid = (lo + hi) / 2
        if betainc(a, b, mid) < q:
            lo = mid
        else:
            hi = mid
    return (lo + hi) / 2


def wilson_lower(s, n, z=1.6449):
    if n == 0:
        return 0.0
    p = s / n
    den = 1 + z * z / n
    centre = p + z * z / (2 * n)
    margin = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n))
    return (centre - margin) / den


def at_least_k(p, k):
    """P(at least k successes) for independent probabilities p (..., n) along the last axis: exact DP, O(n k)."""
    p = np.asarray(p, dtype=float)
    shape = p.shape[:-1]
    n = p.shape[-1]
    if k <= 0:
        return np.ones(shape)
    if k > n:
        return np.zeros(shape)
    # f[j] = P(exactly j successes so far) for j < k; the tail is 1 - sum.
    f = np.zeros(shape + (k,))
    f[..., 0] = 1.0
    for i in range(n):
        pi = p[..., i][..., None]
        shifted = np.concatenate([np.zeros(shape + (1,)), f[..., :-1]], axis=-1)
        f = f * (1 - pi) + shifted * pi
    return 1 - f.sum(axis=-1)


def at_least_k_weighted(p, pieces, k):
    """Like at_least_k, but unit i holds pieces[i] pieces that are available together (one failure domain).
    p has shape (..., units)."""
    p = np.asarray(p, dtype=float)
    shape = p.shape[:-1]
    total = int(sum(pieces))
    if k <= 0:
        return np.ones(shape)
    if k > total:
        return np.zeros(shape)
    f = np.zeros(shape + (total + 1,))
    f[..., 0] = 1.0
    for i, m in enumerate(pieces):
        pi = p[..., i][..., None]
        shifted = np.concatenate([np.zeros(shape + (m,)), f[..., :-m]], axis=-1)
        f = f * (1 - pi) + shifted * pi
    return f[..., k:].sum(axis=-1)


def brier(pred, actual):
    return float(np.mean((pred - actual) ** 2))


def logloss(pred, actual):
    p = np.clip(pred, 1e-4, 1 - 1e-4)
    return float(-np.mean(actual * np.log(p) + (1 - actual) * np.log(1 - p)))


def table(headers, rows):
    """A Markdown table."""
    out = ["| " + " | ".join(headers) + " |", "|" + "---|" * len(headers)]
    for r in rows:
        out.append("| " + " | ".join(str(c) for c in r) + " |")
    return "\n".join(out)
