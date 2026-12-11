# Job queue and job history

Two tools for anyone who cuts or engraves several pieces in a row: the **job queue**, which walks you from one document to the next without ever leaving the machine on its own, and the **job history**, which remembers how each job turned out and with which settings.

## Job queue

**Machine > Job Queue…** opens the list of pending jobs. Each item is a **document open in a tab** or a **`.tlaku` file** (opened in a tab when its turn comes), with its **number of copies** and, if you want, a **step reminder** ("switch to 3 mm MDF") shown before that job starts.

![The confirmation step between two queue jobs](../../../apps/desktop/docs/screenshots/72-cola-paso-confirmacion.png)

### The rule that never changes: the queue never moves on by itself

A laser that nobody is watching is a fire hazard. That is why the queue is **guided**, not an unattended mode:

1. **Between one job and the next, the queue always stops** and opens **Next queue job**. This also applies to the copies of the same document: each copy asks for its own confirmation (useful to swap the workpiece).
2. There you must tick that you **changed the material or placed the workpiece**, that you are **next to the machine with the area clear**, and the boxes of your checklist (the one in the [start dialog](09-enviar-con-seguridad.md)). While one is missing, **Continue** stays disabled.
3. Optionally you can **Frame** the job to see where it will land, **skip it**, **pause** or **stop** the queue.
4. **Continue sends nothing**: it brings the document to the front and opens the **regular start dialog**, with its pre-flight review and its checklist. The job goes out when you confirm there.
5. If you close the step window with **Not now** (or `Esc`), the queue keeps waiting; the **Queue 2/5 · Waiting for your confirmation** pill (bottom left) reopens it.

If a job **fails or is cancelled**, the queue **stops** and does not offer the next one; when you retry it asks for confirmation again. Stopping the queue while a job is already on the machine **does not cancel it**: it runs to the end and the queue does not continue afterwards.

### What you can do with the list

- **Add** the current tab, all open tabs, or `.tlaku` files. Up to 50 jobs.
- **Reorder** with the arrows, **change the copies** (1 to 99), **skip** a job (it can be put back), **remove** it or **remove the finished ones**. What is on the machine cannot be removed or skipped.
- **Pause the queue**: while waiting for confirmation it stops asking until you **Resume**; with a job running, it pauses **when that job ends**. Pausing the queue does not pause the machine (that is the job's **Pause**).
- See the **overall progress** (jobs finished, bar and percentage) and the **estimated time left** (from each tab's preview, or how long that file took last time; if data is missing it says so).
- If a tab without a file is closed, its job can no longer be opened: the queue stops when it reaches it and tells you.
- The queue remembers **which files, how many copies and which reminders** it has between sessions. A queue that was only set up **starts stopped with no copies done**: nothing is sent until you start it and confirm each step. Unsaved tabs are not remembered. If the queue was **left half done** when you closed, see "Resuming a half-done queue".

### Resuming a half-done queue

If you close Tlaku with the queue half done (some copy already finished, or a job on the machine), opening it again shows **A queue was left half done**: how many jobs you had completed, which one you were on and its copy. You choose:

- **Resume where it left off:** the queue comes back with its progress and stops at the step it was on, **asking for the usual confirmation** (material, clear area and the checklist) and then the start dialog. **Resuming sends nothing.**
- **Later** (or `Esc`): the queue comes back **paused** with its progress; resume it whenever you like from **Machine > Job queue...** with **Resume**.
- **Start over:** the list with no copies done and stopped, like a freshly built queue.
- **Discard the queue:** empties it.

Before offering it, Tlaku checks the queue's files:

- If one **no longer exists** (or cannot be opened), it says so and, on resume, that job is **skipped** so the queue does not get stuck.
- If one **changed** since the queue last moved on (you edited it or another program replaced it), it says so: check that the design is the one you want before continuing. The comparison uses the file's content; saving it yourself after the last step also counts as a change.
- If a **job was on the machine** when you closed, that copy **does not count as done** and is asked for again: check the part and the material before repeating it.
- Jobs from **unsaved tabs** cannot be remembered; the notice says how many there were.

**Limits:** the progress is remembered only on the computer where you closed it (it does not travel in backups or bundles), and the resumed queue goes back to the start of that step in the list, not to the middle of a job: what was already on the machine is not continued on its own (that is what **Resume an interrupted job** is for, if your machine supports it).

The **live view** shows in one line which step the queue is on ("Queue: job 2 of 5 · "lid.tlaku", copy 1 of 3").

### With the phone

The [phone remote control](09e-control-desde-el-celular.md) **shows the queue** (status, progress, time left, the current job and the list) in a read-only card. **Confirming the next job from the phone** follows the same rules as starting a job from it, plus one: tick the checklist on the phone (with a fourth box, *I already changed the material or the workpiece*) and the document the queue is waiting for must be **framed on the computer** and be the one in the active tab. If that is not met, the phone says why and it is done from the computer. The phone can never advance the queue any other way.

## Job history

**Help > Job History…** (formerly "Job Log") keeps, for every job you sent to a machine from this computer:

- **Date and time**, **machine**, **document** (name and path) and the **tab** it came from.
- **Estimated** and **actual time** (without pauses), and the **result**: **Finished**, **Cancelled**, **Failed**, **Interrupted** (with the percentage and **Continue** if a checkpoint remains; also if the app closed in the middle of a job) or **Running**.
- The **layers** that went out with their **speed, power, passes, mode and interval** (and angle, bidirectional, air assist and kerf), the **material** from your library whose settings match the layer's, the **area** of the shapes and the **cut length**.
- A **thumbnail** of the toolpath and your **notes** (edited in the detail and saved automatically).

![A history job's detail: data, layers with their settings, notes and actions](../../../apps/desktop/docs/screenshots/73-historial-detalle.png)

### Search and filter

Above the table there is a search box (document, path, tab, machine, material, layers, message and notes; case and accent insensitive) and filters by **machine**, **material**, **result** and **dates** (from and to). **Clear filters** resets them.

### Repeat with these settings

In the detail, **Repeat with these settings** opens the job's document (if it is already open, its tab is activated; if the file no longer exists, it offers to use the active tab) and shows **which layer settings would change** (speed, power, passes...). On confirming they are applied as **one Undo step**. It **sends nothing to the machine**: you check the preview and send it with the regular start dialog.

### Export to CSV

**Export CSV** saves the rows you are looking at (with filters applied) to a `.csv` any spreadsheet opens: date, machine, document, path, tab, material, result, message, estimated and actual times, area, length, layer summary and notes. Cells that look like formulas are protected.

### Where it is stored

Only on this computer, in a file (`job-history.jsonl`, one job per line) inside the **application data folder**; it does not travel in the project or in bundles, it never leaves your computer, and Tlaku windows share it. It keeps **up to 1000 jobs** by default (**Keep up to**, at the bottom of the history, or **Preferences > Files**: 20 to 20,000); the oldest are dropped when exceeded. The previous version's log (200 jobs) is **migrated automatically** the first time. **Remove from the history** deletes one job and **Clear the log** deletes them all (both ask for confirmation). History jobs still feed the **calibrated estimate** in [Cost and price](07c-costos-y-precio.md).

It does not record G-code exports or what you send from the console.
