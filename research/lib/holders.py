"""Holder selection algorithms compared in availability/sims/a3 and used by later simulations.

A candidate i has an hourly availability profile p[i, h] and a cost c[i]. An item stored as k-of-n pieces at a set S
is available in hour h with probability P(at least k of S online). Targets:
  average    mean over hours >= target
  every-hour each hour >= target
"""
import itertools
import numpy as np
import stats

def availability(p, S, k=1, mode="average"):
    if len(S) < k:
        return 0.0
    if k == 1:
        per = 1 - np.prod(1 - p[list(S)], axis=0)
    else:
        per = stats.at_least_k(p[list(S)].T, k)
    return float(per.mean() if mode == "average" else per.min())

def feasible(p, S, target, k=1, mode="average"):
    return availability(p, S, k, mode) >= target - 1e-12

def _gain_fn(p, k, mode, target):
    """Returns f(S) whose increase greedy maximizes per unit cost. For k=1 these are the monotone submodular
    functions of the plan: mean coverage (average) or the truncated sum of -ln(1 - p) (every hour)."""
    if k == 1 and mode == "every-hour":
        W = -np.log(1 - target)
        w = -np.log(np.clip(1 - p, 1e-12, 1))
        return lambda S: float(np.minimum(W, w[list(S)].sum(axis=0)).sum()) if S else 0.0
    def f(S):
        if not S:
            return 0.0
        a = availability(p, S, k, mode)
        # Before k pieces exist the tail is 0; reward expected online pieces so greedy can start (lexicographic).
        return a + 1e-3 * float(np.minimum(p[list(S)].sum(axis=0), k).mean()) / k
    return f

def greedy(p, cost, target, k=1, mode="average", candidates=None, limit=64):
    """Greedy cover: repeatedly add the candidate with the largest gain per unit cost until the target is met."""
    cand = list(range(len(cost))) if candidates is None else list(candidates)
    f = _gain_fn(p, k, mode, target)
    S, value = [], 0.0
    while not feasible(p, S, target, k, mode):
        if len(S) >= limit or not cand:
            return None
        best, best_ratio, best_value = None, -1.0, value
        for i in cand:
            v = f(S + [i])
            ratio = (v - value) / cost[i]
            if ratio > best_ratio:
                best, best_ratio, best_value = i, ratio, v
        if best is None or best_ratio <= 0:
            return None
        S.append(best); cand.remove(best); value = best_value
    return S

def improve(p, cost, S, target, k=1, mode="average", candidates=None, rounds=200):
    """Local search: drop members that are not needed (most expensive first), then try 1-for-1 swaps with cheaper
    outsiders that keep the target, until nothing improves."""
    if S is None:
        return None
    S = list(S)
    pool = [i for i in (range(len(cost)) if candidates is None else candidates) if i not in S]
    for _ in range(rounds):
        changed = False
        for i in sorted(S, key=lambda i: -cost[i]):
            T = [j for j in S if j != i]
            if feasible(p, T, target, k, mode):
                S = T; pool.append(i); changed = True
        for i in sorted(S, key=lambda i: -cost[i]):
            for j in sorted(pool, key=lambda j: cost[j]):
                if cost[j] >= cost[i]:
                    break
                T = [x for x in S if x != i] + [j]
                if feasible(p, T, target, k, mode):
                    S = T; pool.remove(j); pool.append(i); changed = True
                    break
        if not changed:
            break
    return S

def order_until(p, cost, target, order, k=1, mode="average", limit=64):
    S = []
    for i in order:
        if feasible(p, S, target, k, mode):
            return S
        if len(S) >= limit:
            return None
        S.append(i)
    return S if feasible(p, S, target, k, mode) else None

def exhaustive(p, cost, target, k=1, mode="average"):
    """Exact minimum-cost feasible set by enumeration (small candidate lists only)."""
    n = len(cost)
    best, best_cost = None, np.inf
    for r in range(k, n + 1):
        for S in itertools.combinations(range(n), r):
            c = sum(cost[i] for i in S)
            if c < best_cost and feasible(p, S, target, k, mode):
                best, best_cost = list(S), c
    return best

def improve_pairs(p, cost, S, target, k=1, mode="average", candidates=None):
    """improve(), then replace any two members by one cheaper outsider while the target holds."""
    S = improve(p, cost, S, target, k, mode, candidates)
    if S is None:
        return None
    pool = [i for i in (range(len(cost)) if candidates is None else candidates) if i not in S]
    changed = True
    while changed:
        changed = False
        for a, b in itertools.combinations(sorted(S, key=lambda i: -cost[i]), 2):
            for j in sorted(pool, key=lambda j: cost[j]):
                if cost[j] >= cost[a] + cost[b]:
                    break
                T = [x for x in S if x not in (a, b)] + [j]
                if feasible(p, T, target, k, mode):
                    S = improve(p, cost, T, target, k, mode, candidates); pool = [i for i in pool if i not in S]
                    changed = True
                    break
            if changed:
                break
    return S

def multistart(p, cost, target, k=1, mode="average", starts=8, candidates=None):
    """Greedy cover started from the empty set and from each of the `starts` best single candidates (by gain per
    cost), each followed by local search; the cheapest result wins."""
    cand = list(range(len(cost))) if candidates is None else list(candidates)
    best = improve_pairs(p, cost, greedy(p, cost, target, k, mode, cand), target, k, mode, cand)
    single = sorted(cand, key=lambda i: -availability(p, [i], 1, "average") / cost[i])[:starts]
    single += sorted(cand, key=lambda i: cost[i])[:2]
    for s in single:
        rest = [i for i in cand if i != s]
        f = _gain_fn(p, k, mode, target)
        S, value = [s], f([s])
        while not feasible(p, S, target, k, mode) and rest:
            gains = [((f(S + [i]) - value) / cost[i], i) for i in rest]
            g, i = max(gains)
            if g <= 0:
                break
            S.append(i); rest.remove(i); value = f(S)
        if not feasible(p, S, target, k, mode):
            continue
        S = improve_pairs(p, cost, S, target, k, mode, cand)
        if best is None or sum(cost[i] for i in S) < sum(cost[i] for i in best):
            best = S
    return best
