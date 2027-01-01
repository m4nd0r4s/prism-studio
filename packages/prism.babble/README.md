# prism.babble

A voice without words. It reads a text and speaks it in made-up syllables: one for each group of vowels, with the
pauses of the commas and full stops, and the tune of a question. The same text always sounds the same.

```gobo
use babble

let seconds = babble::say("Atenção, toda a costa. Câmbio.", "radio", 1.0, 6.5, 0.6)
```

- `place`: `"radio"` (narrow band, a little broken) or `"room"`.
- `pitch`: 1 a man, 1.5 a woman, 1.9 a child; below 0.8 something that learned to speak.
- `pace`: syllables per second. 6 is calm, 9 is afraid, 3 is somebody who copies.
- `loud`: 0 to 1, on the `Voices` channel of the mixer.
- `babble::stop()` cuts it off, `babble::left()` tells what is left, `babble::length(text, pace)` plans ahead.

The thirty sounds are made by `tools/make.py` (plain Python, no packages). Change the formants there for another voice.
