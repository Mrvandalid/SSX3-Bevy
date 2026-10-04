# ISO 9660 disc image

Parser: `ssx3_formats::iso`. Standard ECMA-119; only the parts the SSX 3 discs use.

- Sectors are 2048 bytes. Both discs (retail `.iso`, alpha `.bin`) are plain 2048-byte images.
- Volume descriptors start at sector 16, each with `CD001` at byte 1. Type 1 is the primary descriptor; type 255 ends the set.
- In the primary descriptor, bytes 40–71 are the volume id (space- or NUL-padded) and bytes 156–189 are the root directory record.
- A directory record: byte 0 length, bytes 2–5 extent sector (LE), 10–13 data length (LE), byte 25 flags (bit 1 = directory), byte 32 name length, name from byte 33. Names end in `;1`, and extensionless files end in `.`; both are stripped.
- Records never cross a sector boundary: a length byte of 0 means "skip to the next sector".
- The first two records of every directory are `.` and `..`, named `0x00` and `0x01`.

Retail volume: 196 entries, listed in [retail-listing.txt](retail-listing.txt).
