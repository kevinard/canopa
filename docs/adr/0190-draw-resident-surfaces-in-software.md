# 0190. Draw resident surfaces in software

Status: accepted

## Context

The Shell and Notify run for the whole session and are still for most of it. With the
GPU renderer, the Shell held a Vulkan device all that time: about 78 MB of GPU memory
and 18 MB of driver libraries, more than everything else it allocates. Notify started
a device for each group of banners and dropped it afterwards.

Their surfaces are small: a bar, a panel, a banner. Only opening and closing a panel
animates. ADR 0189 already draws password dialogs in software for the same reasons.

glibc and Tokio add to this. Each busy thread gets its own heap arena, which keeps what
the thread frees, and Tokio starts one worker per processor.

## Decision

The Shell and Notify use the software renderer unless `ICED_BACKEND` names another.
exwlshell takes the choice as `ExWlSettings::renderer_backend`.

The Iced fork makes this look the same and cost less:

- surfaces have transparency, which needs an unreleased softbuffer;
- shadows and translucent borders draw as on the GPU, and rotated pictures draw at all;
- a scaled picture, which panel transitions draw on each frame, blends whole rows in
  fixed point, and a shadow computes distances only at its corners;
- each frame tells the compositor what changed. Without that, it uploads and draws the
  whole surface again.

A message redraws every surface unless `redraw_scope` says otherwise. The messages that
a frame itself sends, for accessibility and blur, redraw nothing: they would send more,
and keep the Shell, Notify and the compositor drawing for as long as a panel or a
banner shows.

Both run on `canopa_ui::resident`: two Tokio workers and two heap arenas. The Shell
trims its heap two seconds after the last panel or menu closes.

The lock screen, Files and Settings keep the GPU renderer. They draw whole windows and
scroll.

## Consequences

- The Shell holds no GPU memory, and a broken GPU driver cannot stop the bar.
- On a 1280 by 800 output, opening and closing panels takes slightly less processor time
  than with the GPU, compositor included. The cost grows with the panel's pixels, so a
  large and dense display can reverse that. `ICED_BACKEND=wgpu` restores the GPU
  renderer.
- A new message that a frame sends belongs in `redraw_scope`.
- A custom Iced shader widget cannot be used on these surfaces.
- The portal backend and the smaller daemons were measured with the same runtime
  settings and gained nothing, so they keep the defaults.
