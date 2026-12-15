# bevy-bindless-shader-buffer

This benchmark measures [bevyengine/bevy#26982](https://github.com/bevyengine/bevy/pull/26982),
which fixes [#26960](https://github.com/bevyengine/bevy/issues/26960).

The bug: when only the plain data of a bindless material changes, Bevy can normally update the
data in place (the fast path). For a material with a `ShaderBuffer` binding, the check that
allows this looked in the wrong map, so it always failed. Every update then freed and
reallocated the material's slab slot and rebuilt the slab's bind group.

`baseline/` builds against `32cacb4`, the parent of the fix. `fix/` builds against `30de058`,
the head of the PR. Both binaries compile the same `shared/bench.rs`.

## How it works

The app spawns `--materials` instances of a bindless material, each with its own texture, a
shared `ShaderBuffer` and one cube. Every frame it changes the color, a plain-data field, of
`--changed` of those materials, spread evenly across all slabs. It renders with vsync off and
reports frame times after a warmup.

`--material control` uses the same material without the `ShaderBuffer` binding. That material
takes the fast path on both commits, so the two builds should match. At startup the app prints
`bindless: true|false`, because the code the PR changes only runs when the GPU supports
bindless.

## Usage

```sh
./scripts/compare.sh            # all scenarios, 3 alternating repeats
./scripts/compare.sh 5          # 5 repeats
SCENARIOS="storage:10000:5000 control:10000:5000" ./scripts/compare.sh

cargo run --release -p bench-fix -- --help
cargo run --release -p bench-baseline -- --materials 10000 --changed 5000

# Per-system CPU time breakdown. Tracing overhead inflates the frame times.
cargo run --release -p bench-baseline --features profile -- --materials 1000 --changed 100
```

A scenario has the form `material:materials:changed`.

## Results

These numbers come from an Apple M4 Max running macOS 15, with a release build and 3 repeats
of 500 frames. Each value is the median across runs.

| Scenario | Baseline fps | Fix fps | Gain |
| --- | ---: | ---: | ---: |
| storage, 1000 materials, 100 changed per frame | 432 | 489 | 1.13× |
| storage, 10000 materials, 0 changed | 58 | 58 | 1.00× |
| storage, 10000 materials, 100 changed | 56 | 57 | 1.02× |
| storage, 10000 materials, 1000 changed | 53 | 56 | 1.06× |
| storage, 10000 materials, 5000 changed | 24 | 57 | 2.32× |
| control, 10000 materials, 5000 changed | 56 | 56 | 1.00× |

The gain grows with the number of materials changed per frame. The fix removes CPU work on the
render thread, so it only raises fps when that thread is the bottleneck. When frames are limited
by the GPU or by waiting for the swapchain, the saving shows up only in the `profile` breakdown.
For example, with 1000 materials and 100 changed per frame, the baseline spends about 0.4–0.7 ms
per frame in `prepare_material_bind_groups`, rebuilding slab bind groups. With the fix that drops
to almost nothing.

## Notes

- The material uses `#[data(0, T, binding_array(10))]`, as `StandardMaterial` does. A
  struct-level `#[uniform(0, T, binding_array(10))]` creates a new buffer on every change, so it
  never takes the fast path, before or after the fix. Materials declared that way won't benefit
  from this PR.
- The benchmark needs a GPU with bindless support and opens a window.
