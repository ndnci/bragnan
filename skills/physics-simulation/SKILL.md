---
name: physics-simulation
description: "Simulates objects and machines that move, fall and touch with MuJoCo, and shows the result as a 3D scene to play back."
tools: [workshop_run, workshop_files, workshop_batch, view_help]
category: data
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: simulation
---

1. Say in one line what is simulated, with its sizes, masses and what you assume (friction, no air). Ask only for what changes the answer.
2. Work in the workshop with `workshop_run` and `$KIT_SIMULATION/bin/python`. Describe the world in MJCF (metres, kilograms, seconds, z up) and load it with `mujoco.MjModel.from_xml_string`. There is no screen and no graphics card: do not render, record positions instead.
3. Run it with the script below, then check it before you believe it: energy does not grow by itself, nothing goes through the ground, halving `timestep` gives the same result. Say so when it does not.
4. Copy the scene to the person's files with `workshop_files`, named `<what>.scene.json`, and show it in the answer with its file id: a `view:scene` block whose body is `{"title": "…", "file": "<id>"}`. A few bodies over a few seconds can be written straight in the block (`view_help` for `scene`).
5. Give the figures that answer the question (speed, force, time, distance) with their units beside the scene, as a chart when they change over time.
6. Compare variants with `workshop_batch`. Say what a simulation cannot tell: real materials, wear and play are not in it.

```python
import json
import mujoco
import numpy as np

SHAPES = {2: "sphere", 3: "capsule", 5: "cylinder", 6: "box", 7: "mesh", 0: "plane"}

def record(model, data, seconds, path, title="", fps=30, step=None):
    """Runs the simulation and writes what moved as a .scene.json file."""
    geoms = [g for g in range(model.ngeom) if int(model.geom_type[g]) in SHAPES]
    bodies = []
    for g in geoms:
        shape, size = SHAPES[int(model.geom_type[g])], model.geom_size[g].tolist()
        # MuJoCo gives halves; a scene gives whole lengths.
        body = {"shape": shape, "size": {
            "sphere": size[:1], "box": [2 * s for s in size],
            "plane": [2 * (s or 5) for s in size[:2]],
        }.get(shape, [size[0], 2 * size[1]])}
        if shape == "mesh":
            m = model.geom_dataid[g]
            v, n = model.mesh_vertadr[m], model.mesh_vertnum[m]
            f, k = model.mesh_faceadr[m], model.mesh_facenum[m]
            body = {"shape": "mesh", "points": model.mesh_vert[v:v + n].round(5).tolist(),
                    "faces": model.mesh_face[f:f + k].tolist()}
        if name := model.geom(g).name:
            body["label"] = name
        r, gr, b, _ = model.geom_rgba[g]
        if (r, gr, b) != (0.5, 0.5, 0.5):
            body["color"] = "#%02x%02x%02x" % tuple(round(255 * c) for c in (r, gr, b))
        body["path"] = []
        bodies.append(body)
    mujoco.mj_forward(model, data)
    for frame in range(int(seconds * fps) + 1):
        while data.time < frame / fps:
            if step:
                step(model, data)  # sets data.ctrl
            mujoco.mj_step(model, data)
        for body, g in zip(bodies, geoms):
            quat = np.zeros(4)
            mujoco.mju_mat2Quat(quat, data.geom_xmat[g])
            body["path"].append([round(float(x), 4) for x in (*data.geom_xpos[g], *quat)])
    for body in bodies:
        if all(p == body["path"][0] for p in body["path"]):  # what never moves is said once
            first = body.pop("path")[0]
            body["at"], body["turn"] = first[:3], first[3:]
    with open(path, "w") as out:
        json.dump({"title": title, "fps": fps, "bodies": bodies}, out, separators=(",", ":"))
```
