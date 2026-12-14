"""Short lattice detours for two-pin nets. Lengths exclude the identical via spans."""

import math


def cells(a, b):
    dx, dy = b[0] - a[0], b[1] - a[1]
    count = max(abs(dx), abs(dy))
    assert count and (not dx or not dy or abs(dx) == abs(dy))
    return [(a[0] + i * dx // count, a[1] + i * dy // count) for i in range(count + 1)]


def expand(path):
    return [path[0]] + [p for a, b in zip(path, path[1:]) for p in cells(a, b)[1:]]


def length(path):
    return sum(map(math.dist, path, path[1:]))


def tune(paired, tracks, escapes, pads, grid, mm, limits, dense=False):
    def xy(point):
        return tuple(float(c[:-2]) for c in point)

    def path(track):
        return [tuple(round(c / grid) for c in xy(q)) for q in track["points"]]

    lookup = {key: (n, x, y) for key, n, x, y, *_ in pads}
    tails = dict.fromkeys(paired, 0.0)
    via = set()
    for esc in escapes:
        n, x, y = lookup[esc["pin"]]
        via.add(tuple(round(c / grid) for c in xy(esc["via"])))
        if n in tails:
            tails[n] += length(
                [(x, y)] + list(map(xy, esc.get("bends", []))) + [xy(esc["via"])]
            )
    routes = {t["net"]: t for t in tracks if t["net"] in paired}
    assert len(routes) == len(paired) == sum(t["net"] in paired for t in tracks)

    def total(n):
        return length(path(routes[n])) * grid + tails[n]

    def adjust(net, delta):
        track = routes[net]
        blocked = set(via)
        cross = set()
        for t in tracks:
            if t is track or t["layer"] != track["layer"]:
                continue
            steps = expand(path(t))
            blocked.update(steps)
            for (x, y), (u, v) in zip(steps, steps[1:]):
                if x != u and y != v:
                    cross.add((x + u, y + v))

        def clear(points):
            if len(set(points)) != len(points):
                return False
            for p in points[1:-1]:
                if p in blocked or abs(p[0]) > limits[0] or abs(p[1]) > limits[1]:
                    return False
            for (x, y), (u, v) in zip(points, points[1:]):
                if (
                    x != u
                    and y != v
                    and ((x + u, y + v) in cross or (x, v) in via or (u, y) in via)
                ):
                    return False
            return True

        line = path(track)
        best = delta
        # Search straight and diagonal runs. Rotate the ramp pattern with
        # the segment. Keep two cells between parallel legs and reject any
        # crossing, corner near a via, reversal or bend sharper than 45 degrees.
        for i, (a, b) in enumerate(zip(line, line[1:])):
            seq = cells(a, b)
            dx, dy = seq[1][0] - a[0], seq[1][1] - a[1]
            scale = math.hypot(dx, dy)
            for h in range(1, min(10, (len(seq) - 4) // 2) + 1):
                for rise in range(0, 8):
                    error = abs(
                        delta - 2 * grid * scale * (h * (math.sqrt(2) - 1) + rise)
                    )
                    if error >= best:
                        continue
                    found = False
                    for j in range(1, len(seq) - 2 * h - 3):
                        for sign in (-1, 1):

                            def shift(k, r):
                                return seq[k][0] + sign * r * dy, seq[k][
                                    1
                                ] - sign * r * dx

                            plateau = [shift(k, h + rise) for k in (j + h, j + h + 2)]
                            if rise:
                                if h < 2:
                                    continue
                                # Extra rise needs two diagonal transitions
                                # on each side to preserve the bend limit.
                                plateau = (
                                    [shift(j + 1, 1), shift(j + 1, 1 + rise)]
                                    + plateau
                                    + [
                                        shift(j + 2 * h + 1, 1 + rise),
                                        shift(j + 2 * h + 1, 1),
                                    ]
                                )
                            candidate = (
                                line[: i + 1]
                                + [seq[j]]
                                + plateau
                                + [seq[j + 2 * h + 2]]
                                + line[i + 1 :]
                            )
                            if clear(expand(candidate)):
                                best = error
                                track["points"] = [
                                    [mm(x * grid), mm(y * grid)] for x, y in candidate
                                ]
                                found = True
                                break
                        if found:
                            break

        if dense and best > 0.065:
            current = path(track)
            remaining = delta / grid + length(line) - length(current)
            # A ramp may overshoot. Retry from the original path in that case.
            if remaining < 0:
                current, remaining = line, delta / grid
            if remaining > 0:
                detour = local_detour(
                    expand(current), remaining, blocked, via, cross, limits
                )
                if (
                    detour
                    and abs((length(detour) - length(line)) * grid - delta) < best
                    and clear(expand(detour))
                ):
                    track["points"] = [[mm(x * grid), mm(y * grid)] for x, y in detour]

    result = []
    it = iter(paired)
    for p, n in zip(it, it):
        short, long = sorted((p, n), key=total)
        before = total(long) - total(short)
        for _ in range(4):
            if dense:
                short, long = sorted((p, n), key=total)
            difference = total(long) - total(short)
            if difference < 0.10:
                break
            adjust(short, difference)
            if total(long) - total(short) >= difference - 1e-7:
                break
        result.append(
            dict(
                positive=p,
                negative=n,
                layers=[routes[t]["layer"] for t in (p, n)],
                before_mm=round(before, 4),
                positive_mm=round(total(p), 4),
                negative_mm=round(total(n), 4),
                after_mm=round(abs(total(p) - total(n)), 4),
            )
        )
    return result


def local_detour(points, extra, blocked, via, cross, limits):
    """Find a legal splice even on a run too short for a full tuning ramp."""
    steps = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)]
    directions = [
        steps.index((u - x, v - y)) for (x, y), (u, v) in zip(points, points[1:])
    ]
    best = extra
    answer = None
    budget = 45000
    # Include bends in the search window, keeping the untouched portions fixed.
    for span in (8, 13, 5, 18):
        for start in range(len(points) - span):
            end = start + span
            goal = points[end]
            target = length(points[start : end + 1]) + extra
            fixed = set(points[:start] + points[end + 1 :])
            occupied = blocked | fixed
            mids = set(cross)
            for i, ((x, y), (u, v)) in enumerate(zip(points, points[1:])):
                if not start <= i < end and x != u and y != v:
                    mids.add((x + u, y + v))
            segment = [points[start]]

            def visit(direction, cost):
                nonlocal best, answer, budget
                budget -= 1
                if budget <= 0 or best < 0.03:
                    return
                x, y = segment[-1]
                dx, dy = abs(goal[0] - x), abs(goal[1] - y)
                if (
                    cost + max(dx, dy) + (math.sqrt(2) - 1) * min(dx, dy)
                    > target + best - 1e-8
                ):
                    return
                if (x, y) == goal:
                    if end < len(directions) and (
                        directions[end] - direction
                    ) % 8 not in (0, 1, 7):
                        return
                    if abs(cost - target) < best - 1e-8:
                        answer = points[:start] + segment + points[end + 1 :]
                        best = abs(cost - target)
                    return
                for code in (
                    range(8)
                    if direction is None
                    else (direction, (direction + 1) % 8, (direction - 1) % 8)
                ):
                    a, b = steps[code]
                    u, v = x + a, y + b
                    if abs(u) > limits[0] or abs(v) > limits[1] or (u, v) in segment:
                        continue
                    if (u, v) != goal and (u, v) in occupied:
                        continue
                    mid = (x + u, y + v)
                    if a and b:
                        if mid in mids or (u, y) in via or (x, v) in via:
                            continue
                        mids.add(mid)
                    segment.append((u, v))
                    visit(code, cost + math.hypot(a, b))
                    segment.pop()
                    if a and b:
                        mids.remove(mid)

            visit(directions[start - 1] if start else None, 0)
            if best < 0.03 or budget <= 0:
                break
        if best < 0.03 or budget <= 0:
            break
    if answer is None:
        return None
    return (
        [answer[0]]
        + [
            b
            for a, b, c in zip(answer, answer[1:], answer[2:])
            if (a[0] + c[0], a[1] + c[1]) != (2 * b[0], 2 * b[1])
        ]
        + [answer[-1]]
    )
