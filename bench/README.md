# Benchmarks

Everything in the README's benchmark sections comes from these scripts. The data is fetched, not stored: the repository holds no photos and no third-party samples.
Pin: Python 3.13, Pillow 13.0.0 (libjpeg-turbo 3.2.0, libwebp 1.6.0, zlib-ng 2.3.3), pyvips 3.2.0 with libvips 8.18.8 (`pip install "pyvips[binary]"`), ImageMagick 7.1.2-38 Q16
(the official portable Linux build from the GitHub release; it needs `libgomp.so.1`).

```sh
# 0. build the binary: scripts/build.sh   (O3, --proved).  Packages go into a directory outside the repo:
pip install --target ~/safeimg-pylib pillow numpy
pip install --target ~/safeimg-benchlib "pyvips[binary]"
export PILLOW_PATH=~/safeimg-pylib VIPS_PATH=~/safeimg-benchlib MAGICK=/path/to/magick OMP_NUM_THREADS=1

# 1. photos (62 Wikimedia Commons featured pictures) and the correctness test set (330 re-encodes of them in every mode)
python3 bench/fetch_photos.py ~/safeimg-samples/photos
python3 bench/make_testset.py ~/safeimg-samples/photos ~/safeimg-samples/testset --count 330

# 2. decoder correctness against Pillow                       -> results/correctness.md
python3 bench/correctness.py bin/safeimg ~/safeimg-samples/testset
# 3. thumbnail agreement and speed                            -> results/thumbs.md, results/speed.md
python3 bench/thumbs.py bin/safeimg ~/safeimg-samples/photos 20
python3 bench/speed.py bin/safeimg ~/safeimg-samples/photos
# 4. safety table over public malformed samples (pinned commits, data only)    -> results/safety.md
bench/fetch_samples.sh ~/safeimg-samples2
python3 bench/safety.py bin/safeimg ~/safeimg-samples2/corpus --extra tests/fixtures
# 5. paste the tables into the README
python3 bench/update_readme.py
```

`results/` holds the last run (markdown tables and JSON). `fetch_samples.sh` writes `corpus/MANIFEST.sha256`, the SHA-256 of every sample used.

Method notes:

- **Correctness** compares RGBA pixels where both decoders say the pixel is not fully transparent, so a difference in how a tool fills transparent pixels does not count.
  PSNR 99 means identical. 16-bit grayscale is scaled to 8 bits with rounding on both sides.
- **Agreement** is PSNR against Pillow's full-size decode resized with Lanczos (no draft mode, no reduction gap). It is a yardstick, not a ground truth.
- **Speed** runs every tool single-threaded on every photo 3 times after a warm-up pass and sums the per-image median. CPU time (user+system) is the headline on this shared host,
  wall time is also reported. CLIs (safeimg, ImageMagick) are measured per process including start-up, the libraries (Pillow, libvips) in-process.
- **Safety** counts any exit status other than 0 or 1, any signal, any timeout (30 s) as a crash. It does not run other tools on the samples.
