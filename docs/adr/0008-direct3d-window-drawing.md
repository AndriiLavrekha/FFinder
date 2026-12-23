# ADR 0008: Direct3D Window Drawing

Status: accepted

Date: 2026-12-23

## Context

Resizing the window stuttered and froze. On a laptop with AMD integrated graphics, each size change took 184 ms in the median and up to 1.4 seconds. Most of that time was spent in the OpenGL driver, which also kept a thread busy while the window was idle.

## Decision

- Draw the window with Direct3D 12 through `wgpu`, the other backend that `eframe` supports. Remove the OpenGL backend.
- Prefer the low-power graphics card, limit waiting frames to one, and request small memory blocks.
- Keep the settings in one place, `ffinder_gui::window_options`, for the tray window and the standalone window.

## Consequences

- With the other changes of the same day, a size change takes 16 to 20 ms in the median on the same computer. The slowest step in each of five runs took 24 to 109 ms. One of the five runs also had a single 2.4 second stall while dragging a column. Its cause is unknown, and it did not happen again.
- The program file grows by about 4 MB, and the window uses about 35 MB more memory.
- Windows 10 and later include Direct3D 12 and a software version of it for computers without a suitable graphics card.
- FFinder adds no unsafe code. The unsafe graphics calls stay inside the dependency.

## Alternatives Considered

- OpenGL without waiting for the display: no better in the measurement.
- Direct3D 12 on the high-performance graphics card: equally fast, but uses more power.

## Validation

- Scripted resizing, scrolling and column dragging in the real window, before and after the change.
- Not tested: a computer without a graphics card, Windows 10, and a graphics driver update while FFinder is running.
