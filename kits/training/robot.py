"""Has a robot learn by trying, in a simulation, in a workshop of its own, without network (ADR-0114).

Bragnan runs `python robot.py step` again and again until it answers `"done": true`. Each step tries for about
a minute and a half and keeps where it is, so that a command that is stopped or a server that restarts costs
one step. `python robot.py skip` goes on with half of the processors, after a step that took too much.

The method is augmented random search (Mania, Guy and Recht, 2018): change the controller a little at random, in
one way and in the opposite one, keep what went further. The controller is one table of numbers, so that it is
small, quick on a processor, and can be read. It is measured at the end in tries it never made, beside a robot
that does nothing, and once more in worlds that are a little different. Every answer is one line of JSON.
"""

import json
import math
import multiprocessing
import os
import sys
import time

# One processor for each try: numpy would start as many threads as there are, for tables this small.
os.environ.setdefault("OPENBLAS_NUM_THREADS", "1")
os.environ.setdefault("OMP_NUM_THREADS", "1")
os.environ.setdefault("MKL_NUM_THREADS", "1")

import gymnasium
import mujoco
import numpy as np

SEED = 7
STEP_SECONDS = 90
MEASURED = 20
SCENE_SECONDS = 12
SCENE_FPS = 25
# How far a world may differ: masses, friction and joints, each by up to this much.
CHANGE = 0.2

# directions tried at once, how many of them count, size of a stride, size of a change
TASKS = {
    "balance": {"world": "InvertedPendulum-v5", "score": "seconds", "search": (8, 4, 0.02, 0.03)},
    "swim": {"world": "Swimmer-v5", "score": "metres", "search": (4, 2, 0.02, 0.015)},
    "run": {"world": "HalfCheetah-v5", "score": "metres", "search": (32, 8, 0.02, 0.03)},
    "hop": {"world": "Hopper-v5", "score": "metres", "search": (16, 8, 0.01, 0.025), "alive": True},
    "walk": {"world": "Walker2d-v5", "score": "metres", "search": (40, 30, 0.025, 0.03), "alive": True},
}


class Refused(Exception):
    """Nothing can be learned; the code is a text of the app."""


def load(name):
    with open(name, encoding="utf-8") as f:
        return json.load(f)


def save(name, value):
    with open(name + ".tmp", "w", encoding="utf-8") as f:
        json.dump(value, f, allow_nan=False, separators=(",", ":"))
    os.replace(name + ".tmp", name)


# ── The world ──


def a_world(task):
    # Staying up is not an aim of its own for those that must go somewhere: standing still would be enough.
    more = {"healthy_reward": 0.0} if TASKS[task].get("alive") else {}
    return gymnasium.make(TASKS[task]["world"], **more)


class Changed:
    """The same world with other masses, friction and joints, until it is left."""

    KEYS = ("body_mass", "body_inertia", "geom_friction", "dof_damping")

    def __init__(self, env, rng):
        self.model, self.rng = env.unwrapped.model, rng

    def __enter__(self):
        self.kept = {k: getattr(self.model, k).copy() for k in self.KEYS}
        by = lambda n: self.rng.uniform(1 - CHANGE, 1 + CHANGE, n)
        mass = by(self.model.nbody)
        self.model.body_mass[:] *= mass
        self.model.body_inertia[:] *= mass[:, None]
        self.model.geom_friction[:, 0] *= by(1)
        self.model.dof_damping[:] *= by(self.model.nv)

    def __exit__(self, *_):
        for k, v in self.kept.items():
            getattr(self.model, k)[:] = v


class Same:
    def __enter__(self):
        pass

    def __exit__(self, *_):
        pass


def one_try(env, weights, mean, std, seed, changed=False, watch=None):
    """One episode: its reward, how far, how long, whether it fell, and what was observed."""
    low, high = env.action_space.low, env.action_space.high
    seen_sum = np.zeros(env.observation_space.shape[0])
    seen_square = np.zeros_like(seen_sum)
    with Changed(env, np.random.default_rng(seed)) if changed else Same():
        now, _ = env.reset(seed=seed)
        data = env.unwrapped.data
        start, reward, steps, fell = float(data.qpos[0]), 0.0, 0, False
        if watch:
            watch(env)
        while True:
            seen_sum += now
            seen_square += now * now
            action = np.clip(weights @ ((now - mean) / std), low, high)
            now, got, fell, over, _ = env.step(action.astype(env.action_space.dtype))
            reward += float(got)
            steps += 1
            if watch:
                watch(env)
            if fell or over or not np.isfinite(now).all():
                break
        metres = float(data.qpos[0]) - start
    return {
        "reward": reward if math.isfinite(reward) else -1e9,
        "metres": metres if math.isfinite(metres) else 0.0,
        "seconds": steps * float(env.unwrapped.dt),
        "fell": bool(fell),
        "steps": steps,
        "seen": (seen_sum, seen_square),
    }


ENV = None


def enter(task):
    global ENV
    ENV = a_world(task)


def do_try(args):
    return one_try(ENV, *args)


class Many:
    """Several tries at once, one for each processor."""

    def __init__(self, task, workers):
        self.task, self.workers, self.pool = task, workers, None

    def __enter__(self):
        if self.workers > 1:
            self.pool = multiprocessing.get_context("fork").Pool(self.workers, enter, (self.task,))
        else:
            enter(self.task)
        return self

    def __exit__(self, *_):
        if self.pool:
            self.pool.terminate()
            self.pool.join()

    def __call__(self, tries):
        if self.pool:
            return self.pool.map(do_try, tries, chunksize=max(1, len(tries) // (4 * self.workers)))
        return [do_try(t) for t in tries]


def processors():
    here = len(os.sched_getaffinity(0))
    try:
        with open("/sys/fs/cgroup/cpu.max", encoding="ascii") as f:
            most, period = f.read().split()
        if most != "max":
            here = min(here, max(1, round(int(most) / int(period))))
    except (OSError, ValueError):
        pass
    return max(1, min(here, 8))


# ── What is learned ──


class Learned:
    """The table of numbers, and what is usual among what the robot observes."""

    def __init__(self, task):
        env = a_world(task)
        self.shape = (env.action_space.shape[0], env.observation_space.shape[0])
        env.close()
        self.weights = np.zeros(self.shape)
        self.count = 0.0
        self.sum = np.zeros(self.shape[1])
        self.square = np.zeros(self.shape[1])

    def usual(self):
        if self.count < 2:
            return np.zeros(self.shape[1]), np.ones(self.shape[1])
        mean = self.sum / self.count
        std = np.sqrt(np.maximum(self.square / self.count - mean * mean, 0))
        return mean, np.where(std < 1e-6, 1.0, std)

    def saw(self, tries):
        for t in tries:
            self.count += t["steps"]
            self.sum += t["seen"][0]
            self.square += t["seen"][1]


def keep_arrays(learned, best):
    with open("learned.npz.tmp", "wb") as f:
        np.savez(f, weights=learned.weights, count=learned.count, sum=learned.sum, square=learned.square,
                 best=best[0], best_mean=best[1], best_std=best[2])
    os.replace("learned.npz.tmp", "learned.npz")


def read_arrays(task):
    learned = Learned(task)
    if not os.path.exists("learned.npz"):
        return learned, (learned.weights.copy(), *learned.usual())
    with np.load("learned.npz") as kept:
        for k in ("weights", "sum", "square"):
            setattr(learned, k, kept[k].copy())
        learned.count = float(kept["count"])
        return learned, (kept["best"].copy(), kept["best_mean"].copy(), kept["best_std"].copy())


def one_round(many, task, learned, number, varied):
    """Tries changes both ways, and moves towards those that went further."""
    ways, count, stride, size = TASKS[task]["search"]
    rng = np.random.default_rng([SEED, number])
    changes = rng.standard_normal((ways, *learned.shape))
    mean, std = learned.usual()
    first = 1_000_000 + number * ways
    tries = many([
        (learned.weights + side * size * change, mean, std, first + i, varied)
        for i, change in enumerate(changes) for side in (1, -1)
    ])
    learned.saw(tries)
    rewards = np.array([t["reward"] for t in tries]).reshape(ways, 2)
    best = np.argsort(-rewards.max(axis=1))[:count]
    spread = rewards[best].std()
    if spread > 1e-9:
        towards = np.tensordot(rewards[best, 0] - rewards[best, 1], changes[best], axes=1)
        learned.weights = learned.weights + stride / (count * spread) * towards
    return len(tries)


def median(tries, key):
    return float(np.median([t[key] for t in tries]))


def learn(job, state, seconds):
    """Goes on trying for this long."""
    task = job["task"]
    score = TASKS[task]["score"]
    learned, best = read_arrays(task)
    began = time.monotonic()
    looked = began - 60
    with Many(task, state["workers"]) as many:
        while True:
            now = time.monotonic()
            last = now - began >= seconds
            # A look at the controller itself, without the changes, from time to time and at the end.
            if last or now - looked >= max(3.0, seconds / 12):
                mean, std = learned.usual()
                seen = many([(learned.weights, mean, std, 500 + i) for i in range(8)])
                at = state["seconds"] + now - began
                state["curve"].append([round(at, 1), round(median(seen, score), 3)])
                reward = float(np.mean([t["reward"] for t in seen]))
                if state["best"] is None or reward > state["best"]:
                    state["best"] = reward
                    best = (learned.weights.copy(), mean, std)
                looked = time.monotonic()
            if last:
                break
            state["tries"] += one_round(many, task, learned, state["round"], job["varied"])
            state["round"] += 1
    state["seconds"] += time.monotonic() - began
    keep_arrays(learned, best)


# ── What it is worth ──


def about(tries):
    return {
        "metres": round(median(tries, "metres"), 3),
        "seconds": round(median(tries, "seconds"), 3),
        "fell": sum(t["fell"] for t in tries),
    }


def is_better(score, nothing, trained):
    """Against a robot that does nothing: most of its tries beyond most of the others."""
    a = np.array([t[score] for t in nothing])
    b = np.array([t[score] for t in trained])
    least = 0.5 if score == "metres" else 0.2 * float(np.median(a))
    if np.percentile(b, 25) > np.percentile(a, 75) + least:
        return "yes"
    return "unsure" if np.median(b) > np.percentile(a, 75) + least else "no"


def holds(score, same, changed):
    """Whether it does as well in worlds that are a little different."""
    before, after = median(same, score), median(changed, score)
    if before <= 0 or after >= 0.8 * before:
        return "yes"
    return "partly" if after >= 0.4 * before else "no"


SHAPES = {2: "sphere", 3: "capsule", 5: "cylinder", 6: "box"}


class Camera:
    """Where each part is, `SCENE_FPS` times a second, as a scene an answer plays back (ADR-0112)."""

    def __init__(self):
        self.times, self.places = [], []

    def __call__(self, env):
        at = env.unwrapped.data.time
        if at > SCENE_SECONDS or (self.times and at < len(self.times) / SCENE_FPS - 1e-9):
            return
        model, data = env.unwrapped.model, env.unwrapped.data
        frame = []
        for g in range(model.ngeom):
            quat = np.zeros(4)
            mujoco.mju_mat2Quat(quat, data.geom_xmat[g])
            frame.append([round(float(x), 4) for x in (*data.geom_xpos[g], *quat)])
        self.times.append(at)
        self.places.append(frame)

    def scene(self, model, title):
        bodies, low, high, ground = [], math.inf, -math.inf, None
        for g in range(model.ngeom):
            kind = int(model.geom_type[g])
            path = [frame[g] for frame in self.places]
            if kind == mujoco.mjtGeom.mjGEOM_PLANE:
                ground = path[0]
            if kind not in SHAPES:
                continue
            size = [float(s) for s in model.geom_size[g]]
            # MuJoCo gives halves; a scene gives whole lengths.
            whole = {"sphere": size[:1], "box": [2 * s for s in size]}
            body = {
                "shape": SHAPES[kind],
                "size": [round(s, 4) for s in whole.get(SHAPES[kind], [size[0], 2 * size[1]])],
            }
            red, green, blue, _ = model.geom_rgba[g]
            body["color"] = "#%02x%02x%02x" % tuple(round(255 * float(c)) for c in (red, green, blue))
            if all(p == path[0] for p in path):
                body["at"], body["turn"] = path[0][:3], path[0][3:]
            else:
                body["path"] = path
                low, high = min(low, *(p[0] for p in path)), max(high, *(p[0] for p in path))
            bodies.append(body)
        if ground and low < high:
            long = round(high - low + 6, 2)
            bodies.insert(0, {"shape": "plane", "size": [long, 6.0], "at": [round((low + high) / 2, 2), 0.0, ground[2]]})
        return {"title": title, "fps": SCENE_FPS, "bodies": bodies}


def finish(job, state):
    task = job["task"]
    score = TASKS[task]["score"]
    _, (weights, mean, std) = read_arrays(task)
    idle = np.zeros_like(weights)
    with Many(task, state["workers"]) as many:
        fresh = range(900_000, 900_000 + MEASURED)
        tries = many(
            [(idle, mean, std, s) for s in fresh]
            + [(weights, mean, std, s) for s in fresh]
            + [(weights, mean, std, s, True) for s in fresh]
        )
    nothing, trained, changed = (tries[i * MEASURED:(i + 1) * MEASURED] for i in range(3))

    # The try people see is an ordinary one, neither the best nor the worst.
    usual = sorted(range(MEASURED), key=lambda i: trained[i][score])[MEASURED // 2]
    env, camera = a_world(task), Camera()
    one_try(env, weights, mean, std, fresh[usual], watch=camera)
    save("episode.scene.json", camera.scene(env.unwrapped.model, job["name"]))
    save("policy.json", {
        "about": "action = clip(weights x (observation - mean) / std, low, high)",
        "world": TASKS[task]["world"],
        "made_with": {"gymnasium": gymnasium.__version__, "mujoco": mujoco.__version__},
        "weights": weights.tolist(),
        "mean": mean.tolist(),
        "std": std.tolist(),
        "low": env.action_space.low.tolist(),
        "high": env.action_space.high.tolist(),
    })
    longest = env.spec.max_episode_steps * float(env.unwrapped.dt)
    env.close()
    save("report.json", {
        "score": score,
        "tries": state["tries"],
        "learned_seconds": round(state["seconds"]),
        "measured": MEASURED,
        "longest": round(longest, 2),
        "nothing": about(nothing),
        "trained": about(trained),
        "changed": about(changed),
        "better": is_better(score, nothing, trained),
        "holds": holds(score, trained, changed),
        "curve": thinned(state["curve"]),
    })


def thinned(curve, most=120):
    """Enough points to draw it."""
    if len(curve) <= most:
        return curve
    return [curve[round(i * (len(curve) - 1) / (most - 1))] for i in range(most)]


def the_state():
    if os.path.exists("state.json"):
        return load("state.json")
    return {"seconds": 0.0, "round": 0, "tries": 0, "best": None, "curve": [], "workers": processors()}


def progress(job, state):
    parts = math.ceil(job["seconds"] / STEP_SECONDS) + 1
    part = parts if state.get("done") else min(parts - 1, int(state["seconds"] / STEP_SECONDS + 0.5))
    return {"done": state.get("done", False), "part": part, "parts": parts, "curve": thinned(state["curve"])}


def step():
    job, state = load("job.json"), the_state()
    if state.get("done"):
        return progress(job, state)
    if job["task"] not in TASKS:
        raise Refused("unknown_task")
    left = job["seconds"] - state["seconds"]
    if left > 1:
        learn(job, state, min(left, STEP_SECONDS))
    else:
        finish(job, state)
        state["done"] = True
    save("state.json", state)
    return progress(job, state)


def skip():
    job, state = load("job.json"), the_state()
    if state["workers"] <= 1:
        raise Refused("too_slow")
    state["workers"] = max(1, state["workers"] // 2)
    save("state.json", state)
    return progress(job, state)


def main():
    work = {"step": step, "skip": skip}[sys.argv[1]]
    try:
        answer = work()
    except Refused as e:
        answer = {"refused": str(e)}
    print("\n" + json.dumps(answer, allow_nan=False))


if __name__ == "__main__":
    main()
