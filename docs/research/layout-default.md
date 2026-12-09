# Pipeline layout default candidate

Enable existing narrow local pipeline storage in CLI defaults; explicit FASTC_PIPELINE_LAYOUT=0 remains canonical. Existing proof conditions and library defaults unchanged. Test default vs explicit generated C and output parity with symbolic and other optimization flags disabled. The chosen workload is not asserted to trigger layout; existing layout-specific golden tests are also required. Research branch only; validation pending.

## Recorded symbolic baseline

User local Ryzen 7 7700X WSL2, commit 9dc3a3d, bench/pipeline_virtual.fc, 50 alternating standalone executions per mode including process startup: canonical min/median/max 45.1182/49.3409/81.4719 ms; symbolic 4.8292/5.2573/6.2852 ms. All outputs 11951893296. Separate five runs per mode median peak RSS 37200 vs 1388 KiB. 9.39x median speedup, 96.27% lower RSS. Not a cross-language benchmark.
