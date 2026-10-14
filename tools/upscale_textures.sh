#!/bin/sh
# Prepares world textures for an AI upscaler and turns its results into
# override files for the hd-textures mod (docs/mods.md, *Overrides*).
# Needs ffmpeg. The upscaling itself happens elsewhere (any 4x upscaler);
# results may be JPEG, since only colour is taken from them.
#
#   upscale_textures.sh sky-prep <textures> <dome> <out>
#       A sky's eight wall panels as one panorama, padded with the other
#       end's 64 px so the wrap is continuous (<out>/sky<dome>_panorama.png,
#       1152x256), and its dome (<out>/sky<dome>_dome.png).
#   upscale_textures.sh sky-finish <textures> <dome> <padded.png> <pano4x> <dome4x> <overrides> [blur]
#       The upscaled panorama's wrap seam crossfaded, tone-matched to the
#       original (blur, default 2), cut into the panels; the dome too.
#   upscale_textures.sh tile-prep <texture.png> <out.png>
#       A tiling texture as 3x3 copies, so the upscaler sees its edges wrap.
#   upscale_textures.sh tile-finish <texture.png> <tiled4x> <out.png> [blur]
#       The middle copy of the upscaled 3x3, tone-matched, with its alpha.
#   upscale_textures.sh finish <texture.png> <upscaled> <out.png> [blur]
#       One texture (no wrap), tone-matched, with its alpha.
#
# <textures> is the folder `ssx3-extract world-textures <bam.ssb> <dir>`
# wrote (tex_NNNN.png); <dome> a sky's dome texture: the panels are the
# next eight (dome+1 the cap and first lower panel, +2..+5 the upper ring,
# +6..+8 the rest of the lower ring; `ssx3-extract world-model <bam.ssb>
# skytop` lists them). Overrides go in <overrides>/tex_NNNN.png
# (textures-override/world/).
#
# Tone matching keeps the original's colours: the result is the original's
# low frequencies (lanczos-resized, gaussian sigma 8 at 4x, or
# $TONE_SIGMA: smaller keeps more of the original, such as the 1-2 px
# highlights on snow ridges) plus the upscale's detail above them; then a gaussian blur of [blur] (0 for none)
# softens it for a backdrop's depth of field. Alpha is the original's,
# lanczos-resized, since upscalers drop it.
set -e

die() { echo "$*" >&2; exit 1; }
size() { ffprobe -v error -show_entries stream=width,height -of csv=p=0:s=x "$1"; }
tex() { printf '%s/tex_%04d.png' "$1" "$2"; }

# tone <upscaled> <original> <w> <h> <blur> <out>: colour only (rgb24).
tone() {
  blur=$5; sig=${TONE_SIGMA:-8}
  if [ "$blur" = 0 ]; then post=null; else post="gblur=sigma=$blur"; fi
  ffmpeg -v error -y -i "$1" -i "$2" -filter_complex \
    "[0]format=rgb24,scale=$3:$4,split[a][a2];[a2]gblur=sigma=$sig[ab];[a][ab]blend=all_expr='clip(A-B+128,0,255)'[d];[1]format=rgb24,scale=$3:$4:flags=lanczos,gblur=sigma=$sig[ob];[ob][d]blend=all_expr='clip(A+B-128,0,255)',$post" \
    -c:v png "$6"
}

# with_alpha <colour> <x> <y> <w> <h> <original> <out>: a crop of the
# colour image with the original's alpha resized to it.
with_alpha() {
  ffmpeg -v error -y -i "$1" -i "$6" -filter_complex \
    "[0]crop=$4:$5:$2:$3,format=rgba[c];[1]scale=$4:$5:flags=lanczos,format=rgba,alphaextract[a];[c][a]alphamerge" "$7"
}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

case "$1" in
sky-prep)
  [ $# = 4 ] || die "sky-prep <textures> <dome> <out>"
  T=$2; b=$3; O=$4; mkdir -p "$O"
  ffmpeg -v error -y -i "$(tex $T $((b+2)))" -i "$(tex $T $((b+3)))" -i "$(tex $T $((b+4)))" -i "$(tex $T $((b+5)))" \
    -i "$(tex $T $((b+1)))" -i "$(tex $T $((b+6)))" -i "$(tex $T $((b+7)))" -i "$(tex $T $((b+8)))" -filter_complex \
    "[0][1][2][3]hstack=4[top];[4][5][6][7]hstack=4[bot];[top][bot]vstack,format=rgb24,split=3[a][b][c];[a]crop=64:256:960:0[l];[c]crop=64:256:0:0[r];[l][b][r]hstack=3" \
    "$O/sky${b}_panorama.png"
  ffmpeg -v error -y -i "$(tex $T $b)" -vf format=rgb24 "$O/sky${b}_dome.png"
  echo "$O/sky${b}_panorama.png $(size "$O/sky${b}_panorama.png"), $O/sky${b}_dome.png"
  ;;
sky-finish)
  [ $# -ge 7 ] || die "sky-finish <textures> <dome> <padded.png> <pano4x> <dome4x> <overrides> [blur]"
  T=$2; b=$3; padded=$4; pano=$5; dome=$6; O=$7; blur=${8:-2}; mkdir -p "$O"
  # The left padding is the right end drawn again beside the start: fade
  # the right end's last 128 px into it, so the wrap meets what the
  # upscaler drew continuous.
  ffmpeg -v error -y -i "$pano" -filter_complex \
    "[0]format=rgb24,scale=4608:1024,split=3[m][a0][b0];[a0]crop=128:1024:4224:0[a];[b0]crop=128:1024:128:0[b];[a][b]blend=all_expr='A*(1-X/W)+B*(X/W)'[x];[m][x]overlay=4224:0" \
    -c:v png "$tmp/p.png"
  tone "$tmp/p.png" "$padded" 4608 1024 "$blur" "$tmp/pt.png"
  tone "$dome" "$(tex $T $b)" 1024 1024 "$blur" "$tmp/dt.png"
  i=0
  for k in 2 3 4 5 1 6 7 8; do
    t=$((b + k))
    with_alpha "$tmp/pt.png" $((256 + (i % 4) * 1024)) $(( (i / 4) * 512 )) 1024 512 "$(tex $T $t)" "$(tex $O $t)"
    i=$((i + 1))
  done
  with_alpha "$tmp/dt.png" 0 0 1024 1024 "$(tex $T $b)" "$(tex $O $b)"
  echo "sky $b: $(tex $O $b) and its eight panels"
  ;;
tile-prep)
  [ $# = 3 ] || die "tile-prep <texture.png> <out.png>"
  ffmpeg -v error -y -i "$2" -filter_complex "[0]format=rgb24,split=3[a][b][c];[a][b][c]hstack=3,split=3[d][e][f];[d][e][f]vstack=3" "$3"
  echo "$3 $(size "$3")"
  ;;
tile-finish)
  [ $# -ge 4 ] || die "tile-finish <texture.png> <tiled4x> <out.png> [blur]"
  wh=$(size "$2"); w=${wh%x*}; h=${wh#*x}; w4=$((w * 4)); h4=$((h * 4))
  # Tone-matched over the whole 3x3 (so its blur wraps), then the middle.
  ffmpeg -v error -y -i "$2" -vf "format=rgb24,split=3[a][b][c];[a][b][c]hstack=3,split=3[d][e][f];[d][e][f]vstack=3" "$tmp/o3.png"
  tone "$3" "$tmp/o3.png" $((w4 * 3)) $((h4 * 3)) "${5:-0}" "$tmp/t.png"
  with_alpha "$tmp/t.png" $w4 $h4 $w4 $h4 "$2" "$4"
  echo "$4 ${w4}x${h4}"
  ;;
finish)
  [ $# -ge 4 ] || die "finish <texture.png> <upscaled> <out.png> [blur]"
  wh=$(size "$2"); w4=$((${wh%x*} * 4)); h4=$((${wh#*x} * 4))
  tone "$3" "$2" $w4 $h4 "${5:-0}" "$tmp/t.png"
  with_alpha "$tmp/t.png" 0 0 $w4 $h4 "$2" "$4"
  echo "$4 ${w4}x${h4}"
  ;;
*)
  sed -n '2,30p' "$0"; exit 1 ;;
esac
