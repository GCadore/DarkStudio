#!/usr/bin/env python3
"""DarkOps Python Worker: Visual scene prompt builder & Playwright Flow automation hook.

Contract:
    python3 workers/flow_playwright.py --job-dir <path> [--max-scenes 6]

Emits a single WorkerOutput JSON object to stdout:
    {"status": "ok", "artifacts": [...], "metrics": {...}, "message": "..."}
"""

from __future__ import annotations

import argparse
import importlib.util
import json
import os
import pathlib
import re
import sys
from typing import Any


def load_context(job_dir: pathlib.Path) -> tuple[str, list[dict[str, Any]]]:
    topic = "Anomalia SCP em contenção"
    scenes: list[dict[str, Any]] = []

    script_path = job_dir / "03_script_and_risk.json"
    if script_path.is_file():
        try:
            data = json.loads(script_path.read_text(encoding="utf-8"))
            if isinstance(data, dict):
                if isinstance(data.get("topic"), str) and data["topic"].strip():
                    topic = data["topic"].strip()
                elif isinstance(data.get("title"), str) and data["title"].strip():
                    topic = data["title"].strip()

                blocks = data.get("blocks") or data.get("scenes") or []
                if isinstance(blocks, list):
                    for idx, block in enumerate(blocks, start=1):
                        if isinstance(block, dict):
                            text = str(
                                block.get("visual_cue")
                                or block.get("text")
                                or block.get("narration")
                                or ""
                            ).strip()
                            scene_id = str(block.get("id") or f"scene_{idx:02d}")
                        else:
                            text = str(block).strip()
                            scene_id = f"scene_{idx:02d}"
                        if text:
                            scenes.append({"scene_id": scene_id, "source_text": text[:280]})
        except Exception:
            pass

    if not scenes:
        dossier_path = job_dir / "02_dossier.md"
        if dossier_path.is_file():
            raw = dossier_path.read_text(encoding="utf-8")
            heading_match = re.search(r"^#\s+(.+)$", raw, flags=re.MULTILINE)
            if heading_match:
                topic = heading_match.group(1).strip()
            paragraphs = [
                p.strip()
                for p in re.split(r"\n\s*\n", raw)
                if p.strip() and not p.strip().startswith("#")
            ]
            for idx, para in enumerate(paragraphs[:6], start=1):
                scenes.append({"scene_id": f"scene_{idx:02d}", "source_text": para[:280]})

    return topic, scenes


def build_scene_prompts(
    topic: str,
    raw_scenes: list[dict[str, Any]],
    max_scenes: int,
) -> list[dict[str, Any]]:
    base_style = (
        "cinematic dark sci-fi horror, first-person POV bodycam footage, "
        "concrete underground containment facility, volumetric emergency red lighting, "
        "photorealistic 35mm grain, moody shadows, no text, no watermark"
    )
    negative_prompt = (
        "cartoon, anime, bright daylight, text, watermark, logo, gore, explicit blood"
    )

    if not raw_scenes:
        defaults = [
            "Corredor de contenção subterrâneo mal iluminado com sirene âmbar piscando ao fundo",
            "Porta blindada de aço com visor estreito e névoa fria escapando pela fresta",
            "Sala de monitoramento com telas CRT granuladas mostrando câmeras de segurança",
            "Visão em primeira pessoa entrando na câmara de contenção sob luz de emergência",
        ]
        raw_scenes = [
            {"scene_id": f"scene_{idx:02d}", "source_text": desc}
            for idx, desc in enumerate(defaults, start=1)
        ]

    prompts: list[dict[str, Any]] = []
    for idx, item in enumerate(raw_scenes[:max_scenes], start=1):
        cue = item["source_text"]
        prompts.append(
            {
                "index": idx,
                "scene_id": item["scene_id"],
                "topic": topic,
                "prompt": f"{topic} — {cue}. Style: {base_style}",
                "negative_prompt": negative_prompt,
                "aspect_ratio": "16:9",
                "duration_hint_sec": 8,
            }
        )
    return prompts


def run_playwright_hook(
    flow_dir: pathlib.Path,
    prompts: list[dict[str, Any]],
) -> tuple[list[str], dict[str, Any], str]:
    from playwright.sync_api import sync_playwright

    target_url = os.environ.get("DARKOPS_FLOW_URL", "about:blank")
    captured_artifacts: list[str] = []

    with sync_playwright() as p:
        browser = p.chromium.launch(headless=True)
        try:
            page = browser.new_page(viewport={"width": 1280, "height": 720})
            page.goto(target_url, wait_until="domcontentloaded", timeout=15000)
            shot_path = flow_dir / "flow_session_preview.png"
            page.screenshot(path=str(shot_path))
            captured_artifacts.append(str(shot_path))
        finally:
            browser.close()

    return (
        captured_artifacts,
        {
            "mode": "playwright_browser",
            "target_url": target_url,
            "scene_count": len(prompts),
            "playwright_available": True,
            "browser_enabled": True,
        },
        f"Hook Playwright executado ({len(prompts)} cenas preparadas)",
    )


def main() -> int:
    parser = argparse.ArgumentParser(description="DarkOps Flow Visuals Worker")
    parser.add_argument("--job-dir", required=True, help="Diretório raiz do job")
    parser.add_argument("--max-scenes", type=int, default=6, help="Número máximo de cenas")
    args = parser.parse_args()

    job_dir = pathlib.Path(args.job_dir)
    flow_dir = job_dir / "visuals" / "flow"
    flow_dir.mkdir(parents=True, exist_ok=True)

    topic, raw_scenes = load_context(job_dir)
    prompts = build_scene_prompts(topic, raw_scenes, max(1, args.max_scenes))

    has_playwright = importlib.util.find_spec("playwright") is not None
    browser_enabled = os.environ.get("DARKOPS_ENABLE_BROWSER", "0") == "1"

    manifest = {
        "topic": topic,
        "mode": "playwright_browser" if (has_playwright and browser_enabled) else "manifest_dry_run",
        "scene_count": len(prompts),
        "scenes": prompts,
    }
    manifest_path = flow_dir / "flow_manifest.json"
    manifest_path.write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8")

    artifacts = [str(manifest_path)]
    metrics: dict[str, Any] = {
        "mode": "manifest_dry_run",
        "scene_count": len(prompts),
        "playwright_available": has_playwright,
        "browser_enabled": browser_enabled,
    }
    message = f"Manifesto visual Flow gerado com {len(prompts)} prompts (modo dry-run)"

    if has_playwright and browser_enabled:
        try:
            extra_artifacts, browser_metrics, browser_msg = run_playwright_hook(flow_dir, prompts)
            artifacts.extend(extra_artifacts)
            metrics = browser_metrics
            message = browser_msg
        except Exception as exc:
            metrics["mode"] = "manifest_dry_run"
            metrics["browser_fallback_reason"] = str(exc)
            message = (
                f"Playwright indisponível em runtime ({exc}); "
                f"mantido manifesto estruturado com {len(prompts)} cenas"
            )

    output = {
        "status": "ok",
        "artifacts": artifacts,
        "metrics": metrics,
        "message": message,
    }
    print(json.dumps(output, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
