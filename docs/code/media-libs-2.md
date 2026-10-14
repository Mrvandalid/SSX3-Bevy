# Movies, the heap and video, EA's sound library and PATH's tail: second pass

The functions that the code map left skimmed in four areas (round of 2026-10-12): `movies` (`0x3B0048`–`0x3B4000`, 84), `heap-video` (`0x251098`–`0x255298`, 65), `library: EA sound` (`0x3B4090`–`0x3C0000`, 135) and the rest of `library: EA` in `0x3D0668`–`0x3DA998` (55). Each was decompiled or disassembled, its constants and tables read with `elf-words`, and its callers found with `code-calls`/`code-refs`. [loading.md](loading.md) (*Movies*), [streaming-2.md](streaming-2.md) (*The movie stream*), [sound.md](sound.md) (*PATH*, *The library's voices*), [audio-2.md](audio-2.md) and [speech.md](speech.md) stay the reference for what they cover; this doc adds what each remaining function does.

None of the four areas is what its name says throughout:
- `movies` holds the RCMP codec's own methods and a software MPEG-2 header parser, and then, from `0x3B2078`, **EA's shape (`SHP`/`.ssh`) image library** that the texture loaders use.
- `heap-video` holds a block heap that nothing calls any more, the allocation wrappers everything does call, and the movie player and video texture.
- `library: EA sound` starts with the end of the shape library and **RefPack decompression** (`0x3B4090`–`0x3B4850`), then the sound library's host side, and ends with **a DTS encoder** (`0x3BC4B8`–`0x3BFF30`).
- The `library: EA` part is PATH's unused API and two of the speech library's helpers.

Mistakes found in other docs are under *Corrections*, and what the port should change is under *For the port*.

## Movies (`0x3B0048`–`0x3B2078`)

**The codec front** (`AV::VideoStreamBuffer`'s owner, made by `0x3AFF80`): `+0x00` a chunk held back, `+0x04`–`+0x13` the parameters (`+0x04` the user word, `+0x08` the read callback, `+0x0C` the release callback), `+0x14` the codec. Every call into the codec goes through its vtable in GCC 2's form (an 8-byte slot: the `this` adjustment as a short, then the function). **The RCMP codec** (0x80 bytes, vtable `0x456450`; its base's is `0x456410`): `+0x0C` destroy (`0x3B04F0`), `+0x14` open (`rcmp_mpeg_open`), `+0x1C` decode up to a frame (`0x3B0BA0`), `+0x24` the pictures decoded (`+0x10`), `+0x2C` the frame rate (the float at `0x508F08`), `+0x34` release a picture (`0x3B0C90`). It keeps two lists of pictures (`+0x18` in use, `+0x20` free), the MPEG buffer `+0x2C` and the chunk buffer `+0x78`/`+0x7C`.

**A picture** (0x18 bytes, `0x3B0348`): a 32-bit `SHP` image of the frame's size, cleared to black, with an attribute block (`i`) whose data reads `USE` then `240`; a reference count `+0x10`.

**How frames are taken** (read for the port): the movie player's tick calls `av_stream_next_frame` with the position `av_stream_frame_due` computed (the clock + lead in frames, a float); that converts it to an unsigned frame number and asks the codec to decode **up to** it (`rcmp_decode_to`): decode one picture, and while the codec's picture count is still below the number asked, release it and decode the next, stopping early at the stream's end (`0x402728`). So **a movie that falls behind drops frames to catch up**; on time it decodes exactly one. The count then goes to the stream's `+0x44`, which the next due test uses.

**The decoder's feed** (`rcmp_refill`, the MPEG library's callback through the stub at `0x3B0660`): the next video chunk (held back or read), its payload copied into the chunk buffer padded with zeros to 16 bytes past its end, the chunk released, a chunk count `+0x14` kept; at the stream's end the buffer gets four sequence-end codes (`00 00 01 B7`). Video chunks are tagged `MPCh` **or `MPCd`** (`av_is_video_tag`).

**The header parser** (`0x3B0D78`–`0x3B1F90`): the MPEG Software Simulation Group's `mpeg2decode` header code, used by `rcmp_mpeg_open` to read the first headers before Sony's library starts (bit reader state at `[0x509A88]`: `+0` the byte pointer, `+4` the bit buffer, `+8` the bits held; refilled while under 25). The sequence header gives the size (`0x508EF4`, `0x508EF8`) and the frame-rate code (`0x508F10`); the sequence extension **sets the frame rate** `0x508F08` = the table at `0x44BF88` [the code] × (n + 1) / (d + 1): 0, **22.977** (the reference code's 23 × 1000 / 1001 slip for 23.976), 24, 25, 29.97003, 30, 50, 59.94006, 60. The disc's movies use 25 and 29.97 only, so the slip never shows.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3B0048` | `av_codec_attach` | read | `(front, codec, word)`: the codec kept at `+0x14`, the word at `+0x00`, and the codec's `+0x14` (open) called with the front. From `av_stream_read_video`. |
| `0x3B0088` | `av_codec_destroy` | read | The codec's `+0x0C` with 3 (delete), `+0x14` cleared. |
| `0x3B00D0` | `av_codec_picture_count` | read | The codec's `+0x24`; 0 without one. |
| `0x3B0150` | `av_codec_decode_to` | read | With no codec yet and nothing held, the read callback first (which makes the codec); then the codec's `+0x1C` with the frame number; 0 without a codec. |
| `0x3B01D0` | `av_codec_release_picture` | read | The codec's `+0x34`. From `movie_player_close`, `vidtex_destroy`, `vidtex_release_frame`. |
| `0x3B0200` | `rcmp_next_chunk` | read | The chunk held back (cleared), else one from the read callback. |
| `0x3B0248` | `rcmp_release_chunk` | read | The release callback. |
| `0x3B0270` | `av_videobuf_init` | read | A 0xC-byte `VideoStreamBuffer` cleared. |
| `0x3B0288`, `0x3B02A8` | `av_decoder_params_init`, `av_decoder_params_set` | read | The front's 16-byte parameters: cleared with `+0x0C` = 2; set from four words. |
| `0x3B02C0` | `av_alloc_static_init` | read | Static init of the AV allocator object at `0x508E30` (its vtable `0x456490` in place, or the constructor `0x3AFF60`). |
| `0x3B0308`, `0x3B0328` | — | read | Its global constructor and destructor thunks (`.ctors`/`.dtors`). |
| `0x3B0348` | `rcmp_picture_new` | read | A picture (above): states 3, kind 2, the image by `shp_image_new(w, h, 32, …, 0xF0)`, its pixels cleared (w/16 × h/16 × 1 KB), the image's type byte set to 5. Also called from `0x42DC20` (a `.gnu.linkonce` copy). |
| `0x3B0430` | `rcmp_picture_delete` | read | The image freed, states 7, freed on flag bit 0. |
| `0x3B0498`, `0x3B04F0` | `rcmp_construct`, `rcmp_destruct` | read | The codec: vtable, two empty lists, no buffers; the destructor frees both buffers and every picture of both lists, then the base vtable. |
| `0x3B0660` | — | read | Not a Ghidra function: the MPEG library's bitstream callback, `rcmp_refill(user, …)`, returns 1 (its address is taken by `rcmp_mpeg_open`). |
| `0x3B0690` | `rcmp_refill` | read | The feed (above). Hands the buffer to Sony's library (`0x4025C0`). |
| `0x3B0AF0`, `0x3B0AF8` | — | read | Not Ghidra functions: vtable `+0x24` (the picture count `+0x10`) and `+0x2C` (the frame rate at `0x508F08`). |
| `0x3B0BA0` | `rcmp_decode_to` | read | Vtable `+0x1C` (above): decodes until the count reaches the frame asked, releasing each picture passed over. |
| `0x3B0C20` | `rcmp_take_free_picture` | read | The first free picture moved to the in-use list with a count of 1; 0 when none is free. |
| `0x3B0C90` | — | read | Not a Ghidra function: vtable `+0x34`, a picture's count dropped and, at 0, the picture moved back to the free list. |
| `0x3B0CF0` | `rcmp_new` | read | The codec factory: 0x80 bytes from the AV allocator, constructed. |
| `0x3B0D38` | `mpeg2_error` | read | Empty (the error print compiled out). |
| `0x3B0D40` | `av_is_video_tag` | read | True for the tags `MPCh` and `MPCd`. |
| `0x3B0D78`, `0x3B0DA8`, `0x3B0DC0`, `0x3B0DE0`, `0x3B0E50`, `0x3B0E90`, `0x3B0EF8` | `mpeg2_bits_init`, `mpeg2_show_bits`, `mpeg2_get_bit`, `mpeg2_flush_bits`, `mpeg2_get_bits`, `mpeg2_flush_bits32`, `mpeg2_get_bits32` | read | The bit reader (above), MSB first. |
| `0x3B0F28` | `mpeg2_get_header` | read | Start codes until a picture: `0x1B3` sequence header, `0x1B8` GOP, `0x100` the picture header (returns 1), `0x1B7` the end (returns 0). From `rcmp_mpeg_open`. |
| `0x3B0FE8` | `mpeg2_next_start_code` | read | Byte-aligns, then skips bytes to the next `00 00 01`. |
| `0x3B1040` | `mpeg2_sequence_header` | read | Size, aspect, rate code, bit rate, VBV size, the two quantiser matrices (zigzag `0x44BE18`, the default intra matrix `0x44BE98`, 16 for the other) copied to the chroma ones. |
| `0x3B1230`, `0x3B12F8` | `mpeg2_gop_header`, `mpeg2_picture_header` | read | The GOP's time code and flags; the picture's temporal reference, type, VBV delay and the MPEG-1 motion codes for P/B pictures. |
| `0x3B13C8` | `mpeg2_slice_header` | read | No caller (the slices are Sony's library's): the vertical extension for tall pictures, the priority, the quantiser scale (non-linear table `0x44BED8`), the extra information. |
| `0x3B14D8` | `mpeg2_extension_and_user_data` | read | Each `0x1B5` extension by its 4-bit id (1 sequence, 2 display, 3 quant matrices, 4 copyright, 5 scalable, 7 picture display, 8 picture coding, 9 spatial, 10 temporal), `0x1B2` user data skipped. |
| `0x3B1600` | `mpeg2_sequence_extension` | read | Profile/level, progressive, chroma format, the size and bit-rate extensions, and the frame rate (above). |
| `0x3B1810`, `0x3B18A8`, `0x3B1A30`, `0x3B1B18`, `0x3B1C08`, `0x3B1D80`, `0x3B1E48`, `0x3B1EF0` | `mpeg2_sequence_display_extension`, `mpeg2_quant_matrix_extension`, `mpeg2_sequence_scalable_extension`, `mpeg2_picture_display_extension`, `mpeg2_picture_coding_extension`, `mpeg2_picture_spatial_scalable_extension`, `mpeg2_picture_temporal_scalable_extension`, `mpeg2_copyright_extension` | read | The other extensions, read into globals and not used by the game (temporal scalability reports an error). |
| `0x3B1E68`, `0x3B1EB0`, `0x3B1ED0` | `mpeg2_extra_bit_information`, `mpeg2_marker_bit`, `mpeg2_user_data` | read | Skips the extra bytes; reads one bit (its message argument dropped); skips to the next start code. |
| `0x3B1F90` | `mpeg2_update_temporal_reference` | read | The reference decoder's true-frame-number tracking (wrap at 1024); only when the reader is the base layer's (`0x509048`). |

## The shape library (`0x3B2078`–`0x3B4258`)

EA's `SHP` image code: the `.ssh` files' images and the blocks chained after each. A block starts with a type byte and the offset to the next block in bits 8–31; an image's `+0x04`/`+0x06` are its width and height, `+0x0C` its flags (bits 28–31 the mip count, bit 12 pixels at an offset given at `+0x10`, bit 13 swizzled). Block types: an image's depth (1 4-bit, 2 8-bit, 3 16-bit, 4 24-bit, 5 32-bit, …, `0x60`–`0x62` DXT1/3/5, bit 0x80 RefPack-compressed), palettes `0x20`–`0x38`, `0x6F` a comment, `0x69` an attribute block, `0x70` a long name, `0x7C` a hot-spot list. Callers: the texture manager's search (`texmgr_find` → `ssh_find_image`, [render.md](render.md)), the particle and crowd textures, the front end's pictures, the movie's pictures, and `shp_unpack` from the debug front end's `backs.ssh` (both images there are type `0x82`, 8-bit RefPack).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3B2078`, `0x3B38F8`, `0x3B3528` | `shp_depth_bits`, `shp_depth_type`, `shp_type_bits` | read | A depth's bits through its type (0 counts as 32); a depth to a type: 4 → 1, 8 → 2, 15/16 → 3, 32 → 5, and the decimal-coded formats 555 and 1555 → 3, 8888 → 5; a type to its bits (the byte table `0x44BFD0`). |
| `0x3B20A8` | `shp_pixels_size` | read | `(w, h, depth, mips)`: the bytes of the pixels with mips, each level 16-aligned and halved down to 1; 0 for sizes over 65,536 or w × h over 10⁹. |
| `0x3B21D8`, `0x3B3408` | `shp_palette_entries`, `shp_palette_type` | read | 16 for 4-bit, 256 for 8-bit; a palette depth to its block type (15/16 → `0x20`, 32 → `0x21`, 18 and 24 → 0). |
| `0x3B2208`, `0x3B2318` | `shp_image_size`, `shp_image_layout` | read | The size of an image with its palette, comment and attribute blocks; laying them out: the header, a palette of 0xFF bytes below 32 bits or a grey ramp with opaque alpha, a comment block, and the attribute block (data `USE`, flag 0x10). |
| `0x3B25B8`, `0x3B26B8` | `shp_image_new`, `shp_image_free` | read | Named `SHP%dx%dx%d`, allocated 16-aligned through the hook at `0x44C054`, laid out; freed through `0x44C058` with its type byte cleared. |
| `0x3B26E0` | `dxt_alpha_block` | read | A 4×4 block's alpha into the pixels' fourth bytes: DXT3's 4-bit values doubled into 8 (a \| a << 4), or DXT5's two levels and six (or four, with 0 and 255) interpolated with rounding. |
| `0x3B29C8` | `dxt_color_block` | partly read | A DXT colour block in MMI code: the two 565 colours expanded, two more mixed between them (3/8 and 5/8 weights in the four-colour case, their mean and a transparent one in the three-colour case), the 2-bit indices picking per pixel. The MMI arithmetic wasn't checked instruction by instruction; no image on the disc is DXT, so it isn't needed. |
| `0x3B2E58` | `dxt_has_alpha` | read | Whether a DXT3/5 image's alpha needs decoding. It checks every other block (a 32-byte stride over 16-byte blocks), and for DXT3 compares a 64-bit word with `0x00000000FFFFFFFF`, which an opaque block (all ones) never equals, so DXT3 alpha is always decoded. |
| `0x3B2F00` | `dxt_decode_level` | read | A level's blocks: colour, plus alpha when the type has it and `dxt_has_alpha` says so. |
| `0x3B30C8` | `shp_unpack` | read | An image made plain into a new allocation (`unShp`, or `undxt` for DXT): a RefPack image unpacked (`0x3B4348`), a DXT image decoded to 32-bit at sizes rounded up to 4 with every mip, any other copied (`shp_copy`); the blocks after it copied behind. From `0x17AD38` only. |
| `0x3B3450`, `0x3B3508` | `ssh_find_image`, — | read | An image of an `.ssh` by name (its long name, else its 4-character one); the thunk. Called by the texture manager, the particles, the crowd and `ssx_game_init`. |
| `0x3B3560`, `0x3B3850`, `0x3B3890` | `ssh_long_name`, `ssh_image_name`, `shp_find_attr` | read | A chain's `p` block's text; an image's 4-character name by index (0 past the count); the data of the chain's `i` block when its flag 0x10 is set. |
| `0x3B35A0`, `0x3B3700`, `0x3B3FC8` | `shp_pixel_bytes`, `shp_block_size`, `shp_chain_size` | read | A block's data size by type (palettes with CSM1 swizzle rounded to 8 entries), any block's size (a RefPack block by its unpacked size, `0x3B4850`), and a whole chain's with each block 16-aligned (palettes so their data is). |
| `0x3B3990`, `0x3B3B60` | `shp_pixel_offset`, `shp_pixel_address` | read | A pixel's bit offset, or its address, at (x, y) in mip n: linear, or swizzled for flag bit 13 (palettes reordered in groups of 8). `0x3B3990` has no caller. |
| `0x3B3D68`, `0x3B3E00`, `0x3B3E88`, `0x3B3F10`, `0x3B3F98` | `gs_swizzle_offset`, `gs_swizzle4`, `gs_swizzle8`, `gs_swizzle16`, `gs_swizzle32` | read | The swizzled offsets by depth (the GS's 4-, 8- and 16-bit block layouts; 32-bit is linear). |
| `0x3B4090`, `0x3B41E0`, `0x3B4258` | `shp_copy_chain`, `shp_copy`, `shp_is_palette_type` | read | A chain copied, re-linked and re-aligned (an attribute block's text remade from the width); an image copied whole into a new allocation named by its long name; whether a type is a palette (`0x20`–`0x22`, `0x24`, `0x29`–`0x2A`, `0x2C`–`0x2E`, `0x30`–`0x33`, `0x38`). |

**RefPack** (`0x3B4290`–`0x3B4850`): EA's LZ compression (`10 FB`, `90 FB` with a 4-byte size; bit 0 of the first byte adds a 3- or 4-byte packed size before the unpacked size). Called by the riders' textures, the boot loader, the script files, the world's streaming and the shapes. The port already unpacks it from the data.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3B4290`, `0x3B4348` | `refpack_unpack_checked`, `refpack_unpack` | read | Unpacks when the header is `10 FB`/`90 FB` (with or without bit 0); 0 for any other. |
| `0x3B4368`, `0x3B4500` | `ea_compressed_size`, — | read | The unpacked size from the header of any of EA's compressions (`10`, `18`, `1A`, `1E`, `30`, `32`, `34`, `46` `FB` with 3 bytes; `90`, `98`, `9A`, `9E`, `B0`, `B2`, `B4`, `C6` with 4); 0 when not compressed. The second is its unreferenced thunk. |
| `0x3B4520` | `refpack_decode` | read | The decoder: the four command forms (2-byte, 3-byte, 4-byte, literal run, and the stop command with up to 3 trailing bytes); returns the unpacked size and, when asked, the packed size used. |
| `0x3B4850` | `refpack_packed_size` | read | Walks the commands without writing to measure the packed size; returns the unpacked size. |

## The block heap and the allocation wrappers (`0x251098`–`0x252D58`)

**The block heap is dead.** Up to 64 heaps by id (`0x4D1E38`), each with sentinel blocks `SB` named `%s LOW`/`%s HIGH` (or `%s LINK` for an added region), free blocks `FB` in two address-ordered lists, used blocks `OB`, block headers `MB` (`0x251098`: magic, flags, size, previous, next), an optional lock, and a dump with a CRC-16/ARC per block. Its allocator `bheap_alloc` is reached only through five wrappers (`0x252948`, `0x252990`, `0x2529E0`, `0x252A38`, `0x252A98`) that nothing calls, and its constructor through `0x2516D0` (a heap 0 named `RAM`), which nothing calls either.

**What the game uses instead** is the twin set of wrappers over the system allocator ([system.md](system.md)): `mem_alloc_aligned` (`0x252348`: `mem_alloc_array` with the alignment's power of two, less 2, in flag bits 24–27 and bit 28 set) through `0x252928`, `0x252968` (128-byte aligned: `rider_setup`, the sound banks, `0x2B0A08`), `0x2529B8`, `0x252A08`, `0x252A68`; and `mem_free_safe` (`0x251D70`, 34 callers: `mem_free_array` unless null). `0x251FC0` and `0x252080` are the block's size and a realloc under the allocator's mutex (`0x538500`).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x251098` | `bheap_block_header` | read | Writes a block header (`MB`, flags, size, previous, next); returns size + 16. |
| `0x2510B8` | `bheap_clear_all` | read | No caller: the 64 heap slots cleared. |
| `0x2510E0` | `bheap_create` | read | Only from `0x2516D0` (no caller): a heap laid out in a region (sentinels, one free block between, the heap's record after the low sentinel, the lock when asked); returns the free size. |
| `0x2519D8` | `bheap_dump` | read | No live caller: each block's type, name, address, size, flags and CRC-16/ARC (seed 0xFBEA) through a print callback, then `TOTAL FREE MEMORY`. |
| `0x251360`, `0x2513D0` | `bheap_destroy`, `bheap_free_all` | read | No callers: a heap's lock deleted and its record cleared; every used block of a heap freed (through `mem_free_safe`, so not into the heap). |
| `0x251600` | `bheap_find_by_name` | read | No caller: a block by name across the heaps (names are never kept: `0x252020` returns 0). Its range ends with `0x2516C8` (empty) and `0x2516D0` (`bheap_create(0, "RAM", …)`, no caller). |
| `0x251718` | `bheap_add_region` | read | No caller: a second region linked into a heap with `LINK` and `HIGH` sentinels. |
| `0x251930`, `0x251990`, `0x2519B8` | `bheap_debug_print`, `bheap_dump_debug`, — | read | A printf to debug channel 2 (`0x3E5918`); `bheap_dump` with it; a thunk. No callers. |
| `0x251C10`, `0x251C78` | `bheap_check_link`, `bheap_check_block` | read | The dump's checks: a link points at a valid `FB`/`SB`; a block is a valid sentinel, free block or used block (a used block with flag 0x2000 must end with `BEND`); the error code at gp−0x29C. |
| `0x251D70` | `mem_free_safe` | read | `mem_free_array` unless null; returns 1. |
| `0x251D98` | `bheap_free` | read | No caller: a block returned to its heap, merged with free neighbours. |
| `0x251FC0`, `0x252080` | `mem_block_size_locked`, `mem_realloc_locked` | read | Under the allocator's mutex: a block's size (`0x3198C0`); a resize (`0x319900`). `0x252080` sits in a function table. |
| `0x252020`, `0x252028`, `0x252328` | `mem_block_name`, `mem_block_extra`, `bheap_extra_size` | read | Always 0; a word kept past the data when flag 0x800 is set; the heap's per-block extra (`+0x30`). |
| `0x2520E0` | `bheap_resize` | read | No caller: a used block shrunk or grown into a free neighbour in place. |
| `0x252348` | `mem_alloc_aligned` | read | `(name, size, align, from_top, flags)` → `mem_alloc_array` (above); the name is dropped. |
| `0x2523D8` | `bheap_alloc` | read | Only from the dead wrappers: first fit from the bottom, or from the top (flag 0x100), or best fit (0x200), with alignment; an out-of-memory hook (gp−0x294) may retry. |
| `0x252928`, `0x252968`, `0x2529B8`, `0x252A08`, `0x252A68` | `mem_alloc_aligned_thunk`, `mem_alloc_128`, `mem_alloc_plain`, `mem_alloc_unnamed`, `mem_alloc_unnamed0` | read | The live wrappers (above). |
| `0x252948`, `0x252990`, `0x2529E0`, `0x252A38`, `0x252A98` | `bheap_alloc_thunk`, `bheap_alloc_128`, `bheap_alloc_plain`, `bheap_alloc_unnamed`, `bheap_alloc_unnamed0` | read | The same wrappers into `bheap_alloc`; no callers. `0x252A98`'s range also holds unreferenced inline copies of the free-list walks. |

## The movie player and the video texture (`0x252D58`–`0x255298`)

The player (`MoviePlayer`, 0x44 bytes): `+0x00` the end status, `+0x04` "no new frame this tick", `+0x08` paused, `+0x0C` the picture taken, `+0x10`/`+0x34` a word copied at construction, `+0x14` the parameters (0x24 bytes), `+0x38` the AV stream, `+0x3C` the video texture, `+0x40` a frame waits for the draw. The parameters' defaults (`0x252D58`): no files, `+0x1C` 0x1F, `+0x20` 1.0.

**The video texture** (0x54 bytes, vtable `0x47FBF0`; base `0x47FC30`): `+0x0C` destroy, `+0x14` set position, `+0x1C` set scale, `+0x24` **show a frame** (`0x254720`: the picture kept, each 16-pixel strip's texture updated from the picture's pixels through the renderer's `+0x18C`, then drawn), `+0x2C` draw the last again, `+0x34` **release the frame** (`0x254898`: waits until the renderer is idle, then gives the picture back to the codec). So `movie_player_tick` calls `+0x34` to release the previous picture before it decodes the next, and the upload happens in the draw.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x252D58` | `movie_params_default` | read | The parameters' defaults (above). |
| `0x252D90` | `movie_player_new` | read | The AV allocator installed (`0x253578`), the parameters defaulted, the fields cleared. From the front end, the gallery's player and the NIS video. |
| `0x252DE0` | `movie_player_delete` | read | Closed, freed on bit 0. |
| `0x252E28` | `movie_player_open_file` | read | No caller: closes, then opens a video file with default parameters. |
| `0x252E70` | `movie_player_open` | read | [loading.md](loading.md): one AV stream of 512 KB, or a video and an audio stream. |
| `0x252FC0` | `movie_player_close` | read | With a stream and a texture, waits for the renderer (`gfx_wait_idle`); a picture still held while a frame waits is released; the texture destroyed (a texture count at gp−0x274 decremented); the stream deleted; the status words cleared. |
| `0x253090`, `0x253338`, `0x253410`, `0x253368` | `movie_player_begin`, `movie_player_play`, `movie_player_tick`, `movie_player_draw` | read | [loading.md](loading.md); `movie_player_play` begins only with a stream. The tick re-read: when no frame waits and one is due, the texture's `+0x34`, then `av_stream_next_frame` with the due position; the end status taken once no picture comes. |
| `0x253220` | `movie_player_run` | read | No caller: plays a movie to its end in a loop of its own (draw, the renderer's `+0xA4`, yield, wait, take the due frame). |
| `0x2534B8`, `0x253518` | `movie_player_pause`, `movie_player_resume` | read | While playing and not ended: `av_stream_pause`/`av_stream_play` once, flag `+0x08`. From `nis_video_draw`. |
| `0x253578`, `0x2535A8`, `0x2535D0` | `av_alloc_install`, `av_alloc_cb`, `av_free_cb` | read | The AV library's allocator hooks (`0x508E30` allocate → `mem_alloc_aligned`, `0x508E34` free → `mem_free_safe`) and the flags word `0x508E38` = 0x400. |
| `0x2535F0`, `0x2548F8` | — | read | Return their argument (no callers). |
| `0x253630`, `0x253E08`, `0x254938` | `static_vectors_init`, `static_vectors_ctor`, `static_vectors_init2` | read | A translation unit's static constructor filling 56 constant vectors (`0x4D1F38`–`0x4D22B8`: 1.0, 0.5, 0 and gp−0x4DB4… constants); the `.ctors` thunk; a second unit's copy with its own table. Nothing reads either table. |
| `0x253E28` | `float_log2` | read | The exponent of an int converted to a float (a power of two's log). |
| `0x253E40` | `vidtex_new` | read | 0x54 bytes from the AV allocator, `vidtex_init`. |
| `0x253EC8`, `0x253ED8` | `vidtex_set_position`, `vidtex_set_scale` | read | `+0x40`–`+0x48`; `+0x4C`, `+0x50`. |
| `0x254290` | `vidtex_destroy` | read | Each strip's texture released through the renderer's `+0x194` and freed, the strip array freed, a held picture released, the base vtable; freed on bit 0. |
| `0x254720`, `0x254878`, `0x254898` | `vidtex_show_frame`, `vidtex_draw_last`, `vidtex_release_frame` | read | Vtable `+0x24`, `+0x2C`, `+0x34` (above). |
| `0x255110`, `0x255140` | `vidtex_base_delete`, — | read | The base's deleting destructor; an empty method. |
| `0x255148`, `0x255188` | — | read | No callers: 0x54-byte allocations from the AV allocator (unused copies of `vidtex_new`'s first half). |

## EA's sound library, host side (`0x3B4E70`–`0x3BC480`)

What [sound.md](sound.md) (*The library's voices*, *The output*, *The sequencer*) and [audio-2.md](audio-2.md) left by name. The library's globals: `0x50A45C` started, `0x50A45D` the master level, `0x50A45E` the lock depth, `0x50A466` the voice count (records of 0x8C bytes at `[0x50A4D8]`), `0x50A468` the time stamp, `[0x50A4DC]` the bank table (16-byte records), `0x509AA0` the stream table (`[0x50A32E]` = 8 slots). The default config (`0x3C07E0`) gives 48 SPU voices (`0x50A318`) and 8 each of two other kinds (`0x50A316`, `0x50A317`).

**Voice allocation and stealing** (`voice_alloc`, `0x3B9C00`, from the voice start `0x3BAC90` and `0x3C63C4`): a play asks for n records in a range of the voice table at a priority (the region's, kept at `+0x2A`). It takes free records first, the least recently freed first (the stamp `+0x2C`). When too few are free it **steals**: among the busy records whose priority is at most 100, the lowest priority below the new one's (at or below it when the config byte `0x50A324` is set; the default config leaves it 0), the oldest stamp breaking ties. With n records found they are sorted, each stolen voice stopped (`snd_voice_stop` of its handle), marked busy with the stamp and priority, and the first given the handle: a generation counter (`0x44C078`, +0x100 per play, wrapping to 0) | its index, and the list of the others; with fewer, −9 and nothing changes. A voice's release (`voice_free`, `0x3BA0A0`) stamps it; a voice of a multi-region group (`+0x26`) that carries the group's mark (`+0x27`) is held in state 2 until the group's others are gone (read again 2026-10-14: a play of several regions, `0x3BB0D8`, gives each a new group byte, `voice_new_group`, and marks the last; the stamp is the library's tick count, `0x50A468`, raised by each library tick `0x3B5140`, which the service runs before the frees, `0x3C14F8`). Ported: `ssx3-game`'s `audio::SpuVoices`, `SpuFlags::state`.

**Streams** (the sound library's `SCHl` streams: the music's parts, speech lines, a movie's audio): a stream (0x138 bytes) holds a chunked reader (its own, or the caller's: the movies'), a voice queue of blocks for a software voice, and request records (0x28 bytes: `+0x0C` the id, `+0x14` samples played, `+0x18` the total, `+0x1C` buffered, `+0x20` the lookahead in ms, `+0x24` started). Each part asked for (`sstream_queue`) becomes a request read up to its `SCEl`. The service (`sstream_service`, on the library's thread through `0x3C5B68`) reads chunks for each stream: an `SCHl` makes the next request current and parses its header; when the format (codec, rate, channels) differs from the one playing, the stream waits for the voice to drain, then restarts the voice in the new format; an `SCDl` block is queued on the voice. A request with a lookahead waits until that much is buffered (bytes × 1000 / its rate factor) or its file is read; a negative lookahead waits until set (`sstream_request_set_lookahead`). The movie's audio is queued so and started by `av_audio_start` setting it to 0. The voice's played-samples callback (`sstream_consumed`) advances the requests and ends each at its total. Codec rate factors (bytes per 256 samples): PS-ADPCM (5) 0x92, EA-XA (10) 0x88, PCM16 (8) 0x200, 4 0x33, 0x16 0x66, 0x10/0x17 8 per channel.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3B4E70` | `snd_shutdown` | read | −14 when not started; effects off (`snd_set_effect(0, 0, 0, −1, −1)`), the subsystems' shutdown hooks (`0x50A4C0`–`0x50A4D4`: banks, streams, sequencer…), the speakers' tables freed, every voice stopped, the bank hook with −1, the driver stopped (`0x3C1DB8`), the voice and bank tables freed, the memory shut, the flag cleared. From `ps2sm_shutdown`. |
| `0x3B4F90` | `snd_started` | read | `0x50A45C`. From `av_stream_init` and `av_audio_create` (no audio without it). |
| `0x3B4FA0`, `0x3B4FC0` | `snd_periodic_cb`, — | read | EA's periodic callback running the library's poll (`0x3C5C30`); an empty hook. |
| `0x3B4FC8` | `snd_driver_start` | read | From `ps2sm_init`: the empty hook at `0x50A3B0`, the periodic callback registered once (`0x3E53E0`, every tick), the thread callback `0x3BC460` (`0x3E4580`). |
| `0x3B5030` | `snd_counter_callbacks` | read | From the driver's service: when the counter `0x50A4A8` changed, every callback of the list `0x50A49C`. |
| `0x3B53B0`, `0x3B53D0`, `0x3B53F0`, `0x3B5428` | `snd_lock_default`, `snd_unlock_default`, `snd_lock`, `snd_unlock` | read | The lock through the hooks `0x44C06C`/`0x44C070` (by default `0x3C2ED0`/`0x3C2F30`) and its depth. |
| `0x3B5498` | `snd_tick_remove` | read | A callback removed from the 100 Hz tick list (`snd_tick_add`'s). |
| `0x3B5578`, `0x3B55B0` | `snd_event_add`, `snd_event_remove` | read | The event callbacks (`0x50A4B0`, count `0x50A461`), told of each region added or removed (`sound_driver_event`). |
| `0x3B5670`, `0x3B56B8` | `snd_spu_window`, `snd_spu_largest_free` | read | The SPU allocation window in 64-byte units (from at least 0x5040, to at most 2 MB, −1 for either default; −8 outside); the largest free gap and its address. |
| `0x3B56F0`, `0x3B5720`, `0x3B5790`, `0x3B57B0`, `0x3B59E8` | `snd_mem_clamp`, `snd_mem_init`, `snd_mem_shutdown`, `snd_mem_alloc`, `snd_mem_free` | read | The library's EE memory in the buffer the game gives it: first fit, 16-byte rounded, records of 8 bytes growing down from the buffer's end. |
| `0x3C4D30` | `snd_driver_latency_zero` | read | Returns 0 (`jr ra` with v0 = 0; read 2026-10-14), so the movies' clock takes no latency. |
| `0x3B5AB0` | `snd_latency_ms` | read | The driver's latency (`0x3C4D30`, always 0) when started, else 0 (`av_stream_clock_ms`). |
| `0x3B5AE8` | `snd_region_events` | read | A region's recorded events each sent to every event callback with the kind (0 added, 2 removed, 3 a stream's buffer). |
| `0x3B5BE8` | `snd_bank_add` | read | [audio-2.md](audio-2.md): a bank slot; its sample data copied to SPU memory in 4 KB DMA pieces (two parts, memory kinds 0x100 and 8); each patch's regions relocated (`snd_patch_fixup`); 7, or 8 with no sample data, −6 without room. Installs `snd_bank_remove` as the bank hook. |
| `0x3B5E50` | `snd_bank_remove` | read | A bank (or all for −1): −8 unless loaded and idle; every voice playing from it stopped, each region's removal event, its SPU memory freed. |
| `0x3B6028`, `0x3B6078`, `0x3B6098` | `snd_bank_check`, `snd_bank_header_size`, `snd_bank_move` | read | 0, −8 not loaded, −18 busy; the header's size (`+8`); the header copied elsewhere and the slot pointed there. |
| `0x3B6120` | `snd_bank_playing` | read | 1 while a voice from the bank still sounds. From the world's banks (`0x2B253C`…). |
| `0x3B61C0` | `snd_bank_stream_header` | read | A bank slot's stream header parsed into the caller's records (`0x3BB370`), per-channel buffers freed. PATH's bank streams. |
| `0x3B62D8` | `snd_patch_fixup` | read | A patch's regions in a memory kind relocated (`0x3C39F8`) and announced. |
| `0x3B6370` | `snd_play` | read | `(bank, slot, request)`: −8 unless loaded and the slot exists, else `0x3BB0D8` on the patch. |
| `0x3B6408`, `0x3B6498` | `sstream_voice_start`, `sstream_rate_factor` | read | The stream's voice made from its format (`0x3C62B0`), a per-channel setting applied when given (`0x3B8818`), state 1; the bytes per 256 samples (above). |
| `0x3B6528`, `0x3B6588`, `0x3B6F60` | `sstream_close_all`, `sstream_get`, `sstream_count` | read | The shutdown hook; a stream by index; the streams open. |
| `0x3B65C0`, `0x3B6628`, `0x3B6660` | `sstream_request_done`, —, `sstream_consumed` | read | A request back to the free list; the voice queue's release callback (a block's chunk back to the reader; not a Ghidra function); the played callback (above, giving up after 200 passes). |
| `0x3B6720`, `0x3B69F8`, `0x3B6BD0` | `sstream_on_header`, `sstream_on_data`, `sstream_on_chunk` | read | `SCHl`, `SCDl` (sample count and channel offsets, byte-swapped for big-endian headers; a first block flagged), and the dispatch (other chunks given back). |
| `0x3B6C48`, `0x3B6D28` | `sstream_prebuffering`, `sstream_service` | read | The lookahead test and the service (above). |
| `0x3B6FA0`, `0x3B7368`, `0x3B7988` | `sstream_open`, —, `sstream_open_on_reader` | read | `(options, n, queue size, buffer, size, reader, own)`: a free slot (−9 none), its records, voice queue and reader, the play options (24 bytes at `+0xEC`); the first installs the service. With its own reader the low-water mark is a third of it. The thunk; the movies' form with their reader. |
| `0x3B7238`, `0x3B7428`, `0x3B7938`, `0x3B7960` | `sstream_queue`, —, `sstream_queue_part`, `sstream_queue_memory` | read | A part asked of the reader (by file, from memory, or already given), a request with its id and lookahead; −8, −13, −1 on failures. |
| `0x3B7388`, `0x3B7448` | `sstream_close`, `sstream_stop` | read | Stopped and freed (the last removes the service); stopped: the voice reset, the reader flushed, the buffers and requests released, the formats cleared. |
| `0x3B75C0`, `0x3B7618`, `0x3B7650` | `sstream_request_get`, `sstream_mem_size`, `sstream_buffer_size` | read | A request by id; the memory for n requests and a queue; that plus a reader of n + 2 chunks (`stream_open_struct`'s `0x3B7650(8, 300)`). |
| `0x3B7698`, `0x3B7790` | `sstream_status`, `sstream_request_status` | read | The requests, the current id and the ms buffered; a request's state (3 gone, 0 waiting, 1 queued, 2 playing), ms played, left and buffered. |
| `0x3B78D0` | `sstream_request_set_lookahead` | read | A request's lookahead (`+0x20`); 0 lets it play. |
| `0x3B79C0`, `0x3B7A00`, `0x3B7A68`, `0x3B7AB0`, `0x3B7B08`, `0x3B7B60`, `0x3B7BA0`, `0x3B7C30`, `0x3B7C70` | `sstream_set_level`, `sstream_fade`, `sstream_level`, `sstream_set_azimuth`, `sstream_set_pitch`, `sstream_set_volume`, `sstream_set_send`, `sstream_set_rate_factor`, `sstream_set_low_water` | read | The stream's voice controls, each also kept in the play options so a restart keeps it: level (`0x3B8140`), a fade over ms / 10 ticks to a level (`0x3B8080`), the level now (else the kept one), azimuth and elevation, pitch (held to 0x4000), the volume byte, an effect send, `+0x6A`, the reader's low water. |
| `0x3B7CB0` | `snd_set_master` | read | The master level; every busy voice's factor and channels remade. |
| `0x3B7D68`, `0x3B7DE0`, `0x3B7E08`, `0x3B7EF0`, `0x3B8030` | `snd_effect_bus`, `snd_effect_kinds`, `snd_set_effect`, `snd_set_effect_level`, `snd_spu_effect_depth` | read | The effect (reverb) buses per memory kind (software 4, SPU 8, 0x100); setting a bus's type and parameters, its level (SPU depth = level / 127 both sides) and every voice's send. The game only turns them off (`ps2sm_shutdown`); `0x3C5960` is the library's own. |
| `0x3B8210`, `0x3B8250`, `0x3B82E0`, `0x3B8388`, `0x3B8418` | `voice_level`, `voice_set_volume`, `voice_set_pitch`, `voice_set_rate_factor`, `voice_set_send` | read | Per voice of a handle: the level's whole part (`+0x3A`); the volume byte `+0x5F`; the pitch `+0x88` (it stops at the first voice already at that pitch); `+0x6A` (software voices, `0x3C8690`); send i (`+0x61` + i, its level = the two bytes × the bus level >> 6, `0x3BA290`). |
| `0x3B8588`, `0x3B8608`, `0x3B8628` | `snd_stop_all`, `voice_has_ended`, `voice_time_left` | read | Every voice stopped; a handle with no voice; the most time left of a handle's voices in 10 ms (samples left × 100 / rate, over the pitch and `+0x6A` in 4.12; "for ever" at a pitch below 0x11; −7 on an error). |
| `0x3B8818`, `0x3B8880` | `voice_set_channel_param`, `voice_set_channel_param2` | read | A setting for each software channel (`0x3C4BB8`, `0x3C4C78`); the second has no caller. |
| `0x3B93D0`, `0x3B9410`, `0x3B9850`, `0x3B9918` | `seq_shutdown`, `seq_stop_all`, `seq_pause`, `seq_resume` | read | The sequencer's tick removed; all 16 stopped; a playing sequence (state 3) to 5 with its notes' voices stopped, and back (from `0x2AC840`, `0x2AC890`, the MIDI player's pause). Ported (`seq::Sequencer::pause`, `resume`, 2026-10-12): the sequencer's ticks run on through the pause, the paused sequence skipped; `voice_record_resume` sends the pitch 0x1000 before `seq_resume`, so `seq_set_pitch` (`0x3B96B8`, state 3 only) refuses it and the sequence plays on at the pause's pitch 0 until something sends another. |
| `0x3B9BC8`, `0x3B9C00`, `0x3BA0A0`, `0x3BA550`, `0x3BAC18`, `0x3BA290` | `voice_alloc_taken`, `voice_alloc`, `voice_free`, `voice_next_of`, `voice_new_group`, `voice_send_level` | read | Allocation and stealing (above); the walk over a handle's voices; a new group byte not in use; a send's level. |
| `0x3BC080`, `0x3BC460` | `snd_speakers_free`, `snd_thread_cb` | read | The speakers' tables freed; the thread callback (`0x3C5958`). |
| `0x3BC480` | `dts_install` | read | From the game's set-up (`0x2A8B74`): the encoder's three hooks at `0x50C240` (`0x3BE7F0` its work size, `0x3BE880` its set-up, `0x3BEC40` a frame). |

**The EE's software mixer** (read 2026-10-14, from the service's pass): `eemix_render` (`0x3C84B8(outputs, samples)`) mixes a pass in blocks of at most 512 samples (`eemix_block`), each output pointer (one per channel, `[0x515545]` of them) moved on by `[0x51554C]` after each. `eemix_block` (`0x3C8120`): the effect sends (`[0x51554F]`, one) and each channel's float buffer (`0x515610` + 4k, from `0x5155F8`) cleared; then each of the `[0x515544]` voices (0x60 bytes at `[0x51571C]`) in state 2: a voice just started (byte 1) first gives 16 samples through `eemix_voice_first16` (`0x3C7600`: its source's first 16, each channel's gain ramped from the last to the new over them when it changed, `0x3C7378`, else added at the gain by `[0x515720]`), then the rest of the block is asked of its **source object** (`+0x40`, its first method with the count and the scratch buffers `[0x5155F0]`, `[0x5155F4]`): negative ends the voice (`0x3C7F80`), else the samples given are added into each channel with a gain (`+0x1C` + 4k) not 0 and into the effect send (`+0x38`), its last sample kept (`+0x3C`). Then the block hook (`[0x515550]`), and each channel's output object (`+0x34` of its record, through an effect `+0x4C` when set) writes the block into the output. So the stream's rate conversion to the mix's 36 kHz is the source object's, not read: which objects the streams' voices get, and their resampling, are what remain. A stream's voice is made by `sstream_voice_make` (`0x3C62B0`, renamed; from `sstream_voice_start`): the library's voices for its channels (`voice_alloc` at priority 0x65), each voice record filled from the format and the stream's settings (its level sent, `voice_send_level`), then bound to the stream by `0x3CDD00` (read): unless the record's flags say otherwise, each channel's software voice (the library's index less the SPU's counts) made by `eemix_voice_make` (`0x3C7CA8`, renamed): its source chain at `+0x40` (`0x3C8A98` appends) is a decoder by the codec (8, 10, 4, 0x16, 0x10, 0x17 → constructors at `0x515558` + 12 × codec + 4 × mode, sizes at `0x5155A0`; not read) and, given the stream's buffer, a 0x1828-byte stage (`0x3CADD0`: process `0x3CACF8` → `0x3CAB20`, blocks through `0x3CA678` with a factor 1.0 at `+0x24`; its meaning not settled); the voice's channel gains and settings after. The resampling to 36 kHz is in these (not read).

**The DTS encoder** (`0x3BC4B8`
–`0x3BFF30`, identified): the driver's start (`0x3C16D0`) calls the first two hooks only on the surround path (config `+0x49` bit 1), in mode 2 for five speakers and 1 otherwise; the speaker option's names in the executable include `kT_20SpeakerDTS` and `DTS 4.0`/`DTS 5.1`. It works on frames of 224, 352 or 480 (`0xE0`, `0x160`, `0x1E0`) with coefficient tables at `0x44C580`–`0x44D100`, moves them through the scratchpad by DMA (`0x3BC4B8`), and packs a bitstream in byte-swapped 16-bit words (`0x3BC638`). Only the game's sound mode 3 uses it, and the port has no such output.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3BC4B8`, `0x3BC578`, `0x3BC638`, `0x3BC6F0`, `0x3BCBC8`, `0x3BCD70`, `0x3BD108`, `0x3BD510`, `0x3BD958`, `0x3BE230`, `0x3BE7F0`, `0x3BE880`, `0x3BEC40`, `0x3BEF30`, `0x3BEF90`, `0x3BF010`, `0x3BF0F0`, `0x3BF200`, `0x3BF350`, `0x3BF420`, `0x3BF4B0`, `0x3BF610`, `0x3BF6E0`, `0x3BF7A0`, `0x3BF8B0`, `0x3BF9D0`, `0x3BFAF0`, `0x3BFCF0`, `0x3BFF30` | `spr_dma_to`, `dts_*` | library | The encoder (above): `0x3BC4B8` a DMA to the scratchpad (waiting on bit 0x10000); `0x3BC638` the bit packer; `0x3BEC40` a frame (the channels analysed by `0x3BCD70` and its fifteen VU0 helpers `0x3BEF30`–`0x3BFCF0`, quantised by `0x3BD108` or `0x3BD958` by mode, packed by `0x3BD510` or `0x3BE230`). |

## PATH's tail and the speech library (`0x3D0668`–`0x3DA998`)

Every PATH function here is API that the game never calls, apart from the stream helpers PATH's own code uses. Most look "taken by a pointer" only because the exception tables (`.eh_frame` at `0x44EA20`…) list them. PATH's instances are the four records of 0x928 bytes at `0x517010` (`+0x30` the type word: bits 24–27 and 28–31 the instance bits a handle names, `+0x34` used); a handle's bits 0–23 pick stream slots (`+0x58`, 24 of them).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3D0668` | `path_event_add_action` | read | A 16-byte action appended to an event (the count in bits 16–21 of `+0x0C`). |
| `0x3D07C8` | — | read | Not a Ghidra function, no caller: sets bit 26 of `+0x18` when the second argument lies at or past the first + 0x10. |
| `0x3D07F0` | `path_stream_state_by_handle` | read | `path_stream_state` of the handle's stream. |
| `0x3D0A20` | `path_post_event_all` | read | No caller: a made-up event (one action of type 4 with the value) copied to every instance the handle names. |
| `0x3D0FC0`, `0x3D1490`, `0x3D15D8` | `path_stop_all`, `path_remove_all_events`, `path_count_events` | read | No callers: every stream of the named instances stopped; their 16 events removed; the first named instance's pending events counted (−18 when PATH is off or locked). |
| `0x3D1158` | `path_fatal` | read | Locks PATH (−1) and exits (`0x410F00(0)`). |
| `0x3D11A8`, `0x3D11E0`, `0x3D1218`, `0x3D1238`, `0x3D2B60` | `path_debug_print`, — | read | Empty (the debug print and stubs). |
| `0x3D1220`, `0x3D1230`, `0x3D2AF0`, `0x3D2B10`, `0x3D2B30` | — | read | The word at `0x44F03C`; the identity; thunks to `0x3D1218`, `0x3D1220`, `path_stream_close`. |
| `0x3D1C88` | — | read | Not a Ghidra function, no caller: whether one of the current instance's events matching an event's id byte has an action of a type with bit 26 set. |
| `0x3D25B8` | `path_stream_close` | read | The first stream the handle names closed (`pathx_stream_close`); an instance left with none loses its map and the instances are re-sorted (`path_sort_instances`); with none left anywhere PATH's platform shuts. From the song's end (`0x2B1CA0`). |
| `0x3D2770` | `path_stream_segment_time` | read | No caller: meant to give the longest segment's time × a factor, but it uses the last segment's (the maximum it keeps is unused). |
| `0x3D2B68` | `path_set_mem_hooks` | read | No caller: the allocate and free hooks `0x44F024`, `0x44F028`. |
| `0x3D2B80`, `0x3D2BA8` | `path_stream_voice`, `path_stream_mem_size` | read | A stream's driver slot (`+0x54`, −8 without one); a stream's memory (`pathx_stream_mem_size` + 0x110 + 16 n, 16-aligned, + 16). |
| `0x3D2BF8`, `0x3D2C90`, `0x3D2D38` | `path_stream_set_28`, `path_stream_bank_remove`, `path_set_callbacks` | read | `pathx_stream_set_28` on a stream (no caller); a bank removed from a stream (`pathx_bank_remove`, from `0x3D2A80`); the named instances' two callback words (no caller). |
| `0x3D2DF8` | `path_author` | read | The author string (`0x44E948`). |
| `0x3D43E8`, `0x3D4520` | — | read | Not Ghidra functions, no callers: a map node's last record by index (0 out of range); the record of a 4-byte table nearest a value in both its first bytes (its u16 at `+2`). |
| `0x3D4450` | `path_beat_info_get` | read | No caller: `path_beat_info`'s two fields (0 and −1 on failure). |
| `0x3D45A0`, `0x3D4790`, `0x3D4DE0`, `0x3D4E80`, `0x3D4F08` | `path_stream_bank`, `path_sort_instances`, `path_stream_by_handle`, `path_stream_count`, `path_find_handle` | read | A stream's bank from the instance's list (`+0x924`); the four instances sorted by type word; the stream a handle names; the streams in the named instances; a handle for (instance, slot) of type 0x2 or 0x1 whose stream answers (no caller). |
| `0x3D5810`, `0x3D5A38`, `0x3D5F48`, `0x3D5F98` | `path_channel_ramp_tick`, `path_fx_ramp_tick`, `path_channel_ramp_start`, `path_fx_ramp_start` | read | Actions 11 and 16 (*PATH*, *Actions*), unused by the disc's maps: a ramp from the level now to a target over the instance's time (`+0x1C`, or `+0x24`) on its curve (`+0x20`, `+0x28` & 0x7F: 1 linear, 2 quadratic, 3 (1/t)/25, 0 none but the end), the level = the lower end + the gap × the curve, the target set at t ≥ 1 and the ramp cleared. The channel ramp only ever sets channel 0. |
| `0x3D51E8`, `0x3D5E68`, `0x3D54B8`, `0x3D5350`, `0x3D5EB0`, `0x3D5C58`, `0x3D5D38` | `path_fade_streams`, `path_stream_fade`, `path_fade_watch`, `path_set_channel_targets`, `path_stream_channel_target`, `path_set_word_14`, `path_set_word_18` | read | No callers: a driver fade of the named streams to a level × the stream's level / 100; its watcher (at a target of 0 the stream stops); channel targets; the instances' `+0x14`, `+0x18`. |
| `0x3D6710`, `0x3D6AD0`, `0x3D6B88` | `sed_reseed_headers`, `sed_header_mark_slice`, `sed_header_clear_marks` | read | No caller: a new seed for every play-once header, its marks cleared and the seed's slice of lines marked again (the slice = seed mod the header's slice count, lines i·n/k to (i+1)·n/k). |
| `0x3D67A8`, `0x3D67B0`, `0x3D67F0` | `sed_header_table_size`, `sed_set_header_table`, `sed_remove_header` | read | The table's size; its memory and count (cleared); a header's slot cleared (from `0x2AF640`). |
| `0x3D89A8` | `sed_combo_flags_ok` | read | For `sed_search_combos`: each part's line's flag columns (−1 test, −2 set) checked against the flag words its earlier parts set; 1 when every part agrees. Unused by the disc's speech. |
| `0x3DA460` | `sed_resolution_length` | read | No caller: a resolution's total line size × 100 / the rate. |

## Corrections

- loading.md, *Movies* (the tick): "the frame taken (`+0x0C`) is uploaded to the video texture (its vtable's `+0x34`)". `+0x34` (`vidtex_release_frame`) waits for the renderer and gives the shown picture back to the codec; the upload is the draw's `+0x24` (`vidtex_show_frame`). The next frame is taken with the due position, not one frame on (*Movies*, above).
- loading.md and movie.md: the video chunks the codec takes are `MPCh` and `MPCd` (`av_is_video_tag`); "any tag starting `M`" is the reader's filter.
- loading.md, `0x3B0110`: "the method not followed": the codec's `+0x2C` returns the sequence extension's frame rate (`0x508F08`).
- network.md, *The block heap*: the block heap isn't used at all; `0x252968` and its siblings go to the system allocator (`mem_alloc_array`), and `0x2523D8` is reached only through uncalled wrappers.
- audio-2.md, `0x2A9F10` `stream_drop_current` → `0x3B78D0`: that sets the current request's lookahead (`sstream_request_set_lookahead`); with 0 the request plays without waiting for its buffer. It doesn't drop it.
- sound.md, `0x3D2DF8` etc.: most of the skimmed PATH rows are API nothing calls; "taken by a pointer" there is the exception table.
- README.md, areas: `0x3B2078`–`0x3B4258` is the shape library and `0x3B4290`–`0x3B4850` RefPack, not movies or sound; `0x3BC4B8`–`0x3BFF30` is the DTS encoder.

## For the port

- **Dropping late frames**: ported (2026-10-12, `ssx3-game`'s `movie.rs`, `Movie::tick`): after a frame is shown the next is decoded up to frame ⌊(clock + lead) × rate / 1000⌋, those passed dropped, as `rcmp_decode_to` does.
- **Voice stealing** (`voice_alloc`) is ported (`ssx3_audio::snd::voice_alloc`, `audio::SpuVoices`, 2026-10-12): with all 48 SPU voices busy, a new sound takes the lowest-priority older voice below its own priority (regions' priorities above 100 can't be taken), or doesn't play. Whether a race ever runs out of voices is open; a trace of the voice table (`[0x50A4D8]`, `+0x69` busy) in a busy race would say.
- **A stream's prebuffer**: a request waits for its lookahead (`sstream_prebuffering`) before its blocks reach the voice, so a speech line or a music part starts that much after it is asked for. `ssx3_audio::path` models PATH's own lookahead (when it queues); whether `ssx3-game`'s playing adds the library's wait isn't checked here.
- **A format change on a stream** waits for the voice to drain, then restarts it: `sstream_service` (`0x3B6D28`) looks at a stream in state 2 each pass and, once the voice has nothing queued (`0x3C67E8` not above 0), takes the new format (`+0x84`… into `+0x1C`…), clears `+0x9C`, resets the voice (`0x3C6838`) and starts it again (`sstream_voice_start`), then reads on in the same pass (up to 8 chunks, or as many as the voice has room for in state 1). Ported for the speech's deck (`speech.rs`, `Deck::render`: a line in another rate or channel count silent until the next pass on the voices' clock, 2026-10-12); and for the music's main stream (`race_music.rs`, `Deck::render`, 2026-10-12: its first part after a stop or a new song waits for a pass too, the format then cleared).
- `voice_set_pitch` stops at the first voice of a handle already at the asked pitch, so a multi-region sound whose first region's pitch is already set leaves the others at their old pitch. Which of the game's pitch changes reach multi-region sounds isn't traced.
- Nothing else here changes what the port shows or plays: the shape library, RefPack and the MPEG-2 headers are done from the data; the block heap is unused; the DTS output and the reverb buses are off in the stereo modes the port has.

## Left

- `dxt_color_block` (`0x3B29C8`) is partly read (its MMI arithmetic); no image on the disc needs it.
- The DTS encoder's 29 functions are identified, not read; they matter only for the DTS speaker modes.
- Not followed: the library's thread internals named here only by use (`0x3C4D30`, `0x3C62B0`, `0x3C6608`, `0x3C8690`, `0x3C8978`), the renderer's `+0xA4`, `+0x18C`, `+0x194`.
