# Animal calls

One call per animal: raw 16 bit little endian mono at 22050 Hz, built into the binary and pitched
onto the melodies in `src/voice.rs`.

`frog`, `hedgehog` and `whale` are synthesized. The others are cut from the audio of short clips generated
with Gemini (`gemini-omni-1.2-flash`).
