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

## Next (needs approval)
Add optional `bpm`, `time_signature`, `keyscale` and `negative_prompt` to music jobs and pass them
to the composer's request, with a `style` list that fills in a genre's tempo and instruments.
Not yet tested: `negative_prompt` (`lm_negative_prompt`) and the XL SFT model (not installed).
