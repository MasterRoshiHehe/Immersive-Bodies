"""Makes the skin of the breasts finer in Lucia's own body mesh for Top Press. Needs Python 3 and numpy.

    make_fine_body.py <folder with the three files of make_own_body.py> <new folder>

Every triangle on the breasts is cut into 16 in the near file and into 4 in the middle one; everything else stays as it
is. New points lie on the curve through the old ones (butterfly rule), with bone weights from the same rule, so that the
breasts also get rounder at big sizes. The results hold game data: keep them on your own computer.
"""
import os, struct, sys
import numpy as np

NAME, MARK = "hand_fr1_000_full", b"TopPress"
VIRTUAL, PHYSICAL = 0x50000000, 0x60000000
LEVELS = (0x50, 0x58, 0x60, 0x68)
# How often the triangles are halved, for each level of each file: 1 = into 4, 2 = into 16.
ROUNDS = {"+hi": [2], "": [1, 0], "+lo": [0]}
AXES = {0: (2, 1, 0), 1: (2, 0, 1), 2: (0, 1, 2)}
# Where the breasts are, millimetres in the mesh as made, and how far around these places the mesh gets finer.
ZONE = [
    (-142, -37, 291), (-142, -53, 302), (-141, -22, 273), (-141, -20, 247), (-140, -62, 260), (-140, -52, 273),
    (-139, -35, 265), (-139, -45, 252), (-138, -72, 249), (-138, -34, 249), (-138, -69, 283), (-138, -80, 271),
    (-137, -90, 260), (-137, -56, 240), (-137, -32, 229), (-135, -83, 238), (-135, -46, 235), (-134, -98, 251),
    (-134, -66, 316), (-133, -69, 227), (-132, -49, 211), (-130, -60, 221), (-130, -93, 229), (-130, -106, 243),
    (-129, -84, 295), (-129, -96, 283), (-127, -106, 272), (-127, -61, 182), (-126, -81, 217), (-126, -112, 262),
    (-123, -67, 198), (-123, -116, 255), (-122, -74, 209), (-118, -117, 234), (-117, -78, 328), (-115, -108, 219),
    (-115, -123, 248), (-114, -123, 265), (-113, -123, 269), (-113, -124, 262), (-112, -97, 305), (-112, -109, 292),
    (-111, -118, 280), (-110, -126, 259), (-110, -87, 155), (-109, -125, 272), (-109, -98, 207), (-108, -89, 172),
    (-106, -128, 264), (-106, -128, 258), (-106, -90, 188), (-105, -128, 246), (-104, -92, 200), (-104, -127, 272),
    (-103, -127, 231), (-102, -130, 259), (-100, -84, 332), (-100, -123, 282), (-99, -131, 262), (-98, -115, 295),
    (-98, -130, 268), (-98, -103, 309), (-96, -121, 216), (-95, -132, 249), (-88, -112, 205), (-86, -110, 170),
    (-85, -133, 235), (-85, -134, 257), (-84, -108, 186), (-83, -107, 198), (-79, -132, 272), (-76, -92, 334),
    (-74, -122, 294), (-74, -129, 222), (-73, -111, 309), (-68, -136, 247), (-64, -121, 212), (-59, -118, 205),
    (-56, -120, 194), (-56, -125, 179), (-56, -134, 266), (-52, -133, 235), (-52, -98, 333), (-49, -125, 289),
    (-49, -115, 306), (-41, -126, 226), (-37, -130, 256), (-35, -123, 220), (-30, -122, 282), (-29, -114, 299),
    (-26, -123, 248), (-23, -126, 212), (-22, -129, 190), (-18, -119, 244), (-17, -116, 275), (-11, -120, 237),
    (11, -120, 237), (17, -116, 275), (18, -119, 244), (22, -129, 190), (23, -126, 212), (26, -123, 248),
    (29, -114, 299), (30, -122, 282), (35, -123, 220), (37, -130, 256), (41, -126, 226), (49, -115, 306),
    (49, -125, 289), (52, -98, 333), (52, -133, 235), (56, -134, 266), (56, -125, 179), (56, -120, 194),
    (59, -118, 205), (64, -121, 212), (68, -136, 247), (73, -111, 309), (74, -129, 222), (74, -122, 294),
    (76, -92, 334), (79, -132, 272), (83, -107, 198), (84, -108, 186), (85, -134, 257), (85, -133, 235),
    (86, -110, 170), (88, -112, 205), (95, -132, 249), (96, -121, 216), (98, -103, 309), (98, -130, 268),
    (98, -115, 295), (99, -131, 262), (100, -123, 282), (100, -84, 332), (102, -130, 259), (103, -127, 231),
    (104, -127, 272), (104, -92, 200), (105, -128, 246), (106, -90, 188), (106, -128, 258), (106, -128, 264),
    (108, -89, 172), (109, -98, 207), (109, -125, 272), (110, -87, 155), (110, -126, 259), (111, -118, 280),
    (112, -109, 292), (112, -97, 305), (113, -124, 262), (113, -123, 269), (114, -123, 265), (115, -123, 248),
    (115, -108, 219), (117, -78, 328), (118, -117, 234), (122, -74, 209), (123, -116, 255), (123, -67, 198),
    (126, -112, 262), (126, -81, 217), (127, -61, 182), (127, -106, 272), (129, -96, 283), (129, -84, 295),
    (130, -106, 243), (130, -93, 229), (130, -60, 221), (132, -49, 211), (133, -69, 227), (134, -66, 316),
    (134, -98, 251), (135, -46, 235), (135, -83, 238), (137, -32, 229), (137, -56, 240), (137, -90, 260),
    (138, -80, 271), (138, -69, 283), (138, -34, 249), (138, -72, 249), (139, -45, 252), (139, -35, 265),
    (140, -52, 273), (140, -62, 260), (141, -20, 247), (141, -22, 273), (142, -53, 302), (142, -37, 291),
]
AROUND = 0.014


class File:
    def __init__(self, raw):
        if raw[:4] not in (b"RSC8", b"8CSR"):
            sys.exit("not a .zdd with its header")
        self.head = struct.unpack_from("<4I", raw)
        self.size = self.head[2] & 0x7FFFFFF0
        self.d = raw[16:]
        assert len(self.d) == self.size + (self.head[3] & 0xFFFFFFF0), "length"

    def u16(self, o): return struct.unpack_from("<H", self.d, o)[0]
    def u32(self, o): return struct.unpack_from("<I", self.d, o)[0]

    def ptr(self, o, base=VIRTUAL):
        if o is None or not 0 <= o <= self.size - 8:
            return None
        p = struct.unpack_from("<Q", self.d, o)[0] - base
        end = self.size if base == VIRTUAL else len(self.d) - self.size
        return p if 0 <= p < end else None

    def geometries(self):
        found = []
        for o in range(0, self.size - 0x70, 16):
            out = []
            for level in LEVELS:
                head = self.ptr(o + level)
                models = self.ptr(head) if head is not None else None
                if models is None or not 0 < self.u16(head + 8) <= 64:
                    if level == LEVELS[0]:
                        break
                    continue
                for i in range(self.u16(head + 8)):
                    model = self.ptr(models + 8 * i)
                    geoms = self.ptr(model + 8) if model is not None and model + 0x38 <= self.size else None
                    n = self.u16(model + 0x36) if geoms is not None else 0
                    gs = [self.ptr(geoms + 8 * k) for k in range(n)] if 0 < n <= 1024 else [None]
                    ok = all(g is not None and None not in (self.ptr(g + 8), self.ptr(g + 0x40))
                             and self.ptr(self.ptr(g + 8) + 0x18, PHYSICAL) is not None for g in gs)
                    if not ok:
                        out = []
                        break
                    out += [(LEVELS.index(level), g) for g in gs]
            if out:
                found.append(out)
        assert len(found) == 1, "one drawable"
        return found[0]


class Geometry:
    def __init__(self, f, g):
        self.f, self.g = f, g
        self.vb = f.ptr(g + 8)
        self.decl = f.ptr(self.vb + 0x40)
        self.at = f.ptr(self.vb + 0x18, PHYSICAL)
        self.vlen = f.u32(self.vb + 8) * (f.u16(self.vb + 0xC) & 0xFFF)
        self.unit = f.u16(self.vb + 0xC) & 0xFFF
        self.mo = f.ptr(g + 0x40)
        self.ml = f.ptr(self.mo)
        self.mat = f.ptr(self.ml + 0x18, PHYSICAL)
        self.mlen = f.u32(self.ml + 8) * (f.u16(self.ml + 0xC) & 0xFFF)
        self.munit = f.u16(self.ml + 0xC) & 0xFFF
        self.n = f.u32(self.decl + 0x138) >> 10
        d, base = f.d, f.size + self.at
        self.slots = sorted(((s, f.u32(self.decl + 4 * s), d[self.decl + 0xD0 + s], d[self.decl + 0x104 + s])
                             for s in range(52) if d[self.decl + 0xD0 + s]), key=lambda x: x[1])
        self.v = {s: np.frombuffer(d, np.uint8, self.n * size, base + off).reshape(self.n, size).copy() for s, off, size, _ in self.slots}
        end = self.slots[0][1]
        for s, off, size, _ in self.slots:
            assert off == end, "streams lie one after the other"
            end += size * self.n
        assert end == self.vlen
        self.header = d[base:base + self.slots[0][1]]
        m = f.size + self.mat
        self.nm, self.flags, self.nt, self.nr = struct.unpack_from("<HHII", d, m)
        self.recs = np.frombuffer(d, "<u2", 8 * self.nm, m + 12).reshape(-1, 8).copy()
        tris = np.frombuffer(d, "<u4", self.nt, m + 12 + 16 * self.nm)
        refs = np.frombuffer(d, "<u2", self.nr, m + 12 + 16 * self.nm + 4 * self.nt).astype(int)
        self.cut = []
        v0 = t0 = 0
        for k, r in enumerate(self.recs):
            nv, nt = (int(r[0]) & 127) + 1, (int(r[0]) >> 7) + 1
            assert int(r[2]) == v0 & 0xFFFF and int(r[3]) == t0 & 0xFFFF, "meshlets lie one after the other"
            t = tris[t0:t0 + nt]
            assert (t >> 21 == k).all()
            self.cut.append(refs[v0:v0 + nv][np.stack([t & 127, t >> 7 & 127, t >> 14 & 127], 1)])
            v0, t0 = v0 + nv, t0 + nt
        assert (v0, t0) == (self.nr, self.nt)
        h = self.header
        self.off, self.order, self.step = np.array(struct.unpack_from("<3f", h, 0x60), float), struct.unpack_from("<I", h, 0x6C)[0], np.array(struct.unpack_from("<3f", h, 0x70), float)

    def positions(self):
        q = self.v[0].copy().view("<u8").ravel()
        f = [q >> np.uint64(8) & np.uint64(0xFFFFFF), (q >> np.uint64(32) & np.uint64(0xFFFF)) << np.uint64(8) | q & np.uint64(0xFF), q >> np.uint64(48)]
        p = np.empty((self.n, 3))
        for k, a in enumerate(AXES[self.order]):
            p[:, a] = f[k].astype(float) * self.step[k] + self.off[k]
        return p

    def words(self, p):
        f = [np.clip(np.rint((p[:, a] - self.off[k]) / self.step[k]), 0, 65535 if k == 2 else 0xFFFFFF).astype(np.uint64) for k, a in enumerate(AXES[self.order])]
        w = f[1] & np.uint64(0xFF) | f[0] << np.uint64(8) | f[1] >> np.uint64(8) << np.uint64(32) | f[2] << np.uint64(48)
        return w.astype("<u8").view(np.uint8).reshape(-1, 8)


def normals(v):
    w = v.copy().view("<u4").ravel()
    x, y = (w & 1023) / 1023 * 2 - 1, (w >> 10 & 1023) / 1023 * 2 - 1
    z = 1 - abs(x) - abs(y)
    a, b = np.where(z < 0, np.copysign(1 - abs(y), x), x), np.where(z < 0, np.copysign(1 - abs(x), y), y)
    n = np.stack([a, b, z], 1)
    return n / np.linalg.norm(n, axis=1, keepdims=True)


def unit(a):
    return a / np.maximum(np.linalg.norm(a, axis=1, keepdims=True), 1e-12)


# A normal's word: bits 0-19 the normal on an octahedron, 20-29 the angle of the picture's direction (tangent of the
# first uv set) in the axes that Duff et al. 2017 give for that normal, 30 its side, 31 always set but for a few.
def axes_of(n):
    s = np.where(n[:, 2] >= 0, 1., -1.)
    q = -1 / (s + n[:, 2])
    b = n[:, 0] * n[:, 1] * q
    return np.stack([1 + s * n[:, 0] ** 2 * q, s * b, -s * n[:, 0]], 1), np.stack([b, s + n[:, 1] ** 2 * q, -n[:, 1]], 1)


def tangents(words):
    w = words.copy().view("<u4").ravel()
    x, y = axes_of(normals(words))
    a = (w >> np.uint32(20) & np.uint32(1023)).astype(float) / -1023 * 2 * np.pi
    return x * np.cos(a)[:, None] + y * np.sin(a)[:, None]


def across(words):
    """The other direction of the picture."""
    side = np.where(words.copy().view("<u4").ravel() >> np.uint32(30) & np.uint32(1), 1., -1.)
    return np.cross(normals(words), tangents(words)) * side[:, None]


def pack(n, t, side):
    """The word for this normal and tangent. `side`: a word that has the side."""
    n = n / abs(n).sum(1, keepdims=True)
    h = np.where(n[:, 2:] < 0, np.copysign(1 - abs(n[:, 1::-1]), n[:, :2]), n[:, :2])
    f = np.rint((h * .5 + .5) * 1023).astype(np.uint32)
    w = f[:, 0] | f[:, 1] << np.uint32(10)
    x, y = axes_of(normals(w.astype("<u4").view(np.uint8).reshape(-1, 4)))
    a = np.arctan2((t * y).sum(1), (t * x).sum(1)) / (-2 * np.pi) % 1
    return w | np.rint(a * 1023).astype(np.uint32) << np.uint32(20) | side & np.uint32(1 << 30) | np.uint32(1 << 31)


def plain_normals(p, words, faces, uv):
    """A few normals (15 to 28 a level) lack the top bit all others have, and read as others do they point anywhere. Their
    middles would too, so they get the way their triangles face, and the picture's direction there."""
    w = words.copy().view("<u4").ravel()
    _, of = np.unique(np.round(p * 1e6).astype(np.int64), axis=0, return_inverse=True)
    of = of.ravel()
    e, f = p[faces[:, 1]] - p[faces[:, 0]], p[faces[:, 2]] - p[faces[:, 0]]
    u = uv.copy().view("<i2").reshape(-1, 2).astype(float)
    a, b = u[faces[:, 1]] - u[faces[:, 0]], u[faces[:, 2]] - u[faces[:, 0]]
    turn = np.sign(a[:, 0] * b[:, 1] - b[:, 0] * a[:, 1])[:, None]
    side, along = np.cross(e, f), (e * b[:, 1:] - f * a[:, 1:]) * turn
    face, way = np.zeros((of.max() + 1, 3)), np.zeros((len(p), 3))
    for k in range(3):
        np.add.at(face, of[faces[:, k]], side)
        np.add.at(way, faces[:, k], along)
    face, plain = unit(face), w >> np.uint32(31) == 1
    out = np.sign(np.median((face[of] * normals(words)).sum(1)[plain]))
    odd = np.where(~plain)[0]
    if len(odd):
        n = face[of[odd]] * out
        w[odd] = pack(n, way[odd] - n * (way[odd] * n).sum(1, keepdims=True), w[odd])
    return w.view(np.uint8).reshape(-1, 4)


# Stream 33: how fast the weight of each bone but the first changes along the surface, by the point's own tangent and
# against its other direction, times two: a size (half float) and numbers of which the largest is 127. With it the game
# finds the normals of skin that its bones stretch, so it has to fit the weights, the normal and the tangent of its point.
SIDES = np.array([2., -2.])


def slopes(words, rows, bones, nb):
    """Of every bone, as a direction in space: points x bones x 3."""
    n, k = len(rows), (rows.shape[1] - 2) // 2
    v = rows[:, :2].copy().view("<f2").astype(float) * (rows[:, 2:].astype(float) - 128) / 127
    v = v.reshape(n, k, 2) / SIDES
    of = v[:, :, :1] * tangents(words)[:, None] + v[:, :, 1:] * across(words)[:, None]
    out = np.zeros((n, nb, 3))
    for i in range(k):
        np.add.at(out, (np.arange(n), bones[:, i + 1]), of[:, i])
    np.add.at(out, (np.arange(n), bones[:, 0]), -of.sum(1))
    return out


def pack_slopes(words, of, bones, weights):
    n, k = len(of), bones.shape[1] - 1
    d = of[np.arange(n)[:, None], bones[:, 1:]] * (weights[:, 1:] > 0)[:, :, None]
    v = np.stack([(d * tangents(words)[:, None]).sum(2), (d * across(words)[:, None]).sum(2)], 2) * SIDES
    v = v.reshape(n, 2 * k)
    size = abs(v).max(1, keepdims=True)
    return np.concatenate([size.astype("<f2").view(np.uint8).reshape(-1, 2),
                           np.rint(v / np.where(size == 0, 1, size) * 127 + 128).astype(np.uint8)], 1)


def finer(g, rounds):
    """Points and triangles after halving; the triangles by the meshlet they came from."""
    zone = np.array(ZONE, float) / 1000
    p, v, cut = g.positions(), {s: a for s, a in g.v.items()}, g.cut
    fmt = {s: (size, f) for s, _, size, f in g.slots}
    sets = [(a, b) for a, b in ((16, 20), (17, 21)) if a in v and b in v]
    # Bone weights as a table: a point's place in space decides them, seams have them alike.
    nb = max(int(v[b].max()) for _, b in sets) + 1
    w = np.zeros((g.n, nb))
    for a, b in sets:
        for k in range(4):
            np.add.at(w, (np.arange(g.n), v[b][:, k]), v[a][:, k].astype(float))
    w /= w.sum(1, keepdims=True)
    near = np.array([((zone - q) ** 2).sum(1).min() < AROUND ** 2 for q in p])
    assert near.any()
    before, plain = v[4], plain_normals(p, v[4], np.concatenate(cut), v[28])
    odd = (plain != before).any(1)
    # Near the breasts an odd one gets words of the common kind for good, from the point that shares its place: the skin
    # is bent there, and it has to follow.
    _, of = np.unique(np.round(p * 1e6).astype(np.int64), axis=0, return_inverse=True)
    of, bones, share = of.ravel(), *(np.concatenate([v[s[k]] for s in sets], 1).astype(int) for k in (1, 0))
    for i in np.where(odd & near)[0]:
        same = np.where((of == of[i]) & ~odd)[0]
        if len(same):
            j = same[:1]
            n, t = normals(before[j]), tangents(plain[i:i + 1])
            side = plain[i:i + 1].copy().view("<u4").ravel()
            word = pack(n, t - n * (t * n).sum(1, keepdims=True), side).astype("<u4").view(np.uint8).reshape(-1, 4)
            if 33 in v:
                v[33][i] = pack_slopes(word, slopes(before[j], v[33][j], bones[j], nb), bones[i:i + 1], share[i:i + 1])[0]
            before[i] = plain[i] = word[0]
            odd[i] = False
    v[4] = plain
    for _ in range(rounds):
        faces = np.concatenate(cut)
        _, at, of = np.unique(np.round(p * 1e6).astype(np.int64), axis=0, return_index=True, return_inverse=True)
        of = of.ravel()
        key = lambda a, b: (a, b) if a < b else (b, a)
        split = {key(of[f[k]], of[f[(k + 1) % 3]]) for f in faces[near[faces].any(1)] for k in range(3)}

        wing = {}
        for f in of[faces]:
            for k in range(3):
                wing.setdefault(key(f[k], f[(k + 1) % 3]), set()).add(int(f[(k + 2) % 3]))

        def rule(e):
            a, b = e
            s = {a: .5, b: .5}
            two = list(wing[e])
            if len(two) == 2:
                far = [[x for x in wing[key(q, c)] if x not in (a, b)] for c in two for q in (a, b)]
                if all(len(x) == 1 for x in far):
                    for c in two:
                        s[c] = s.get(c, 0) + .125
                    for x in far:
                        s[x[0]] = s.get(x[0], 0) - .0625
            return s

        places = {}
        for e in split:
            s = rule(e)
            i, c = at[list(s)], np.array(list(s.values()))
            q = np.clip((w[i] * c[:, None]).sum(0), 0, None)
            top = np.argsort(-q, kind="stable")[:4 * len(sets)]
            keep = np.zeros(nb)
            keep[top] = q[top]
            places[e] = ((p[i] * c[:, None]).sum(0), keep / keep.sum())
        made, ends, new = {}, [], []

        def middle(a, b):
            m = made.get(key(a, b))
            if m is None:
                m = made[key(a, b)] = len(p) + len(ends)
                ends.append(key(a, b))
                new.append(places[key(of[a], of[b])])
            return m

        done = []
        for c in cut:
            out = []
            for a, b, c_ in c:
                t = [int(a), int(b), int(c_)]
                m = [middle(t[k], t[(k + 1) % 3]) if key(of[t[k]], of[t[(k + 1) % 3]]) in split else None for k in range(3)]
                n = sum(x is not None for x in m)
                if n == 0:
                    out.append(t)
                elif n == 3:
                    out += [[t[0], m[0], m[2]], [m[0], t[1], m[1]], [m[2], m[1], t[2]], [m[0], m[1], m[2]]]
                elif n == 1:
                    k = next(k for k in range(3) if m[k] is not None)
                    out += [[t[k], m[k], t[(k + 2) % 3]], [m[k], t[(k + 1) % 3], t[(k + 2) % 3]]]
                else:
                    k = next(k for k in range(3) if m[k] is None)  # the whole side: from k to k + 1
                    i, j, l = t[k], t[(k + 1) % 3], t[(k + 2) % 3]
                    x, y = m[(k + 1) % 3], m[(k + 2) % 3]
                    out += [[i, j, x], [i, x, y], [y, x, l]]
            done.append(np.array(out))
        a, b = np.array(ends).T
        q, u = np.array([x[0] for x in new]), np.array([x[1] for x in new])
        for s in v:
            size, form = fmt[s]
            x, y = v[s][a], v[s][b]
            if s == 0:
                add = g.words(q)
            elif s == 4:
                n = unit(normals(x) + normals(y))
                add = pack(n, tangents(x) + tangents(y), x.copy().view("<u4").ravel()).astype("<u4").view(np.uint8).reshape(-1, 4)
            elif s == 33:
                continue
            elif s in (8, 9, 10, 11) and form == 0x18:
                o, r = x.copy().view("<u4").ravel(), y.copy().view("<u4").ravel()
                three = lambda c: np.stack([c >> np.uint32(10 * k) & np.uint32(1023) for k in range(3)], 1) / 1023 * 2 - 1
                f = np.rint((unit(three(o) + three(r)) * .5 + .5) * 1023).astype(np.uint32)
                add = (o & np.uint32(0xC0000000) | f[:, 0] | f[:, 1] << np.uint32(10) | f[:, 2] << np.uint32(20)).astype("<u4").view(np.uint8).reshape(-1, 4)
            elif s in (16, 17, 20, 21):
                continue
            elif s in (28, 29, 30, 31) and form == 0x26:
                i, j = x.copy().view("<i2").reshape(-1, 2).astype(int), y.copy().view("<i2").reshape(-1, 2).astype(int)
                far = abs(i - j).max(1) > 4000  # another island of the picture: no middle
                add = np.where(far[:, None], i, np.rint((i + j) / 2)).astype("<i2").view(np.uint8).reshape(-1, 4)
            elif s == 26:  # the region clothes hide it by is a number
                add = x
            else:  # colours and packed directions: the middle, but not across the end of a circle
                i, j = x.astype(int), y.astype(int)
                far = abs(i - j).max(1) > 64
                add = np.where(far[:, None], i, (i + j + 1) // 2).astype(np.uint8)
            v[s] = np.concatenate([v[s], add])
        k = 4 * len(sets)
        top = np.argsort(-u, axis=1, kind="stable")[:, :k]
        val = np.take_along_axis(u, top, 1) * 255
        whole = np.floor(val).astype(int)
        for i, short in enumerate(255 - whole.sum(1)):
            whole[i, np.argsort(-(val[i] - whole[i]), kind="stable")[:short]] += 1
        top = np.where(whole > 0, top, 0)
        for i, (sa, sb) in enumerate(sets):
            v[sa] = np.concatenate([v[sa], whole[:, 4 * i:4 * i + 4].astype(np.uint8)])
            v[sb] = np.concatenate([v[sb], top[:, 4 * i:4 * i + 4].astype(np.uint8)])
        if 33 in v:
            assert v[33].shape[1] == 2 + 2 * (k - 1), "a form of stream 33 that is not known"
            old = np.concatenate([v[s] for _, s in sets], 1)
            i, j = old[a].astype(int), old[b].astype(int)
            one, two = (~odd[x][:, None, None] for x in (a, b))  # what the slopes of an odd one mean is not known
            mid = (slopes(v[4][a], v[33][a], i, nb) * one + slopes(v[4][b], v[33][b], j, nb) * two) / np.maximum(one * 1 + two, 1)
            v[33] = np.concatenate([v[33], pack_slopes(v[4][len(p):], mid, top, whole)])
        odd = np.concatenate([odd, np.zeros(len(u), bool)])
        near = np.concatenate([near, np.array([near[i] or near[j] for i, j in ends]) & np.array([((zone - x) ** 2).sum(1).min() < AROUND ** 2 for x in q])])
        p, w, cut = np.concatenate([p, q]), np.concatenate([w, u]), done
    v[4][:len(before)] = before
    return p, v, cut


def meshlets(g, p, cut):
    """The game's own where nothing changed, new ones of at most 128 points and triangles where something did."""
    recs, tris, refs = [], [], []

    def put(faces, old=None):
        used, local = np.unique(faces, return_inverse=True)
        local = local.reshape(-1, 3)
        if old is None:
            q = p[used]
            cell = np.floor((q.min(0) + q.max(0)) / 2 * 16).astype(int)
            radius = float(np.linalg.norm(q - (cell + .5) / 16, axis=1).max())
            half = int(np.float16(radius).view(np.uint16))
            while float(np.uint16(half).view(np.float16)) < radius:
                half += 1
            x, y, z = (int(c) + 2048 for c in cell)
            rec = [0, half, 0, 0, (x | y << 12) & 0xFFFF, (x | y << 12) >> 16, z, 0]
        else:
            rec = [int(x) for x in old]
        rec[0] = (len(faces) - 1) << 7 | (len(used) - 1)
        rec[2], rec[3] = sum(map(len, refs)) & 0xFFFF, sum(map(len, tris)) & 0xFFFF
        recs.append(rec)
        tris.append((local[:, 0] | local[:, 1] << 7 | local[:, 2] << 14 | (len(recs) - 1) << 21).astype("<u4"))
        refs.append(used.astype("<u2"))

    for old, before, faces in zip(g.recs, g.cut, cut):
        if len(before) == len(faces):
            put(faces, old)
            continue
        # Neighbours together: always the triangle that needs the fewest new points, the nearest first.
        left, mid = list(range(len(faces))), p[faces].mean(1)
        while left:
            have, mine = set(), []
            start = mid[left[0]]
            while left and len(mine) < 128:
                best = min(left, key=lambda i: (len(set(faces[i]) - have), ((mid[i] - start) ** 2).sum()))
                if len(have | set(faces[best])) > 128:
                    break
                have |= set(faces[best])
                mine.append(best)
                left.remove(best)
            put(faces[mine])
    assert len(recs) < 2048
    nt, nr = sum(map(len, tris)), sum(map(len, refs))
    out = struct.pack("<HHII", len(recs), g.flags, nt, nr) + np.array(recs, "<u2").tobytes() + b"".join(t.tobytes() for t in tris) + b"".join(r.tobytes() for r in refs)
    return out + bytes(-len(out) % 16), len(recs), nt, nr


def vertices(g, v):
    """The vertex buffer with more points. Its first bytes say where each stream starts, in their own way."""
    n = len(v[0])
    new, at = {}, g.slots[0][1]
    for s, _, size, _ in g.slots:
        new[s] = at
        at += size * n
    head = bytearray(g.header)
    for i in range(1, min(23, len(head) // 4)):
        word = struct.unpack_from("<I", head, 4 * i)[0]
        if not word:
            continue
        off = (word >> 8) + 64
        s, base = max(((s, o) for s, o, _, _ in g.slots if o <= off), key=lambda x: x[1])
        k, rest = divmod(off - base, g.n)
        assert rest == 0 and k <= 16, "a word of the header is not understood"
        struct.pack_into("<I", head, 4 * i, new[s] + k * n - 64 << 8 | word & 0xFF)
    return bytes(head) + b"".join(v[s].tobytes() for s, *_ in g.slots), new, at


def make(source, target, rounds):
    f = File(open(source, "rb").read())
    head, d = f.head, bytearray(f.d[:f.size])
    all_of = [(level, Geometry(f, g)) for level, g in f.geometries()]
    assert [level for level, _ in all_of] == list(range(len(rounds))), "levels"
    known = {o for _, g in all_of for o in (g.vb + 0x18, g.ml + 0x18)}
    end = PHYSICAL + len(f.d) - f.size
    pointers = np.frombuffer(f.d[:f.size // 8 * 8], "<u8")
    assert {int(o) * 8 for o in np.nonzero((pointers >= PHYSICAL) & (pointers < end))[0]} == known, "nothing but meshes"
    blocks = {}
    for (level, g), r in zip(all_of, rounds):
        assert g.header[:0] == b"" and bytes(g.v[0][:8, 0]) == MARK, "not made by make_own_body.py"
        p, v, cut = finer(g, r) if r else (g.positions(), g.v, g.cut)
        verts, starts, length = vertices(g, v)
        mesh, nm, nt, nr = meshlets(g, p, cut) if r else (f.d[f.size + g.mat:f.size + g.mat + g.mlen], g.nm, g.nt, g.nr)
        assert not (r == 0 and verts != f.d[f.size + g.at:f.size + g.at + g.vlen]), "unchanged stays unchanged"
        n = len(v[0])
        assert n <= 32766 and length % g.unit == 0 and len(mesh) % g.munit == 0
        blocks[g.at], blocks[g.mat] = verts, mesh
        for s, at in starts.items():
            struct.pack_into("<I", d, g.decl + 4 * s, at)
        struct.pack_into("<I", d, g.decl + 0x138, n << 10 | f.u32(g.decl + 0x138) & 0x3FF)
        same = f.d[g.g + 0x58:g.g + 0x60] == f.d[g.vb + 8:g.vb + 0x10]
        struct.pack_into("<I", d, g.vb + 8, length // g.unit)
        if same:
            d[g.g + 0x58:g.g + 0x60] = d[g.vb + 8:g.vb + 0x10]
        struct.pack_into("<I", d, g.ml + 8, len(mesh) // g.munit)
        assert struct.unpack_from("<HHI", f.d, g.mo + 8) == (g.nm, g.nt, g.nr << 8)
        struct.pack_into("<HHI", d, g.mo + 8, nm, nt, nr << 8)
        print(f"  level {level}: {g.n} -> {n} points, {g.nt} -> {nt} triangles, {g.nm} -> {nm} groups")
    out = bytearray()
    for old in sorted(blocks):
        out += bytes(-len(out) % 16)
        for o in known:
            if struct.unpack_from("<Q", f.d, o)[0] - PHYSICAL == old:
                struct.pack_into("<Q", d, o, PHYSICAL + len(out))
        out += blocks[old]
    out += bytes(-len(out) % 0x10000)
    raw = struct.pack("<4I", head[0], head[1], head[2], len(out) | head[3] & 0xF) + bytes(d) + bytes(out)
    # Read it again.
    for (_, a), (_, b) in zip(all_of, ((l, Geometry(File(raw), g)) for l, g in File(raw).geometries())):
        assert (b.v[0][:a.n] == a.v[0]).all() and max(c.max() for c in b.cut) == b.n - 1 and b.n >= a.n
    open(target, "wb").write(raw)
    print(f"{os.path.basename(target)}: {len(raw):,} bytes")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    os.makedirs(sys.argv[2], exist_ok=True)
    for end, rounds in ROUNDS.items():
        make(os.path.join(sys.argv[1], NAME + end + ".zdd"), os.path.join(sys.argv[2], NAME + end + ".zdd"), rounds)
