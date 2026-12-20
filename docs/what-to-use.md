# What to use

Generated 2026-12-20 from measured results; do not edit by hand. The same data
is served by `GET /v1/capabilities` and `GET /v1/recommend`. Order is rank: the first
row is the first choice. Time is seconds for one standard job after the model is loaded.
Licence: `commercial`, `conditional` (commercial with a condition such as a revenue cap),
`research-personal` (not for commercial use) or `unknown`.

## image.generate

A new picture from words.

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | qwen-image-2.1-turbo | research-personal | 7.8 s | blind round 2, six prompts: good on five (not the sprite sheet) | best speed and quality together; caveat: Qwen Research License: not for commercial use; caveat: sprite sheet failed |
| 2 | qwen-image-2512 | commercial | 100 s | blind rounds 1 and 2: first on four of six in round 1; mixed in round 2 | Apache-2.0; exact words in pictures; caveat: slow; caveat: extra fingers on hands; caveat: portrait slightly fake in round 2 |
| 3 | flux2-klein-mossfet | commercial | 3.1 s | blind round 2: good on landscape, portrait and product; MOSSFET sharper in 9 of 12 pairs | fastest; Apache-2.0; caveat: wrong sign text; caveat: extra fingers on hands; caveat: sprite sheet failed |
| 4 | ideogram-mossfet | conditional | 12 s | blind round 2: good on landscape, portrait, product and sign text | caveat: commercial use only below a revenue limit; caveat: extra fingers on hands; caveat: sprite sheet did not follow the prompt |

Settings tested: qwen-image-2.1-turbo: steps 8, cfg 1, size 1024x1024; qwen-image-2512: steps 30, cfg 2.5, size 1024x1024; flux2-klein-mossfet: steps 4, cfg 1, size 1024x1024; ideogram-mossfet: steps 12, cfg 1, size 1024x1024.

## image.edit

Change one thing in a picture and keep the rest, from a reference picture.

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | qwen-image-2.1-turbo | research-personal | 11 s | blind edit round 2, nine edits: average score 3.3 of 4 | best at removing objects; best at the steam and background edits; caveat: Qwen Research License: not for commercial use; caveat: needs the vision file |
| 2 | flux2-klein-4b | commercial | 5 s | blind edit rounds 1 and 2, nine edits: average score 3.1 of 4 | fastest; best at adding an object and at lettering on an object; Apache-2.0; caveat: left some rocks when asked to remove them |
| 3 | ideogram-4.6-dev | conditional | 15 s | blind edit rounds 1 and 2: average score 2.0 of 4; best only at changing sign words | caveat: removed nothing when asked; caveat: invented roof did not look real; caveat: its own editing pipeline is not in sd-server |

## image.text

Pictures that contain exact words (signs, posters, menus).

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | qwen-image-2512 | commercial | 100 s | blind text round, four prompts: nailed the chalkboard menu, second on the concert poster | spelled every word right; Apache-2.0; caveat: slow |
| 2 | qwen-image-2.1-turbo | research-personal | 8.6 s | blind text round, four prompts: spelled everything right, best concert poster | caveat: Qwen Research License: not for commercial use |
| 3 | ideogram-4.6-dev | conditional | 12 s | blind text round, four prompts: spelled everything right | caveat: chalkboard and concert picture looked fake or odd; caveat: commercial use only below a revenue limit |

