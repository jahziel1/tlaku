# Design scripts

A **script** is a short JavaScript program that builds shapes and text for you: a grid of holes, letters on a circle, a plate with several names. You write it (or receive it from someone else), adjust its values in a form, press **Preview**, see what it would do and decide whether to apply it.

> **Note:** a script **only designs. It never touches the machine:** it cannot connect it, move it, frame or start a job, and it cannot read or write files or use the internet either. That does not depend on a check: those functions simply do not exist inside the script.

## Before you start: what you should know

- **Nothing runs by itself.** Opening the dialog, opening a `.tlakuscript` file or double-clicking one **runs nothing**. The script runs only when you press **Preview**.
- **Read the code of a script you did not write** before running it, as with any program. When you open a file, Tlaku reminds you and **does not even read its parameters** until you press **Read parameters**.
- **It runs isolated:** no internet, no files, with a maximum of **2 seconds** and limited memory. If it goes over or makes a mistake, you see the error with its line and your design does not change.
- **You decide:** the result is shown in the same Before / Proposal window that the MCP server uses. Applying makes **a single step** in the history ("Script: ..."): one **Undo** removes everything. Discarding changes nothing.
- If you change the design while looking at the proposal, it **expires** and you press Preview again. While a job is running from that tab it cannot be applied.

## Step by step

1. Go to **Tools > Design Scripts…**. The first time it comes with a minimal script; the **Examples** buttons load the numbered grid, the text on a circle or the name plates.
2. If the script declares **parameters**, their **form** appears above the code. Change the values you want; Tlaku remembers the ones for each script while the app stays open, and **Original values** puts back the author's.
3. Or type or paste your own script. Line numbers are on the left and the code is colored (keywords, texts, numbers and comments). When you stop typing, the form is read again by itself.
4. If objects are selected, the script sees them (`tlaku.doc.selection`); if not, it sees the whole design.
5. Press **Preview**. The Before / Proposal window appears with what is new highlighted.
6. **Apply**, **Adjust** or **Discard**. When you apply, the dialog closes. **Adjust** discards the proposal and takes you back to the form with your values so you can change them and try again; **Discard** goes back to your code without touching anything.
7. **Save…** writes the code to a `.tlakuscript` file (UTF-8 text) and **Open…** loads it again.

If something fails, the message gives the **line and column** and that line is marked in red in the editor. If the code does not even let the parameters be read, it says so under the examples without marking anything as a script error.

## What a script looks like

```js
tlaku.script({
  api: 1,
  name: 'Row of circles',
  description: 'Five 10 mm circles spaced 15 mm apart.',
  params: {
    count: { type: 'integer', label: 'How many', default: 5, min: 1, max: 50 },
    gap:   { type: 'number', label: 'Spacing', unit: 'mm', default: 15, min: 11, max: 100 },
  },
  run(p) {
    const { ops } = tlaku;
    for (let i = 0; i < p.count; i++) {
      ops.addShape({ shape: 'circle', at: [10 + i * p.gap, 10], d_mm: 10 });
    }
  },
});
```

- A file defines **one** script with `tlaku.script({ api, name, description, params, run })`. Without that call, or with two, it is an error. `params` is optional; so are `name_en` and `description_en`, in case the script is shared in English.
- Measures are in **millimetres**; the origin is **bottom-left** and **Y grows upwards**.
- `run(p)` receives the form values in `p`, already validated.
- `tlaku.doc` is the design, **read-only**: `layers`, `objects`, `selection` and `bounds_mm`.
- `tlaku.ops.*` are the design operations. They are the same as the MCP server's (`tlaku_apply_ops`): `addShape`, `addText`, `transform`, `boolean`, `offset`, `close`, `delete`, `duplicate`, `setLayer`, `simplify`, `removeSmall`, `bridges`, `split`, `fillHoles` and `polarArray`. Each returns the id of what it creates, to use in the next one.
- The order of operations matters; they are all applied together or none is.

## Parameters

Each parameter has `type`, `label` (the form label), `default` and, optionally, `label_en` (the label when the interface is in English). Up to **24** per script.

| `type` | `run` receives | Own fields |
|---|---|---|
| `number` | a number | `min`, `max`, `step`, `unit` (only a label, for example `'mm'`) |
| `integer` | a whole number | `min`, `max` |
| `text` | a text | `max_length` (200 by default) |
| `list` | an array of texts (one line per item, no empty lines) | `max_items` (100), `max_length` (200) |
| `bool` | `true` or `false` | |
| `choice` | one of the `value`s in `options` | `options: [{ value, label, label_en }]` |
| `layer` | a layer name (existing or to be created) | `default` is required |

**Tlaku validates and bounds the values before calling `run`:** a number out of range is clipped to `min`/`max`, a whole number is rounded, a text is cut to `max_length`, a list loses its empty lines and is cut to `max_items`, and an empty layer counts as its `default`. The script never sees a value outside what it declared. A mistake in the declaration (an unknown type, a `default` out of range, a misspelled field) is marked on the line of `tlaku.script`.

## Helpers a script has

All are pure functions: they touch nothing and do not change from one preview to the next.

| Helper | What for |
|---|---|
| `tlaku.geo.polar(cx, cy, r, degrees)` | `[x, y]` of the point on a circle (degrees counter-clockwise from +X) |
| `tlaku.geo.grid(cols, rows, dx, dy)` | array of `{ i, col, row, x, y }`; `row` grows upwards (up to 20,000 cells) |
| `tlaku.geo.rotate([x, y], degrees, [cx, cy])` | rotates a point around another (the origin by default) |
| `tlaku.geo.lerp(a, b, t)` | interpolates between two numbers or two points |
| `tlaku.geo.range(n)`, `range(a, b)`, `range(a, b, step)` | list of numbers (up to 100,000) |
| `tlaku.geo.round(n, decimals)` | rounds |
| `tlaku.geo.bboxUnion(...boxes)`, `bboxCenter(box)` | box that wraps several `[x0, y0, x1, y1]` boxes, and its center |
| `tlaku.measure.text(text, { size_mm, font, bold, italic, letter_spacing_mm })` | `{ w_mm, h_mm }`: the box that text would have with `addText` (the same text engine; up to 500 calls and 2000 characters) |
| `tlaku.rng(seed)` | seeded generator: `r()` gives a number in [0, 1); `r.int(a, b)`, `r.range(a, b)`, `r.pick(list)` and `r.shuffle(list)`. The same seed always gives the same values |
| `tlaku.doc.find(id)` | the object with that id, or `null` |
| `tlaku.doc.byLayer(name)` | the objects of a layer (case-insensitive) |
| `tlaku.doc.selectionBounds()` | the box of what is selected, or `null` if nothing is |

## The three included examples

- **Numbered grid:** columns × rows of squares with their number engraved in the middle (up to 20 × 20 = 800 operations).
- **Text on a circle:** spreads the letters of a text along an arc, each turned toward the center, with an optional ring.
- **Name plates:** one plate per name in the list, as wide as the text needs (it uses `tlaku.measure.text`), with a hole to hang it.

They are normal `.tlakuscript` files: load them, see how they are made and change them.

## Limits

| What | Limit |
|---|---|
| Preview time | 2 seconds |
| Memory | 32 MiB |
| Operations | 1000 per script |
| Parameters | 24 per script |
| Code size | 64 KiB |

`eval`, `import`, `fetch`, timers, `Date`, `Math.random` and anything asynchronous do not exist: the same preview always gives the same result (for repeatable randomness, use `tlaku.rng(seed)`).

## Common problems

- **"The file does not call tlaku.script":** the call that defines the script is missing.
- **"The script definition is not valid":** a parameter is declared wrongly; the message says which one and the line points at `tlaku.script`.
- **"The script took more than 2 s":** there is a very long or infinite loop; check the exit condition.
- **"The script creates more than 1000 operations":** split the work into several scripts or join shapes with a single operation (for example `path` with SVG data).
- **The form does not appear:** the script does not declare `params`, or its code has an error (it is reported under the examples). If the code comes from a file, press **Read parameters**.
- **The preview does not open:** a job is running from that tab, or another proposal is already open.
- **What comes next:** "My scripts" in a folder of their own is planned and does not exist yet. From the tablet you can already open, save on the device and run scripts (**More → Scripts**; only the parameters are adjusted there, the code is not edited: see "Design from a tablet").

For the technical detail and the security design, see `docs/diseno-scripts.md` in the repository.
