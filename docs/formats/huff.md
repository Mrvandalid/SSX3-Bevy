# HUFF (EA's Huffman codex)

EA's Huffman "codex" (`huff_about` `0x2C8070`: `HUFF`, "Huffman", FrANK G. Barchard) packs the frames of a saved replay ([code/replays.md](../code/replays.md), *Saved replays*). Read from the encoder (`huff_encode` `0x2C9E28`, `huff_encode_core` `0x2C9C88`, `huff_build_codes` `0x2C8B70`, the tree `0x2C8498`/`0x2C8420`, the writer `0x2C9770`, the bits `0x2C8328`, the numbers `0x2C87A0`) and the decoder (`0x2C73E8`), 2026-10-11. Parser and packer: `ssx3_formats::huff` (the packer is the game's, byte for byte, with the replay save's options).

## Layout

All fields are big-endian and the bit stream is read most significant bit first.

| Bytes | What |
|---|---|
| 2 | Kind: `30 FB` plain, `32 FB` delta-coded once, `34 FB` twice; bit 0 of the first byte (`31 FB`, `33 FB`, `35 FB`) when a second size follows |
| 3 | The unpacked size (with bit 0: another size first, then the unpacked size) |
| … | The bit stream |

**Numbers** (counts, skips, runs): a class `c` as `c` zero bits and a one, then `c + 2` bits added to 2^(c+2) − 4 (class 0: 0–3, class 1: 4–11, …). The encoder's classes from 0x80000 use other bases, which the decoder doesn't share; nothing the game packs gets there.

**The table**: the clue (8 bits), a symbol that escapes; the count of codes of each length from 1, until the code space is full (the decoder stops when the next first code, shifted to 16 bits, wraps to 0); then each symbol, by length and then value, as a number: how many unused byte values lie between it and the previous symbol, counting round from 0 after 255. Codes are canonical in that order.

**The data**: a symbol's code is its byte, except the clue's: the clue then a number n > 0 repeats the last byte n times; the clue, 0, a 0 bit and eight bits is that byte (the clue's own value); the clue, 0 and a 1 bit ends the stream. The encoder pads its end with seven zero bits and never writes a partial last byte.

`32 FB` and `34 FB` add each byte to a running sum (twice for `34 FB`) after unpacking.

## The encoder's choices (option 0x39, longest code 15)

- One clue: the start of the longest run of unused byte values (the later of equals; the scan that measures a gap reads on into the deltas' first count and skips the used value that ends it), or the least used value when every one is used. Its weight is the number of runs of 0xFF bytes or more (at least 1).
- A run (a byte equal to the one before, measured up to 0x7531 bytes) is escaped when the clue's code, the run's number and 3 bits (`len(clue) + 2·class(n) + 3`, 0x14 from 0xFC) cost less than the run's bytes coded one by one.
- Huffman lengths by pairing the two lightest weights, searched from the end of the list down; then the longest codes held to 15 bits by moving the deepest pair's last leaf under the longest shorter code.
- No delta codes (option bit 2), whatever the kind byte allows.
