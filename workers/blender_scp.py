#!/usr/bin/env python3
"""DarkOps Python Worker: Blender 3D / HyperFrames render orchestrator.

Contract:
    python3 workers/blender_scp.py --job-dir <path> [--mode preview|final] [--blend-file <path>]

Emits a single WorkerOutput JSON object to stdout:
    {"status": "ok", "artifacts": [...], "metrics": {...}, "message": "..."}
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import shutil
import subprocess
import sys
from typing import Any


def load_shots(job_dir: pathlib.Path) -> list[dict[str, Any]]:
    flow_manifest = job_dir / "visuals" / "flow" / "flow_manifest.json"
    if flow_manifest.is_file():
        try:
            data = json.loads(flow_manifest.read_text(encoding="utf-8"))
            scenes = data.get("scenes", [])
            if isinstance(scenes, list) and scenes:
                return [
                    {
                        "shot_id": str(s.get("scene_id", f"shot_{i:02d}")),
                        "duration_sec": float(s.get("duration_hint_sec", 6)),
                        "camera": "pov_handheld_rig",
                        "prompt_ref": str(s.get("prompt", ""))[:200],
                    }
                    for i, s in enumerate(scenes, start=1)
                ]
        except Exception:
            pass

    script_path = job_dir / "03_script_and_risk.json"
    if script_path.is_file():
        try:
            data = json.loads(script_path.read_text(encoding="utf-8"))
            blocks = data.get("blocks") or data.get("scenes") or []
            if isinstance(blocks, list) and blocks:
                return [
                    {
                        "shot_id": f"shot_{i:02d}",
                        "duration_sec": 6.0,
                        "camera": "pov_handheld_rig",
                        "prompt_ref": str(b)[:200],
                    }
                    for i, b in enumerate(blocks, start=1)
                ]
        except Exception:
            pass

    return [
        {
            "shot_id": "shot_01",
            "duration_sec": 6.0,
            "camera": "pov_corridor_entry",
            "prompt_ref": "Entrada no corredor de contenção com iluminação vermelha",
        },
        {
            "shot_id": "shot_02",
            "duration_sec": 6.0,
            "camera": "pov_containment_glass",
            "prompt_ref": "Aproximação da janela blindada da câmara",
        },
        {
            "shot_id": "shot_03",
            "duration_sec": 6.0,
            "camera": "pov_cctv_cutaway",
            "prompt_ref": "Corte para monitor CCTV granulado com timestamp",
        },
    ]


def resolve_blend_template(job_dir: pathlib.Path, explicit_blend: str | None) -> pathlib.Path | None:
    candidates: list[pathlib.Path] = []
    if explicit_blend:
        candidates.append(pathlib.Path(explicit_blend))
    env_blend = os.environ.get("DARKOPS_BLENDER_TEMPLATE")
    if env_blend:
        candidates.append(pathlib.Path(env_blend))
    candidates.append(job_dir / "scene.blend")

    for candidate in candidates:
        if candidate.is_file():
            return candidate
    return None


def main() -> int:
    parser = argparse.ArgumentParser(description="DarkOps Blender Render Worker")
    parser.add_argument("--job-dir", required=True, help="Diretório raiz do job")
    parser.add_argument(
        "--mode",
        choices=("preview", "final"),
        default="preview",
        help="Perfil de renderização (preview ou final)",
    )
    parser.add_argument("--blend-file", default=None, help="Caminho opcional de template .blend")
    parser.add_argument("--fps", type=int, default=24, help="Taxa de quadros alvo")
    args = parser.parse_args()

    job_dir = pathlib.Path(args.job_dir)
    render_dir = job_dir / "renders" / args.mode
    render_dir.mkdir(parents=True, exist_ok=True)

    is_final = args.mode == "final"
    width, height = (1920, 1080) if is_final else (960, 540)
    samples = 64 if is_final else 16
    shots = load_shots(job_dir)
    total_duration_sec = sum(float(s.get("duration_sec", 6.0)) for s in shots)

    audio_master = job_dir / "audio" / "master.wav"
    render_plan = {
        "render_profile": args.mode,
        "engine": "CYCLES" if is_final else "BLENDER_EEVEE_NEXT",
        "resolution": {"width": width, "height": height},
        "fps": args.fps,
        "samples": samples,
        "total_duration_sec": total_duration_sec,
        "audio_sync_source": str(audio_master) if audio_master.is_file() else None,
        "output_dir": str(render_dir),
        "shots": shots,
    }

    plan_path = render_dir / "render_plan.json"
    plan_path.write_text(json.dumps(render_plan, ensure_ascii=False, indent=2), encoding="utf-8")

    blender_bin = shutil.which("blender")
    blend_template = resolve_blend_template(job_dir, args.blend_file)

    artifacts = [str(plan_path)]

    if blender_bin and blend_template:
        driver_script = render_dir / "_darkops_bpy_driver.py"
        output_frame_prefix = render_dir / ("final_" if is_final else "still_")
        driver_code = f"""
import bpy
scene = bpy.context.scene
scene.render.resolution_x = {width}
scene.render.resolution_y = {height}
scene.render.fps = {args.fps}
scene.render.filepath = {str(output_frame_prefix)!r}
if hasattr(scene, "cycles"):
    scene.cycles.samples = {samples}
bpy.ops.render.render(animation={str(is_final)}, write_still={str(not is_final)})
"""
        driver_script.write_text(driver_code.strip() + "\n", encoding="utf-8")

        proc = subprocess.run(
            [
                blender_bin,
                "--background",
                str(blend_template),
                "--python",
                str(driver_script),
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode != 0:
            err_output = {
                "status": "error",
                "artifacts": artifacts,
                "metrics": {
                    "mode": f"blender_{args.mode}",
                    "returncode": proc.returncode,
                },
                "message": f"Blender falhou (exit {proc.returncode}): {proc.stderr.strip()[:500]}",
            }
            print(json.dumps(err_output, ensure_ascii=False))
            return proc.returncode

        rendered_files = sorted(
            str(p)
            for p in render_dir.iterdir()
            if p.is_file() and p.suffix.lower() in {".png", ".jpg", ".mp4", ".mkv", ".avi"}
        )
        artifacts.extend(rendered_files)
        output = {
            "status": "ok",
            "artifacts": artifacts,
            "metrics": {
                "mode": f"blender_{args.mode}",
                "render_profile": args.mode,
                "blender_available": True,
                "blend_template": str(blend_template),
                "resolution": f"{width}x{height}",
                "fps": args.fps,
                "samples": samples,
                "shot_count": len(shots),
                "rendered_files": len(rendered_files),
            },
            "message": f"Renderização Blender ({args.mode}) concluída com {len(rendered_files)} arquivo(s)",
        }
        print(json.dumps(output, ensure_ascii=False))
        return 0

    meta_path = render_dir / "render_metadata.json"
    meta_path.write_text(
        json.dumps(
            {
                "mode": "dry_run_manifest",
                "render_profile": args.mode,
                "blender_available": bool(blender_bin),
                "blend_template_found": bool(blend_template),
                "plan_path": str(plan_path),
                "note": "Instale o Blender e forneça scene.blend (ou --blend-file) para renderização real.",
            },
            ensure_ascii=False,
            indent=2,
        ),
        encoding="utf-8",
    )
    artifacts.append(str(meta_path))

    output = {
        "status": "ok",
        "artifacts": artifacts,
        "metrics": {
            "mode": "dry_run_manifest",
            "render_profile": args.mode,
            "blender_available": bool(blender_bin),
            "blend_template_found": bool(blend_template),
            "resolution": f"{width}x{height}",
            "fps": args.fps,
            "samples": samples,
            "shot_count": len(shots),
            "total_duration_sec": total_duration_sec,
        },
        "message": (
            f"Plano de renderização ({args.mode}) salvo em modo dry_run_manifest "
            f"({len(shots)} shots, {width}x{height}@{args.fps}fps)"
        ),
    }
    print(json.dumps(output, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
