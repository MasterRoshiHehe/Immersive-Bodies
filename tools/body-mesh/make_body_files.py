"""Makes the three body files that tops pressing in and soft breasts need, from your own game files. Needs Python 3 and numpy.

    python make_body_files.py <folder with the extracted files> <"mods" folder of your runtime>

The first folder is searched for hand_fr1_000_nude_cull.zdd, +hi and +lo. The results go to stream\\top_press in the
second one. They hold game data: keep them on your own computer and don't share them.
"""
import os, struct, sys, tempfile

import make_fine_body as fine
import make_own_body as own


def find(folder):
    names = {own.OLD + end + ".zdd": end for end in ("", "+hi", "+lo")}
    found = {}
    for where, _, files in os.walk(folder):
        for f in files:
            if f in names:
                found.setdefault(names[f], os.path.join(where, f))
    missing = [n for n, end in names.items() if end not in found]
    if missing:
        sys.exit("not found in " + folder + ": " + ", ".join(missing))
    return found


def with_header(data):
    """vicerpf writes a model without the 16 bytes that stand before it in the archive: they are put back here."""
    if data[:4] in (b"RSC8", b"8CSR"):
        return data
    virtual = len(data) % 0x10000  # the points and triangles after it fill whole blocks of 64 KB
    return struct.pack("<4s3I", b"RSC8", 0x1FB1, virtual | 0xB, len(data) - virtual | 1) + data


def main(source, mods):
    if not os.path.isdir(mods):
        sys.exit("no such folder: " + mods)
    found, out = find(source), os.path.join(mods, "stream", "top_press")
    with tempfile.TemporaryDirectory() as made:
        for end, path in found.items():
            whole = os.path.join(made, "game" + end + ".zdd")
            with open(path, "rb") as f, open(whole, "wb") as g:
                g.write(with_header(f.read()))
            own.make(whole, os.path.join(made, own.NEW + end + ".zdd"))
        os.makedirs(out, exist_ok=True)
        for end, rounds in fine.ROUNDS.items():
            name = fine.NAME + end + ".zdd"
            fine.make(os.path.join(made, name), os.path.join(out, name), rounds)
    print("Done: " + out)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(*sys.argv[1:3])
