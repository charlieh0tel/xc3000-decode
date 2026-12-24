"""Which bits belong to which features, from designs of many at once.

Each result is the set of features a design programs and the set of bits
that differ from the blank bitstream.  A feature can own only bits that
differ in every design with it.  Chance leaves a rare feature more than
its own, so each bit is given to as few features as explain it: the one
in most of the designs where the bit differs, then the next, until every
such design has one.  A bit a feature already known explains needs no
other.
"""

import collections


def solve(results, known=None):
    """({feature: its bits}, the count of bits no feature explains).
    KNOWN gives some features' bits."""
    known = {feature: set(bits) for feature, bits in (known or {}).items()}
    possible, designs = {}, collections.defaultdict(set)
    for index, (features, changed) in enumerate(results):
        for feature in features:
            possible[feature] = possible[feature] & changed if feature in possible else set(changed)
            designs[feature].add(index)
    differing, claims = collections.defaultdict(set), collections.defaultdict(list)
    for index, (features, changed) in enumerate(results):
        for bit in changed - set().union(*(known.get(feature, ()) for feature in features)):
            differing[bit].add(index)
    for feature, bits in possible.items():
        if feature in known:
            if designs[feature] and not known[feature] <= bits:
                raise SystemExit(f"{feature}: not the bits it had before")
            continue
        for bit in bits:
            claims[bit].append(feature)
    owned = {feature: known.get(feature, set()) for feature in possible}
    unexplained = 0
    for bit, where in differing.items():
        left = set(where)
        while left:
            feature = max(claims[bit], key=lambda name: (len(designs[name] & left), str(name)), default=None)
            if feature is None or not designs[feature] & left:
                unexplained += len(left)
                break
            owned[feature].add(bit)
            left -= designs[feature]
    return owned, unexplained
