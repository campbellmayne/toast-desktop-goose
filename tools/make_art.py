"""Generates all of Toast's pixel art.

Every sprite is drawn procedurally from simple shapes, then outlined.
Outputs:
  assets/atlas.bin   palette-indexed atlas (1 byte per pixel)
  src/atlas.rs       sprite rectangles, anchors and palette (generated)
  assets/preview.png scaled preview sheet with labels
  assets/toast.ico   app icon
Run: python3 tools/make_art.py
"""
import math
import os
import sys

from PIL import Image, ImageDraw

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# ---------------------------------------------------------------- palette
PAL = [
    (".", (0, 0, 0, 0)),
    ("K", (43, 38, 52, 255)),      # outline
    ("W", (250, 247, 240, 255)),   # white feathers
    ("G", (208, 203, 196, 255)),   # grey shade
    ("g", (170, 165, 160, 255)),   # darker grey (wing lines)
    ("O", (247, 157, 46, 255)),    # orange beak / feet
    ("D", (196, 104, 20, 255)),    # dark orange
    ("E", (20, 18, 24, 255)),      # eye
    ("P", (246, 160, 170, 255)),   # cheek pink
    ("M", (140, 30, 40, 255)),     # mouth inside
    ("R", (226, 52, 44, 255)),     # tomato red
    ("r", (168, 28, 30, 255)),     # tomato dark
    ("h", (255, 150, 140, 255)),   # tomato highlight
    ("L", (88, 178, 72, 255)),     # leaf green
    ("l", (48, 120, 52, 255)),     # dark green
    ("Y", (252, 214, 64, 255)),    # yellow / gold
    ("y", (204, 150, 24, 255)),    # dark gold
    ("T", (205, 110, 70, 255)),    # terracotta
    ("t", (150, 72, 46, 255)),     # dark terracotta
    ("S", (92, 62, 44, 255)),      # soil
    ("B", (70, 120, 220, 255)),    # blue
    ("b", (40, 70, 150, 255)),     # dark blue
    ("V", (180, 90, 220, 255)),    # violet
    ("C", (255, 250, 225, 255)),   # cream (labels / bubble)
    ("H", (255, 90, 120, 255)),    # heart pink-red
    ("Z", (120, 150, 230, 255)),   # sleepy z blue
    ("N", (30, 30, 36, 255)),      # near black (top hat)
    ("A", (255, 255, 255, 255)),   # pure white highlight
]
IDX = {k: i for i, (k, _) in enumerate(PAL)}


class Canvas:
    def __init__(self, w, h):
        self.w, self.h = w, h
        self.p = [["."] * w for _ in range(h)]

    def set(self, x, y, c):
        x, y = int(round(x)), int(round(y))
        if 0 <= x < self.w and 0 <= y < self.h:
            self.p[y][x] = c

    def get(self, x, y):
        if 0 <= x < self.w and 0 <= y < self.h:
            return self.p[y][x]
        return "."

    def ellipse(self, cx, cy, rx, ry, c, shade=None):
        for y in range(self.h):
            for x in range(self.w):
                dx = (x + 0.5 - cx) / rx
                dy = (y + 0.5 - cy) / ry
                if dx * dx + dy * dy <= 1.0:
                    if shade and shade(x, y):
                        self.p[y][x] = shade(x, y)
                    else:
                        self.p[y][x] = c

    def rect(self, x0, y0, x1, y1, c):
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                self.set(x, y, c)

    def line(self, x0, y0, x1, y1, c):
        n = int(max(abs(x1 - x0), abs(y1 - y0))) + 1
        for i in range(n + 1):
            t = i / max(n, 1)
            self.set(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, c)

    def thick(self, pts, r, c):
        for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
            n = int(max(abs(x1 - x0), abs(y1 - y0)) * 2) + 1
            for i in range(n + 1):
                t = i / n
                self.ellipse(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, r, r, c)

    def poly(self, pts, c):
        for y in range(self.h):
            for x in range(self.w):
                px, py = x + 0.5, y + 0.5
                inside = False
                j = len(pts) - 1
                for i in range(len(pts)):
                    xi, yi = pts[i]
                    xj, yj = pts[j]
                    if (yi > py) != (yj > py) and px < (xj - xi) * (py - yi) / (yj - yi) + xi:
                        inside = not inside
                    j = i
                if inside:
                    self.p[y][x] = c

    def outline(self, c="K"):
        add = []
        for y in range(self.h):
            for x in range(self.w):
                if self.p[y][x] != ".":
                    continue
                for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                    if self.get(x + dx, y + dy) not in (".", c):
                        add.append((x, y))
                        break
        for x, y in add:
            self.p[y][x] = c

    def stamp(self, art, ox, oy):
        for y, row in enumerate(art):
            for x, ch in enumerate(row):
                if ch != ".":
                    self.set(ox + x, oy + y, ch)


# ---------------------------------------------------------------- goose
FW, FH = 40, 40


def goose(head=(27, 11), neck_base=(22, 24), body_dy=0, legs=(0, 0, 0, 0),
          sit=False, beak="closed", eye="open", wings="fold", cheeks=False,
          hop=0, dangle=False):
    """Returns (canvas, head anchor). Goose faces right."""
    c = Canvas(FW, FH)
    by = 28 + body_dy + (3 if sit else 0) - hop
    hx, hy = head[0], head[1] - hop
    nbx, nby = neck_base[0], neck_base[1] + body_dy + (3 if sit else 0) - hop

    # legs first (behind body)
    if not sit:
        lt = 34 - hop
        for i, (lx, (dx, lift)) in enumerate(zip((13, 19), ((legs[0], legs[1]), (legs[2], legs[3])))):
            col = "D" if i == 0 else "O"
            if dangle:
                c.line(lx, lt, lx + dx, lt + 4, col)
                c.line(lx + dx, lt + 5, lx + dx + 1, lt + 5, col)
            else:
                fy = 38 - lift - hop
                c.line(lx, lt, lx + dx, fy - 1, col)
                c.line(lx + dx - 1, fy, lx + dx + 2, fy, col)

    # tail
    c.poly([(8, by - 4), (1, by - 9), (3, by - 4), (2, by - 2), (9, by + 1)], "W")
    # body with belly shade
    c.ellipse(16, by, 11, 7, "W", shade=lambda x, y: "G" if y >= by + 4 else None)
    # neck
    c.thick([(nbx, nby), ((nbx + hx) / 2 + 0.5, (nby + hy) / 2), (hx - 1, hy + 2)], 2.6, "W")
    # head
    c.ellipse(hx, hy, 4.6, 4.2, "W")

    # wing
    if wings == "fold":
        c.ellipse(14, by - 1, 7, 3.8, "G")
        c.ellipse(14.5, by - 1.6, 6, 2.8, "W")
        c.line(8, by, 13, by + 2, "g")
        c.line(9, by + 1, 15, by + 2, "g")
    else:
        top = by - 15 if wings == "up" else by - 11
        c.poly([(9, by - 2), (4, top), (11, top + 3), (14, top + 1), (20, by - 2)], "G")
        c.poly([(10, by - 3), (6, top + 2), (11, top + 5), (14, top + 3), (18, by - 3)], "W")
        c.line(7, top + 3, 12, by - 3, "g")

    # beak
    bx = int(hx + 4)
    if beak == "closed":
        c.rect(bx, int(hy), bx + 3, int(hy), "O")
        c.rect(bx, int(hy) + 1, bx + 2, int(hy) + 1, "D")
        c.set(bx + 4, hy, "O")
    elif beak == "open":
        c.rect(bx, int(hy) - 1, bx + 3, int(hy) - 1, "O")
        c.set(bx + 4, hy - 2, "O")
        c.rect(bx, int(hy), bx + 2, int(hy) + 1, "M")
        c.rect(bx, int(hy) + 2, bx + 3, int(hy) + 2, "D")
    elif beak == "down":  # pecking ground: beak points down-right
        c.rect(bx - 1, int(hy) + 1, bx + 1, int(hy) + 2, "O")
        c.rect(bx, int(hy) + 3, bx + 1, int(hy) + 3, "D")
    # eye
    ex, ey = int(hx + 1), int(hy - 2)
    if eye == "open":
        c.set(ex, ey, "E"); c.set(ex, ey + 1, "E")
    elif eye == "closed":
        c.set(ex - 1, ey + 1, "K"); c.set(ex, ey + 1, "K"); c.set(ex + 1, ey + 1, "K")
    elif eye == "happy":
        c.set(ex - 1, ey + 1, "K"); c.set(ex, ey, "K"); c.set(ex + 1, ey + 1, "K")
    elif eye == "angry":
        c.set(ex, ey, "R"); c.set(ex, ey + 1, "E")
        c.line(ex - 2, ey - 2, ex + 1, ey - 1, "K")
    elif eye == "wide":
        c.rect(ex, ey - 1, ex + 1, ey + 1, "E"); c.set(ex, ey - 1, "A")
    if cheeks:
        c.set(ex - 1, ey + 3, "P"); c.set(ex, ey + 3, "P")
    c.outline()
    return c, (int(hx), int(hy - 4))


def goose_frames():
    f = {}
    # idle: subtle breathing + blink
    f["IDLE"] = [goose(), goose(head=(27, 12), body_dy=0), goose(eye="closed")]
    # walk cycle
    walk_legs = [(2, 0, -2, 0), (0, 0, 0, 2), (-2, 0, 2, 0), (0, 2, 0, 0)]
    f["WALK"] = [goose(legs=l, body_dy=(-1 if i % 2 else 0), head=(27, 11 + (0 if i % 2 else 1)))
                 for i, l in enumerate(walk_legs)]
    # angry run: neck forward and low, wings flapping
    run_legs = [(3, 0, -3, 1), (0, 1, 0, 2), (-3, 1, 3, 0), (0, 2, 0, 1)]
    f["RUN"] = [goose(head=(31, 17), neck_base=(22, 25), legs=l, eye="angry",
                      beak="open" if i % 2 else "closed",
                      wings="up" if i % 2 else "mid", body_dy=(-1 if i % 2 else 0))
                for i, l in enumerate(run_legs)]
    # honk
    f["HONK"] = [goose(head=(28, 8), beak="open", eye="open"),
                 goose(head=(29, 7), beak="open", eye="angry", wings="mid")]
    # eat (peck)
    f["EAT"] = [goose(head=(31, 31), neck_base=(23, 25), beak="down"),
                goose(head=(31, 28), neck_base=(23, 25), beak="closed")]
    # sleep: sitting, head tucked
    f["SLEEP"] = [goose(sit=True, head=(23, 21), neck_base=(21, 24), eye="closed"),
                  goose(sit=True, head=(23, 22), neck_base=(21, 24), eye="closed", body_dy=1)]
    # sit (focus mode, watches you work)
    f["SIT"] = [goose(sit=True, head=(27, 14)), goose(sit=True, head=(27, 14), eye="closed")]
    # happy hop
    f["HAPPY"] = [goose(eye="happy", cheeks=True, beak="open", wings="up", hop=0),
                  goose(eye="happy", cheeks=True, beak="open", wings="mid", hop=3, legs=(1, 0, -1, 0))]
    # being carried
    f["HELD"] = [goose(eye="wide", beak="open", wings="up", dangle=True),
                 goose(eye="wide", beak="open", wings="mid", dangle=True, legs=(1, 0, -1, 0))]
    return f


# ---------------------------------------------------------------- props
def tomato(golden=False, ripe=True):
    c = Canvas(11, 11)
    body, dark = ("Y", "y") if golden else (("R", "r") if ripe else ("L", "l"))
    c.ellipse(5.5, 6.5, 4.6, 4.0, body, shade=lambda x, y: dark if y >= 9 else None)
    c.set(3, 5, "A" if golden else "h"); c.set(3, 6, "h" if not golden else "C")
    c.stamp(["lLl", ".l."], 4, 1)
    c.set(5, 0, "l")
    c.outline()
    return c


def plant(stage):
    """Tomato plant in a pot. stage 0..5"""
    c = Canvas(32, 40)
    # stem & leaves
    heights = [0, 6, 12, 17, 19, 20]
    h = heights[stage]
    sx = 16
    if h:
        c.line(sx, 27, sx, 27 - h, "l")
        c.line(sx + 1, 27, sx + 1, 27 - h + 1, "L")
        leaves = [(27 - h + 2, -1), (27 - h + 2, 1)] if stage == 1 else []
        for i in range(1, stage + 1 if stage > 1 else 0):
            y = 27 - i * 4
            if y < 27 - h:
                break
            side = -1 if i % 2 else 1
            leaves.append((y, side))
            if stage >= 3:
                leaves.append((y + 1, -side))
        for y, side in leaves:
            x0 = sx + (0 if side < 0 else 1)
            c.ellipse(x0 + side * 3.5, y, 3.2, 1.6, "L")
            c.line(x0, y, x0 + side * 5, y - 1, "l")
        if stage == 1:
            c.ellipse(sx - 2, 27 - h + 1, 2.2, 1.3, "L")
            c.ellipse(sx + 3, 27 - h + 1, 2.2, 1.3, "L")
    if stage == 3:
        for fx, fy in ((sx - 5, 13), (sx + 6, 16), (sx + 1, 8)):
            c.stamp([".Y.", "YOY", ".Y."], fx, fy)
    if stage >= 4:
        spots = [(sx - 9, 13), (sx + 3, 9), (sx + 4, 17)]
        for i, (tx, ty) in enumerate(spots):
            t = tomato(ripe=(stage == 5 and i != 1) or (stage == 5 and i == 1))
            if stage == 4:
                t = tomato(ripe=False)
            for y in range(t.h):
                for x in range(t.w):
                    if t.p[y][x] != ".":
                        c.set(tx + x, ty + y, t.p[y][x])
    # pot
    c.poly([(5, 28), (27, 28), (24, 39), (8, 39)], "T")
    c.rect(4, 27, 28, 30, "T")
    c.rect(4, 30, 28, 30, "t")
    c.rect(6, 27, 26, 27, "S")
    c.line(9, 33, 9, 37, "t")
    c.outline()
    return c


def heart():
    c = Canvas(9, 8)
    c.stamp([".HH.HH.", "HAHHHHH", "HHHHHHH", ".HHHHH.", "..HHH..", "...H..."], 1, 1)
    c.outline()
    return c


def zz(size):
    rows = ["####", "..#.", ".#..", "#...", "####"] if size > 3 else ["###", "..#", ".#.", "#..", "###"]
    c = Canvas(len(rows[0]) + 2, len(rows) + 2)
    for y, r in enumerate(rows):
        for x, v in enumerate(r):
            if v == "#":
                c.set(x + 1, y + 1, "Z")
    c.outline()
    return c


def anger():
    c = Canvas(9, 9)
    c.stamp([".RR.RR.", "R.R.R.R", "RR...RR", ".......", "RR...RR", "R.R.R.R", ".RR.RR."], 1, 1)
    return c


def sweat():
    c = Canvas(6, 8)
    c.stamp(["..B.", ".BB.", "BBAB", "BBBB", ".BB."], 1, 1)
    c.outline()
    return c


FONT = {
    "0": ["###", "#.#", "#.#", "#.#", "###"], "1": [".#.", "##.", ".#.", ".#.", "###"],
    "2": ["###", "..#", "###", "#..", "###"], "3": ["###", "..#", ".##", "..#", "###"],
    "4": ["#.#", "#.#", "###", "..#", "..#"], "5": ["###", "#..", "###", "..#", "###"],
    "6": ["###", "#..", "###", "#.#", "###"], "7": ["###", "..#", ".#.", ".#.", ".#."],
    "8": ["###", "#.#", "###", "#.#", "###"], "9": ["###", "#.#", "###", "..#", "###"],
    ":": [".", "#", ".", "#", "."], "x": ["...", "#.#", ".#.", "#.#", "..."],
    "H": ["#.#", "#.#", "###", "#.#", "#.#"], "O": ["###", "#.#", "#.#", "#.#", "###"],
    "N": ["#..#", "##.#", "#.##", "#..#", "#..#"], "K": ["#.#", "##.", "#..", "##.", "#.#"],
    "!": ["#", "#", "#", ".", "#"], "Z": ["###", "..#", ".#.", "#..", "###"],
    "?": ["##.", "..#", ".#.", "...", ".#."], "+": ["...", ".#.", "###", ".#.", "..."],
}


def glyph(ch):
    rows = FONT[ch]
    c = Canvas(len(rows[0]), 5)
    for y, r in enumerate(rows):
        for x, v in enumerate(r):
            if v == "#":
                c.set(x, y, "K")
    return c


def bubble(text, fg="K"):
    widths = [len(FONT[ch][0]) for ch in text]
    w = max(sum(widths) + len(text) - 1 + 6, 12)
    c = Canvas(w + 2, 13)
    x = (w + 2 - (sum(widths) + len(text) - 1)) // 2
    c.rect(2, 1, w - 1, 9, "C")
    c.rect(1, 2, w, 8, "C")
    c.stamp(["CC", "C."], 4, 10)
    for ch, gw in zip(text, widths):
        for y, r in enumerate(FONT[ch]):
            for xx, v in enumerate(r):
                if v == "#":
                    c.set(x + xx, 3 + y, fg)
        x += gw + 1
    c.outline()
    return c


def bubble_gift():
    """Speech bubble with a little wrapped present: Toast found something."""
    c = bubble("??")
    c.rect(4, 2, c.w - 5, 8, "C")
    c.stamp(["HHVHH", "HHVHH", "VVVVV", "HHVHH", "HHVHH"], (c.w - 5) // 2, 3)
    c.stamp(["V.V"], (c.w - 5) // 2 + 1, 2)
    c.outline()
    return c


# ---------------------------------------------------------------- toys
def pig(frame):
    """Little pink pig toy, two trotting frames."""
    t = Canvas(11, 11)
    legs = [2, 7] if frame == 0 else [3, 6]
    for x in legs:
        t.rect(x, 7, x, 9, "H")
    t.ellipse(4.8, 5.6, 4.3, 2.7, "P")
    t.ellipse(8.0, 4.6, 2.2, 2.1, "P")
    t.rect(10, 4, 10, 5, "H")  # snout
    t.set(8, 4, "E")
    t.set(7, 2, "H")  # ear
    t.set(0, 4, "H")  # curly tail
    t.outline()
    return t


def toast(frame):
    """A buttered slice of toast. Frame 1 is flipped edge-on mid-air."""
    t = Canvas(11, 11)
    if frame == 0:
        t.ellipse(3.0, 3.6, 2.7, 2.5, "t"); t.ellipse(7.5, 3.6, 2.7, 2.5, "t")
        t.rect(1, 4, 9, 9, "t")
        t.ellipse(3.1, 4.0, 1.7, 1.5, "y"); t.ellipse(7.4, 4.0, 1.7, 1.5, "y")
        t.rect(2, 4, 8, 8, "y")
        t.rect(4, 5, 6, 7, "Y")  # butter
        t.set(4, 5, "C")
    else:
        t.rect(0, 7, 10, 9, "t")
        t.rect(1, 8, 9, 8, "y")
    t.outline()
    return t


def yarn(frame):
    t = Canvas(11, 11)
    t.ellipse(5.5, 5.5, 4.4, 4.4, "V")
    lines = [((2, 4), (8, 2)), ((2, 7), (9, 5)), ((3, 9), (9, 8))] if frame == 0 else \
            [((3, 2), (5, 9)), ((5, 2), (8, 8)), ((7, 2), (9, 6))]
    for (x0, y0), (x1, y1) in lines:
        t.line(x0, y0, x1, y1, "H")
    t.outline()
    t.set(10, 8, "V"); t.set(10, 9, "H")  # loose thread
    return t


def duck(frame):
    t = Canvas(11, 11)
    oy = 0 if frame == 0 else 1
    t.ellipse(5, 7.5 + oy * 0.5, 4.5, 2.8 - oy * 0.4, "Y")
    t.ellipse(6.5, 3.5 + oy, 2.4, 2.3, "Y")
    t.rect(9, 3 + oy, 10, 4 + oy, "O")
    t.set(7, 3 + oy, "E")
    t.set(1, 5 + oy, "Y")
    t.line(3, 7 + oy, 5, 8 + oy, "y")
    t.outline()
    return t


# ---------------------------------------------------------------- hats
def hat(kind):
    c = Canvas(14, 12)
    if kind == "PARTY":
        c.poly([(7, 0.5), (2, 11.5), (12, 11.5)], "V")
        for y in range(c.h):
            for x in range(c.w):
                if c.p[y][x] == "V" and (x + y) % 4 == 0:
                    c.p[y][x] = "Y"
        c.set(7, 0, "H"); c.set(6, 0, "H"); c.set(7, 1, "H")
    elif kind == "BEANIE":
        c.ellipse(7, 10, 5.8, 5.5, "B")
        c.rect(1, 9, 12, 11, "b")
        c.ellipse(7, 3.5, 1.8, 1.8, "C")
        for x in (3, 6, 9):
            c.line(x, 6, x, 8, "b")
    elif kind == "CROWN":
        c.poly([(1.5, 11.5), (1.5, 4), (4.5, 7.5), (7, 2.5), (9.5, 7.5), (12.5, 4), (12.5, 11.5)], "Y")
        c.rect(2, 10, 12, 11, "y")
        c.set(7, 7, "R"); c.set(4, 9, "B"); c.set(10, 9, "L")
    elif kind == "TOPHAT":
        c.rect(3, 1, 10, 9, "N")
        c.rect(3, 7, 10, 8, "R")
        c.rect(0, 10, 13, 11, "N")
        c.set(4, 2, "g")
    elif kind == "FLOWER":
        c.stamp([".HH.", "HHHH", "HHHH", ".HH."], 5, 4)
        c.stamp(["YY", "YY"], 6, 5)
        c.stamp(["LL", ".L"], 2, 8)
    elif kind == "CHEF":
        c.ellipse(4, 4.5, 3.2, 3.2, "W"); c.ellipse(10, 4.5, 3.2, 3.2, "W"); c.ellipse(7, 3, 3.5, 3, "W")
        c.rect(2, 6, 11, 11, "W")
        c.line(2, 9, 11, 9, "G")
    elif kind == "WIZARD":
        c.poly([(9, 0.5), (3, 10.5), (12, 10.5)], "b")
        c.poly([(9, 1.5), (4.5, 9.5), (10, 9.5)], "B")
        c.rect(0, 10, 13, 11, "b")
        c.set(7, 4, "Y"); c.set(6, 7, "Y"); c.set(9, 8, "A"); c.set(9, 1, "Y")
    elif kind == "COWBOY":
        c.rect(4, 2, 9, 9, "T")
        c.set(4, 2, "."); c.set(9, 2, "."); c.rect(6, 2, 7, 3, "t")  # dented crown
        c.rect(4, 8, 9, 8, "S")  # hat band
        c.rect(1, 9, 12, 10, "T")
        c.rect(0, 7, 0, 9, "T"); c.rect(13, 7, 13, 9, "T")  # brim curls up at the sides
        c.rect(2, 10, 11, 10, "t")
        c.set(5, 3, "h"); c.set(5, 4, "h")
    elif kind == "HALO":
        c.ellipse(7, 4, 6, 2.4, "Y")
        c.ellipse(7, 4, 3.8, 1.1, ".")
        c.set(3, 3, "A")
    c.outline()
    if kind == "HALO":
        c.rect(4, 3, 10, 4, ".")  # see-through middle
    return c


# ---------------------------------------------------------------- pack
def build():
    sprites = []  # (name, canvas, anchor)
    for group, frames in goose_frames().items():
        for i, (cv, anc) in enumerate(frames):
            sprites.append((f"{group}_{i}", cv, anc))
    for s in range(6):
        sprites.append((f"PLANT_{s}", plant(s), (0, 0)))
    sprites.append(("TOMATO", tomato(), (0, 0)))
    sprites.append(("GOLDEN", tomato(golden=True), (0, 0)))
    sprites.append(("HEART", heart(), (0, 0)))
    sprites.append(("ZBIG", zz(5), (0, 0)))
    sprites.append(("ZSMALL", zz(3), (0, 0)))
    sprites.append(("ANGER", anger(), (0, 0)))
    sprites.append(("SWEAT", sweat(), (0, 0)))
    sprites.append(("BUBBLE_HONK", bubble("HONK!"), (0, 0)))
    sprites.append(("BUBBLE_HUNGRY", bubble("?"), (0, 0)))
    sprites.append(("BUBBLE_ZZZ", bubble("ZZZ", "Z"), (0, 0)))
    sprites.append(("BUBBLE_GIFT", bubble_gift(), (0, 0)))
    for name, fn in (("PIG", pig), ("DUCK", duck), ("YARN", yarn), ("TOAST", toast)):
        for i in range(2):
            sprites.append((f"TOY_{name}_{i}", fn(i), (0, 0)))
    for h in ("PARTY", "FLOWER", "BEANIE", "CHEF", "TOPHAT", "CROWN", "WIZARD", "COWBOY", "HALO"):
        sprites.append((f"HAT_{h}", hat(h), (0, 0)))
    names = {"0": "D0", "1": "D1", "2": "D2", "3": "D3", "4": "D4", "5": "D5", "6": "D6",
             "7": "D7", "8": "D8", "9": "D9", ":": "COLON", "x": "TIMES", "+": "PLUS"}
    for ch, nm in names.items():
        sprites.append((f"GLYPH_{nm}", glyph(ch), (0, 0)))

    aw = 256
    x = y = rowh = 0
    placed = []
    for name, cv, anc in sprites:
        if x + cv.w > aw:
            x, y, rowh = 0, y + rowh, 0
        placed.append((name, cv, anc, x, y))
        x += cv.w
        rowh = max(rowh, cv.h)
    ah = y + rowh
    atlas = bytearray(aw * ah)
    for name, cv, anc, px, py in placed:
        for yy in range(cv.h):
            for xx in range(cv.w):
                atlas[(py + yy) * aw + px + xx] = IDX[cv.p[yy][xx]]
    with open(os.path.join(ROOT, "assets", "atlas.bin"), "wb") as f:
        f.write(atlas)

    # rust
    out = ["// @generated by tools/make_art.py - do not edit", "#![allow(dead_code)]",
           "use crate::gfx::Spr;", "",
           f"pub const ATLAS_W: usize = {aw};", f"pub const ATLAS_H: usize = {ah};",
           'pub static ATLAS: &[u8] = include_bytes!("../assets/atlas.bin");',
           f"pub const FRAME_W: i32 = {FW};", f"pub const FRAME_H: i32 = {FH};", "",
           f"pub const PALETTE_LEN: usize = {len(PAL)};", "/// 0xAARRGGBB", "pub static PALETTE: [u32; PALETTE_LEN] = ["]
    for k, (r, g, b, a) in PAL:
        out.append(f"    0x{a:02X}{r:02X}{g:02X}{b:02X}, // {k}")
    out.append("];\n")
    groups = {}
    for name, cv, anc, px, py in placed:
        out.append(f"pub const {name}: Spr = Spr {{ x: {px}, y: {py}, w: {cv.w}, h: {cv.h}, ax: {anc[0]}, ay: {anc[1]} }};")
        if name.rsplit("_", 1)[-1].isdigit() and not name.startswith("GLYPH"):
            groups.setdefault(name.rsplit("_", 1)[0], []).append(name)
    out.append("")
    for g, ns in groups.items():
        out.append(f"pub const {g}: &[Spr] = &[{', '.join(ns)}];")
    with open(os.path.join(ROOT, "src", "atlas.rs"), "w") as f:
        f.write("\n".join(out) + "\n")

    # preview
    pal = {k: v for k, v in PAL}
    scale = 5
    cols = 8
    cell = 44 * scale
    rows = (len(placed) + cols - 1) // cols
    img = Image.new("RGBA", (cols * cell, rows * (cell + 16)), (120, 160, 190, 255))
    dr = ImageDraw.Draw(img)
    for i, (name, cv, anc, px, py) in enumerate(placed):
        cx, cy = (i % cols) * cell, (i // cols) * (cell + 16)
        sp = Image.new("RGBA", (cv.w, cv.h))
        sp.putdata([pal[ch] for row in cv.p for ch in row])
        s = scale if cv.w > 16 else scale * 2
        sp = sp.resize((cv.w * s, cv.h * s), Image.NEAREST)
        img.alpha_composite(sp, (cx + (cell - sp.width) // 2, cy + (cell - sp.height) // 2))
        dr.text((cx + 4, cy + cell), name, fill=(255, 255, 255, 255))
    img.save(os.path.join(ROOT, "assets", "preview.png"))

    # hero image: goose wearing chef hat next to plant
    hero = Image.new("RGBA", (90, 48), (0, 0, 0, 0))
    def put(cv, ox, oy):
        sp = Image.new("RGBA", (cv.w, cv.h)); sp.putdata([pal[ch] for row in cv.p for ch in row])
        hero.alpha_composite(sp, (ox, oy))
    g, anc = goose()
    put(g, 2, 6)
    h = hat("CHEF"); put(h, 2 + anc[0] - h.w // 2, 6 + anc[1] - h.h + 3)
    put(plant(5), 52, 6)
    hero.resize((hero.width * 6, hero.height * 6), Image.NEAREST).save(os.path.join(ROOT, "assets", "hero.png"))

    # icon: goose head close-up
    g, _ = goose()
    sp = Image.new("RGBA", (FW, FH)); sp.putdata([pal[ch] for row in g.p for ch in row])
    head = sp.crop((14, 0, 38, 24))
    icon = Image.new("RGBA", (24, 24)); icon.alpha_composite(head)
    big = icon.resize((256, 256), Image.NEAREST)
    big.save(os.path.join(ROOT, "assets", "toast.ico"),
             sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (256, 256)])
    print(f"{len(placed)} sprites, atlas {aw}x{ah}")


if __name__ == "__main__":
    build()
