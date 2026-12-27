"""把全出血图标重新排版到 macOS 图标网格：1024 画布，主体 824，圆角 185."""
from PIL import Image, ImageDraw

SRC = "src-tauri/icons/icon.png"      # 512 全出血原图
OUT = "src-tauri/icons/app-icon.png"  # 1024 新源图

icon = Image.open(SRC).convert("RGBA")

# 主体缩放到 824（LANCZOS 高质量放大）
body = icon.resize((824, 824), Image.LANCZOS)

# 画布 1024，透明
canvas = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))

# 圆角蒙版（macOS 标准 radius ≈ 185）
mask = Image.new("L", (824, 824), 0)
ImageDraw.Draw(mask).rounded_rectangle([0, 0, 823, 823], radius=185, fill=255)

canvas.paste(body, (100, 100), mask)
canvas.save(OUT)
print("saved", OUT)
