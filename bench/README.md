# Recompilation benchmark

Measures how well the decompiled output recompiles: decompile a jar with
the release build, then run whole-output `javac` over the result and count
errors.

```bat
cargo build --release
bench\bench.bat                      :: gson 2.11.0 (auto-downloaded if missing)
bench\bench.bat path\to\other.jar    :: any jar
powershell -File bench\count_err.ps1 :: error messages grouped by count
powershell -File bench\symbols.ps1   :: missing symbols grouped by name
powershell -File bench\grep_err.ps1 -Pattern "cannot find symbol" -Limit 10
bench\diffruns.bat                   :: determinism: two runs must be identical
```

Requires a JDK (`javac` on PATH). All scratch output lands in `bench/work/`
(gitignored): `out/` (decompiled sources), `javac_err.txt`, `classes/`.

Methodology notes:

- The output directory is wiped before each run — stale files skew counts.
- `javac -Xmaxerrs 5000` so counts are not truncated.
- For jars containing `module-info.class`, remove the emitted
  `module-info.java` before compiling: a broken module descriptor makes
  javac bail out early and under-report errors massively (see README).

Baseline when this harness landed: gson 2.11.0 → 644 javac errors,
644 on repeated runs, `diffruns` diff count 0. (Since reduced to 333
by the import/type-variable/literal-coercion fixes that followed.)
