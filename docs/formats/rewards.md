# The rewards file (`DATA/BE/RWRDPS2.DAT`)

What the career unlocks and how each reward is shown: trophies, medals, cards, posters, art, figures, characters, outfits. Read from the code that loads it (`docs/code/backend.md`, *The career*), and its layout matches the file on the disc.

Loaded by the back end (`DATA/BE/RWRDPS2.DAT` on the disc, whose layout matches; the path string is not in the code read; `rewards_load` `0x15ADC8`: synchronously at start-up, into a block tagged `Rewards File`, or through the front end's loader; `rewards_parse` `0x15A888` into `0x4C3898`, `rewards_table` `0x15A4E8`). Nine sections, each a u32 type and a u32 count then the records; after them a u32 and the string pool, the records' string offsets counted from 1 (0 none):

| Type | Records | Content |
|---|---|---|
| 0 | 12 × 12 bytes | trophies: name, icon, code (`Peak 1 Race Trophy`, …) |
| 1 | 16 × 12 | medals: four kinds × platinum, gold, silver, bronze |
| 2 | 30 × 8 | peak passes: label, icon (ten characters × three peaks) |
| 3 | 43 × 16 | posters: name, picture, code, and a packed word: the peak (bits 16–23), the price ÷ 10 (bits 0–15) |
| 4 | 116 × 16 | trading cards |
| 5 | 100 × 16 | concept art |
| 6 | 2 × 16 | videos (`data/movies/intro.mpc`, `mtnalive.mpc`) |
| 7 | 28 × 16 | figures |
| 8 | 20 × 16 | the extra characters: name, face, help text, the packed word with the character id in bits 24–31 |
