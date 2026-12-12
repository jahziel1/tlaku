# Design scripts

A **script** is a short JavaScript program that builds shapes and text for you: a grid of holes, letters on a circle, a plate with several names. You write it (or receive it from someone else), press **Preview**, see what it would do and decide whether to apply it.

> **Note:** a script **only designs. It never touches the machine:** it cannot connect it, move it, frame or start a job, and it cannot read or write files or use the internet either. That does not depend on a check: those functions simply do not exist inside the script.

## Before you start: what you should know

- **Nothing runs by itself.** Opening the dialog, opening a `.tlakuscript` file or double-clicking one **runs nothing**. The script runs only when you press **Preview**.
- **Read the code of a script you did not write** before running it, as with any program. When you open a file, Tlaku reminds you.
- **It runs isolated:** no internet, no files, with a maximum of **2 seconds** and limited memory. If it goes over or makes a mistake, you see the error with its line and your design does not change.
- **You decide:** the result is shown in the same Before / Proposal window that the MCP server uses. Applying makes **a single step** in the history ("Script: ..."): one **Undo** removes everything. Discarding changes nothing.
- If you change the design while looking at the proposal, it **expires** and you press Preview again. While a job is running from that tab it cannot be applied.

## Step by step

1. Go to **Tools > Design Scripts…**. The first time it comes with an example script.
2. Type or paste your script. Line numbers are on the left.
3. If objects are selected, the script sees them (`tlaku.doc.selection`); if not, it sees the whole design.
4. Press **Preview**. The Before / Proposal window appears with what is new highlighted.
5. **Apply** or **Discard**. When you apply, the dialog closes; when you discard, you go back to your code.
6. **Save…** writes the code to a `.tlakuscript` file (UTF-8 text) and **Open…** loads it again.

If something fails, the message gives the **line and column** and that line is marked in red in the editor.

## What a script looks like

```js
tlaku.script({
  api: 1,
  name: 'Row of circles',
  description: 'Five 10 mm circles spaced 15 mm apart.',
  run() {
    const { ops } = tlaku;
    for (let i = 0; i < 5; i++) {
      ops.addShape({ shape: 'circle', at: [10 + i * 15, 10], d_mm: 10 });
    }
  },
});
```

- A file defines **one** script with `tlaku.script({ api, name, description, run })`. Without that call, or with two, it is an error.
- Measurements are in **millimetres**; the origin is **bottom-left** and **Y grows upwards**.
- `tlaku.doc` is the design **read-only**: `layers`, `objects`, `selection` and `bounds_mm`.
- `tlaku.ops.*` are the design operations. They are the same as the MCP server's (`tlaku_apply_ops`): `addShape`, `addText`, `transform`, `boolean`, `offset`, `close`, `delete`, `duplicate`, `setLayer`, `simplify`, `removeSmall`, `bridges`, `split`, `fillHoles` and `polarArray`. Each returns the id of what it creates, to use in the next one.
- The order of the operations matters; they are all applied together or none is.

## Limits

| What | Limit |
|---|---|
| Preview time | 2 seconds |
| Memory | 32 MiB |
| Operations | 1000 per script |
| Code size | 64 KiB |

`eval`, `import`, `fetch`, timers, `Math.random` and anything asynchronous do not exist: the same preview always gives the same result.

## Common problems

- **"The file does not call tlaku.script":** the call that defines the script is missing.
- **"The script took longer than 2 s":** there is a very long or endless loop; check the exit condition.
- **"The script creates more than 1000 operations":** split the work into several scripts or combine shapes in one operation (for example `path` with SVG data).
- **The preview does not open:** a job is running from that tab, or another proposal is already open.
- **What comes next:** parameters with a form, geometry helpers and bundled examples, and using them from the tablet, are planned and do not exist yet.

For the technical detail and the safety design, see `docs/diseno-scripts.md` in the repository.
