# The engine, second pass: system, splines' range, collision, models, input, the riding stragglers

The functions that [system.md](system.md), [world.md](world.md), [anim.md](anim.md), [rider.md](rider.md), [race.md](race.md), [crash.md](crash.md), [ai.md](ai.md) and [scripts.md](scripts.md) left skimmed in six areas of the code map (round of 2026-10-12): 318 functions, read in address order by disassembly (a capstone listing with the gp words and `lui` pairs resolved) and, for the longer ones, Ghidra's decompile checked against it. Callers come from `code-calls`, constants from `elf-words`. Sony's and the C library's code is identified, not read (PLAN.md §2); MD5 and Doug Lea's malloc are libraries too (status `library`). Names below are ours; the `FUN_` ones were renamed in Ghidra to them.

Two findings matter for the port's traces: `math_atan` is a polynomial (an error of up to 1.3 × 10⁻⁵ rad against the true atan) used by 25 riding functions, and the slerp `0x31B778` differs from glam's. See *For the port*.

## System (`0x317030`–`0x31BE18`)

### The platform's jobs, the platform object (`PS2ExecutionMan`, vtable `0x48D4D8`)

The game manager (gp+0x2AF4) holds the platform at `+0x08`. The platform object (0x142C0 bytes, built by `0x31AA48` after `system_init`; base vtable `0x48D5A0`) holds a job callback and its argument (`+0x00`, `+0x04`), its vtable at `+0x08`, semaphores `+0x0C` (the job's), `+0x18` (the frame's), the main thread's id `+0x10`, a frame-wait flag `+0x1C`, the quit flag `+0x20`, the timer thread `+0x4030`, its semaphore `+0x4034` and gate `+0x4038` ([main.md](main.md)), and the loader thread `+0x14040`, its semaphore `+0x14044` and the mode it is to load `+0x14048`. Vtable words: `+0x0C` destroy `0x3205A0`, `+0x14` `exec_start`, `+0x1C` `exec_stop`, `+0x24` `0x31A520`, `+0x2C` `exec_signal_frame`, `+0x34` `0x3205D0`, `+0x3C` `exec_nop`, `+0x44` `exec_tick_rate`, `+0x4C` `exec_load_mode`, `+0x54` `exec_mode_loaded`, `+0x5C` `0x31A4A0`, `+0x64` `0x31A4E0`, `+0x6C` `exec_job_begin`, `+0x74` `exec_job_park`.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x317030` | `game_job_start` | read | (manager, callback, argument): `exec_job_start` on the manager's platform. No direct caller (taken by the code that sets a job). |
| `0x317050` | `game_job_run` | read | `exec_job_run(platform, 1)`; from `game_run` and nine sites of `main_loop`. |
| `0x317128` | `game_platform_destroy` | read | The platform's `+0x1C` (stop), then, when there is one, its deleting destructor (`+0x0C`, flags 3). |
| `0x317180` | `exec_base_init` | read | Callback and argument 0, the base vtable `0x48D5A0` at `+0x08`. |
| `0x3171A0` | `exec_job_start` | read | Stores the callback and argument, then the platform's `+0x6C`. |
| `0x3171D0` | `exec_job_run` | read | (platform, park): calls the callback with its argument if one is set; then with `park` non-zero the platform's `+0x74`. |
| `0x317248` | `game_platform` | read | The manager's (gp+0x2AF4) platform `+0x08`. |
| `0x31A3F8` | `exec_stop` | read | `+0x1C`: removes the timer callback `exec_timer_signal` (`0x3E46A0`), sets the quit flag `+0x20`, signals the loader's and the timer's semaphores, yields twice, terminates and deletes the timer and loader threads, deletes the four semaphores (`+0x4034`, `+0x14044`, `+0x18`, `+0x0C`). |
| `0x31A590` | `exec_signal_frame` | read | `+0x2C` (the end of each `game_timer_tick`): when `+0x1C` is set, signals the frame semaphore `+0x18`. |
| `0x31A5B8` | `exec_wait_job` | read | Waits on the job semaphore `+0x0C`. |
| `0x31A5D8` | `exec_job_park` | read | `+0x74`: signals `+0x0C`, then yields for ever (a thread that ran a job parks here). |
| `0x31A5F8` | `exec_job_begin` | read | `+0x6C`: sets the timer gate `+0x4038` (the timer stops signalling); from any thread but the loader, a kernel thread call (`0x423910`) on the loader thread; on the main thread runs the job at once (`exec_job_run(this, 0)`), from another thread signals the frame (`+0x2C`) and waits for the job (`exec_wait_job`). |
| `0x31A688`, `0x31A690` | `exec_nop`, `exec_tick_rate` | read | `+0x3C` does nothing; `+0x44` returns 60. |
| `0x31A728` | `exec_loader_thread` | read | The loader thread: waits on `+0x14044`; with the quit flag clear calls the pending mode's vtable `+0x10` (its load) and clears `+0x14048`, again; with it set wakes the main thread (`0x4238D0` on `+0x10`), yields and returns. |
| `0x31A7A0`, `0x31A7C8` | `exec_load_mode`, `exec_mode_loaded` | read | `+0x4C`: the mode into `+0x14048`, the loader signalled; `+0x54`: whether `+0x14048` is empty. |
| `0x31A7E0`, `0x31A7E8` | `tray_flag_clear`, `tray_watch` | read | Clears gp+0xDF8; the disc-tray watch (registered by `system_init` through `0x3E53E0`): the first call asks the CD tray state (`0x402208(2)`) and clears gp+0xDFC; when both bits 1–2 of `0x519640` are set it asks again, sets gp+0xDF8 when the tray reports opened, clears those bits and calls `0x3E38C8`. Returns 0. |
| `0x31AAD0` | `exec_boot_elf` | read | From `net_boot_ntgui`: the manager's `+0x5C` object's `+0x10`, IOP resets (`0x402040(2)`, `0x401308(0)`, `0x401308(5)`, `0x425BB8`), then `LoadExecPS2` (`0x42C2A0`) with the caller's file and arguments. |
| `0x3205A0`, `0x3205D0` | `exec_delete`, `exec_thread_id` | read | The platform's deleting destructor (base vtable back, free on bit 0); `+0x34`: the current thread's id (`0x423890`). |

### System start-up, the IOP, power-off

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x31A878` | `system_init` | read | Reboots the IOP (`iop_reboot` with gp+0xDBC), loads `SIO2MAN`, `PADMAN`, `LIBSD`, `SNDDRV`, `MCMAN`, `MCSERV` (`iop_load_module`, each retried); library set-up (`0x409530`, `0x3FF098(0)`); reads the console clock (`0x402110`) and seeds `rand_clock` with its first word xor its second shifted left 3; `0x3E4C00`; the heap: a 0x400-byte `malloc`/`free` probe gives the end of the C heap, rounded up to 64 plus 0x800, to the end of memory (`0x423980`) for `heap_init`; `0x3E6278(2)`; `timer_install(60)`; the file system (`0x3DE478`/`0x3DE508` with a block {0x24, `0x252968`, `0x251D70`, 2}); `0x3DC728(0x30, 500, 0x20)`; `0x3DEFD8(16, 0)`; `0x3E54B0(0x3E3B50)`; registers `tray_watch` (`0x3E53E0`); the device `cd:` (`0x3DD9C8`). |
| `0x319338` | `iop_reboot` | read | `0x426008(0)`, `0x42A718`, `iop_reboot_dnas`, `0x401308(0)`, `0x402040(2)`, `0x427928`. |
| `0x319388`, `0x3193B8` | `iop_modules_folder`, `iop_module_path` | read | `"%sDATA\MODULES\"` with `cdrom0:\`; a module's path: a name holding `:` is used as it is, else folder + name + `;1`. |
| `0x319440` | `iop_load_module` | read | (base, name, retry, args size, args): loads the IRX (`0x42B668`); on failure retries for ever when `retry` is set, else only while the error is −204 (busy). 20 callers. |
| `0x3194B8` | `iop_module_call` | read | Two IOP-library calls on a module name (`0x42B038(name, 0, 0, &result)`, `0x42B240(name)`); no callers. |
| `0x3194F8` | `iop_load_msifrpc` | read | `MSIFRPC.IRX` (from the online set-up `0x228F28`). |
| `0x319528` | `lib_call_40ade8` | read | A wrapper of library call `0x40ADE8`; no callers. |
| `0x319548` | `iop_reboot_dnas` | read | Reboots the IOP with `DNAS271.IMG` from the modules' folder (`0x42BB68` until accepted, `0x42BB30` until done), then re-initialises the RPC. |
| `0x319658`, `0x3195C8`, `0x319638` | `poweroff_install`, `poweroff_thread`, `poweroff_handler` | read | With the `dev9` module present: a semaphore (gp+0x2AE4) and a thread (gp+0x2B00; stack `0x538510`, 0x2000 bytes, priority 1, `"HWFLAG"` the gp's own string) that waits on it, then sends `dev9x:` its shut-down (`devctl` 0x4402, retried) and polls the CD until idle, for ever; the power-off callback (`0x400948`) signals the semaphore. |
| `0x31A1B8` | `main_thread_priority` | read | A kernel thread call (`0x423830`) on gp+0xDF4's thread with 0x65 (from `0x228318`). |
| `0x1001C8`, `0x1001D0` | `crt_exit`, `crt_exit_thread` | read | `exit(0)` (`0x42C2E8`); kernel syscall 0x23 (ExitThread), handed by `entry` as the main thread's exit. |
| `0x1001D8`, `0x100218` | `crt_register_frames`, `crt_deregister_frames` | read | The exception frames at `0x43CA00` registered (`0x414318`, object `0x4A5748`) and deregistered (`0x414370`). |

### The heap's helpers and the pools

The heap (`heap_init`) is dlmalloc on an arena object at `0x4FEC50` (`+0` the malloc state, 0x378 bytes at the aligned base; `+4`/`+8` the break's start and top; `+0xC` the room left) under the mutex `0x538500`. The seven pools ([system.md](system.md)): 8, 16, 32, 64, 128, 256 and 512-byte blocks in regions of 0x800, 0x2000, 0x6000, 0x32000, 0x25800, 0x20000 and 0x20000 bytes (256, 512, 768, 3,200, 1,200, 512 and 256 blocks; bases gp+0x2AF0, +0x2AE0, +0x2AEC, +0x2AFC, +0x2B04, +0x2AF8, +0x2AE8), each a free list whose head sits just past the region.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x317C08` | `heap_lock_sync` | read | Takes and drops the heap mutex. No callers. |
| `0x317C40` | `heap_pool_counts` | read | `mem_pool_counts`. No callers. |
| `0x319758` | `heap_init` | read | (base, size): the mutex (`0x3E5280`), gp+0xDE4 the base, gp+0xDE8 the size, the dlmalloc arena (`dl_create`), gp+0xDE0 = 1, `mem_pools_init`. |
| `0x3196F8` | `heap_free_bytes` | read | Under the mutex: the heap's size less dlmalloc's in-use total (`dl_mallinfo`). No callers. |
| `0x3198C0` | `mem_block_size_locked` | read | A block's size: its pool's block size, else dlmalloc's usable size. |
| `0x319900` | `mem_resize` | read | `"resizeBlock"`: a new block of the size asked, the old one's bytes copied (the smaller of the two sizes), the old one freed. From the network (`0x252080`), `gl_realloc`, `istr_realloc`. |
| `0x3199F0` | `mem_pool_counts` | read | `mem_pool_counts_unlocked` under the mutex. |
| `0x319A38`, `0x319A40` | `mem_stub`, `mem_stub_zero` | read | Empty; returns 0. |
| `0x319C90` | `mem_pool_free` | read | A block back to the pool whose region holds it (by address range, smallest pool first). |
| `0x319DB0` | `mem_in_pool` | read | Whether an address is in any pool's region. |
| `0x319E58` | `mem_pool_block_size` | read | The block size of the pool holding an address (8 … 512), else 0. |
| `0x319F28` | `mem_pool_counts_unlocked` | read | With gp+0xDF0 set, the seven pools' count functions, which are empty stubs: does nothing. |
| `0x31FBB0`, `0x31FBE8`, `0x31FC20`, `0x31FC58`, `0x31FCA0`, `0x31FCE8`, `0x31FD38` | `pool_init_8` … `pool_init_512` | read | Chain a region's blocks into its free list (the head past the region, the last block's link 0). |
| `0x31FD88`, `0x31FDC0`, `0x31FDF8`, `0x31FE30`, `0x31FE80`, `0x31FED0`, `0x31FF10` | `pool_take_8` … `pool_take_512` | read | The head block, or when the list is empty `mem_pool_alloc(size + 4)`: the next pool up (from 512, dlmalloc). |
| `0x31FF50`, `0x31FF60`, `0x31FF70`, `0x31FF80`, `0x31FF98`, `0x31FFB0`, `0x31FFC8` | `pool_give_8` … `pool_give_512` | read | A block pushed back at the head. |
| `0x31FFE0`, `0x31FFE8`, `0x31FFF0`, `0x31FFF8`, `0x320000`, `0x320008`, `0x320010` | — | read | The pools' count functions: empty. |

### Files, the string class

`cString` is a reference-counted string with MFC `CString`'s interface: the object is one pointer to the characters; before them `−0xC` the count (−1: locked, never shared), `−8` the length, `−4` the room; the empty string is the shared `0x48D644` (gp+0xDB8); new data `"cStringData"`, 13 + n bytes. The C library calls: `0x416400` strlen, `0x415C4C` memcpy, `0x415CFC` memmove, `0x415E00` memset, `0x415FF4` strchr, `0x41A8B0` strrchr, `0x41A900` strspn, `0x41A6F8` strcspn, `0x4182B8` vsprintf, `0x417418` sprintf; the ctype table `0x4995F1` (bit 1 upper, 2 lower, 8 space).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x317C60`, `0x317C88`, `0x317CC0` | `file_exists`, `file_size`, `file_size_raw` | read | The file system's query `0x3DE020(name, 1, &size)`: whether it found the file; the size or 0 when not found; the size as the query left it. |
| `0x317CE8`, `0x317CF0` | `file_stub`, `file_stub_call` | read | Empty; a call of it. |
| `0x3173B8`, `0x317418`, `0x317438`, `0x3174C0` | `md5_string_8`, `md5_string_u64`, `md5_string_16`, `md5_string_16_ret` | read | A string's MD5 (`md5_init`/`update`/`final` over its strlen): its first 8 bytes into a buffer, or returned in a register; all 16 into a buffer and a returned copy. No callers. |
| `0x317D10` | `cstr_copy` | read | Shares the other's data (count + 1), or copies it when that is locked. |
| `0x317D68`, `0x317DE0`, `0x317E48`, `0x317EB0` | `cstr_alloc`, `cstr_release`, `cstr_unshare`, `cstr_reserve` | read | Fresh data for n characters (0: the empty string); drop a reference (the data freed at 0); copy before writing when shared; fresh data when shared or too small. |
| `0x317F10`, `0x317F88` | `cstr_alloc_copy`, `cstr_destroy` | read | n characters from an offset into another string; the destructor (release; free on bit 0). 161 callers. |
| `0x318000`, `0x318078`, `0x318100`, `0x318170`, `0x318210` | `cstr_from_cstr`, `cstr_from_cstr_n`, `cstr_assign_n`, `cstr_assign`, `cstr_assign_cstr` | read | Construct from a C string (all, or at most n); assign n characters; assign another (shares unless either is locked); assign a C string (null: empty). |
| `0x318268`, `0x3182F0`, `0x318358`, `0x3183F8` | `cstr_concat_raw`, `cstr_concat`, `cstr_concat_cstr`, `cstr_cstr_concat` | read | Two buffers into new data; the `+` operators (string + string, string + C string, C string + string). |
| `0x318558`, `0x318638`, `0x318690`, `0x3186C8` | `cstr_append_n`, `cstr_append_cstr`, `cstr_append_char`, `cstr_append` | read | `+=`: in place when unshared with room, else concatenated into new data. |
| `0x3186F8`, `0x3187B0`, `0x318820`, `0x318868`, `0x3188E8` | `cstr_get_buffer`, `cstr_release_buffer`, `cstr_get_buffer_len`, `cstr_free_extra`, `cstr_lock_buffer` | read | A writable buffer of at least n; the length set from n or strlen (−1); a buffer with the length set; the data shrunk to the length; the count set to −1 (locked). |
| `0x318940`, `0x318988`, `0x3189C8`, `0x318A10` | `cstr_find_char`, `cstr_find_any`, `cstr_reverse_find`, `cstr_find` | read | Index or −1: a character from a start (strchr); `0x41A830` over the whole string (strpbrk by the MFC pattern; not checked); the last occurrence (strrchr); a substring from a start (`0x41A970`). |
| `0x318A50`, `0x318AB8`, `0x318B20`, `0x318B90` | `cstr_make_upper`, `cstr_make_lower`, `cstr_replace_char`, `cstr_set_at` | read | In place (unshared first). |
| `0x318BE0`, `0x318C48` | `cstr_from_char_n`, `cstr_assign_char` | read | n copies of a character; one character. |
| `0x318C80`, `0x318CB8`, `0x318D50`, `0x318DD0` | `cstr_mid_from`, `cstr_mid`, `cstr_right`, `cstr_left` | read | Substrings, start and count clamped into the string. |
| `0x318E48`, `0x318E98` | `cstr_span_including`, `cstr_span_excluding` | read | The leading run in / not in a set. |
| `0x318EE8`, `0x3191D0` | `cstr_format_v`, `cstr_format` | read | MFC's `FormatV`: estimates the length from the format (flags, width and precision, `*` from the arguments, 8-byte slots; strings by strlen; numbers 32, floats 128 or width + precision), gets that buffer, `vsprintf`, the length by strlen; the varargs wrapper. |
| `0x319218`, `0x3192A0` | `cstr_trim_right`, `cstr_trim_left` | read | Trailing / leading white space removed. |

### VU0 and the maths

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x319F90` | `vu0_restore_flags` | read | Rebuilds VU0's status flags from a saved word: for each of four lanes picks 0, 1, a huge (10³⁰, gp−0x2EE4) or tiny (10⁻³⁰, gp−0x2EE8) value, negated per the sign bits, and runs a VU0 operation on them so the flags come out as saved (they can't be written directly). |
| `0x31A030`, `0x31A0E8` | `vu0_save`, `vu0_restore` | read | VU0's 32 vector registers, integer registers, status, MAC and clip words to and from a 0x210-byte block ([main.md](main.md)). |
| `0x31AB50`, `0x31AB60` | `det2`, `det3` | read | ad − bc; a 3 × 3 determinant by the first row (nine float arguments, the ninth on the stack). |
| `0x31AC40`, `0x31ADD8` | `mat4_det`, `mat4_adjugate` | read | A 4 × 4 determinant by the first row's 3 × 3 minors; the adjugate in place (each cofactor, signs alternating, transposed). |
| `0x31B190` | `mat4_inverse` | read | Determinant, adjugate, every row × 1/det (VU0), no test for 0. Used by the GameModule's draw. Read in full 2026-10-14 (ported, `ssx3_fx::occluder::mat4_inverse`): `det2` `0x31AB50` (ad − bc); `det3` `0x31AB60` (arguments column by column, (a₁(b₂c₃ − c₂b₃) − a₂(b₁c₃ − c₁b₃)) + a₃(b₁c₂ − c₁b₂)); `det4` `0x31AC40` (((m₀₀A − m₀₁B) + m₀₂C) − m₀₃D, the first row's minors); the adjugate `0x31ADD8` in place (every entry loaded first; entry (r, c) the minor without row c and column r, negated where r + c is odd). |
| `0x31B210`, `0x31B270` | `mat4_to_pos_quat`, `mat3_to_quat` | read | Writes the matrix's fourth row (the place) then its rotation as a quaternion (32 bytes out); the rotation: with a positive trace w = √(t + 1)/2 and x, y, z from the off-diagonal differences × 0.5/√(t + 1); else from the largest diagonal element (row-major, element [r·4 + c]), its scale 0.5/r unless r is 0. 9 callers (cameras, `meshanim_new`, `rollermod_new`). |
| `0x31B5F8` | `quat_rotate_between` | read | (q, a, b): axis a × b normalised (nothing when its length is 0), s = that length clamped to 0.99999 (gp−0x2ED8), angle asin s, or π − asin s when a · b < 0; r = (axis · sin(angle/2), cos(angle/2)); q = r ⊗ q (the turn applied after q). `air_orient`. |
| `0x31B478` | `quat_rotate_between_local` | read | The same with q = q ⊗ r (constants gp−0x2EE0, −0x2EDC); no callers. |
| `0x31B778` | `quat_slerp` | read | (t, out, a, b): b negated when a · b < 0; when 1 − a · b > 0.001 (gp−0x2ED0) the angle is π/2 − asin(a · b) and the weights sin((1 − t)θ)/sin θ, sin(tθ)/sin θ; else 1 − t and t (a plain lerp, not normalised). `rider_leg_ik`. |
| `0x31BCF0` | `math_atan` | read | atan by a series: with p(u) = 1 + u(0.16770227 + u(0.06765851 + u(0.05200503 + u·0.05498473))) (gp+0xE08 … +0xE14): for x < −1, √u · p(u) − π/2 with u = 1/(1 + x²); for x > 1, π/2 − √u · p(u); otherwise √u · p(u) with u = x²/(1 + x²), negated for x < 0. It is the arcsine series of 1/√(1 + x²) or x/√(1 + x²); its error peaks at 1.27 × 10⁻⁵ rad (near x = 1.5). 74 callers, 25 of them in the riding code. |

## The splines' range (`0x31CE30`–`0x31FFF8`)

Apart from the splines themselves (already read), MD5 and dlmalloc (libraries, identified) and the pools (above).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x31BE18`, `0x31CE30`, `0x31CE70`, `0x31CF98` | `md5_transform`, `md5_init`, `md5_update`, `md5_final` | library | RSA's MD5 (the init constants 0x67452301 …; the transform unrolled). Callers: the string helpers above and the online code. |
| `0x31DCA0`, `0x31DD28`, `0x31DDA0`, `0x31E1A0`, `0x31E9B0` | `dl_chunk_helper_31dca0`, — | library | dlmalloc's internals: chunk helpers, the system allocation (`sys_alloc`), trimming, `malloc_consolidate`. |
| `0x31E2E0`, `0x31E828`, `0x31EAE0`, `0x31ED90`, `0x31EFB0`, `0x31F320` | `dl_malloc`, `dl_free`, `dl_realloc`, `dl_memalign`, —, `dl_ialloc` | library | malloc, free, realloc (no callers), memalign, the top-down allocation ([system.md](system.md)), and the independent calloc/comalloc core (wrappers `0x31F2D8` with option 3, `0x31F300` with 0). |
| `0x31F2B8`, `0x31F570`, `0x31F5C8`, `0x31F630`, `0x31F680` | `dl_free_wrapper`, `dl_valloc`, `dl_pvalloc`, `dl_trim`, `dl_usable_size` | library | free; memalign to the page (`+0x35C` of the state); its size rounded to the page; malloc_trim; the usable size of a chunk (0 for a free one). |
| `0x31F6E8`, `0x31F8F8` | `dl_mallinfo`, `dl_stats` | library | The statistics. |
| `0x31F9E8`, `0x31FA00`, `0x31FA28`, `0x31FAA0` | `dl_arena_init`, `dl_arena_delete`, `dl_create`, `dl_morecore` | read | The arena object: zeroed; its deleting destructor; set on a region (the base rounded to 16, the state cleared, the break past 0x380); its sbrk: moves the top by n and fails (−1) past the region. |
| `0x31FB00`, `0x31FB20`, `0x31FB40`, `0x31FB60`, `0x31FB88` | — | read | Entry points: malloc, memalign, the top-down allocation; whether an address lies in the arena; free. |

## Collision (`0x3272D8`–`0x340C80`)

### The patch grid cache (`AIFwdDiffCache`)

`patch_grid_cached` ([physics.md](physics.md)) keeps 40 grids (`world_patch_cache_new`) in a hash table of 2n + 13 = 93 buckets (`"AIFwdDiffHash"`, chains sorted by key) and a circular list in use order (`+4` next, `+8` previous). A grid is 0x1CD0 bytes: `+0` its key (the patch, −1 none), the points from `+0x10`, the per-cell triangle data from `+0x650` (81 cells, 0x40 each) and `+0x1A90` (9 coarse cells).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3272D8`, `0x3272F0` | `gridcache_init`, `gridcache_delete` | read | Zeroed; frees the grids and the buckets (and the object on bit 0). |
| `0x327358` | `gridcache_create` | read | n grids (each `grid_init`), linked in a ring with keys −1; the buckets allocated (flag bit 31, cleared). |
| `0x327588` | `gridcache_touch` | read | Moves a grid to the ring's head (most recently used). |
| `0x3275F8`, `0x327678` | `gridcache_unhash`, `gridcache_hash` | read | Out of / into its bucket (key mod the bucket count, `divu`), chains kept in ascending key order. |
| `0x3276C8` | `grid_build` | read | The patch's 16 coefficient rows (`patch+0x40`) into VU0 (`vu0_call16`, vf1–vf16), the microprogram at VU0 address 0 (`MPG 0x43B934`, pairs 0–77, uploaded with its table by `vu0_upload_microcode`), `grid_reset_cells` meanwhile, then VI1 and the results read back into the grid. The program (read 2026-10-14): for each of the ten v weights of the table at VU0 data 0x10 (`0x43C8B8`: (t³, t², t, 1) of t = i/9, stored, not computed: 0.0013717421, 0.012345679, 0.11111111, …), the four rows each (c₀ wₓ + c₁ w_y) + c₂ w_z + c₃ w_w (`mulax`, `madday`, `maddaz`, `maddw`), then for each of the ten u weights the rows combined the same way; 100 points, rows of v outermost. Ported `collide::add_patch` (`GRID_WEIGHTS`, `patch_rows`, `patch_combine`). |
| `0x327730` | `grid_reset_cells` | read | The three first floats of each of the 81 cells and of the 9 coarse cells set to 10¹⁰ (gp−0x2E0C, −0x2E08). |
| `0x340438` | `grid_init` | read | Empty constructor loops (three member arrays). |

### The collision object and its query class

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x327790` | `collobj_copy` | read | Copies the eight child offsets, the place and the 0x140 bytes of tree header from `+0xC0`; the copy's data pointer `+0x98` set to its own `+0xC0`. |
| `0x327870` | `collobj_read` | read | Builds a collision object from a sphere-tree block (`docs/formats/world.md` §9): the header (flag, level count, centre, two 12-byte and two 36-byte tables) unpacked into `+0xC0`, the level table at block `+0x70`, the masks after (count + 1) × 12 bytes (or, with the flag clear, the masks already unpacked), the place = the centre with w 1; returns the bytes used. From `0x32C008`. |
| `0x327AF8` | `collobj_triangle_2s` | read | Two-sided triangle: d = n · (place − a); with \|d\| ≤ the root radius × scale (`0x32C058`), the normal flipped when d < 0, then `spheretree_triangle`. The `+0x2C` of class `0x48DF60` (via `0x3302F0`). |
| `0x327C38`, `0x327C98` | `collobj_debug_draw`, `collobj_debug_draw_node` | read | Masks unpacked, then each leaf drawn as a sphere (graphics manager +0x10D8 object's `+0x2B8`, colour (1, 0, 1, 0)). No callers. |
| `0x329658` | `spheretree_transform` | read | A rider tree into a frame (`0x32F308`): each centre (with its w) by the matrix through VU0, then × the scale, w kept; each radius × the scale; the bound likewise. |
| `0x32C360` | `collobj_tree_test` | read | Masks unpacked, then `spheretree_node_test` from the root (the one-sphere query's `+0x34`). |
| `0x32C3F0`, `0x32CAF0` | `collobj_box`, `collobj_box_node` | read | A tree against a box: at each level the sphere (level radius × scale) by `sphere_box`; below a hit, the masked children in plain order 0–7 (centre + offset × the level's step), the first leaf hit wins and gives the point and normal × depth. |
| `0x32C480`, `0x32CCD0` | `collobj_plane`, `collobj_plane_node` | read | A tree against a plane (no callers): children ordered by the normal, best `+0x94` = 0; each node nearer the plane than its radius plus the best goes down; a leaf with d − r below the best sets it, the push n × (d − r) and the point. True when the best ends below 0. |
| `0x32D608`, `0x32D508` | `collobj_order_children`, `shell_sort_desc` | read | The children's order `+0x9C` by direction: keys −1000 × (offset · dir) truncated to int for the first four offsets and their negations for 7 − i, sorted descending by a Shell sort (gaps 4, 1 from Knuth's table `0x44AB98`), so the children reaching furthest against the direction come first. Also `spheretree_triangle`'s. |
| `0x32FFB0` | `treequery_delete` | read | Class `0x48DF60`'s deleting destructor: frees its frame copy `+0x68`. |
| `0x330008` | `treequery_box_overlap` | read | `+0x4C`: the object's box (place ± root radius × scale on each axis) against the query's. |
| `0x3301D8`, `0x330240` | `treequery_into_frame`, `treequery_back` | read | `+0x0C`: the object copied into `+0x68` (`collobj_copy`) and moved by the matrix and scale (`0x32C238`); `+0x60` uses the copy, `+0x04` = 1. `+0x14`: back to the original `+0x64`, `+0x04` = 0. |
| `0x3302F0`, `0x330390`, `0x330418` | `treequery_triangle_2s`, `treequery_tree`, `treequery_box` | read | `+0x2C`, `+0x34`, `+0x3C`: the tests above; the push turned into a depth (its length) and a unit normal. |
| `0x3404D0`, `0x3404D8`, `0x3404E0` | `query_stub`, `segquery_value`, `spherequery_value` | read | Empty; the segment query's value `+0xA0`; the one-sphere query's: twice its radius when `+0` is set, else −1. |
| `0x33FBA0` | `collision_statics` | read | The unit's static constructor: a table of 56 constant vectors at `0x4FECC0`–`0x4FF030` (the same table each unit including the header gets, see `0x30C600`; no reader found) and the eight child offsets at `0x4FF040` (±1 on each axis, child k: x from bit 2, y from bit 1, z from bit 0, − for a clear bit). |

### The octree walks

The live walks are in [world.md](world.md). `world_query_hits` uses `0x33C7C0` (partly inside) and `0x340A68` (wholly inside), `world_query_instances` `0x33DAA0` and `0x340B88`. `0x33C7C0` was read in full: it queries its own node's patches then instances with the query for partly-inside cells, and if the level is above 11 tests each child's cell grown by 0.2 (gp−0x2D00 … −0x2CEC) against the box, per axis the low half and the high half; children in the order 0, 1, 3, 2, 6, 7, 5, 4; a child whose cell lies wholly inside goes to the all-walker with the wholly-inside query, the others recurse. `0x33DAA0` is the same code instruction for instruction (a listing compared) with `world_query_instance_m1` per node and its own copy of the 0.2s (gp−0x2CE4 … −0x2CD0).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x33C7C0` | `octree_walk_hits` | read | Above. |
| `0x33DAA0` | `octree_walk_instances` | read | Above. |
| `0x340A68`, `0x340B88` | `octree_all_hits`, `octree_all_instances` | read | Every node below: patches then instances (`world_query_patch`, `world_query_instance`), or instances only (`world_query_instance_m1`); children 0–7. |
| `0x3364A0` | `world_segment_all` | read | (world, point, out point, out normal): a vertical segment from z − 100,000 to z + 100,000 (gp−0x2D64), kind 2, its value (20 + H)/(2H) (a point 20 above), up to 64 hits; all eight roots through `0x33D6B0`. The hit whose z is nearest the point's wins (ties, read 2026-10-20 and ported in `ssx3_race::nis`'s `Places::ground`: an instance over a patch, the lower id `+0x78`, the lower patch number `+0x150`); returns 1 and the hit's point and normal, or 0. From `nis_reference_frame`. |
| `0x33D6B0` | `octree_walk_column` | read | Not a box test: a cell is entered when the query point's x and y lie in it grown by 0.2 (gp−0x2CE8), z ignored; its patches and instances queried; children 0, 4, 6, 2, 3, 7, 5, 1, down to level 11. Its wholly-inside branch can't be reached. |
| `0x340508`, `0x3406E8`, `0x340C80` | `octree_walk`, `octree_all_near`, `octree_all_splines` | read | All-walkers of the dead tops: instances (`octree_collect_instances`); instances and patches whose bounds (`+0x158`–`+0x16C`) cross the box, appended to an unchecked list; the segment lists by kind (1 a spline segment when its block's flags `+0x1C` meet the mask, `spline_segment_nearest`; 2 `railmod_nearest`; 3 `flexrail_nearest`). |
| `0x330670` | `octree_top_instances` | read | Called by nothing (no call, no pointer: a closed cluster with its walker; read 2026-10-21). `(near set, box)`: the near set's `+0x04` set to the octree's removal count (`+0xA0`), its instance count `+0x08` zeroed; a collector on the stack (the array `+0x0C`, the count `+0x08`, room 64, never checked; the box); the eight roots in slot order 0–7 (`world+0x10 + 0x14·i`, cell at `world + 0x14·i`), each non-empty one by `octree_cell_test`: 0 (inside) its instances (`octree_collect_instances`) and each child 0–7 whole (`octree_walk`), 2 (crossing) `octree_walk_instances_box`, 1 skipped. Ends with the patch count `+0x10C` and the third list's count `+0x210` set to −1. The instances-only form of `world_collect_near`. |
| `0x3383E8` | `octree_walk_instances_box` | read | `(—, collector, whole-collector, box, node, cell)` (2026-10-21; the first argument a per-root byte, unused; both collectors the same in its only caller): the node's instances (`octree_collect_instances`); at level 11 nothing more. Otherwise the child cells at level − 1, coordinates 2c and 2c + 1, scale 2^(level − 1) built from the exponent bits; on each axis the low and high child's cell grown by 0.2 a side (six separate words at gp−0x2D60…−0x2D4C, all 0x3E4CCCCD) met **strictly** by the box (box min < grown max and grown min < box max), and wholly inside it **strictly** (box min < grown min and grown max < box max); no axis met on x, y or z, nothing. Children in the order 0, 1, 3, 2, 6, 7, 5, 4, each present one met on all three axes: inside on all three, its instances and its children 0–7 by `octree_walk`; otherwise recursion. The inside test is the true one here (unlike `octree_cell_test`'s), so a box wider than a child cell takes it whole. Same cell arithmetic and order as `octree_walk_others` (`0x339060`, ported `ssx3_fx::octree`). |
| `0x331958` | `octree_top_near` | read | Called by nothing (2026-10-21). `(near set, box)`: as `octree_top_instances` with a second collector for the patches (`+0x110`, count `+0x10C`, room 64, unchecked), both counts zeroed: per root inside, the instances, the root's patches (`+0x24`, next at `+0`) whose bounds (`+0x158`–`+0x16C`) meet the box **inclusively** (box min ≤ patch max and patch min ≤ box max, x, y, z), then children 0–7 by `octree_all_near`; crossing, `octree_walk_near_top`. Ends with the third list's count `+0x210` = −1. Unlike the live `world_collect_near` (`0x332880`) it takes no `+0x28` chain (no lights). |
| `0x339EA0` | `octree_walk_near_top` | read | `octree_top_near`'s walker (2026-10-21; called `octree_walk_near` before, a name `0x33B210` holds): per node its instances and its patches by the inclusive bounds test, then the children exactly as `octree_walk_instances_box` (grow words gp−0x2D30…−0x2D1C, all 0.2), a wholly-inside child taking its instances, its patches and `octree_all_near` on its children 0–7. |
| `0x337510` | `octree_top_splines` | read | Called by nothing (2026-10-21). `(world, point, hit out, mask, radius f12)` → found: the world-wide form of `world_spline_nearest` (`0x334148`). The box the point ± the radius (w 0); a query block on the stack: point, hit, mask, &found, &best (both zeroed), &box; the eight roots in slot order by `octree_cell_test`: inside, the root's `+0x28` chain then children 0–7 by `octree_all_splines`; crossing, `octree_walk_splines`. Per chain entry by its kind (`+0x08`): 2 `railmod_nearest` (its object `+0x0C`), 3 `flexrail_nearest`, 1 `spline_segment_nearest` when the segment's spline flags (`[+0x68]+0x1C`) meet the mask, others passed over. Returns the found flag. |
| `0x33E828` | `octree_walk_splines` | read | Its walker (2026-10-21): the node's `+0x28` chain by kind (as above), then the children as `octree_walk_instances_box` (grow words gp−0x2CCC…−0x2CB8, all 0.2), a wholly-inside child taking its chain and `octree_all_splines` on its children 0–7. No node-level box test: every segment of a visited node is measured (each segment's own box test is `spline_segment_nearest`'s). |

## Models and anim (`0x30C460`–`0x316770`)

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x30C460`, `0x30C488`, `0x30C4B8` | `mstats_init`, `mstats_clear`, `mstats_reset` | read | The scripts manager's mission record (`+0x1C4`): `+0`, `+4` 0 and 0xC0 bytes zeroed (the reset, from `0x30B520`, is the same). |
| `0x30C4E8` | `mstats_record` | read | Three words into a ring of 16 records of 12 bytes at `+8`, index `+4` advanced mod 16. From `wscript_mission_query`. |
| `0x30C600`, `0x30D1C0` | `anim_unit_statics`, — | read | A unit's static constructor (called with 1, 0xFFFF): the 56-vector constant table at `0x4FBA80`–`0x4FBE10`. |
| `0x314E20`, `0x315728`, `0x3165A0` | `anim2_unit_statics`, —, — | read | The same table again at `0x4FDE20`–`0x4FE190`; `0x3165A0` calls `0x315748`, another unit's. |
| `0x30D1E0` | `model_init` | read | `RiderModel`'s constructor: its lists and counts zeroed, the four level slots, the scale `+0x140` = (1, 1, 1, 1). |
| `0x30D268` | `model_delete` | read | Frees `+0x38`; for each of the four levels and each part slot, each variant's blend list (`+0xC`) freed and its model handed back to the graphics manager (+0x10D8 object's `+0x384`), the variant table freed; the textures held (`+0x130`, `+0x12C` records of 12) released (`+0x190`); the bone tables (`+0x30`, `+0x34`, `+0x2C`, `+0x0C`, `+0x1C`, `+0x3C`, `+0x130`, `+0x24`, `+0x28`, `+0x20`); the object on bit 0. From `rider_destruct` and `rider_view_reset`. |
| `0x30D568` | `model_init_parts` | read | (model, slots, variants): `+0` the slots' room, `+4` the variants per slot, `+0xC` the slot records (0x58 bytes each, zeroed), `+8` and `+0x60` 0. |
| `0x30D5E0` | `model_attach_lod` | read | (model, level, part, variant): to the slot whose id is the part's `+0x52`, or a new slot (four variant tables of 16-byte entries; id; the part's bone list `+0x18`, `+0x1C`, `+0x2C` made pointers into it; the counts `+0x4A`, `+0x4E`, `+0x50`; the variant): the level's flag and the variant's model and data. |
| `0x30D8F8` | `model_finish` | read | The slot records trimmed to their count and sorted by id (`qsort`, comparator `0x30D8B8`); each slot's first bone, its bone mask (u64) and the running morph index (a slot with morphs gets a mask bit past the bones); the bone count `+0x10`; two pose-matrix arrays (identity, `0x4FEBA0`) and a quaternion-and-place array (defaults `0x4FEC30`); per bone the vertex-offset index (3 for each of the bone's flags bits 0 and 1); the morph table; `texmgr_set_files` and, shared, each texture looked up; per level the graphics manager's fix-up (`charmodel_fixup`, `+0x36C`) per part, collecting the blend lists (`matrix_history_free` around each level); the inverse bind matrices `+0x38` (each bone's local quaternion and place composed with its parent's, then inverted: the rotation transposed, the place −Rᵀt); per level the upload (`+0x374`); unshared, a copy of the graphics manager's 12-byte table (`+0xE80` entries from `+0x280`) into `+0x12C`/`+0x130`. |
| `0x310970` | `model_bone_index` | read | (model, slot, name): the slot's bone names (`+0x38`, 0x50 apart) compared exactly (strcmp); the first bone + i, or −1. 96 callers. |
| `0x310A10` | `model_bone_mask` | read | (model, slot, list): a u64 mask from comma-separated names; `morph` sets the morph's bit (when the slot has one); a name sets its bone's bit when a bone name matches it whole; 0 when the slot is out of range or empty. From `rider_setup` (4). |
| `0x313AF8`, `0x313D78` | `anim_instance_save`, `anim_instance_load` | read | An instance (`AnimSequence`) to and from a stream: `+0`, `+4`–`+0x57`, `+0x60`–`+0x7F`, `+0x80`–`+0xC7` but the marker pointer `+0xAC`, then the markers (a count, 16 bytes each, relinked on load through `+0xC`, tag `0x489F20`). |
| `0x314320` | `anim_remove_instance` | read | Unlinks an instance from its track by address, frees its markers (`0x313930`) and it; the count less 1. |
| `0x314518`, `0x3145A8` | `anim_track_save`, `anim_track_load` | read | A count, then each instance; load: the list emptied, each instance allocated (0xD0, zeroed), loaded and appended (`0x314090`). |
| `0x3146A0`, `0x3146B0`, `0x3146F8` | `mdf_init`, `mdf_delete`, `mdf_release` | read | A model-data holder (`+0` owned buffer, `+4` the data, `+8` data + its i16 at 6 (the model table), `+0xC` data + its word at 8 (the packed bodies)): constructor; deleting destructor; frees what it owns and clears. |
| `0x314740`, `0x314768`, `0x314788`, `0x3147C8` | `mdf_bind_owned`, `mdf_bind`, `mdf_load`, `mdf_parse` | read | Takes a buffer it will free; borrows data; loads a file (`0x3E1E40`) and owns it; sets `+4`–`+0xC`. After it, the model count (the data's i16 at 4, 0 without data). |
| `0x314808`, `0x314898`, `0x314928`, `0x3149D8` | `mdf_has`, `mdf_find`, `mdf_make`, `mdf_make_index` | read | By name (0x60-byte entries, compared by `0x41A678`): whether present; the entry; a copy made: `"MdfModel %s"`, the 0x60-byte header then the body unpacked (`0x3B4348`) from `+0xC` + its offset `+0x10` (size `+0x14`). From `rider_outfit_variants`. |
| `0x315610` | `anim_root_turn` | read | No callers: the controller's root place `+0x30` = `0x4FEB30` and rotation `+0x40` = a quaternion about `0x4FEB60` by −angle (`math_sincos` of −angle/2). Its range: set place and rotation, set the mask `+0x20` (or −1), move a bit from mask `+0` to `+8`, test a bit of `+0`. |
| `0x3165C0`, `0x3165D8`, `0x316610`, `0x316658`, `0x3166A0` | `file_init`, `file_open_new`, `file_delete`, `file_close`, `file_open` | read | A file handle (`+0` −1, `+4` open): constructors (plain; opening); deleting destructor (closes); close (`0x3DE910(handle, 100)`); open: if `0x3DE968(name, 100)` finds it, with gp−0x298 set to the flags for the call, `0x3DE8A0(name, flags, 100, &handle)`. |
| `0x316728`, `0x316748`, `0x316770` | `blockman_init`, `blockman_round`, `blockman_create` | read | A block allocator (granule 16); a size rounded up to the granule; (spec of n (count, size) pairs): one allocation (`"BlockManMem"` tag `0x48D1B0`) holding n 16-byte pool headers (free head, total, block size, base) and each pool's blocks chained. No callers. |
| `0x104D68`, `0x104DE0` | `anim_controller_save`, `anim_controller_load` | read | The controller's 0x50 bytes, then its six tracks (`anim_track_save`; on load each emptied, `0x314390`, then loaded). |

## Input and configuration (`0x320000`–`0x326530`)

### The game manager's inline methods (`0x3203E8`–`0x320630`)

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3203E8`, `0x320418`, `0x320420` | `exec_base_delete`, —, — | read | The base platform's deleting destructor; an empty method; a run of unreferenced manager getters and setters (`+4` ≠ 0, the float `+0x24` set, `+0x10`, floats `+0x14`, `+0x24`, `+0x2C`, `+0x1C`, `+0x18`, `+0xC` get and set, `+0`). |
| `0x320488`, `0x3204B8`, `0x3204E8`, `0x320528`, `0x320558` | `game_platform_signal`, `game_platform_24`, `game_thread_id`, `game_platform_5c`, `game_platform_64` | read | The manager forwarding to its platform's `+0x2C`, `+0x24`, `+0x34` (−1 without a platform), `+0x5C`, `+0x64`; then `&+0x38`, the manager (gp+0x2AF4), `+0x34` set. |
| `0x3205F0`, `0x320610` | `unit_ctor`, `unit_dtor` | read | The unit's global constructor and destructor (`0x320018` with 1 or 0 and 0xFFFF). |
| `0x320630` | `bits_for` | read | Meant as the bits needed for n (⌈log₂ n⌉) by a branch-free leading-zero count; its tests are signed, so by my reading a value whose shifted top byte reaches 0x80 gives a wrong answer (255 → 2). Only the network's `0x252348`. |

### The input map compiler's helpers

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x320EF0` | `inputparse_init` | read | (parser, text, end): cursor and end, line 1, no file name, no error `+0x94`; the temporary-register stack (`+0x108EC`, 63 down to 1, count `+0x109E8`); the 0x800 tree nodes of 16 bytes chained as a free list (`+0xE0`); then every statement. |
| `0x320FC8` | `inputparse_error` | read | `"%s(%d): "` with the file and line, then the message, into a stack buffer that nothing prints; sets the error flag. 35 callers. |
| `0x321058` | `inputparse_skip_statement` | read | Tokens to the next `;` (token 5) or the end, then one more. |
| `0x3210C0`, `0x321100` | `inputparse_node`, `inputparse_free_tree` | read | A node from the free list, zeroed; a tree back to it (0–3 children by its kind, table `0x48D6C0` of 34). |
| `0x324990`, `0x324BA0` | `inputcode_binary`, `inputcode_unary` | read | An operation's code: its operands' code, their temporaries (< 64) back on the stack, a destination register taken when the caller gave none (`"failed to allocate temporary register"`), then the instruction: op (6 bits), destination (6) at bit 6, first operand (10) at bit 12, second (10) at bit 22; `"opcode buffer overflow"` when out of room. Returns the instruction count. |

### The preprocessor

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x325A10` | `preproc_file` | read | (output, path, &size): a growing buffer (`"PreProcBuf"`, 0x800 to start); the path split at the last `/` into folder and name; `preproc_source`; the result copied to an exact allocation, the work buffer freed. |
| `0x325B40` | `preproc_source` | read | Loads `folder + name` (`0x3E1560`), emits `# 1 "path"`, then `preproc_line` until the end; frees the file. |
| `0x325C18` | `preproc_line` | read | Spaces, tabs and CRs copied; `#` a directive; `//` a line comment, `/*` a block comment, another `/` kept; the rest of the line copied, the newline counted. Returns whether not at the end. |
| `0x325DD0`, `0x325E28`, `0x325EF8`, `0x325F40` | `preproc_put_string`, `preproc_put`, `preproc_line_marker`, `preproc_next` | read | Output a string; a character (the buffer grown to the larger of 1.5 × and + 0x400); `# %d "%s"\n`; the next input character into the state (−1 at the end). |
| `0x325F78`, `0x326088` | `preproc_block_comment`, `preproc_line_comment` | read | Newlines inside a block comment kept (and counted), a one-line block comment becomes a space; a line comment keeps its newline. The end of the file inside either is an error. |
| `0x326140` | `preproc_skip_line` | read | To the end of the line, the newline counted. |
| `0x3261B0` | `preproc_directive` | read | Only `include "name"`, relative to the including file's folder, processed recursively, then a line marker back to the includer; anything else an error (`"illegal 'include' directive"`) and the line skipped. |
| `0x3264E8` | `preproc_error` | read | The errors' print: an empty varargs stub. |
| `0x325F74` | — | read | Padding after `preproc_next` (a data word at `0x4A1954` happens to equal it). |

### The pad cache

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3264F0` | `padcache_new` | read | The devices (`ps2pad_create_all`, up to four, into `+0x2EEC`), their count `+0x2EE8`, read index 29, write index 0. |
| `0x326530` | `padcache_delete_devices` | read | Each device's deleting destructor (flags 3). |

## The riding stragglers (`0x1001C8`–`0x13FAD8`)

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x101888` | `danger_remove` | read | (manager, instance): over the 64 entries of 7 words (`+4`), entries of kind 2 (free) skipped; the first whose id (`+0x18`) is the instance's goes to `danger_entry_release`. From native 102 (unused). |
| `0x103480`, `0x103578` | `focusman_save`, `focusman_load` | read | The FocusMan: `+0xD0`, the count `+0` of 16-byte points at `+0x20` (0x20 apart), the object count `+0xD8` and each object `+0xDC` as a stream reference; on load `+0xD4` = 1 and each object's flags `+8`: bit 8 set, bit 9 cleared. |
| `0x108FA8` | `machine_ai_destruct` | read | The AI machine's base destructor: the same as `machine_destruct` ([backend-2.md](backend-2.md)) with the AI classes' vtables (`0x45…` from `0x4581F0`): the vtables put back (stack copies when not most derived), the members `+0xD20`, `+0xC70`, `+0xB40`, `+0xB00`, `+0xAF0`, `+0xAD0`, `+0x9C0`, `+0x610`, `+0x520`, `+0x470`, `+0x3B0` destroyed, `tumble_delete`, `rider_destruct` (bit 1), `mem_free` (bit 0). |
| `0x125EB8` | `machine_player_destruct` | read | The player machine's: the same, after giving back the machine's replay channel (`replay_channel_give_back` with the race's object and `+0xDF8`). |
| `0x11B978` | `rider_destruct` | read | The rider's vtables back to its own (`0x459818`, `0x459790`, `0x4597D0`); its sounds (`rider_sound_destruct`); unregistered as a script object; the controller `+0x784`, the model `+0x780` (`model_delete`), the sphere tree `+0xAA0` (`0x329438`); `+0xAC0`, `+0xABC` freed; the air predictor `+0x788` (`0x113170`); the FocusMan point when `+0x78C` is set (`0x1033F8`), `+0x78C` freed; the trick object `+0x790` (`0x117290`); the near-set buffers `+0x860`, `+0x868`, `+0x864`; the effects at `+0x890` and `+0x88C` (their deleting destructors); the shadow `+0xAA8`; the base vtables back (`0x481988`, `0x481948`, `0x4598C8`), the script object destroyed; free on bit 0. |
| `0x122680` | `debug_overlay_begin` | read | No callers: with gp+0x1468 clear, the race object's (gp−0x848 → `+0x84` → `+0x24`) `+0x30` copied to its `+0x38`, a 640 × 480 orthographic view and a pushed render state set and popped with nothing drawn (a stripped overlay). |
| `0x123E30` | `rider_script_sounds` | read | An actor event with flag 0x10: each of its values (8 bytes) but 0x66: below 100 a place line (`rider_script_line_place`), else line n − 100 about the cast member named in the value (`nis_cast_rider`); either sets `Rider+0xAC8`. |
| `0x123F38` | `rider_spawn_point` | read | Without an actor (`+0x6E4` < 1) the root's place. Else by the actor's byte `+5`: 1 the kind-1 start for the rider's index (`pathman_find_start`), 2 the kind-2 start 0, 3 by the location (`+0x1BC` of the race's `+0x78`): below 14 start 1, 14–16 the rider's, 17–21 start 0, above 21 start 1; 4 the kind-2 start for the rider's index, raised afterwards by 2,999.9426 (gp−0x78A8); other values keep the place. Then a segment from 7,000 below (gp−0x78A4) to 200 above, value 0.9791667 (gp−0x78A0: 50 above the point) picked by `world_query_pick`, the hit replacing the point. |
| `0x136980`, `0x136AD0` | `tumble_new`, `tumble_delete` | read | The tumble object (a class with the Rider as virtual base, vtables `0x4593B0`, `0x459790`, `0x4593F8`): with the most-derived flag, the rider built at `+0x70` and kept at `+0x40`; `+0x44` (its board's tree) 0. The destructor frees that tree (`0x329438`), then `rider_destruct` on bit 1, the memory on bit 0. |
| `0x13F8F8`, `0x13FAD8` | `sort_by_id_merge`, `sort_by_id` | read | A merge sort of pointers by their `+0x78` (unsigned) into an output array: halves sorted into a scratch, merged taking the left on ties; a pair of two is put in order with equal ids swapped. From `world_activate` (the ids are unique). |
| `0x13F8B8` | — | read | An empty varargs stub. |

## What other docs have wrong

- [system.md](system.md): `0x317C08` doesn't hold the mutex, it takes and drops it at once; `0x319F28` counts nothing (the pool counters are empty stubs); `0x3194B8` and `0x319528` aren't DNAS; `0x31B478` is not a variant of `quat_rotate_between` but its mirror (q ⊗ r against r ⊗ q). `0x3198C0` is a block's size and `0x319900` is `resizeBlock`, as said, but resize copies the smaller size. "`0x31B210`: a rotation matrix to a quaternion" writes the matrix's place before the quaternion.
- [system.md](system.md)'s grouped rows put one name on a run of addresses (`mat4_inverse` (`0x31B190`), `quat_rotate_between` (`0x31B5F8`), `mem_pool_free`, `dl_malloc` (`0x31E2E0`), `preproc_file` (`0x325A10`)), and the code map attaches it to every address of the run (so `0x31AB50` shows as `mat4_inverse`, `0x31FB88` as `dl_malloc`, `0x3264E8` as `preproc_file`). The same happens with anim.md's `anim_add_end_marker` on `0x313930`, which frees the markers. The rows should name each address.
- [world.md](world.md): `world_segment_all` is not "a segment query down all eight roots" in the sense of a box walk: its walker tests only the point's x and y against the cells (a column), and it picks by height, not by the segment's fraction. `0x340438` is an empty constructor, not part of the scripts.
- [anim.md](anim.md): `0x30C600`, `0x314E20` don't fill different constants: they write the same 56-vector table into each unit.
- [race.md](race.md): `0x13F8F8` sorts by instance id, with merge sort; `0x1001D0` is ExitThread, not a generic system call.

## For the port

- **`math_atan`** (`0x31BCF0`) is a five-term series, not the true atan: up to 1.27 × 10⁻⁵ rad off. Every riding caller wraps it in the same inline atan2 (x = 0: y itself when y is 0, else ±π/2, + for y ≥ 0; otherwise atan(y / x), and for x < 0 + π when y > 0, − π otherwise, so (0, −1) gives −π). Ported 2026-10-12 as `ssx3_rider::fpu::atan` and `fpu::atan2`, each step in the EE's arithmetic, at the port's transcriptions of `ai_steer`, `ai_strategy_chase`, `riders_rows_tick`/`ai_rival`/`ai_attack`/`ai_wants_reset` (`ai::bearing`), `rider_glances`, `rider_wall_turn`, `rider_catch_rail`, `air_orient`, `state_fall`, `press_pivot`, `state_air_input` (the D-pad's direction), `air_diagonal_share`, `air_rotation_dir`, `rider_anim_by_prewind`, `0x1158B8` (the jump's snap to eight), `rail_step_enter`, `ground_push`, `ride_ground_step` (the ground spin), `cam_algo_yaw_pitch`, `nis_rider_start_frame`, `nis_mark_frame` and the input machine's ops 19 and 20. Left on `f32::atan2`: the port's own turns between frames (`board/tumble.rs`'s crash and `board/frame.rs`'s pose root turns, `race.rs`'s Uber grind turn, `line.rs`'s autopilot), which the game does with matrices, and `camera::vertical_fov` (the renderer's).
- **The slerp** (`0x31B778`, `rider_leg_ik`): the game lerps without normalising when 1 − a · b ≤ 0.001 and takes the angle as π/2 − asin(a · b), by its own sin (`0x31BA28`) and asin (`0x31BBF0`, the atan's series: x + x · u p′(u) within ±0.70710677, ±π/2 ∓ √(1 − x²) p(1 − x²) beyond). Ported 2026-10-12 as `pose::slerp` (with `fpu::sin`, `fpu::asin`, in the EE's arithmetic), where `pose.rs` had glam's `slerp` (threshold 0.9995, normalised lerp, acos). The feet only, under a weight below 1: no trace's score moved.
- **The patch grid** (`grid_build`, `0x3276C8`): read 2026-10-14, a direct evaluation at the table's weights in VU0's arithmetic (above), no forward differences; ported (the port had evaluated the Bézier exactly at i/9).
- **The sphere tree's child order**: `spheretree_triangle` visits children in the order `collobj_order_children` gives (most against the triangle's normal first, by a Shell sort of truncated −1000 × dot keys); since the deepest leaf wins with a strict comparison, only ties (equal depth) can come out differently. Ported 2026-10-12 (`Placed::order_children` in `ssx3-rider/src/spheretree.rs`; the keys' w lanes taken as 0, the octants being directions); no trace's score moved. `spheretree_node_test` (the sphere contact) keeps the plain order, as the game's does.
- `quat_rotate_between` is r ⊗ q (the turn after q); the port's air orientation should compose that way round (`air.rs`, not re-checked here).
- Nothing else in the riding area touches the traces: the danger list's removal (unused native), the FocusMan and controller streams (replays and snapshots), the destructors, the spawn point (actors), and the sort in `world_activate` (unique ids, so stable or not makes no difference).

## Left

- Library calls named by address only (`0x423910`, `0x42B038`, `0x40ADE8`, `0x41A830`, `0x41A678` …).
