"""Makes Lucia's own body mesh for Top Press from your own game files. Only needs Python 3.

    make_own_body.py <hand_fr1_000_nude_cull.zdd> <...+hi.zdd> <...+lo.zdd> <folder>

The three copies are the same body under the name of a mesh that no clothes entry of the game uses. Besides the name
they get a mark in the lowest bits of their first 8 points (under 0.02 mm), so that vi_body can tell them from the mesh
that other people wear. The results hold game data: keep them on your own computer.
"""
import os, struct, sys

OLD, NEW, MARK = "hand_fr1_000_nude_cull", "hand_fr1_000_full", b"TopPress"
VIRTUAL, PHYSICAL = 0x50000000, 0x60000000
LEVELS, HEADER = (0x50, 0x58, 0x60, 0x68), 0x80


def joaat(s):
    h = 0
    for c in s.lower().encode():
        h = (h + c) & 0xFFFFFFFF
        h = (h + (h << 10)) & 0xFFFFFFFF
        h ^= h >> 6
    h = (h + (h << 3)) & 0xFFFFFFFF
    h ^= h >> 11
    return (h + (h << 15)) & 0xFFFFFFFF


def buffers(d, size):
    """Offsets of the vertex buffers of the file's one drawable."""
    u16 = lambda o: struct.unpack_from("<H", d, o)[0]

    def ptr(o, base=VIRTUAL, start=0, end=size):
        if o is None or not 0 <= o <= size - 8:
            return None
        p = struct.unpack_from("<Q", d, o)[0] - base
        return start + p if 0 <= p < end - start else None

    def of(drawable):
        out = []
        for level in LEVELS:
            head = ptr(drawable + level)
            models = ptr(head) if head is not None else None
            if models is None or not 0 < u16(head + 8) <= 64:
                if level == LEVELS[0]:
                    return []
                continue
            for i in range(u16(head + 8)):
                model = ptr(models + 8 * i)
                geoms = ptr(model + 8) if model is not None and model + 0x38 <= size else None
                if geoms is None or not 0 < u16(model + 0x36) <= 1024:
                    return []
                for k in range(u16(model + 0x36)):
                    g = ptr(geoms + 8 * k)
                    vb = ptr(g + 8) if g is not None else None
                    at = ptr(vb + 0x18, PHYSICAL, size, len(d)) if vb is not None else None
                    decl = ptr(vb + 0x40) if vb is not None else None
                    if at is None or decl is None or struct.unpack_from("<I", d, decl)[0] != HEADER or d[decl + 0xD0] != 8:
                        return []
                    out.append(at)
        return out

    found = [b for b in (of(o) for o in range(0, size - 0x70, 16)) if b]
    if len(found) != 1:
        sys.exit("this file is not the body mesh as the game has it")
    return found[0]


def make(source, out):
    raw = bytearray(open(source, "rb").read())
    if raw[:4] not in (b"RSC8", b"8CSR"):
        sys.exit(f"{source}: not a .zdd with its header")
    size = struct.unpack_from("<I", raw, 8)[0] & 0x7FFFFFF0
    d, old = bytes(raw[16:]), struct.pack("<I", joaat(OLD))
    if d.count(old, 0, size) != 1:
        sys.exit(f"{source}: not {OLD}")
    at = 16 + d.find(old, 0, size)
    raw[at:at + 4] = struct.pack("<I", joaat(NEW))
    all_of = buffers(d, size)
    for b in all_of:
        for i, m in enumerate(MARK):
            raw[16 + b + HEADER + 8 * i] = m
    open(out, "wb").write(raw)
    print(f"{os.path.basename(out)}: {len(raw):,} bytes, {len(all_of)} point buffers marked")


if __name__ == "__main__":
    if len(sys.argv) != 5:
        sys.exit(__doc__)
    os.makedirs(sys.argv[4], exist_ok=True)
    for source, end in zip(sys.argv[1:4], ("", "+hi", "+lo")):
        make(source, os.path.join(sys.argv[4], NEW + end + ".zdd"))
