# Phase 58: `accompany` and `add` need real music (docs only)

## What happened
Listening to `accompany` results (the user) found the band unusable on the sung test clip, so
the earlier "works" claims, which came from loudness and spectrum measures, were wrong for that input.
Tests that did not fix it: Q8 against the full-precision base, guidance 4 and 7, the whole-clip
repaint window, and the official Python code (same result). What worked: real music as the input
(a techno mix with the drums removed, and an instruments stem); the user rated the drums, band and
bass usable.

## Files modified
- `README.md`: the `accompany` section, the mode table row, the `add` note and the curl example now
  say the clip must be real music, not a lone voice.
- `docs/music-prompting-guide.md`: the clip-modes note rewritten.
- `docs/music-tempo-test.md`: new phase 58 section; the phase 56 result marked withdrawn.
- `docs/model-registry.md`: the BF16 base tested and not kept.

## Behaviour
No code changes. Inferix still sends guidance 4.0 for these tasks; the guidance-7 renders were the
ones listened to, and guidance 4 measured much the same (not listened to).

## Assumptions and risks
- Whether the part names change what is heard on real music, and whether guidance 4 sounds as good
  as 7, are not established.
- A lone voice is not detected or refused by Inferix; only the docs say so.
