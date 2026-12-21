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
| 1 | qwen-image-2512 | commercial | 100 s | blind rounds 1 to 3: first on portrait, second on landscape and best exact words; 23 of 30 in the five-way round 3 | Apache-2.0; exact words in pictures; caveat: slow; caveat: extra fingers on hands |
| 2 | qwen-image-2.1-turbo | research-personal | 7.8 s | blind rounds 2 and 3: good on five of six in round 2; 21 of 30 in the five-way round 3 (best hands, weakest landscape) | best speed and quality together; caveat: Qwen Research License: not for commercial use; caveat: sprite sheet failed |
| 3 | minimax-h3-image | conditional | 21 s | blind round 3, six prompts: best landscape, good sign text, third on portrait, worst hands; 18 of 30 | best landscape; 6 steps, no guidance; caveat: MiniMax H3 Image Community License: not authorised in the EU, UK, South Korea or the USA; written authorization above US$1M annual revenue; display the name on commercial products; caveat: hands came out two zoomed hands with a messy clock; caveat: sprite sheet showed 16 sprites, not a knight; caveat: 32B text encoder: first picture takes minutes to load |
| 4 | ideogram-mossfet | conditional | 12 s | blind rounds 2 and 3: good on landscape, portrait, product and sign text; 15 of 30 in round 3 | caveat: commercial use only below a revenue limit; caveat: extra fingers on hands; caveat: sprite sheet did not follow the prompt |
| 5 | flux2-klein-mossfet | commercial | 3.1 s | blind rounds 2 and 3: good on landscape, portrait and product in round 2; 13 of 30 in the five-way round 3 (misspelled the sign, weakest portrait) | fastest; Apache-2.0; caveat: wrong sign text; caveat: extra fingers on hands |

Settings tested: qwen-image-2512: steps 30, cfg 2.5, size 1024x1024; qwen-image-2.1-turbo: steps 8, cfg 1, size 1024x1024; minimax-h3-image: steps 6, cfg 1, size 1024x1024; ideogram-mossfet: steps 12, cfg 1, size 1024x1024; flux2-klein-mossfet: steps 4, cfg 1, size 1024x1024.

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

## image.upscale

A picture at 2x or 4x its size.

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | kandinsky-imagesr | commercial | 30 s | side-by-side on photographs: draws real whiskers, fur and brickwork; one comparison, not a blind round | real detail in photographs; MIT; caveat: GPU only; chat waits; caveat: pictures up to about 1024 px; caveat: a minute when the chat model must be unloaded first |
| 2 | upscaler | commercial | 60 s | side-by-side on photographs: smears fur and brick into painted shapes; fine for flat or anime art | runs on the CPU while chat stays loaded; seconds on the GPU; caveat: a 768 px picture takes about a minute on the CPU |

Settings tested: kandinsky-imagesr: scale 4, creativity 4; upscaler: scale 4.

## image.reflection-removal

A photograph taken through glass without the reflections.

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | windowseat | commercial | 50 s | the only model; tried on window photographs, a 1024 px photograph takes about 50 s, most of it loading | Apache-2.0; caveat: takes the GPU; chat waits |

## image.segment

The outline of a thing in a picture, found by name, box or click.

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | sam3 | conditional | 0.2 s | the only model; end to end through Inferix on a dog photo: name, box and click all found the right thing, 13 s the first time (the model loads), 0.2 s after; a masked edit with the mask changed no pixel outside it | by name, box or click; box and name agree (IoU 0.98 to 1.00); three candidates from part to whole for a click; caveat: SAM License: commercial use allowed, but keep the licence text, no weapons, military or espionage use; caveat: a click returns the part under it (a harness strap, not the dog), so ask for the whole candidate; caveat: takes the GPU; chat waits |

## video.generate

A clip from a prompt or a picture.

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | ltx-2.5 | conditional | 120 s | measured clip times; no blind ranking of the three | about 2 minutes a clip after loading; caveat: LTX-2.x Community License: free below USD 10 million of annual revenue, with use restrictions |
| 2 | minimax-h3-fast | unknown | 100 s | measured: a 5 s 864x480 clip with sound in about 1 min 40 s at 8 steps; no blind ranking | picture and stereo sound in one pass; caveat: its own licence by default does not cover some countries; read it; caveat: at 4 steps the framing suffers |
| 3 | minimax-h3 | unknown | 265 s | measured: a 5 s 864x480 clip with sound in about 4 min 25 s at 20 steps; no blind ranking | picture and stereo sound in one pass; caveat: its own licence by default does not cover some countries; read it |

Settings tested: minimax-h3-fast: steps 8; minimax-h3: steps 20.

## video.upscale

A generated clip made sharper and larger.

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | seedvr2-3b | commercial | 90 s | measured on one clip: crisper than the 7B (sharpness 43 against 25) and faster; no flicker added | default; Apache-2.0; caveat: about two seconds a frame; caveat: clips of 0.5 to 15 seconds, at most 1280x720 |
| 2 | seedvr2-7b | commercial | 285 s | measured on the same clip: softer and a bit more natural than the 3B | caveat: slower than the 3B |

## speech.read-aloud

Spoken audio from text.

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | kokoro-82m | unknown | not measured | the only built-in voice set that needs no reference clip; 49 voices in 8 languages; not blind ranked | runs on the CPU; 49 voices; caveat: licence not recorded in this repository; check the model card |
| 2 | pocket-tts | unknown | not measured | clones a voice from a short reference clip; not blind ranked against zipvoice | cloned voices; caveat: needs an exact transcript of the clip; caveat: licence not recorded in this repository |
| 3 | zipvoice | unknown | not measured | clones a voice from a reference clip; a 7 to 10 s line took 3 to 42 s to speak | cloned voices; caveat: licence not recorded in this repository |

## audio.sound-effect

A short sound effect from a prompt.

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | stable-audio-open | conditional | 9 s | blind sound-effect round 1, five prompts, 5 s each: better on all five | recognisable rain on metal, gravel, door and sword; up to 47 seconds; caveat: Stability AI Community License: revenue limit; caveat: the spell clip sounded reversed |
| 2 | moss-soundeffect-v2 | commercial | 8 s | blind sound-effect round 1, five prompts: worse on all five (gravel sounded like a door, sword like a bell, rain like a tape machine, spell clip almost silent) | Apache-2.0; 48 kHz mono; caveat: not usable on these prompts; caveat: up to 30 seconds |

Settings tested: stable-audio-open: steps 100, duration_seconds 5; moss-soundeffect-v2: steps 50, duration_seconds 5.

## audio.music

A music track from a prompt, with optional lyrics, loops and extension.

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | ace-step-xl | commercial | 11 s | blind music round 1, four prompts, 30 s each: first on piano, tied first on tavern, third on dungeon and boss; score 11.5 of 16 | MIT; lyrics, loops, extend, replace and match modes; best piano; caveat: tracks peak at full scale: normalise the level; caveat: dungeon came out too angelic for some games |
| 2 | musicgen | research-personal | 51 s | blind music round 1, four prompts: first on dungeon and boss, third on tavern, last on piano; score 11 of 16 | best dungeon ambience; dramatic boss track; caveat: CC BY-NC 4.0 weights: not for something you sell; caveat: the piano track had more than piano in it; caveat: 32 kHz, 30 s at most |
| 3 | ace-step | commercial | 12 s | blind music round 1, four prompts: second on piano and boss, tied first on tavern, last on dungeon; score 10.5 of 16 | MIT; the smaller, quicker ACE-Step; caveat: tracks peak at full scale: normalise the level |
| 4 | stable-audio-open | conditional | 12 s | blind music round 1, four prompts: last on tavern and boss, second on dungeon; score 7 of 16 | caveat: Stability AI Community License: revenue limit; caveat: instruments drift out of sync on tavern and boss; caveat: up to 47 seconds |

Settings tested: ace-step-xl: duration_seconds 30.

## audio.stems

A track split into vocals, drums, bass and the rest.

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | htdemucs | commercial | 20 s | the only model; a 40 s song takes about 20 s | MIT |

## audio.notes

A recording turned into notes, edited, and put back.

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | basic-pitch | commercial | not measured | the only model; runs on the CPU and answers in seconds | Apache-2.0 |

## mesh.generate

A textured 3D model (.glb) from a picture or a prompt.

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | trellis2 | conditional | 180 s | the model to keep: about 3 minutes; no blind ranking against triposr | TRELLIS.2 is MIT-licensed; caveat: its image encoder DINOv3 has its own licence |
| 2 | triposr | commercial | 20 s | a quick draft in about 20 s; shapes are lumpier and often lean | MIT |

## image.similarity

How alike pictures look to a reference picture.

| # | Model | Licence | Time | Basis | Notes |
|---|---|---|---|---|---|
| 1 | dinov3-vits16 | conditional | 1 s | the only model; runs on the CPU in about a second | caveat: DINOv3 has its own licence from Meta; read it |

