"""Gera os recursos de ícone do Android a partir de assets/promptlens-icon.png.

Uso (a partir de android/):
    python -I tools/gerar_icones.py app/src/main/res <pasta_de_previas>

Gera drawable-nodpi (primeiro plano e monocromático de 432 px), mipmap-* legados
(quadrado e redondo) e as prévias de conferência. Não altera assets/.
"""
import sys, os
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

SRC = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "assets", "promptlens-icon.png")
OUT = sys.argv[1]          # android/app/src/main/res
PREV = sys.argv[2]         # scratchpad preview dir
os.makedirs(PREV, exist_ok=True)
src = Image.open(SRC).convert("RGBA")
a = np.array(src).astype(float)
R, G, B, A = a[..., 0], a[..., 1], a[..., 2], a[..., 3]
H, W = A.shape
yy, xx = np.mgrid[0:H, 0:W]
rad = np.hypot(xx - 256, yy - 256)
lum = (R + G + B) / 3.0
orange = np.clip((R - B - 30) / 110.0, 0, 1)
bright = np.clip((lum - 60) / 110.0, 0, 1)
# Limite radial da lente: o anel externo fica em ~121 px e o brilho em ~131 px.
# Com 176 px, o topo do cartão escuro (highlight da borda) entrava como risco claro perto de y=54.
alpha_lens = np.maximum(orange, bright) * (rad < 140)
alpha_lens = np.clip(alpha_lens * 1.15, 0, 1) * (A / 255.0)
lens = np.zeros_like(a)
lens[..., :3] = np.stack([R, G, B], -1)
lens[..., 3] = alpha_lens * 255
lens_img = Image.fromarray(lens.astype('uint8'), 'RGBA')
# crop to lens area (radius 176 around center) then scale so ring diameter ~ 0.52 of 432 canvas
crop = lens_img.crop((256 - 176, 256 - 176, 256 + 176, 256 + 176))  # 352 px
ring_diam_src = 243.0
target_ring = 0.52 * 432
scale = target_ring / ring_diam_src
fg_size = int(round(352 * scale))
fg_small = crop.resize((fg_size, fg_size), Image.LANCZOS)
canvas = Image.new("RGBA", (432, 432), (0, 0, 0, 0))
canvas.alpha_composite(fg_small, ((432 - fg_size) // 2, (432 - fg_size) // 2))
os.makedirs(os.path.join(OUT, "drawable-nodpi"), exist_ok=True)
canvas.save(os.path.join(OUT, "drawable-nodpi", "ic_launcher_foreground.png"), optimize=True)
# monochrome: white silhouette using foreground alpha
mono = Image.new("RGBA", (432, 432), (255, 255, 255, 0))
mono.putalpha(canvas.getchannel("A"))
mono.save(os.path.join(OUT, "drawable-nodpi", "ic_launcher_monochrome.png"), optimize=True)
# previews: adaptive composite with circle mask and 66dp safe zone
bg = Image.new("RGBA", (432, 432), (0x17, 0x17, 0x1C, 255))
comp = Image.alpha_composite(bg, canvas)
safe = Image.new("L", (432, 432), 0)
ImageDraw.Draw(safe).ellipse((216 - 132, 216 - 132, 216 + 132, 216 + 132), fill=255)
mask72 = Image.new("L", (432, 432), 0)
ImageDraw.Draw(mask72).ellipse((216 - 144, 216 - 144, 216 + 144, 216 + 144), fill=255)
circ = comp.copy(); circ.putalpha(mask72)
prev = Image.new("RGBA", (432 * 2 + 20, 432), (240, 240, 240, 255))
prev.alpha_composite(comp, (0, 0))
prev.alpha_composite(circ, (452, 0))
guide = ImageDraw.Draw(prev)
guide.ellipse((452 + 216 - 132, 216 - 132, 452 + 216 + 132, 216 + 132), outline=(255, 0, 0, 255), width=2)
guide.ellipse((216 - 132, 216 - 132, 216 + 132, 216 + 132), outline=(255, 0, 0, 255), width=2)
prev.convert("RGB").save(os.path.join(PREV, "adaptive_preview.png"))
mono_prev = Image.new("RGBA", (432, 432), (0x17, 0x17, 0x1C, 255))
mono_prev.alpha_composite(mono.copy())
mono_prev.convert("RGB").save(os.path.join(PREV, "mono_preview.png"))
# legacy launcher icons (whole original artwork) + round variant (circle mask)
sizes = {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}
circle_mask = Image.new("L", (512, 512), 0)
ImageDraw.Draw(circle_mask).ellipse((0, 0, 511, 511), fill=255)
disc = Image.new("RGBA", (432, 432), (0, 0, 0, 0))
ImageDraw.Draw(disc).ellipse((0, 0, 431, 431), fill=(0x17, 0x17, 0x1C, 255))
round_src = Image.alpha_composite(disc, canvas)
for d, s in sizes.items():
    dd = os.path.join(OUT, f"mipmap-{d}")
    os.makedirs(dd, exist_ok=True)
    src.resize((s, s), Image.LANCZOS).save(os.path.join(dd, "ic_launcher.png"), optimize=True)
    round_src.resize((s, s), Image.LANCZOS).save(os.path.join(dd, "ic_launcher_round.png"), optimize=True)
# marca original (ícone completo, sem recorte) para a barra do app
src.resize((192, 192), Image.LANCZOS).save(os.path.join(OUT, "drawable-nodpi", "ic_brand.png"), optimize=True)
# legacy previews
lp = Image.new("RGBA", (192 + 20 + 192, 192), (240, 240, 240, 255))
lp.alpha_composite(src.resize((192, 192), Image.LANCZOS), (0, 0))
lp.alpha_composite(round_src.resize((192, 192), Image.LANCZOS), (212, 0))
lp.convert("RGB").save(os.path.join(PREV, "legacy_preview.png"))
print("ok", fg_size, scale)
