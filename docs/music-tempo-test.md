# Does a tempo in the prompt steer ACE-Step? (tested 2026-12-23)

## Question
A consumer was told to write the tempo in the caption ("deep house, 124 BPM, 4/4"). Does that work
with the ACE-Step XL turbo model Inferix runs, and what does?

## Method
Prompt "deep house, warm sub-bass, crisp hi-hats, four on the floor kick", 20 seconds, XL turbo,
Q8_0, `acestep.cpp` build dea01b4. Tempo of each result measured with an onset-autocorrelation
estimate, checked first on synthetic click tracks (80 to 170 BPM; 80 reads as 161, the double,
because the search range is 88 to 176).

1. Through Inferix, 14 jobs: no tempo, "124 BPM, 4/4", "100 BPM, 4/4", "150 BPM, 4/4" in the prompt.
2. Directly through `ace-lm` and `ace-synth`, 6 jobs: the same prompt with `bpm` set to 100, 124
   and 150 in the request, and `timesignature` 4.

## Results
| Tempo given as | Planner chose | Heard (2 or 4 seeds) |
|---|---|---|
| nothing | 81 BPM | about 82 or 165 |
| "124 BPM" in the prompt | 81 BPM | about 80 to 84 or 156 to 170 |
| "100 BPM" in the prompt | 75 BPM | about 80 or 161 |
| "150 BPM" in the prompt | not read | about 85 or 170 |
| `bpm` 100 | 100 | 100.4, 100.4 |
| `bpm` 124 | 124 | 125.0, 122.3 |
| `bpm` 150 | 150 | 148.0, 152.0 |

## Findings
- **Text in the caption does not set the tempo.** The language-model planner (`ace-lm`) wrote its
  own `bpm` (81 for deep house, which is slow for the genre) and the track followed that.
- **The `bpm` field does**, within about 2%. The planner keeps a `bpm`, `timesignature` and
  `keyscale` that are present in the request.
- The ACE-Step tutorial says the same: set tempo, key and time signature through their own
  parameters and keep the caption to style and mood. It lists `bpm` 30 to 300, `keyscale`,
  `timesignature` (4/4, 3/4, 6/8) and `lm_negative_prompt` for what to keep out.
- Inferix music jobs take only `prompt`, `lyrics`, `duration_seconds`, `model`, `seed`, `format` and
  `loop`, so a consumer cannot set the tempo today.

## Repaint (`mode: replace`, also used by `extend` and `merge`), tested the same day
A 19 s house track at 125 BPM; `ace-synth` run directly as Inferix runs it.

| Window | Music outside the window | Tempo | Level inside |
|---|---|---|---|
| 1, 2, 3, 6 and 12 s | 0% different (12 s window: 3%) | 125 in every case | x0.83 to x0.88 (turbo) |
| 6 s, base model, 50 steps, guidance 4 | 7% different | 125 | x0.99 |

- The tutorial gives 3 to 90 s as the working range; windows of 1 and 2 s kept the tempo too.
- `bpm` and `timesignature` in a repaint request made no difference (0.145 against 0.146 in the
  seam measure): the tempo comes from the music around it.
- **The prompt barely steers it.** A flute prompt and a pluck prompt, same seed, differed by 2%
  (turbo) and 4% (base) in the content above 300 Hz, while either differed 42 to 45% from the
  original; turbo against base differed 34%. The result is a new take of the same music, not a
  change of instrument. The README example that asked for "a playful flute solo" was misleading
  and has been changed.
- Seams: the level changes by 0.1 to 0.17 (RMS) across the edge of a window on the turbo model.

## Negative prompt (`lm_negative_prompt`), not offered
Caption "house music ... four on the floor kick drum, hi-hats", 3 seeds, with and without
"drums, kick drum, percussion, hi-hats" as the negative. The beat pulse in the bass (ratio of the
125 BPM peak to the rest of the envelope spectrum) went from 6.0, 8.8, 15.9 to 16.1, 29.1, 12.6:
no sign the drums were removed. It also changed the key the composer chose every time, and on one
earlier run wrote an unreadable key. It only steers the planner's language model, not the
rendering. Not offered; revisit if a base or SFT model with guidance is used.

## Base-model tasks: `complete` and `lego`
A 12 s electric-bass line (from `/v1/audio/notes`) given to `ace-synth` on the XL base model,
50 steps, guidance 4.
- `task_type: complete` with "house drums, warm pads, crisp hi-hats, full band accompaniment"
  worked: the share of energy above 2 kHz went from 0.000 to 0.017 and the level rose from 0.064 to
  0.144.
- `lego` (drums) also worked, with more drum body (lows 0.73 against 0.88 for `complete`).
- `complete` is not offered in Inferix yet (it needs the base model, which is installed for
  `mode: add`). (Phase 58 found it does not suit a lone vocal; it needs real music.)

## Through Inferix after phase 49
`style: deep-house` alone came out at 122.3 BPM (style tempo 122); with `bpm: 128` at 127.8. A
waltz with `bpm: 90`, `3/4` and `D minor` was accepted and echoed in the job; the estimate read
175.8, which is 88 doubled, so the tempo held but the 3/4 meter was not measured. A tempo sent to
`musicgen` is refused with the list of ACE-Step models.

## XL SFT model (`acestep-v15-xl-sft-Q8_0.gguf`), added 2026-12-23
Downloaded (5,305,828,704 bytes, SHA-256 `d7b06fadab214375ef5ebcfa44bf4a10489ea364b119f5b9ecbcd870408bdab9`,
checked against Hugging Face; same repository and MIT licence as the other ACE-Step files) and tried
for repaint at 50 steps and guidance 4: a 6 s window took 10 s, kept the tempo, and a flute prompt
and a pluck prompt still differed by only 3%. So SFT does not make the prompt steer a repaint. It
is not wired into Inferix (the `xl` setting is still the turbo model); whether it makes better
new tracks than turbo has not been measured.

## `accompany` through Inferix (phase 50)
A 12 s bass line with "house drums, warm pads, crisp hi-hats" gave a 12 s track: energy above 2 kHz
0.007 (source 0.000), level 0.243 against 0.064. See the README.

## SFT against turbo for new tracks (phase 51)
Three 20 s tracks, same plan and seed: tempo identical (the planner sets it), SFT up to 27% quieter.
Listening (user): SFT sits higher in frequency, turbo lower, both clear. Offered as
`ace-step-xl-sft`; at 8, 50 and 100 steps the output differs (93%, then 9%), so the 50-step setting
works and is near converged. Through Inferix, SFT and turbo both gave 125 BPM for `bpm: 124`.

## Meter, style tempos, ambient (phase 52 session)
- 3/4 at 96 BPM: the three-beat repeat is the strongest in both seeds (0.47 against 0.25 and 0.44);
  4/4 is clear in one seed of two; 6/8 shows no clear pattern. The planner echoes the meter back.
- Style tempos with no `bpm`: house, tech-house, trance, drum and bass, dubstep, synthwave, chiptune
  and cumbia matched the style's tempo; lofi and hip-hop read double (the estimator searches
  88-176); techno gave 130.8 BPM for seed 1 (style default 132) and 175.8 for seed 3; ambient has no
  beat to measure (estimates 69-120 BPM for a planned 70), so its default cannot be checked this way.
- Vocal `accompany`: see the README.

## Peak level (phase 52)
Every ACE-Step track measured peaks at 0.00 dBFS with 20 to 40 samples at full scale, the same
count from turbo and SFT, so the renderer normalises the peak. `peak_dbfs` and `bit_depth` were added.

## Negative prompt on SFT (2026-12-23)
Only the planner has a negative prompt (`lm_negative_prompt`); `ace-synth` has none, so the renderer
does not change what it does. Rendered with SFT (50 steps, guidance 4.0), "no drums, kick,
percussion, hi-hats" against none, three seeds, beat pulse: 12.9 to 2.9, 9.9 to 7.7, 8.8 to 18.2.
Two of three fall, one rises, and the low-band level goes up and down: not reliable, so it is still
not offered. The odd-looking key (`B?? major`) appeared in a run with no negative prompt too, so it is
not caused by it.

## Negative prompt, stronger guidance (2026-12-23)
`lm_cfg_scale` sets how hard the planner follows its prompts, so the negative prompt was tried at the
default, 5 and 10 (four seeds each, "drums, kick drum, percussion, hi-hats").
- With a kick in the caption: kick pulse (mean) 24.3 to 20.7 at the default, 19.4 to 19.5 at 5,
  19.7 to 15.7 at 10; hat-band level 0.029 to 0.030, 0.029 to 0.019, 0.021 to 0.019. A weak, noisy
  nudge; the kick stays.
- With no drums asked for (the case where it should matter): kick pulse 1.4 to 4.6 at the default and
  7.2 to 9.6 at 5. It went the wrong way.
Seeds vary more than the effect. `negative_prompt` is **not offered**: it cannot take an instrument
out. To get a track without drums, leave drums out of the prompt and say "no drums, beatless" in it.

## `accompany` needs track names (phase 55)
`ace-synth` builds the instruction "Complete the input track with <names>" from `track`, using
standard names joined by ` | ` (a comma or a bare `|` is read as one unknown name and warned about).
Sung 23 s clip made by ACE-Step, base model, 50 steps, same seed: no `track` gave the clip back at
0.99 of its level plus a band at rms 0.018 (against the clip's 0.115). `track: "drums | bass | guitar
| keyboard"` gave the clip at about 0.23 and a band at rms 0.175. A 20 s techno mix as the clip:
source at 0.62, band 0.118. The spoken clip (Kokoro) had no source in the result either way.
`track: "drums"` alone returned the clip nearly unchanged (0.95). The standard names in the binary
include vocals, backing_vocals, drums, bass, guitar, keyboard, percussion, strings, synth, fx,
brass, woodwinds. Inferix now sends drums, bass, guitar and keyboard.

## Choosing the parts of an `accompany` (phase 56)
Sung 23 s clip, base model, 50 steps, seed 5, through Inferix. Clip left in the result / rms of the
new sound: default band 0.27 / 0.190; `strings, synth` 0.25 / 0.158; `drums, bass` 0.25 / 0.172;
`drums` alone 0.94 / 0.017. The new sound had about the same spectrum for all three multi-part
requests (most of its energy below 200 Hz, which includes artefacts of subtracting the clip), so the
names did not measurably change which instruments came out. One part alone fails, so Inferix needs
two or more. An unknown name gets a 400 that lists the valid ones. Not listened to.
**Withdrawn in phase 58:** this test used a lone sung clip, which the model cannot build a band
around (see below), so "the names do not change the result" says nothing about real music. It needs
a retest on a real mix; the spectrum comparison above could not hear the problem either.

## Meter again, four seeds each (2026-12-23)
96 BPM, 40 s, steady-groove prompts, the strength of the rhythm's repeat at 1 to 12 beats.
Strongest repeat per seed (beats): 4/4 gave 2, 4, 2, 2; 3/4 gave 2, 8, 3, 2; 6/8 gave 2, 6, 2, 3. Mean
repeat strength at 3 and 4 beats: 4/4 0.49 and 0.50; 3/4 0.34 and 0.36; 6/8 0.20 and 0.12. A 4/4 track
should show 4 over 3 and a 3/4 track 3 over 4; the numbers do not separate them, and 6/8 simply has
a weaker, shorter repeat. So this measure cannot tell the meters apart, and the earlier two-seed 3/4
result was luck. The planner echoes the meter back, but whether the music follows it is **not
established**: treat `time_signature` as a hint and check by ear.

## Planner size and temperature (phase 57)
Correction first: the keys that looked unreadable in earlier runs (`A?? major`) are flat signs.
The planner writes `A♭ major` in UTF-8 and my script read the file as Windows-1252. Nothing is wrong.

Prompt "chill electronic track with piano, warm bass and soft drums", 20 s, seeds 1 to 4, no `bpm`,
planner default temperature 0.85 (cfg 2.0, top_p 0.9). Planned tempo against measured:
- 4B at 0.4: planned 81, 81, 81, 81; centroid spread 144 Hz. At 0.85: 86, 86, 86, 88; spread 515 Hz.
  At 1.3: 88, 88, 86, 88; spread 1198 Hz. So temperature changes how varied the sound is, and
  barely changes the tempo: **the 4B planner picks 81 to 88 BPM for this prompt at any temperature.**
- 1.7B at 0.85: planned 97, 77, 130, 75 (two tracks in 2/4); measured 98.7, 152 (twice 77), 130.8,
  152 (twice 75). Planner time 2.9 s against 4.8 s for the 4B. More varied tempos and meters, and
  whether they suit the prompt was not judged.
Through Inferix, 20 s tracks took 10 s with the 4B and 8 s with the 1.7B.
Advice for apps: send `bpm` when tempo matters; use `planner: 1.7b` for a wider spread of
tempos, `temperature` above the default for more varied sound. Not listened to.

## `accompany` and `add` on a lone voice, and on real music (phase 58)
**Listened to** (the user), everything below. The sung 23 s clip made by ACE-Step (a voice and
nothing else) was given to the base model for `accompany` and `add`. Every render was unusable: the
band sounded like noise, or the voice came back with nothing added, and in one case the voice got
worse. Measuring loudness and spectrum had passed it, which is why phase 55 and 56 said it worked.

What did **not** fix it (same clip, all heard as bad): the Q8 file against the full-precision
BF16 base from the same repository (the measures matched to the hertz); guidance 4 and 7; the
repaint window set to the whole clip; the official Python code
([ACE-Step-1.5](https://github.com/ACE-Music/ACE-Step-1.5), the 2B base model, its documented
instruction text and `chunk_mask_mode: explicit`), which gave the voice plus a faint piano. So it
is neither the quantisation, the VAE, the settings, nor the C++ engine.

What fixed it: **real music as the input.** A 20 s techno track was split into stems (Demucs). With
the drums removed, `lego` (drums) gave an output with a centroid of 1168 Hz and 2.3% of its energy
above 6 kHz in the Python code, and 891 Hz and 4.3% in `acestep.cpp` with the Q8 base. The user
listened to the Python drums ("good") and bass ("a little choppy, may be the bass style"), and to the
C++ drums, bass and `complete` of the "other" stem (drums and bass added): "usable". The C++ bass
file measures as sub-bass only (centroid 8 Hz); it was called usable by ear, so the measure is
misleading here. With guidance 4.0, which is what Inferix sends, the same inputs measured much like
guidance 7 (drums 874 Hz, 4.0%), and the user listened to both sets: "both appear fine", with slight
differences in tone. So the guidance Inferix sends is kept.

So the rule for apps: give `add` and `accompany` real music (a mix with a gap, or a stem of
instruments), not a lone voice. A lone voice comes back with nothing added or as noise.

## Part names on real music (phase 58)
The techno "other" stem (instruments, no drums, 20 s) as the clip, `complete`, base model, 50 steps,
guidance 4.0, seed 5, `acestep.cpp` direct. Share of the output's energy by band (below 100 Hz,
100-250, 250-1k, 1-4k, 4-8k, above 8k), and level:
- `drums | bass`: 46.3, 33.7, 13.6, 1.4, 1.3, 3.7 (rms 0.122)
- `drums | bass | guitar | keyboard`: 62.4, 26.0, 7.8, 1.4, 0.9, 1.5 (0.152)
- `strings | synth`: 37.7, 19.8, 37.8, 3.8, 0.2, 0.7 (0.125)
- `brass | woodwinds`: 14.1, 16.5, 64.4, 4.4, 0.2, 0.3 (0.114)
So on real music the names **do** steer the result: the rhythm sets are low-heavy, strings and synth
sit higher, and brass and woodwinds have most of their energy at 250 Hz to 1 kHz. This reverses the
phase 56 reading, which came from the lone voice.

Listened to (the user): the sets with drums and bass sounded fine, `brass | woodwinds` mostly fine, but
**`strings | synth` had an issue**. Four more renders of the same stem: seed 1 gave one thin string
sound around the 14 s mark; seed 2 was acceptable with a strange, over-loud overtone; seed 3 was
garbled; `strings | woodwinds` (seed 5) had partly decent sound with garbled sound over it. Seeds 1
and 2 were also far quieter (rms 0.031 and 0.044 against about 0.13). So sets that include `strings`
were unreliable in five renders out of five; the rhythm sets were not.

## Style tempos again: lofi, hip-hop, techno (phase 58 session)
Style only, no `bpm`, 24 s, seeds 1 to 3, through Inferix, onset-repeat strength (0 to 1) at half,
equal and double the style's tempo, and the tempo at the strongest repeat between 60 and 200 BPM.
- lofi (80): strongest at 80.0 in all three seeds; repeat at 40 BPM 0.79, 0.90, 0.85 (the two-beat
  repeat), at 80 0.32, 0.49, 0.69, at 160 0.16, -0.04, 0.10. No sign of double time.
- hip-hop (90): 90.0, 90.5 and 177.5 (about double of 90, which is the same beat read at twice the rate).
- techno (132): strongest at 66.5 to 67 in all three seeds, half of 132; the repeat at 132 itself was
  0.67, 0.44 and 0.91, so the tempo is there.
This measure favours the two-beat repeat, so it cannot tell a tempo from its half or double. What it
shows is that nothing contradicts the style tempos, and that the earlier "lofi and hip-hop read double"
was the estimator's 88 to 176 search range, not the music. Not listened to; ambient still has no beat to
measure.

## Next (needs approval)
Listen to the part-name files and the style tempos.
