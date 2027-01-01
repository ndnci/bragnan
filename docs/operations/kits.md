# Science kits

A science kit is ready-made software for the [workshop](../guide/workshop.md): Python, R or other
programs with their libraries, at versions tested together. An administrator installs a kit once, and
every workshop on the instance has it at once, read-only. The assistant uses it straight away, instead
of installing the same libraries for each person. Each kit also comes with two
skills that tell the assistant how to use it well; they appear in everyone's **Skills** once the kit is
installed.

No kit is installed unless an administrator chooses one. Kits need the code sandbox with its workshop
([Code sandbox and browser](sandbox.md#workshops)).

::: tip 3D works without a kit
The 3D scenes of an answer, the `.glb` and `.stl` models of Files and the **3D object** widget of a page are drawn by the browser: they need no kit. The
**3D and CAD** kit is for making precise parts, in STEP and STL, and the **Physics and robots** kit for simulating what moves.
:::

## The kits

| Kit | What it is for | Download | On the disk | Processors | Skills |
| --- | --- | --- | --- | --- | --- |
| Data and statistics (`data`) | Tables, statistics and charts: pandas, Polars, DuckDB, SciPy, statsmodels, matplotlib, seaborn | 0.4 GB | 2.1 GB | x86_64, aarch64 | `data-analysis`, `statistical-test` |
| Mathematics (`maths`) | Symbolic and numerical mathematics and graphs: NumPy, SciPy, SymPy, mpmath, NetworkX, GNU Octave | 0.5 GB | 2.4 GB | x86_64, aarch64 | `symbolic-maths`, `numerical-model` |
| R (`r`) | R with the tidyverse, data.table, R Markdown, lme4 and survival | 0.4 GB | 2.1 GB | x86_64, aarch64 | `r-analysis`, `r-mixed-models` |
| Machine learning (`ml`) | scikit-learn, XGBoost, LightGBM and PyTorch on the processor | 0.6 GB | 3.0 GB | x86_64, aarch64 | `train-a-model`, `neural-network` |
| 3D and CAD (`cad`) | Parametric parts in STEP and STL with CadQuery; meshes with Gmsh, trimesh and meshio | 0.7 GB | 3.3 GB | x86_64, aarch64 | `parametric-part`, `mesh-a-geometry` |
| Physics and robots (`simulation`) | Objects, machines and robots that move and touch, with MuJoCo; what a robot learns in simulation, with Gymnasium, Stable-Baselines3 and PyTorch on the processor | 0.6 GB | 2.9 GB | x86_64, aarch64 | `physics-simulation` |
| Fluid simulation (`cfd`) | OpenFOAM, Gmsh, meshio and PyVista | 0.6 GB | 3.1 GB | x86_64 | `openfoam-case`, `parameter-sweep` |
| Chemistry and materials (`chemistry`) | RDKit, Open Babel, ASE and pymatgen | 0.4 GB | 1.9 GB | x86_64, aarch64 | `molecule-properties`, `materials-and-atoms` |
| Biology (`biology`) | Biopython, scikit-bio, pysam; samtools, bcftools and minimap2 from Bioconda | 0.4 GB | 2.1 GB | x86_64, aarch64 | `sequence-analysis`, `reads-and-variants` |
| Medicine and studies (`medicine`) | Medical images (DICOM, NIfTI) and the statistics of studies: pydicom, NiBabel, lifelines, scikit-survival | 0.3 GB | 1.7 GB | x86_64, aarch64 | `survival-analysis`, `medical-images` |
| Maps (`maps`) | GeoPandas, GDAL, Shapely, Rasterio and pyproj | 0.4 GB | 1.9 GB | x86_64, aarch64 | `map-and-layers`, `coordinates` |
| Finance (`finance`) | QuantLib, arch, statsmodels and pandas | 0.4 GB | 1.8 GB | x86_64 | `price-instruments`, `volatility-model` |
| Optimisation (`optimisation`) | HiGHS, Pyomo, CVXPY and OR-Tools | 0.1 GB | 0.6 GB | x86_64, aarch64 | `linear-programme`, `what-if` |
| Astronomy (`astronomy`) | Astropy, astroquery and Skyfield | 0.4 GB | 2.1 GB | x86_64, aarch64 | `sky-positions`, `astro-data` |
| Image and signal (`signal`) | scikit-image, OpenCV, PyWavelets, librosa, SciPy and FFmpeg | 0.5 GB | 2.5 GB | x86_64, aarch64 | `image-processing`, `audio-and-signals` |
| Writing (`writing`) | LaTeX with Tectonic, and conversions between formats with Pandoc | 0.1 GB | 0.4 GB | x86_64, aarch64 | `latex-document`, `convert-documents` |

OpenFOAM and QuantLib are published for x86_64 processors only: on an ARM server, these two kits are
shown in red and cannot be installed. The exact packages and versions of each kit are in
[`kits/kits.json`](https://github.com/ndnci/bragnan/blob/main/kits/kits.json), with the licenses of
their main parts; the screen links each license to its text.

::: warning Not a medical device
Bragnan and the Medicine and studies kit are not medical devices. They are not meant to diagnose,
treat or prevent a disease, and their results do not replace the judgement of a health professional.
Data about patients stays under the rules that apply to it (in Europe, the GDPR; elsewhere, their own),
and the administrator decides whether it may be put on this server at all.
:::

## Install, update and uninstall

**Administration → Science kits** lists every kit with how well it fits on this server:

- **Green**: there is room on the disk, and a workshop has the memory the kit should have.
- **Orange**: it fits, with limits. A workshop has less memory than the kit should have (large work
  may stop), or the kit would leave little free space on the disk.
- **Red**: it cannot be installed here: not enough free space, or no version for this processor.

The measure comes from the code sandbox itself (the free space of the disk that holds the kits, and the
memory of one workshop), so it does not need the part that runs local models.

**Install** asks for the kit. The worker installs kits one at a time, in the background, in a container
of the workshop image that reaches the package registries only (conda-forge and Bioconda). It takes a
few minutes per kit. A window shows what the installation writes, line by line; close it and the installation goes
on, **Show the installation** opens it again. A failed installation says why, keeps what it wrote until the next one,
and can be tried again.

When a new version of Bragnan brings a newer version of a kit, the kit shows **Update**. Workshops keep
the version they have until the new one is ready, and workshops already open keep theirs until they
close; the old folder is then deleted. If an update fails, workshops keep the older version.

**Uninstall** removes the kit from workshops opened from then on, deletes its folder, and stops
offering its skills. What people made with a kit stays in their workshops.

Installations, updates and removals are in **Administration → Audit log**.

## At install time

The installer asks which kits to install, on a first install with the code sandbox (none by default).
Without a terminal, give them: `--kits data,maths,r`, or `--no-kits` to skip the question. The answer is
written as `BRAGNAN_INSTALL_KITS`, which only the creation of the first account reads; afterwards, kits
are managed on the screen.

## How it works

- Kits live in one Docker volume, `bragnan-kits`, mounted read-only at `/opt/kits` in every workshop.
  Each kit is a folder `<kit>-<version>` with its environment and a `kit.json` written last: a folder
  without it is not ready and is never offered.
- A workshop is told which kits are installed when it opens. Their programs come after the person's own
  in the search path, so software someone installed in their workshop wins over a kit's.
- The variables a kit sets when it is activated (OpenFOAM's, GDAL's data folders) are recorded at
  install time and given to the workshop.
- Free space: the code sandbox stops workshops when the disk gets too full. An installation does not
  start with less free space than that limit plus 3 GB.

## Kits that need the internet once

The workshop has no internet. Two kits reach it in a few cases, through **Work in the workshop with
internet access**, which asks first and reaches only the sites the administrator allows
([Code sandbox and browser](sandbox.md)):

- **Writing**: Tectonic downloads the LaTeX packages it needs the first time it compiles, from
  `relay.fullyjustified.net` and the address it redirects to. Allow them, or the first compilation
  fails; later ones work offline.
- **Astronomy**: astroquery reads online catalogs (SIMBAD, VizieR, Gaia). Allow the services you use.
