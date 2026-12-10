#!/usr/bin/env python3
"""DarkOps Python Worker: Thumbnail generator (Pillow + stdlib PNG fallback).

Contract:
    python3 workers/thumb_pil.py --job-dir <path> [--text "<PT-BR overlay>"]

Emits a single WorkerOutput JSON object to stdout:
    {"status": "ok", "artifacts": [...], "metrics": {...}, "message": "..."}
"""

from __future__ import annotations

import argparse
import json
import pathlib
import struct
import sys
import textwrap
import zlib
from typing import Any


def read_json_if_exists(path: pathlib.Path) -> dict[str, Any] | None:
    if not path.is_file():
        return None
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else None
    except Exception:
        return None


def resolve_overlay_text(job_dir: pathlib.Path, explicit_text: str | None) -> str:
    if explicit_text and explicit_text.strip():
        return explicit_text.strip()

    meta = read_json_if_exists(job_dir / "05c_metadata.json")
    if meta:
        for key in ("thumbnail_text", "thumb_text", "selected_title", "title"):
            val = meta.get(key)
            if isinstance(val, str) and val.strip():
                return val.strip()
        titles = meta.get("titles")
        if isinstance(titles, list) and titles:
            first = titles[0]
            if isinstance(first, str) and first.strip():
                return first.strip()
            if isinstance(first, dict) and isinstance(first.get("title"), str):
                return first["title"].strip()

    script_data = read_json_if_exists(job_dir / "03_script_and_risk.json")
    if script_data:
        for key in ("title", "hook_title", "topic"):
            val = script_data.get(key)
            if isinstance(val, str) and val.strip():
                return val.strip()

    return "ARQUIVO CLASSIFICADO"


def load_font(size: int) -> Any:
    from PIL import ImageFont

    candidates = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        "/usr/share/fonts/truetype/freefont/FreeSansBold.ttf",
        "C:/Windows/Fonts/arialbd.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
    ]
    for font_path in candidates:
        if pathlib.Path(font_path).is_file():
            try:
                return ImageFont.truetype(font_path, size=size)
            except Exception:
                continue
    return ImageFont.load_default()


def render_with_pillow(
    out_path: pathlib.Path,
    overlay_text: str,
    width: int,
    height: int,
    bg_path: pathlib.Path | None = None,
) -> dict[str, Any]:
    from PIL import Image, ImageDraw

    if bg_path and bg_path.is_file():
        img = Image.open(bg_path).convert("RGB").resize((width, height))
    else:
        img = Image.new("RGB", (width, height), (12, 13, 18))
        draw_bg = ImageDraw.Draw(img)
        # Subtle dark atmospheric crimson-slate vertical gradient + vignette bands
        for y in range(height):
            ratio = y / max(height - 1, 1)
            r = int(14 + 26 * (1.0 - abs(ratio - 0.5) * 2.0))
            g = int(12 + 8 * (1.0 - ratio))
            b = int(18 + 14 * (1.0 - ratio))
            draw_bg.line([(0, y), (width, y)], fill=(r, g, b))

        # CCTV scanlines
        for y in range(0, height, 4):
            draw_bg.line([(0, y), (width, y)], fill=(8, 8, 12))

    draw = ImageDraw.Draw(img)

    # Dark lower gradient band for legibility
    band_top = int(height * 0.48)
    for y in range(band_top, height):
        alpha = (y - band_top) / max(height - band_top, 1)
        shade = int(10 * (1.0 - alpha))
        if y % 2 == 0:
            draw.line([(0, y), (width, y)], fill=(shade, shade, shade + 2))

    # Corner tactical brackets (SCP CCTV framing)
    margin = 36
    arm = 54
    accent = (210, 38, 48)
    draw.line([(margin, margin), (margin + arm, margin)], fill=accent, width=4)
    draw.line([(margin, margin), (margin, margin + arm)], fill=accent, width=4)
    draw.line([(width - margin - arm, margin), (width - margin, margin)], fill=accent, width=4)
    draw.line([(width - margin, margin), (width - margin, margin + arm)], fill=accent, width=4)
    draw.line([(margin, height - margin), (margin + arm, height - margin)], fill=accent, width=4)
    draw.line([(margin, height - margin - arm), (margin, height - margin)], fill=accent, width=4)
    draw.line(
        [(width - margin - arm, height - margin), (width - margin, height - margin)],
        fill=accent,
        width=4,
    )
    draw.line(
        [(width - margin, height - margin - arm), (width - margin, height - margin)],
        fill=accent,
        width=4,
    )

    # Top classification badge
    badge_font = load_font(28)
    badge_text = "REC ●  NÍVEL 4 // ARQUIVO CLASSIFICADO"
    draw.rectangle([(64, 52), (620, 102)], fill=(150, 20, 28))
    draw.text((82, 62), badge_text, fill=(245, 245, 245), font=badge_font)

    # Headline text wrapped for high CTR legibility
    clean_text = overlay_text.upper()
    lines = textwrap.wrap(clean_text, width=20)[:3]
    headline_font = load_font(78)

    y_cursor = int(height * 0.52)
    for line in lines:
        # Heavy drop shadow
        draw.text((78, y_cursor + 5), line, fill=(0, 0, 0), font=headline_font)
        draw.text((74, y_cursor), line, fill=(245, 242, 232), font=headline_font)
        y_cursor += 92

    img.save(out_path, format="PNG", optimize=True)
    return {
        "width": width,
        "height": height,
        "fallback": False,
        "renderer": "pillow",
        "overlay_text": overlay_text,
        "bytes": out_path.stat().st_size,
    }


def _png_chunk(chunk_type: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(chunk_type + data) & 0xFFFFFFFF
    return struct.pack("!I", len(data)) + chunk_type + data + struct.pack("!I", crc)


def render_stdlib_png_fallback(
    out_path: pathlib.Path,
    overlay_text: str,
    width: int,
    height: int,
) -> dict[str, Any]:
    """Generate a valid dark-aesthetic RGB PNG using only Python stdlib (zlib + struct)."""
    signature = b"\x89PNG\r\n\x1a\n"
    ihdr_data = struct.pack("!IIBBBBB", width, height, 8, 2, 0, 0, 0)

    # Build a dark charcoal-crimson frame with an accent stripe (compresses to ~3 KB)
    raw_rows = bytearray()
    for y in range(height):
        raw_rows.append(0)  # Filter type 0 (None)
        if 48 <= y <= 56 or height - 56 <= y <= height - 48:
            row_pixel = bytes((185, 28, 38))
        elif y % 4 == 0:
            row_pixel = bytes((10, 11, 15))
        else:
            row_pixel = bytes((18, 19, 26))
        raw_rows.extend(row_pixel * width)

    idat_data = zlib.compress(bytes(raw_rows), level=6)
    png_bytes = (
        signature
        + _png_chunk(b"IHDR", ihdr_data)
        + _png_chunk(b"IDAT", idat_data)
        + _png_chunk(b"IEND", b"")
    )
    out_path.write_bytes(png_bytes)

    return {
        "width": width,
        "height": height,
        "fallback": True,
        "renderer": "stdlib_png",
        "overlay_text": overlay_text,
        "bytes": len(png_bytes),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="DarkOps Thumbnail Worker (PIL / fallback)")
    parser.add_argument("--job-dir", required=True, help="Diretório raiz do job")
    parser.add_argument("--text", default=None, help="Texto PT-BR para overlay da thumbnail")
    parser.add_argument("--width", type=int, default=1280, help="Largura em pixels")
    parser.add_argument("--height", type=int, default=720, help="Altura em pixels")
    parser.add_argument("--bg", default=None, help="Imagem de fundo opcional")
    args = parser.parse_args()

    job_dir = pathlib.Path(args.job_dir)
    thumbs_dir = job_dir / "thumbs"
    thumbs_dir.mkdir(parents=True, exist_ok=True)

    overlay_text = resolve_overlay_text(job_dir, args.text)
    out_path = thumbs_dir / "thumb_01.png"
    bg_path = pathlib.Path(args.bg) if args.bg else None

    try:
        import PIL  # noqa: F401

        metrics = render_with_pillow(out_path, overlay_text, args.width, args.height, bg_path)
        message = f"Thumbnail renderizada com Pillow ({args.width}x{args.height})"
    except ImportError:
        metrics = render_stdlib_png_fallback(out_path, overlay_text, args.width, args.height)
        message = "Pillow não instalado; gerada thumbnail PNG válida em modo fallback stdlib"

    meta_path = thumbs_dir / "thumb_01_meta.json"
    meta_path.write_text(
        json.dumps(
            {
                "image": str(out_path),
                "overlay_text": overlay_text,
                **metrics,
            },
            ensure_ascii=False,
            indent=2,
        ),
        encoding="utf-8",
    )

    output = {
        "status": "ok",
        "artifacts": [str(out_path), str(meta_path)],
        "metrics": metrics,
        "message": message,
    }
    print(json.dumps(output, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
