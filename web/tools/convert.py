"""Turns the original data files into flat binaries the Rust build embeds.

Run with: python3 -I tools/convert.py <original data dir> <output dir>
Image format: u16 width, u16 height, RGBA bytes (alpha 0 = Allegro's mask colour).
"""
import os
import shutil
import struct
import sys
import zlib


def read_png(path):
    d = open(path, "rb").read()
    i, chunks = 8, {}
    while i < len(d):
        n = struct.unpack(">I", d[i:i + 4])[0]
        t = d[i + 4:i + 8]
        chunks[t] = chunks.get(t, b"") + d[i + 8:i + 8 + n]
        i += 12 + n
    w, h, depth, ctype, _, _, interlace = struct.unpack(">IIBBBBB", chunks[b"IHDR"])
    assert interlace == 0
    channels = {0: 1, 2: 3, 3: 1, 6: 4}[ctype]
    stride = (w * channels * depth + 7) // 8
    bpp = max(1, channels * depth // 8)
    raw = zlib.decompress(chunks[b"IDAT"])
    prev = bytearray(stride)
    pixels = []
    for y in range(h):
        f = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for x in range(stride):
            a = line[x - bpp] if x >= bpp else 0
            b = prev[x]
            c = prev[x - bpp] if x >= bpp else 0
            if f == 1:
                line[x] = (line[x] + a) & 255
            elif f == 2:
                line[x] = (line[x] + b) & 255
            elif f == 3:
                line[x] = (line[x] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pred = a if pa <= pb and pa <= pc else b if pb <= pc else c
                line[x] = (line[x] + pred) & 255
        prev = line
        for x in range(w):
            if ctype == 3:
                bit = x * depth
                idx = (line[bit // 8] >> (8 - depth - bit % 8)) & ((1 << depth) - 1)
                plte = chunks[b"PLTE"]
                trns = chunks.get(b"tRNS", b"")
                pixels.append((*plte[idx * 3:idx * 3 + 3], trns[idx] if idx < len(trns) else 255))
            elif ctype == 2:
                pixels.append((*line[x * 3:x * 3 + 3], 255))
            elif ctype == 6:
                pixels.append(tuple(line[x * 4:x * 4 + 4]))
            else:
                raise ValueError(f"{path}: unsupported colour type {ctype}")
    return w, h, pixels


def to565(r, g, b, a=255):
    """The game ran in 16 bit colour; keep its exact shades and mask rule."""
    r, g, b = r >> 3, g >> 2, b >> 3
    masked = (r, g, b) == (31, 0, 31) or a < 128
    return bytes(((r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2), 0 if masked else 255))


def unlzss(data):
    """Allegro's packfile compression."""
    n, f, threshold = 4096, 18, 2
    ring = bytearray(n)
    r, out, i, flags = n - f, bytearray(), 0, 0
    while i < len(data):
        flags >>= 1
        if not flags & 256:
            flags = data[i] | 0xFF00
            i += 1
            if i >= len(data):
                break
        if flags & 1:
            c = data[i]
            i += 1
            out.append(c)
            ring[r] = c
            r = (r + 1) % n
        else:
            if i + 1 >= len(data):
                break
            pos, length = data[i], data[i + 1]
            i += 2
            pos |= (length & 0xF0) << 4
            length = (length & 0x0F) + threshold
            for k in range(length + 1):
                c = ring[(pos + k) % n]
                out.append(c)
                ring[r] = c
                r = (r + 1) % n
    return bytes(out)


def read_fonts(path):
    d = open(path, "rb").read()
    assert d[:4] == b"slh!"
    d = unlzss(d[4:])
    assert d[:4] == b"ALL."
    pos = 4

    def take(fmt):
        nonlocal pos
        v = struct.unpack_from(fmt, d, pos)
        pos += struct.calcsize(fmt)
        return v

    (count,) = take(">i")
    fonts = []
    for _ in range(count):
        while d[pos:pos + 4] == b"prop":
            pos += 8
            (size,) = take(">i")
            pos += size
        kind = d[pos:pos + 4]
        pos += 4
        csize, usize = take(">ii")
        assert usize >= 0, "individually packed object"
        end = pos + csize
        if kind == b"FONT":
            (height, ranges) = take(">hh")
            assert height == 0, "only the ranged font format is used here"
            glyphs = {}
            for _ in range(ranges):
                depth, first, last = take(">Bii")
                for code in range(first, last + 1):
                    w, h = take(">hh")
                    if depth in (1, 255):
                        row = (w + 7) // 8
                        bits = d[pos:pos + row * h]
                        pos += row * h
                        px = [(bits[y * row + x // 8] >> (7 - x % 8)) & 1 for y in range(h) for x in range(w)]
                    else:
                        px = [1 if v else 0 for v in d[pos:pos + w * h]]
                        pos += w * h
                    glyphs[code] = (w, h, bytes(px))
            fonts.append(glyphs)
        pos = end
    return fonts


def main(src, out):
    os.makedirs(out, exist_ok=True)
    for name in sorted(os.listdir(src)):
        if name.endswith(".png"):
            w, h, px = read_png(os.path.join(src, name))
            with open(os.path.join(out, name[:-4] + ".img"), "wb") as fh:
                fh.write(struct.pack("<HH", w, h) + b"".join(to565(*p) for p in px))
    for name in ("player.nws", "fire.nws", "fire.wav", "siren.wav"):
        shutil.copy(os.path.join(src, name), out)
    # DATA_FONTS_score is the only font the game draws with: digits '0'..'9'.
    score = read_fonts(os.path.join(src, "fonts.dat"))[1]
    blob = bytearray()
    for digit in "0123456789":
        w, h, px = score[ord(digit)]
        blob += bytes((w, h)) + px
    open(os.path.join(out, "score.font"), "wb").write(blob)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
