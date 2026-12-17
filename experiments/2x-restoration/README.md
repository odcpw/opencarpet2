# Desktop 2× restoration

The desktop player can display a Scale2x restoration of the original indexed art. The builder uses the retail DATA files and prepared menu cache and preserves the original sprite frame identities.

After installing the original game, run from the repository root with Python, NumPy and a C++ compiler available:

```sh
python3 experiments/2x-restoration/build_hd_owner_pack.py --owner '/path/to/CD_Files/DATA'
./play desktop --hd-art
```

The default output is `private/experiments/hd-owner-pack/`. Use `--output` when building and `MC2_HD_ART_PACK` when playing to select another directory.
