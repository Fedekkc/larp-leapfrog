#!/usr/bin/env python3
"""larp-leapfrog 3: el presupuesto de GPU por efecto, de las lineas "the card's time per frame" de logs/native.log (docs/LEAPFROG3-COSTO.md).

    python tools/leapfrog3/cost.py logs/native.log [--json]

watch.py promedia todas las muestras; aca solo cuentan las tomadas en el mundo (las del menu y la pausa tienen una decena de listas y un
cuadro de 25 ms que no es del juego), se suma lo que la linea no nombra ("N ms of it in K kinds more than these") y cada clase de trabajo
va a un efecto. Las muestras se separan en tres estados: antes de que Windows sacara memoria de la placa, despues, y con otra resolucion
interna que la del arranque. Solo biblioteca estandar.
"""
import argparse
import json
import re
import sys
from collections import defaultdict

import watch

WORKED = re.compile(r"the graphics queue worked ([\d.]+) ms of ([\d.]+) in (\d+) lists(?:, ([\d.]+) ms of it in (\d+) kinds more than these)?")
KIND = re.compile(r"\| ([\d.]+) ms \(([\d.]+)x\) ([^|;]+)")
DRAWS_INTO = re.compile(r"draws\s+to \[([^\]]*)\]")
SCALE = re.compile(r"upscaler: (?:from now on )?\w+, the engine draws ([\d.]+) of the output")
# Con menos listas la muestra es del menu o de la pausa (alli hay ~10; en el mundo, de 38 a 63).
WORLD_LISTS = 20

# Las palabras de fork_passes.rs (group_of), en su orden: el primero que entra.
WORDS = [
    ("post", ["scenecolortemporalresolve", "taa2_", "bloom", "tonemap", "luminancebilateral", "depthupscale", "disocclusion"]),
    ("rays_shadows", ["rtshadow", "rtdistant", "raytraceshadow", "traceshadowrays", "laserlight", "rtclassification", "balancertcost"]),
    ("rays_gi", ["screenprobes_tracerays", "ppr_raytrace", "gathervbuffer", "deferredgather", "irradiancecache_shadowtrace"]),
    ("rays_reflections", ["raytracevbuffer", "gatheralphavbuffer", "rayprepass", "raytracingresolve"]),
    ("rays_other", ["collisionraytraced", "computeclosestdepth", "raytraced_name", "collecttriangles"]),
    ("water", ["water", "transmissionvolumetrics", "tv_tiled", "facingcount", "classifytilesoptimised", "singlerender"]),
    ("volumetrics", ["raymarch", "volumetric", "inscattering", "density", "cloud", "diffusionhierarchy"]),
    ("shadows", ["shadow", "rasterclassification", "screenspaceonly"]),
    ("gi", ["screenprobes", "finalgather", "irradiancecache", "primary_register", "lightprobes", "ambientmap", "bentcones", "feedbacklist", "svgf", "primary_shade"]),
    ("reflections", ["reflections_", "temporalresolve", "spatialfilter", "raybin", "raybudget", "sortraytiles", "generateraycoords", "variancefilter"]),
    ("lighting", ["gather_classified", "lightloop", "lightgrid", "lightmap", "tileclassification", "tileclassify", "tiling_generate", "skyradiance"]),
    ("culling", ["batchcull", "culling", "scanmip", "mergequads", "emit_static", "visibility", "drawbatch"]),
    ("geometry", ["projdecal", "materialmasks", "skinning", "interpolatestrands"]),
    ("post", ["exposure", "blur", "poweroftwo"]),
    ("transparency", ["transmission"]),
]

# Grupo de fork_passes.rs -> efecto, como lo ve quien juega.
EFFECT = {
    "volumetrics": "niebla y luz volumetrica",
    "gi": "luz indirecta (GI)", "rays_gi": "luz indirecta (GI)",
    "rays_reflections": "reflejos", "reflections": "reflejos",
    "rays_shadows": "sombras", "shadows": "sombras",
    "lighting": "luces directas (tiles)",
    "water": "agua",
    "post": "post (TAA, bloom, tono)",
    "geometry": "geometria (G-buffer, piel, pelo)", "culling": "geometria (G-buffer, piel, pelo)",
    "rays_other": "estructuras de rayos (BVH)",
}
TAIL = "sin nombrar en la linea (cola)"
UNNAMED = "computo sin nombre"
OURS = "upscaler y generador (listas propias)"
COPIES = "copias, clears y layouts"


def group_of(program):
    program = program.lower()
    return next((group for group, words in WORDS if any(word in program for word in words)), "compute_other")


def effect_of(kind, known):
    """El efecto de una clase de trabajo de la linea del motor."""
    if m := watch.PROGRAM.search(kind):
        name = known.get(m[1])
        return UNNAMED if name is None else EFFECT.get(group_of(name), "otro computo")
    if m := DRAWS_INTO.match(kind):
        into = [t.split(":")[-1] for t in m[1].split()]
        colours = sum(t == "Target" for t in into)
        if colours == 0:
            return "sombras"  # (mapas de sombra y pre-pases de profundidad: sin color)
        if colours >= 3:
            return "geometria (G-buffer, piel, pelo)"
        return "draws a 1-2 targets (transparentes, post, HUD)"
    if kind == "structures for rays":
        return "estructuras de rayos (BVH)"
    if kind in ("copies", "clears", "rows for the title's processor", "back to the layouts between lists"):
        return COPIES
    return OURS


def samples(lines):
    """Cada muestra del reloj del motor: cuando, de cuantas listas, la escala interna vigente, y los ms por clase y por efecto."""
    log = watch.read(lines)
    known = watch.names()
    # (La escala interna vigente en cada momento: la del arranque, y las que el jugador eligio despues.)
    scales, first = [], None
    for raw in lines:
        line = watch.ANSI.sub("", raw)
        now = watch.seconds(line)
        first = now if first is None and now is not None else first
        if (m := SCALE.search(line)) and now is not None:
            scales.append((now - first, float(m[1])))
    found = []
    for at, text in log["clock"]:
        m = WORKED.search(text)
        if not m:
            continue
        worked, frame, lists, tail = float(m[1]), float(m[2]), int(m[3]), float(m[4] or 0)
        kinds, effects = defaultdict(float), defaultdict(float)
        for ms, _, kind in KIND.findall(text.split(" the compute queue worked")[0]):
            kind = re.sub(r"tex[0-9]+:", "", kind.strip())
            label = watch.PROGRAM.sub(lambda p: f"{known[p[1]]}:{p[1]}" if p[1] in known else p[0], kind)
            kinds[label] += float(ms)
            effects[effect_of(kind, known)] += float(ms)
        effects[TAIL] += tail
        scale = next((s for since, s in reversed(scales) if since <= at), None)
        found.append({"at": at, "lists": lists, "frame": frame, "worked": worked, "tail": tail, "scale": scale, "kinds": dict(kinds), "effects": dict(effects)})
    _, _, turned = watch.minutes_of_fps(log)
    rows = watch.last_session(log["watch"])
    if rows and (told := watch.number(rows[-1].get("demoted_at_s"))) is not None:
        turned = told
    return found, turned


def mean(of, key):
    sums = defaultdict(float)
    for s in of:
        for name, ms in s[key].items():
            sums[name] += ms
    return {name: ms / len(of) for name, ms in sums.items()} if of else {}


def analyse(lines):
    lines = list(lines)
    found, turned = samples(lines)
    world = [s for s in found if s["lists"] > WORLD_LISTS]
    first = world[0]["scale"] if world else None
    states = {
        "antes": [s for s in world if s["scale"] == first and (turned is None or s["at"] < turned)],
        "despues": [s for s in world if s["scale"] == first and turned is not None and s["at"] >= turned],
        "otra_escala": [s for s in world if s["scale"] != first],
    }
    out = {"muestras": len(found), "en_el_mundo": len(world), "escala_inicial": first, "democion_s": turned, "estados": {}}
    for name, of in states.items():
        n = len(of)
        out["estados"][name] = {
            "muestras": n,
            "escalas": sorted({s["scale"] for s in of if s["scale"] is not None}),
            "cuadro_ms": sum(s["frame"] for s in of) / n if n else None,
            "gpu_ms": sum(s["worked"] for s in of) / n if n else None,
            "efectos": mean(of, "effects"),
            "clases": mean(of, "kinds"),
        }
    return out


def report(result):
    states = result["estados"]
    if not result["en_el_mundo"]:
        return "No hay muestras del reloj del motor tomadas en el mundo: nada que repartir."
    out = [f"Muestras del reloj del motor: {result['muestras']}, {result['en_el_mundo']} en el mundo (mas de {WORLD_LISTS} listas por cuadro); escala interna inicial {result['escala_inicial']}"]
    names = ["antes", "despues", "otra_escala"]
    head = ["", *(f"{n} (n={states[n]['muestras']})" for n in names)]
    rows = [["cuadro ms", *(watch.cell(states[n]["cuadro_ms"], 1) for n in names)], ["GPU con listas nuestras ms", *(watch.cell(states[n]["gpu_ms"], 1) for n in names)]]
    out += ["", watch.grid(head, rows), ""]
    for key, title, top in (("efectos", "Por efecto (ms por cuadro y % del trabajo de la GPU)", 99), ("clases", "Las clases de trabajo mas caras (ms por cuadro)", 24)):
        order = sorted({k for n in names for k in states[n][key]}, key=lambda k: -max(states[n][key].get(k, 0.0) for n in names))[:top]
        rows = []
        for k in order:
            cells = []
            for n in names:
                ms, gpu = states[n][key].get(k, 0.0), states[n]["gpu_ms"]
                cells.append("-" if not states[n]["muestras"] else f"{ms:.2f}" + (f" ({100 * ms / gpu:.0f}%)" if key == "efectos" and gpu else ""))
            rows.append([*cells, k])
        out += [title, "", watch.grid([*names, ""], rows), ""]
    out.append("(antes / despues de la primera democion sostenida, con la escala interna del arranque; otra_escala: lo que se midio con otra. Lo que no")
    out.append(" estuvo entre los nombrados de una muestra cuenta 0 y esta en la cola.)")
    return "\n".join(out)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("log", help="logs/native.log")
    parser.add_argument("--json", action="store_true", help="todo en JSON")
    args = parser.parse_args()
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    with open(args.log, encoding="utf-8", errors="replace") as file:
        result = analyse(file)
    print(json.dumps(result, indent=2, ensure_ascii=False) if args.json else report(result))


if __name__ == "__main__":
    main()
