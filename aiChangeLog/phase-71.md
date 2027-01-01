# Phase 71: stem split on awkward lengths

## Files
- Created: `scripts/media/tests/test_stems_length.py`.
- Modified: `scripts/media/stems.py`.

## Behaviour
- Splitting a track no longer fails with `output_length must be between ...` when going to the
  model's sample rate and back ends a sample short. The stems are cut or padded with silence to
  the input's length.

## Assumptions and risks
- The test stands in for the separation, so it checks lengths only.
