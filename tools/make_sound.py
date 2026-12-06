"""Synthesises Toast's honk sounds (tiny 8-bit mono WAVs). Run: python3 tools/make_sound.py"""
import math, os, struct, wave

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RATE = 11025


def honk(f0, f1, dur, vol=0.55):
    n = int(RATE * dur)
    out, phase = [], 0.0
    for i in range(n):
        t = i / n
        f = f0 + (f1 - f0) * t
        phase += f / RATE
        # nasal honk: a mix of saw and square, with a quick attack and decay
        saw = 2 * (phase % 1.0) - 1
        sq = 1.0 if (phase % 1.0) < 0.35 else -1.0
        env = min(1.0, i / (RATE * 0.012)) * (1 - t) ** 0.6
        out.append((0.6 * saw + 0.4 * sq) * env * vol)
    return out


def silence(d):
    return [0.0] * int(RATE * d)


def write(name, samples):
    with wave.open(os.path.join(ROOT, "assets", name), "wb") as w:
        w.setnchannels(1); w.setsampwidth(1); w.setframerate(RATE)
        w.writeframes(bytes(int(128 + max(-1, min(1, s)) * 127) for s in samples))


write("honk.wav", honk(330, 280, 0.22))
write("honk_angry.wav", honk(420, 300, 0.16) + silence(0.04) + honk(440, 310, 0.2))
write("done.wav", honk(300, 360, 0.18) + silence(0.07) + honk(360, 440, 0.26))
print("ok")
