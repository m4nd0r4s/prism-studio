"""The sounds of prism.babble: fifteen syllables (three ways to begin, five vowels), on the radio and in a room.
Made from nothing, so there is nothing to license: python3 tools/make.py"""
import math, os, random, struct, wave
R = 22050; OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../assets/babble/")
FORMANTS = {"a": (720, 1240, 2500), "e": (460, 1900, 2550), "i": (310, 2200, 2900), "o": (480, 900, 2400), "u": (330, 760, 2250)}
ONSETS = ("soft", "hiss", "stop"); random.seed(1959)

def syllable(onset, vowel, radio):
    f1, f2, f3 = FORMANTS[vowel]; lead = {"soft": .035, "hiss": .060, "stop": .030}[onset]; n = int(R * (lead + .155)); out = [0.0] * n; phase = 0.0; low = 0.0
    for i in range(n):
        t = i / R; u = (t - lead) / .155                                  # the vowel is from 0 to 1
        f0 = 128 * (1.03 - .09 * max(u, 0)) * (1 + .008 * math.sin(t * 34)); phase += f0 / R
        x = 0.0; hiss = random.uniform(-1, 1); low += .35 * (hiss - low)
        loud = min(max(u, 0) / .16, 1) * min((1 - u) / .34, 1) if u > 0 else 0
        hum = math.sin(math.pi * min(t / (lead + .02), 1)) if onset == "soft" else 0
        if loud > 0 or hum > 0:
            glide = min(max(u, 0) / .3, 1); g1 = f1 * (.72 + .28 * glide); g2 = f2 + (1500 - f2) * .35 * (1 - glide)
            for k in range(1, int((3000 if radio else 4200) / f0)):
                f = k * f0; a = math.exp(-((f - g1) / 110) ** 2) + .55 * math.exp(-((f - g2) / 170) ** 2) + .22 * math.exp(-((f - f3) / 240) ** 2) + .04 / k
                if radio: a *= 1 / (1 + (380 / f) ** 4)
                x += math.sin(math.tau * k * phase) * (a * loud + hum * .5 * math.exp(-((f - 260) / 130) ** 2))
        if onset == "hiss" and t < lead + .02: x += (hiss - low) * .55 * math.sin(math.pi * t / (lead + .02))
        if onset == "stop" and .018 < t < lead + .012: x += low * 1.3 * math.exp(-(t - .018) * 190)
        out[i] = math.tanh(2.6 * x) * .8 + .035 * hiss * min(1, i / 300, (n - i) / 300) if radio else x
    top = max(abs(x) for x in out); return [x / top * .8 for x in out]

os.makedirs(OUT, exist_ok=True)
for where in ("radio", "room"):
    for o in ONSETS:
        for v in FORMANTS:
            w = wave.open(f"{OUT}{where}_{o}_{v}.wav", "wb"); w.setnchannels(1); w.setsampwidth(2); w.setframerate(R)
            w.writeframes(b"".join(struct.pack("<h", int(x * 32000)) for x in syllable(o, v, where == "radio"))); w.close()
print(len(os.listdir(OUT)), "sounds")
