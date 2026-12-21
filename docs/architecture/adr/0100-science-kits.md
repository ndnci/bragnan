# ADR-0100: Science kits for the workshop, and series of runs

Status: Accepted · Date: 2026-12-21 · Amends [ADR-0088](0088-skills-catalog.md),
[ADR-0090](0090-workshop.md)

## Context
The workshop (ADR-0090) lets the assistant install software for one person. Scientific work needs large
stacks (pandas and SciPy, R and its packages, OpenFOAM, RDKit, GDAL, LaTeX) that take minutes and a
gigabyte or more to install, would be installed again by each person, and break when their versions do
not fit together. Researchers also run the same computation for many values, which one command at a time
turns into dozens of steps.

## Decision
- **A kit is a fixed recipe**: conda-forge (and Bioconda) packages at exact versions, solved together for
  x86_64 and aarch64, in `kits/kits.json` with its sizes, the memory it should have, the licenses of its
  main parts and two skills. Fifteen kits: data, maths, R, machine learning, CAD (CadQuery; OpenSCAD is
  not on conda-forge), fluids (OpenFOAM, x86_64 only), chemistry, biology, medicine, maps, finance
  (QuantLib, x86_64 only), optimisation, astronomy, image and signal, writing (Tectonic and Pandoc).
  None is installed by default.
- **Installed once for the instance**, by an administrator (capability `features`), in one Docker volume
  `bragnan-kits` mounted read-only at `/opt/kits` in every workshop. The sandbox controller installs a
  kit in a container of the workshop image, as the same unprivileged user, reaching the package
  registries only, with micromamba into `/opt/kits/<kit>-<version>/env`; it records the activation
  variables and writes `kit.json` last. A folder without it is never used and is deleted.
- **The database says what is wanted** (`instance_kits`, a system table no tenant role reads); the
  controller keeps no list. The worker moves kits along one installation at a time, and deletes what
  nobody uses: a version an update replaced is kept 70 minutes, the longest a workshop lives. A failed
  update keeps the version workshops have.
- **Workshops get the kits when they open**: their folders are passed by the agent, checked by the
  controller, and put after the person's own software in the search path, so what a person installed
  wins.
- **The fit is measured by the sandbox controller** (the free space of the kits volume, the memory of a
  workshop, the processor), not by the part that runs local models: green, orange or red on the screen.
- **Skills come with their kit**: the shipped skills of a kit (`kit:` in their header) reach people when
  it is installed and leave when it is uninstalled, unless the person changed them.
- **The installer asks** on a first install with the code sandbox (none by default), or takes `--kits`;
  the first account asks for them.
- **`workshop_batch`** runs one command for up to 200 rows of values, in the workshop without network, at
  most as many at once as the workshop has processors and 16, within one time limit; each name in braces
  is replaced by the row's value quoted for the shell, and lines `RESULT name=value` become columns of a
  table. It does not ask first, like `workshop_run`.
- **The medicine kit says it is not a medical device**, on its screen and in its documentation.

## Alternatives considered
- **One image per kit, or kits baked into the workshop image.** Rejected: the image would grow by about
  30 GB for kits most instances never use, and each change would mean a new image.
- **Installing kits in each person's workshop.** Rejected: the same gigabytes once per person, minutes of
  waiting at first use, and versions that drift apart.
- **pip and PyPI wheels.** Rejected: OpenFOAM, GDAL, R, Octave and Tectonic are not Python packages;
  conda-forge has them all with the same solver.

## Consequences
- An instance that installs every kit uses about 30 GB of disk more; the screen says how much each takes.
- Kit versions change with Bragnan releases: the catalog is part of the binary, and **Update** moves an
  instance to it.
- Two kits need the internet once in a while (Tectonic's packages, astroquery's catalogs), through the
  workshop's online runs, which ask first and reach only the allowed sites.
- A kit's software runs with the same isolation as anything else in the workshop: gVisor, no network,
  no access to the server, files or vault.
