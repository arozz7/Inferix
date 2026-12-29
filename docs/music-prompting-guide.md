# Music requests: what steers the result and what does not

For apps that call `POST /v1/audio/music` (for example a game studio tool). Every statement
here was measured on this server with ACE-Step 1.5 XL (turbo, SFT and base); the numbers are in
`docs/music-tempo-test.md`. Measured means a script, not listening, unless it says so.

## Use fields, not words, for things the model must get right

| You want | Do this | Why |
|---|---|---|
| A tempo | send `bpm` (without it the default planner chose 81 to 88 BPM for a "chill electronic" prompt on every seed; `planner: 1.7b` varied 75 to 130) | Tempo written in `prompt` is ignored (planner chose 81 BPM for "124 BPM" text). With `bpm` set the track landed within 2% of it. |
| A meter or key | `time_signature`, `keyscale` | The server passes them to the model and echoes them back, but a four-seed measurement could not tell 4/4, 3/4 and 6/8 tracks apart. Treat meter as a hint and check by ear. |
| A genre starting point | `style` (see `/v1/media/models`) | Supplies words and a default tempo; `bpm` overrides it. Ambient has no beat, so its tempo cannot be checked. |
| Peak headroom | `peak_dbfs` (for example `-1`) | Tracks come out peaking at 0 dBFS. |
| More than 16 bits | `bit_depth` 24 or 32 (ACE-Step WAV only) | See the README, "File quality". |

## Negative prompts: not offered, and why

There is no `negative_prompt` field. The model has a negative prompt only in its planner, which
decides what the track contains, not in the renderer that makes the sound. It was tried, with the
words "drums, kick drum, percussion, hi-hats":

- When the prompt asked for a kick, the kick stayed. Averaged over four seeds the kick pulse fell
  from 24.3 to 20.7 at the default strength, did not change at 5x, and fell to 15.7 at 10x.
- When the prompt asked for no drums, adding the negative prompt made drums *stronger* (1.4 to
  4.6 at the default; 7.2 to 9.6 at 5x).
- The difference between seeds was larger than any effect.

So a negative prompt cannot take an instrument out of a track, and offering one would suggest it
can. What to do instead:

1. **Leave the unwanted thing out of the prompt.** Naming an instrument, even to exclude it,
   brought it closer in the one no-drums test; treat that as likely, not proven.
2. **Say what you want positively:** "beatless ambient pads", "solo piano, no percussion" is
   better written "solo piano".
3. **Build the track from parts you want:** make the main track, then `mode: add` for one
   instrument on its own and mix in your app. (Removing a part from a finished track was not
   tested; `replace` does not follow its prompt well, see below.)
4. **Try several seeds.** Seeds change the result a lot; ask for three and keep one.

The same limits apply to other styles of exclusion (for example "not salsa"): the planner treats
words in the prompt as things to include.

## What the clip modes do and do not do

- `replace` (repaint) keeps the tempo and keeps everything outside the window. The prompt barely
  steers the new part: a flute prompt and a pluck prompt differed by about 3%. Use it for another
  take, not for a described change. For a described change use `restyle`, `add` or a new track.
- `add` and `accompany` need **real music as the clip**: a mix with a gap (say, a track with the
  drums taken out) or a stem of instruments. Given a lone voice they fail (listened to: noise, or
  the voice with nothing added). Given music, the drums and the band were rated usable, the bass
  usable though a little choppy.
- They return the new part as its own track, as long as your clip; mix it with your clip. On real
  music the part names changed the spectrum a lot (rhythm parts low, strings and synth higher,
  brass and woodwinds mid-range). Listening: drums and bass sets were good, but sets with `strings`
  were garbled or thin in five of five renders; check those by ear.
- `bpm`, `time_signature`, `keyscale` and `style` apply to new tracks and `match`, not to clip modes.

## Planner and temperature

`planner` (`4b` default, `1.7b` smaller and faster) and `temperature` (0.1 to 1.5) shape how a new track
is planned. Temperature changes the sound's variety (brightness varied far more at 1.3 than at 0.4)
but not the tempo. Both are for new tracks only. Measurements in `docs/music-tempo-test.md`.

## Guidance

`guidance` (1 to 10, default 4) sets how closely the 50-step renderer follows the description and the
clip. It applies to `ace-step-xl-sft` new tracks and to `add` and `accompany`; the turbo models take none
and refuse it. On real music 4 and 7 both sounded fine, with slight differences in tone, so change it
only to compare takes. The reply echoes the value used.

## Choosing a model

`ace-step-xl` (turbo, the default) and `ace-step-xl-sft` give the same tempo for the same plan;
listening says SFT sits higher in frequency and turbo lower, both clear. SFT is up to about a quarter
quieter, so set levels per track. MusicGen and Stable Audio are 16-bit and take no lyrics.
