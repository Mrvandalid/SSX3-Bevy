# EA `.inf` configuration files

`DATA/CONFIG/MUSIC.INF`, `PLAYLIST.INF`, `MIX.INF`, `BANKS.INF`, `CROWD.INF`, `SPEECH.INF` (and the unused `SNOW.INF`). Plain text, read by the game's one `.inf` reader (`0x2A7520`–`0x2A7E00`, [sound.md](../code/sound.md), *Other code in the area*). Parsed by `ssx3_formats::inf`.

- `[Name]` starts a section; the game finds one by its exact name (`0x2A7920`/`0x2A7990`). Names may carry trailing spaces after the bracket (`[charsel]      `).
- `KEY = value` lines follow; `#` starts a comment. A value is a quoted string (`"deepend.mpf"`, `"|data\audio\"`) or a number read as an int (`0x2A7E00`) or a float (`0x2A7D98`).
- Keys compare without case (`0x41A678`, a `stricmp`): `MUSIC.INF` writes both `Pathlevel` and `PathLevel`.
- A key may repeat: a song's `CATEGORY` lines each set one of its five category flags; `PLAYLIST.INF`'s `SONG` lines each add a song.
- A line without `=` is a switch (`MUSIC.INF`'s `Whole`, `Quarter`, `Eighth`, `Sixteenth`; none is used on the disc).

**`MUSIC.INF`**: `[GLOBAL]` (`BASEPATH`), then one section per song, the song's index being its place among them (45 on the disc: the 35 playlist songs, `charsel`, `chartune`, the three peaks' hub songs, their three ambient songs, `pktrans`, `mapsel`). The keys are listed in the file's own header comment and in [sound.md](../code/sound.md), *Music* (`cSongConfiguration`).

**`PLAYLIST.INF`**: `[SSX Mix]`, 35 `SONG` lines. Each adds the first song whose section name *contains* it (`playlist_add` `0x2B3C10` compares with `strstr`, `0x41A970`, case-sensitive).

**`MIX.INF`**: `[Mix 0]`–`[Mix 2]` (up to 25), each MUSIC, DJ, PA, CHARACTER, BOARD, COLLISION, AMBIENT, ARCADESFX, ARCADESPEECH (0–100, −1 keeps the current level) and TIME (ms).
