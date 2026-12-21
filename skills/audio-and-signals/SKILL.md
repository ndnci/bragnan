---
name: audio-and-signals
description: "Analyses sound and signals: spectrum, filters, tempo and pitch with SciPy, librosa and FFmpeg."
tools: [workshop_run, workshop_files, workshop_batch]
category: media
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: signal
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Convert any audio or video with `ffmpeg` first (to WAV, mono, a known rate).
3. Use `$KIT_SIGNAL/bin/python`: SciPy for spectra and filters, librosa for tempo, pitch and spectrograms, PyWavelets for wavelets.
4. Draw the signal and its spectrogram as PNG, with axes in seconds and hertz.
5. Give figures with their units and the settings used (window, rate).
