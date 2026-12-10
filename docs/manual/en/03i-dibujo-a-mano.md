# Freehand drawing

The **Freehand drawing** tool (shortcut `D`, in the Tools group) draws with a tablet pen, a mouse or a finger and, on release, leaves a **clean centre line**: a stroke with no thickness, few nodes and Bézier curves, ready to cut or engrave. It is meant for signatures, sketches and hand-made lettering.

## How to use it

1. Pick the tool (`D` or the pencil icon in the tool palette) and the layer you want to draw on.
2. Draw on the canvas. While you draw you see the **ink**, smoothed to remove hand tremor.
3. On release, the engine fits the stroke and adds **one new vector object** to the active layer, selected. It is **a single history step**: one `Ctrl+Z` removes all of it. You can keep drawing without changing tools.
4. `Esc` in the middle of a stroke discards it without leaving anything behind.

A tap with no drag, or a tiny stroke, creates nothing.

## What it does with your stroke

- **It reduces points and fits Bézier curves.** Corners are kept as nodes and smooth stretches become curves. No point of the stroke ends up farther from the result than the **tolerance**.
- **The tolerance follows the zoom**: about 1.5 screen pixels (between 0.02 and 1 mm). Zoom in and the fit is more faithful; zoom out and it is simpler. What you see is what you get.
- **Pressure only changes the thickness of the on-screen ink.** A stroke drawn with heavy or light pressure gives exactly the same geometry.

## Toolbar options

The bar over the canvas has four on/off buttons:

| Option | What it does |
|---|---|
| **Auto-close** (on by default) | If the stroke ends within about 10 pixels of where it started, it is closed and becomes a closed shape. |
| **Join to nearby ends** | If the start or the end lands within about 10 pixels of the end of another **open** path on the same layer, the end snaps exactly onto it. The other object is not touched; you can merge them afterwards with **Join** (Arrange menu). |
| **Snap to 0, 45 and 90°** | Straightens an almost straight stroke (within 6° of those angles) so it is exact. It only acts on strokes that are a single straight line. |
| **Draw with finger** | By default a finger does not draw (see below). With this option it leaves strokes too. |

## Pen, fingers and mouse

- **Mouse and trackpad** work as always; this tool changes nothing in the other tools.
- **The pen draws and selects**: with the other tools it acts like a mouse.
- **With Freehand drawing, one finger pans the view** instead of drawing, so resting your hand does not leave marks.
- **Two fingers pan and zoom** at once, with any tool. If a first finger had started something (a selection, a drag), it is discarded when the second one arrives.
- **While the pen is down, touches are ignored** (your palm). If the pen arrives while fingers are already on the canvas, those touches are cancelled and ignored until they lift.
- If the system cancels a stroke (for example, a notification), it is discarded without leaving anything behind.

## What is missing or different

- **It does not recognise shapes** (circle, rectangle, line) when you hold the pen still, and it does not snap to the grid: you get the fitted stroke, nothing more. For exact shapes use the shape tools.
- **Tested with synthetic events and with the mouse**; **not yet with a real Wacom, Surface or iPad**. If you try it on one, tell us how it went.
- The pen's coalesced events (`getCoalescedEvents`) are used when the browser offers them; on non-secure connections strokes may arrive with fewer points.
- It is a desktop tool: editing from a tablet over the local network is future work.
