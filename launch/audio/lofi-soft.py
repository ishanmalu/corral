"""Lofi soft: pure tones, no crackle, no saturation, gentle reverb, quiet master.
Lofi: slow, clean, smooth (half-time ~71 BPM feel). Original synth beats on the same grid as the video (142 BPM, bar 1.690 s).
Every style hits: logo pop, drop 3.380, cuts 6.761 / 10.141, montage 13.521 (one hit per beat), lockup 15.211.
usage: python styles.py <style 1-6> out.wav"""
import sys, numpy as np, wave
SR = 48000; BPM = 142; B = 60 / BPM; BAR = 4 * B; S16 = B / 4; LEN = 18.6
N = int(SR * LEN); L = np.zeros(N); R = np.zeros(N); rng = np.random.default_rng(11)
DROP, CUTS, MONT, LOCK = 2 * BAR, [4 * BAR, 6 * BAR], 8 * BAR, 8 * BAR + 4 * B
LOGO = (1.55 - 1.2) * DROP / 3.6
T = lambda n: np.arange(n) / SR

def add(sig, t, pan=0.0, g=1.0):
    i = int(t * SR); j = min(N, i + len(sig))
    if i >= N or j <= i: return
    s = sig[: j - i] * g; L[i:j] += s * (1 - max(0, pan)); R[i:j] += s * (1 + min(0, pan))
def env(n, a, d): t = T(n); return np.minimum(1, t / max(a, 1e-4)) * np.exp(-t / d)
def osc(f, n, kind="sin"):
    ph = 2 * np.pi * np.cumsum(np.broadcast_to(f, (n,))) / SR
    if kind == "sin": return np.sin(ph)
    if kind == "sq": return np.sign(np.sin(ph)) * .6
    if kind == "saw": return ((ph / np.pi) % 2 - 1) * .5
def lp(x, k):  # cheap lowpass
    return np.convolve(x, np.ones(k) / k, "same")
def noise(n): return rng.standard_normal(n)

def e808(f0, f1, dur, slide=.06, drive=2.2):
    n = int(SR * dur); t = T(n); f = f1 + (f0 - f1) * np.exp(-t / slide)
    s = osc(f, n) + .25 * osc(2 * f, n); return np.tanh(drive * s) * env(n, .002, dur * .45)
def kick(punch=120, d=.09):
    n = int(SR * .4); t = T(n); f = 48 + punch * np.exp(-t / .03); return np.tanh(3 * osc(f, n)) * np.exp(-t / d)
def snare(tone=190, d=.09):
    n = int(SR * .3); t = T(n); x = noise(n); x -= lp(x, 6)
    return (.8 * x * np.exp(-t / d) + .6 * osc(tone, n) * np.exp(-t / .05)) * .7
def clap():
    n = int(SR * .3); t = T(n); x = noise(n); x -= lp(x, 4); e = np.zeros(n)
    for o in (0, .01, .02): e += np.exp(-np.maximum(0, t - o) / .012) * (t >= o)
    return x * (e + np.exp(-t / .1) * .5) * .45
def hat(open_=False):
    n = int(SR * (.25 if open_ else .05)); t = T(n); x = noise(n); x -= lp(x, 3)
    return x * np.exp(-t / (.08 if open_ else .014)) * .35
def shaker():
    n = int(SR * .07); t = T(n); x = noise(n); x -= lp(x, 2); return x * np.sin(np.pi * t / t[-1]) * .2
def rim():
    n = int(SR * .08); t = T(n); return (osc(1700, n) + osc(820, n)) * np.exp(-t / .012) * .3
def tom(f):
    n = int(SR * .35); t = T(n); return osc(f * (1 + .6 * np.exp(-t / .03)), n) * np.exp(-t / .12) * .5
def bell(f, d=.45):
    n = int(SR * 1.2); t = T(n)
    s = osc(f, n) + .45 * osc(f * 2.76, n) * np.exp(-t / .25) + .2 * osc(f * 5.4, n) * np.exp(-t / .08)
    return s * env(n, .003, d) * .22
def pluck(f, d=.18):
    n = int(SR * .6); return lp(osc(f, n, "saw"), 3) * env(n, .002, d) * .4
def marimba(f):
    n = int(SR * .5); t = T(n); return (osc(f, n) + .3 * osc(f * 4, n) * np.exp(-t / .03)) * env(n, .001, .12) * .4
def sqlead(f, dur):
    n = int(SR * dur); return lp(osc(f, n, "sq"), 4) * env(n, .003, dur * .6) * .32
def pad(freqs, dur, kind="sin", g=.12):
    n = int(SR * dur); t = T(n)
    s = sum(osc(f * (1 + .003 * np.sin(2 * np.pi * .3 * t + k)), n, kind) for k, f in enumerate(freqs)) / len(freqs)
    if kind != "sin": s = lp(s, 12)
    return s * np.minimum(1, t / .6) * np.minimum(1, (dur - t) / .6) * g
def stab(freqs, dur=.25):
    n = int(SR * dur); s = sum(osc(f, n, "saw") for f in freqs) / len(freqs); return lp(s, 5) * env(n, .002, .08) * .6
def impact(g=1.0):
    n = int(SR * 2.4); t = T(n); x = lp(noise(n), 40)
    boom = osc(38 + 60 * np.exp(-t / .08), n) * np.exp(-t / .6); return (x * np.exp(-t / .5) * .6 + boom) * .55 * g
def brass(freqs, dur=1.0):
    n = int(SR * dur); s = sum(osc(f, n, "saw") + osc(f * 1.005, n, "saw") for f in freqs) / len(freqs)
    return lp(s, 7) * env(n, .03, .5) * .5
def riser(dur, g=.5):
    n = int(SR * dur); t = T(n); x = noise(n); out = np.empty(n); acc = 0.0; k = np.linspace(80, 4, n).astype(int)
    for i in range(n): acc += (x[i] - acc) / k[i]; out[i] = acc
    return out * (t / dur) ** 2 * 1.6 * g

Fs = [46.25, 46.25, 58.27, 55.0, 46.25, 41.2, 49.0, 55.0]
CH = [[185, 220, 277.2], [146.8, 185, 220], [164.8, 207.7, 246.9], [138.6, 164.8, 207.7]]
nb = int(LEN / BAR) + 1

def common(montage_hit, lock_tail):
    for c in [DROP] + CUTS: add(impact(), c); add(kick(), c)
    add(riser(BAR), DROP - BAR, 0, .5); add(impact(.8), LOGO)
    for k in range(4): montage_hit(MONT + k * B, k)
    add(impact(1.2), LOCK); add(kick(), LOCK); lock_tail(LOCK)


style = sys.argv[1]
# jazzy 7th/9th voicings (Dmaj9, Bm9, Gmaj7, A13-ish)
CH7 = [[146.8, 185, 220, 277.2, 329.6], [123.5, 146.8, 185, 220, 277.2], [98, 146.8, 185, 246.9, 293.7], [110, 164.8, 196, 246.9, 277.2]]
ROOT = [73.4, 61.7, 49.0, 55.0]
wob = lambda n: 1 + .0025 * np.sin(2 * np.pi * .6 * T(n))          # tape wow
def rhodes(f, d=1.2):
    n = int(SR * 2.4); t = T(n); w = wob(n)
    s = osc(f * w, n) + .18 * osc(2 * f * w, n) * np.exp(-t / .5)
    return s * env(n, .02, d) * .15
def softpiano(f, d=.9):
    n = int(SR * 2.0); t = T(n); s = osc(f, n) + .22 * osc(2 * f, n) * np.exp(-t / .6)
    return s * env(n, .008, d) * .15
def softpluck(f): n = int(SR * 1.2); t = T(n); return (osc(f * wob(n), n) + .1 * osc(2 * f, n) * np.exp(-t / .2)) * env(n, .01, .45) * .2
def lkick(): n = int(SR * .4); t = T(n); return osc(45 + 35 * np.exp(-t / .05), n) * np.minimum(1, t / .004) * np.exp(-t / .14) * .55
def lsnare():
    n = int(SR * .35); t = T(n); x = lp(noise(n), 14); return (x * np.minimum(1, t / .003) * np.exp(-t / .08) * .25 + osc(180, n) * np.exp(-t / .03) * .15)
def lhat(): n = int(SR * .05); t = T(n); x = lp(noise(n), 3); return x * np.minimum(1, t / .002) * np.exp(-t / .01) * .06
def sub(f, dur): n = int(SR * dur); t = T(n); return osc(f, n) * np.minimum(1, t / .02) * np.minimum(1, (dur - t) / .1) * .35
def swell(dur, g=.4):   # soft reversed swell into a cut
    n = int(SR * dur); t = T(n); x = lp(lp(noise(n), 60), 60); return x * (t / dur) ** 3 * g * .5
def crackle():
    x = np.zeros(N); idx = rng.integers(0, N, int(LEN * 40)); x[idx] = rng.standard_normal(len(idx)) * .5
    hiss = lp(noise(N), 3) * .006; return lp(x, 2) + hiss
LEAD = {"rhodes": rhodes, "piano": softpiano, "pluck": softpluck}[style]
SW = S16 * .28
for b in range(nb):
    t0 = b * BAR; c = CH7[b % 4]; full = t0 >= DROP
    if t0 < LOCK + BAR:
        for k, f in enumerate(c): add(rhodes(f) if style != "piano" else softpiano(f), t0 + k * .012, .15 * (k - 2), .8)
        # little melody on top
        mel = [(4, c[-1] * 2), (7, c[-2] * 2), (10, c[-1] * 2), (14, c[2] * 2)] if b % 2 else [(6, c[-2] * 2), (12, c[-1] * 2)]
        for st, f in mel: add(LEAD(f), t0 + st * S16 + (SW if st % 2 else 0), .25, .7)
    if t0 >= MONT: continue
    if full:
        # half-time boom bap: kick on 1 and the "and" of 2, snare on 3
        for st in (0, 6, 10): add(lkick(), t0 + st * S16 + (SW if st % 4 else 0), 0, .9 if st == 0 else .7)
        add(lsnare(), t0 + 8 * S16)
        for st in range(0, 16, 2): add(lhat(), t0 + st * S16 + (SW if st % 4 == 2 else 0), .3, .9 if st % 4 else .6)
        add(sub(ROOT[b % 4], BAR * .95), t0)
    else:
        for st in range(0, 16, 4): add(lhat(), t0 + st * S16, .3, .5)
for c in [DROP] + CUTS: add(swell(B * 2), c - B * 2, 0, 1); add(lkick(), c)
add(swell(BAR), DROP - BAR, 0, .6)
for k in range(4): add(lkick(), MONT + k * B, 0, .8); [add(rhodes(f * 2), MONT + k * B, 0, .5) for f in CH7[k][1:4]]
for k, f in enumerate(CH7[0]): add(rhodes(f, 2.2) if style != "piano" else softpiano(f, 2.2), LOCK + k * .02, .15 * (k - 2), 1.1)
add(sub(73.4, 3.0), LOCK); add(LEAD(CH7[0][-1] * 2), LOCK + B, .2, .8)

# warm it up: gentle lowpass on the whole mix
L[:] = lp(L, 4); R[:] = lp(R, 4)
# soft hall reverb: decaying filtered noise impulse, FFT convolution
ir_n = int(SR * 2.2); ir = lp(lp(noise(ir_n), 20), 20) * np.exp(-T(ir_n) / .55); ir /= np.sqrt(np.sum(ir ** 2))
def verb(x):
    m = 1 << int(np.ceil(np.log2(len(x) + ir_n))); y = np.fft.irfft(np.fft.rfft(x, m) * np.fft.rfft(ir, m), m)[: len(x)]; return y
wl, wr = verb(L), verb(np.roll(R, 240)); L[:] = L * .8 + wl * .25; R[:] = R * .8 + wr * .25
mix = np.stack([L, R], 1); fl = int(SR * 1.2); fade = np.ones(N); fade[-fl:] = np.linspace(1, 0, fl); mix *= fade[:, None]
mix = mix / np.max(np.abs(mix)) * .5   # peak -6 dB, no clipping
with wave.open(sys.argv[2], "wb") as w:
    w.setnchannels(2); w.setsampwidth(2); w.setframerate(SR); w.writeframes((mix * 32767).astype("<i2").tobytes())
print("style", style, "ok")
