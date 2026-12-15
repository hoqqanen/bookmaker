#!/usr/bin/env bash
# Download the fonts the web app serves, pinned by commit and checksum.
# All are under the SIL Open Font License, except DejaVu (Bitstream Vera).
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p site/fonts

GOOGLE=https://raw.githubusercontent.com/google/fonts/97b86ff6f36da243cc5de16185f9e82eebec2970/ofl
NOTO=https://raw.githubusercontent.com/notofonts/noto-cjk/Serif2.003/Serif/SubsetOTF
TYPST=https://raw.githubusercontent.com/typst/typst-assets/v0.15.1/files/fonts

while read -r name url; do
  [ -n "$name" ] || continue
  dest="site/fonts/$name"
  want=$(awk -v n="$name" '$2 == n { print $1 }' fonts.sha256 2>/dev/null || true)
  if [ -f "$dest" ] && [ -n "$want" ] && [ "$(shasum -a 256 "$dest" | cut -d' ' -f1)" = "$want" ]; then
    continue
  fi
  echo "fetching $name"
  curl -fsSL --retry 3 -o "$dest.part" "$url"
  if [ -n "$want" ] && [ "$(shasum -a 256 "$dest.part" | cut -d' ' -f1)" != "$want" ]; then
    rm "$dest.part"
    echo "checksum mismatch for $name" >&2
    exit 1
  fi
  mv "$dest.part" "$dest"
done <<EOF
Baskervville.ttf $GOOGLE/baskervville/Baskervville%5Bwght%5D.ttf
Baskervville-Italic.ttf $GOOGLE/baskervville/Baskervville-Italic%5Bwght%5D.ttf
LibreBaskerville.ttf $GOOGLE/librebaskerville/LibreBaskerville%5Bwght%5D.ttf
LibreBaskerville-Italic.ttf $GOOGLE/librebaskerville/LibreBaskerville-Italic%5Bwght%5D.ttf
EBGaramond.ttf $GOOGLE/ebgaramond/EBGaramond%5Bwght%5D.ttf
EBGaramond-Italic.ttf $GOOGLE/ebgaramond/EBGaramond-Italic%5Bwght%5D.ttf
CrimsonPro.ttf $GOOGLE/crimsonpro/CrimsonPro%5Bwght%5D.ttf
CrimsonPro-Italic.ttf $GOOGLE/crimsonpro/CrimsonPro-Italic%5Bwght%5D.ttf
Literata.ttf $GOOGLE/literata/Literata%5Bopsz,wght%5D.ttf
Literata-Italic.ttf $GOOGLE/literata/Literata-Italic%5Bopsz,wght%5D.ttf
LibertinusSerif-Regular.otf $TYPST/LibertinusSerif-Regular.otf
LibertinusSerif-Italic.otf $TYPST/LibertinusSerif-Italic.otf
LibertinusSerif-Bold.otf $TYPST/LibertinusSerif-Bold.otf
LibertinusSerif-BoldItalic.otf $TYPST/LibertinusSerif-BoldItalic.otf
DejaVuSansMono.ttf $TYPST/DejaVuSansMono.ttf
NotoSerifTC-Regular.otf $NOTO/TC/NotoSerifTC-Regular.otf
NotoSerifTC-Bold.otf $NOTO/TC/NotoSerifTC-Bold.otf
NotoSerifSC-Regular.otf $NOTO/SC/NotoSerifSC-Regular.otf
NotoSerifSC-Bold.otf $NOTO/SC/NotoSerifSC-Bold.otf
NotoSerifJP-Regular.otf $NOTO/JP/NotoSerifJP-Regular.otf
NotoSerifJP-Bold.otf $NOTO/JP/NotoSerifJP-Bold.otf
NotoSerifKR-Regular.otf $NOTO/KR/NotoSerifKR-Regular.otf
NotoSerifKR-Bold.otf $NOTO/KR/NotoSerifKR-Bold.otf
EOF
